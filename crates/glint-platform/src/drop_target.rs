//! Native OLE drop import. Real files remain references; virtual files and image
//! bytes are materialised in Glint's own DropCache only after a confirmed drop.
use std::cell::Cell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
    mpsc::{self, Receiver, Sender},
};
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, HWND, POINTL};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapEncoderNoCache,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::Marshal::CoMarshalInterThreadInterfaceInStream;
use windows::Win32::System::Com::StructuredStorage::CoGetInterfaceAndReleaseStream;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, DVASPECT_CONTENT, FORMATETC, IDataObject, IStream,
    STGMEDIUM, STREAM_SEEK_SET, TYMED_HGLOBAL, TYMED_ISTREAM,
};
use windows::Win32::System::DataExchange::{GetClipboardFormatNameW, RegisterClipboardFormatW};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl, OleInitialize,
    OleUninitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{
    DragQueryFileW, HDROP, IDataObjectAsyncCapability, SHCreateMemStream,
};
use windows::core::{HRESULT, Interface, PCWSTR, implement};

const MAX_FILES: usize = 60;
const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_JOBS: usize = 2;
static JOBS: AtomicUsize = AtomicUsize::new(0);
type ImportResult = Result<Vec<PathBuf>, String>;

pub(crate) struct DropRegistration {
    hwnd: HWND,
    _target: IDropTarget,
    results: Receiver<ImportResult>,
    alive: Arc<std::sync::atomic::AtomicBool>,
}
impl DropRegistration {
    pub fn new(hwnd: HWND) -> windows::core::Result<Self> {
        unsafe {
            OleInitialize(None)?;
        }
        let (tx, results) = mpsc::channel();
        let alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let target: IDropTarget = IslandDropTarget {
            hwnd,
            supported: Cell::new(false),
            tx,
            alive: alive.clone(),
        }
        .into();
        if let Err(e) = unsafe { RegisterDragDrop(hwnd, &target) } {
            unsafe {
                OleUninitialize();
            }
            return Err(e);
        }
        Ok(Self {
            hwnd,
            _target: target,
            results,
            alive,
        })
    }
    pub fn drain(&self) -> impl Iterator<Item = ImportResult> + '_ {
        self.results.try_iter()
    }
}
impl Drop for DropRegistration {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
        unsafe {
            let _ = RevokeDragDrop(self.hwnd);
        }
        // Destroy the interface before releasing this thread's OLE apartment.
        // _target's remaining reference is harmless (only plain Rust fields in its destructor).
        unsafe {
            OleUninitialize();
        }
    }
}

#[implement(IDropTarget)]
struct IslandDropTarget {
    hwnd: HWND,
    supported: Cell<bool>,
    tx: Sender<ImportResult>,
    alive: Arc<std::sync::atomic::AtomicBool>,
}
impl IslandDropTarget {
    fn effect(&self, pt: &POINTL, effect: *mut DROPEFFECT) {
        if effect.is_null() {
            return;
        }
        let allowed = self.supported.get()
            && crate::window::ole_drop_contains(self.hwnd, pt.x, pt.y)
            && JOBS.load(Ordering::Acquire) < MAX_JOBS;
        unsafe {
            *effect = if allowed && (*effect).0 & DROPEFFECT_COPY.0 != 0 {
                DROPEFFECT_COPY
            } else {
                DROPEFFECT_NONE
            };
        }
    }
}
#[allow(non_snake_case)]
impl IDropTarget_Impl for IslandDropTarget_Impl {
    fn DragEnter(
        &self,
        data: Option<&IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        self.supported.set(data.is_some_and(supported));
        self.effect(pt, effect);
        Ok(())
    }
    fn DragOver(
        &self,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        self.effect(pt, effect);
        Ok(())
    }
    fn DragLeave(&self) -> windows::core::Result<()> {
        self.supported.set(false);
        Ok(())
    }
    fn Drop(
        &self,
        data: Option<&IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        self.supported.set(data.is_some_and(supported));
        self.effect(pt, effect);
        if effect.is_null() || unsafe { *effect } == DROPEFFECT_NONE {
            return Ok(());
        }
        let Some(data) = data else {
            return Ok(());
        };
        log_formats(data);
        if JOBS
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_JOBS).then_some(n + 1)
            })
            .is_err()
        {
            unsafe {
                *effect = DROPEFFECT_NONE;
            }
            return Ok(());
        }
        let job = Job;
        // Honour OLE's asynchronous extraction contract when the source provides it.
        // Other sources are read before Drop returns; never retain an un-marshalled STA object.
        let work = async_source(data)
            .map(Work::Async)
            .unwrap_or_else(|| Work::Captured(capture(data)));
        let tx = self.tx.clone();
        let alive = self.alive.clone();
        let spawn = std::thread::Builder::new()
            .name("glint-drop-import".into())
            .spawn(move || {
                let _job = job;
                let sta = Sta::new();
                let result = if let Some(_sta) = sta {
                    let dir = glint_core::GlintConfig::data_dir().join("DropCache");
                    match work {
                        Work::Captured(p) => p.and_then(|p| materialise(p, &dir, &alive)),
                        Work::Async(m) => m.extract(&dir, &alive),
                    }
                } else {
                    Err("无法初始化图片导入，请再试一次".into())
                };
                if alive.load(Ordering::Acquire) {
                    let _ = tx.send(result);
                }
            });
        if spawn.is_err() {
            unsafe {
                *effect = DROPEFFECT_NONE;
            }
            let _ = self.tx.send(Err("图片导入暂时繁忙，请重试".into()));
        }
        self.supported.set(false);
        Ok(())
    }
}
struct Job;
impl Drop for Job {
    fn drop(&mut self) {
        JOBS.fetch_sub(1, Ordering::AcqRel);
    }
}
struct Sta;
impl Sta {
    fn new() -> Option<Self> {
        unsafe {
            OleInitialize(None).ok()?;
        }
        Some(Self)
    }
}
impl Drop for Sta {
    fn drop(&mut self) {
        unsafe {
            OleUninitialize();
        }
    }
}

// Only this COM-created marshal stream crosses threads, not IDataObject or arbitrary IStream.
struct Marshalled {
    raw: usize,
}
impl Drop for Marshalled {
    fn drop(&mut self) {
        if self.raw == 0 {
            return;
        }
        // Failed worker launch / cancelled extraction must also end the source operation.
        if let Some(_sta) = Sta::new() {
            if let Ok(data) = self.unmarshal() {
                if let Ok(a) = data.cast::<IDataObjectAsyncCapability>() {
                    unsafe {
                        let _ = a.EndOperation(E_FAIL, None, 0);
                    }
                }
            }
        }
        if self.raw != 0 {
            unsafe {
                drop(IStream::from_raw(self.raw as *mut _));
            }
            self.raw = 0;
        }
    }
}
impl Marshalled {
    fn unmarshal(&mut self) -> windows::core::Result<IDataObject> {
        let stream = unsafe { IStream::from_raw(self.raw as *mut _) };
        self.raw = 0;
        let result: windows::core::Result<IDataObject> =
            unsafe { CoGetInterfaceAndReleaseStream(&stream) };
        // CoGetInterfaceAndReleaseStream consumes its stream reference, on success AND failure.
        std::mem::forget(stream);
        result
    }
    fn extract(mut self, dir: &Path, alive: &std::sync::atomic::AtomicBool) -> ImportResult {
        let data = self
            .unmarshal()
            .map_err(|_| "源应用已取消图片导出，请重新拖入".to_string())?;
        let result = capture(&data).and_then(|p| materialise(p, dir, alive));
        if let Ok(a) = data.cast::<IDataObjectAsyncCapability>() {
            let success = result.is_ok();
            unsafe {
                let _ = a.EndOperation(
                    if success { HRESULT(0) } else { E_FAIL },
                    None,
                    if success { DROPEFFECT_COPY.0 } else { 0 },
                );
            }
        }
        result
    }
}
fn async_source(data: &IDataObject) -> Option<Marshalled> {
    let a = data.cast::<IDataObjectAsyncCapability>().ok()?;
    unsafe {
        a.SetAsyncMode(true).ok()?;
        a.StartOperation(None).ok()?;
        match CoMarshalInterThreadInterfaceInStream(&IDataObject::IID, data) {
            Ok(s) => Some(Marshalled {
                raw: s.into_raw() as usize,
            }),
            Err(_) => {
                let _ = a.EndOperation(E_FAIL, None, 0);
                None
            }
        }
    }
}
enum Work {
    Captured(Result<Payload, String>),
    Async(Marshalled),
}
enum Payload {
    Paths(Vec<PathBuf>),
    Files(Vec<(String, Vec<u8>)>),
    Image(Vec<u8>),
    Dib(Vec<u8>),
    ImageUrl(String),
}

fn fmt(name: &str) -> u16 {
    let wide: Vec<_> = name.encode_utf16().chain(Some(0)).collect();
    unsafe { RegisterClipboardFormatW(PCWSTR(wide.as_ptr())) as u16 }
}
fn format(id: u16, index: i32, tymed: u32) -> FORMATETC {
    FORMATETC {
        cfFormat: id,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: index,
        tymed,
    }
}
fn has(data: &IDataObject, id: u16) -> bool {
    [TYMED_HGLOBAL.0, TYMED_ISTREAM.0]
        .into_iter()
        .any(|tymed| unsafe { data.QueryGetData(&format(id, -1, tymed as u32)).is_ok() })
}
fn supported(data: &IDataObject) -> bool {
    [
        15,
        8,
        17,
        fmt("PNG"),
        fmt("image/png"),
        fmt("FileGroupDescriptorW"),
        fmt("FileGroupDescriptor"),
        fmt("DownloadURL"),
        fmt("HTML Format"),
        fmt("text/html"),
    ]
    .into_iter()
    .any(|id| has(data, id))
}
struct Medium(STGMEDIUM);
impl Drop for Medium {
    fn drop(&mut self) {
        unsafe {
            ReleaseStgMedium(&mut self.0);
        }
    }
}
fn get(data: &IDataObject, id: u16, index: i32) -> Option<Medium> {
    [
        TYMED_HGLOBAL.0 | TYMED_ISTREAM.0,
        TYMED_HGLOBAL.0,
        TYMED_ISTREAM.0,
    ]
    .into_iter()
    .find_map(|tymed| unsafe {
        data.GetData(&format(id, index, tymed as u32))
            .ok()
            .map(Medium)
    })
}
fn bytes(data: &IDataObject, id: u16, index: i32, limit: usize) -> Result<Vec<u8>, String> {
    let m = get(data, id, index).ok_or("源应用未提供可读取的文件数据")?;
    unsafe {
        if m.0.tymed == TYMED_HGLOBAL.0 as u32 {
            let h = m.0.u.hGlobal;
            let size = GlobalSize(h);
            if size == 0 || size > limit {
                return Err("拖入数据过大或为空".into());
            }
            let p = GlobalLock(h) as *const u8;
            if p.is_null() {
                return Err("无法读取拖入数据".into());
            }
            let out = std::slice::from_raw_parts(p, size).to_vec();
            let _ = GlobalUnlock(h);
            Ok(out)
        } else if m.0.tymed == TYMED_ISTREAM.0 as u32 {
            let s = m.0.u.pstm.as_ref().ok_or("虚拟文件数据流为空")?;
            let _ = s.Seek(0, STREAM_SEEK_SET, None);
            read_stream(s, limit)
        } else {
            Err("源应用使用了暂不支持的拖放格式".into())
        }
    }
}
fn read_stream(s: &IStream, limit: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 32768];
    loop {
        let mut n = 0;
        unsafe {
            s.Read(chunk.as_mut_ptr().cast(), chunk.len() as u32, Some(&mut n))
                .ok()
                .map_err(|_| "虚拟文件读取失败")?;
        }
        if n as usize > chunk.len() {
            return Err("无效的虚拟文件数据流".into());
        }
        if n == 0 {
            break;
        }
        if out.len() + n as usize > limit {
            return Err("拖入数据超过 64 MB，请先保存为文件再拖入".into());
        }
        out.extend_from_slice(&chunk[..n as usize]);
    }
    Ok(out)
}
fn capture(data: &IDataObject) -> Result<Payload, String> {
    if let Some(m) = get(data, 15, -1) {
        if m.0.tymed == TYMED_HGLOBAL.0 as u32 {
            unsafe {
                let h = HDROP(m.0.u.hGlobal.0);
                let n = DragQueryFileW(h, u32::MAX, None);
                if n as usize > MAX_FILES {
                    return Err("一次最多拖入 60 个文件".into());
                }
                let mut paths = Vec::new();
                for i in 0..n {
                    let len = DragQueryFileW(h, i, None);
                    if len > 32767 {
                        continue;
                    }
                    let mut w = vec![0; len as usize + 1];
                    DragQueryFileW(h, i, Some(&mut w));
                    let path = PathBuf::from(String::from_utf16_lossy(&w[..len as usize]));
                    if path.exists() {
                        paths.push(path);
                    }
                }
                if !paths.is_empty() {
                    return Ok(Payload::Paths(paths));
                }
            }
        }
    }
    // Image bytes before delayed virtual files: avoids needless browser downloads.
    for id in [fmt("PNG"), fmt("image/png")] {
        if has(data, id) {
            return bytes(data, id, -1, MAX_BYTES).map(Payload::Image);
        }
    }
    for id in [17, 8] {
        if has(data, id) {
            return bytes(data, id, -1, MAX_BYTES).map(Payload::Dib);
        }
    }
    for (id, wide) in [
        (fmt("FileGroupDescriptorW"), true),
        (fmt("FileGroupDescriptor"), false),
    ] {
        if !has(data, id) {
            continue;
        }
        let desc = bytes(data, id, -1, 65536)?;
        let descriptors = descriptors(&desc, wide)?;
        let mut files = Vec::new();
        let mut remaining = MAX_BYTES;
        for (index, (name, declared)) in descriptors.into_iter().enumerate() {
            if declared.is_some_and(|size| size > remaining as u64) {
                return Err("虚拟文件超过 64 MB，请先保存后拖入".into());
            }
            let content = bytes(data, fmt("FileContents"), index as i32, remaining)?;
            if declared.is_some_and(|size| size != content.len() as u64) {
                return Err("源应用未完整导出文件，请重新拖入".into());
            }
            remaining -= content.len();
            files.push((name, content));
        }
        if !files.is_empty() {
            return Ok(Payload::Files(files));
        }
    }
    if has(data, fmt("DownloadURL")) {
        let raw = bytes(data, fmt("DownloadURL"), -1, 2 * 1024 * 1024)?;
        if let Some(url) = download_image_url(&raw) {
            return Ok(Payload::ImageUrl(url));
        }
    }
    for id in [fmt("HTML Format"), fmt("text/html")] {
        if !has(data, id) {
            continue;
        }
        let raw = bytes(data, id, -1, 2 * 1024 * 1024)?;
        if let Some(url) = html_image_url(&String::from_utf8_lossy(&raw)) {
            return Ok(Payload::ImageUrl(url));
        }
    }
    Err("源应用没有导出图片或文件数据；可先复制图片，或保存后拖入".into())
}
fn u32at(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}
fn descriptors(b: &[u8], wide: bool) -> Result<Vec<(String, Option<u64>)>, String> {
    let n = u32at(b, 0).ok_or("无效的虚拟文件列表")? as usize;
    let stride = if wide { 592 } else { 332 };
    if n == 0 || n > MAX_FILES || 4 + n * stride > b.len() {
        return Err("虚拟文件列表为空、过多或已损坏".into());
    }
    let mut out = Vec::new();
    for i in 0..n {
        let f = &b[4 + i * stride..4 + (i + 1) * stride];
        let flags = u32at(f, 0).unwrap();
        if flags & 4 != 0 && u32at(f, 36).unwrap() & 16 != 0 {
            return Err("虚拟文件夹请先保存，再从文件管理器拖入".into());
        }
        let raw = &f[72..];
        let name = if wide {
            let w: Vec<_> = raw
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|c| *c != 0)
                .collect();
            String::from_utf16_lossy(&w)
        } else {
            String::from_utf8_lossy(&raw[..raw.iter().position(|c| *c == 0).unwrap_or(raw.len())])
                .into_owned()
        };
        let size = (flags & 0x40 != 0)
            .then(|| ((u32at(f, 64).unwrap() as u64) << 32) | u32at(f, 68).unwrap() as u64);
        out.push((safe_name(&name), size));
    }
    Ok(out)
}
fn safe_name(raw: &str) -> String {
    let mut name: String = raw
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(120)
        .collect();
    name = name.trim_matches([' ', '.']).to_string();
    if name.is_empty() {
        name = "拖入文件".into();
    }
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str())
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
    {
        name.insert(0, '_');
    }
    name
}
fn download_image_url(raw: &[u8]) -> Option<String> {
    // Chromium's DownloadURL is UTF-8; some desktop hosts export UTF-16LE.
    let value = if raw.len() > 3 && raw[1] == 0 {
        String::from_utf16_lossy(
            &raw.chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .take_while(|c| *c != 0)
                .collect::<Vec<_>>(),
        )
    } else {
        String::from_utf8_lossy(raw)
            .trim_end_matches('\0')
            .to_string()
    };
    let mut parts = value.splitn(3, ':');
    if !parts.next()?.to_ascii_lowercase().starts_with("image/") {
        return None;
    }
    parts.next()?;
    Some(parts.next()?.to_string())
}
fn html_image_url(html: &str) -> Option<String> {
    // Inspect an actual img element, not page links/text. Preserve URL case and entities.
    let lower = html.to_ascii_lowercase();
    let mut offset = 0;
    while let Some(pos) = lower[offset..].find("<img") {
        let start = offset + pos;
        let end = start + lower[start..].find('>')?;
        offset = end + 1;
        let tag = &html[start + 4..end];
        let l = tag.to_ascii_lowercase();
        let bytes = tag.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i].is_ascii_whitespace() {
                i += 1;
                continue;
            }
            let begin = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
                i += 1;
            }
            let attr = &l[begin..i];
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i == bytes.len() || bytes[i] != b'=' {
                continue;
            }
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let q = bytes.get(i).copied()?;
            let quoted = q == b'\'' || q == b'"';
            if quoted {
                i += 1;
            }
            let begin = i;
            while i < bytes.len()
                && if quoted {
                    bytes[i] != q
                } else {
                    !bytes[i].is_ascii_whitespace()
                }
            {
                i += 1;
            }
            let value = &tag[begin..i];
            if quoted && i < bytes.len() {
                i += 1;
            }
            if attr == "src" {
                return Some(
                    value
                        .replace("&amp;", "&")
                        .replace("&#38;", "&")
                        .replace("&quot;", "\""),
                );
            }
        }
    }
    None
}
fn materialise(
    payload: Payload,
    dir: &Path,
    alive: &std::sync::atomic::AtomicBool,
) -> ImportResult {
    if !alive.load(Ordering::Acquire) {
        return Err("拖放已取消".into());
    }
    let files = match payload {
        Payload::Paths(paths) => return Ok(paths),
        Payload::Files(files) => files,
        Payload::Dib(dib) => {
            vec![("拖入图片.png".into(), normalise_dib(&dib)?)]
        }
        Payload::Image(bytes) => vec![("拖入图片.png".into(), normalise_image(&bytes)?)],
        Payload::ImageUrl(url) => {
            if let Some(path) = local_image_path(&url) {
                if path.is_file() {
                    return Ok(vec![path]);
                }
                return Err("图片的本地文件已不存在".into());
            }
            let bytes = if url.starts_with("data:image/") {
                data_image(&url)?
            } else if url.starts_with("blob:") {
                return Err("源应用只提供了内部图片地址；请复制图片或先保存，再拖入".into());
            } else if url.starts_with("https://") || url.starts_with("http://") {
                // Only runs for an explicitly dropped image, off the UI thread; no account cookies/API keys.
                let response = crate::usage::http::http_request(
                    "GET",
                    &url,
                    &[],
                    None,
                    8000,
                    false,
                    MAX_BYTES,
                )
                .map_err(|_| "图片地址无法读取；请在聊天里复制图片或保存后拖入")?;
                if response.status != 200 {
                    return Err("图片地址需要登录或已失效；请复制图片或保存后拖入".into());
                }
                response.body
            } else {
                return Err("源应用未提供可导出的图片地址".into());
            };
            vec![("拖入图片.png".into(), normalise_image(&bytes)?)]
        }
    };
    save_files(dir, files, alive)
}
fn save_files(
    dir: &Path,
    files: Vec<(String, Vec<u8>)>,
    alive: &std::sync::atomic::AtomicBool,
) -> ImportResult {
    std::fs::create_dir_all(dir).map_err(|_| "无法创建图片保存位置")?;
    let mut saved = Vec::new();
    let result = (|| {
        for (name, bytes) in files {
            if !alive.load(Ordering::Acquire) {
                return Err("拖放已取消".into());
            }
            let name = safe_name(&name);
            let name_path = Path::new(&name);
            let stem = name_path.file_stem().unwrap_or_default().to_string_lossy();
            let ext = name_path
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .unwrap_or_default();
            let mut created = None;
            for i in 0..10000 {
                let path = dir.join(if i == 0 {
                    name.clone()
                } else {
                    format!("{stem} ({i}){ext}")
                });
                match std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)
                {
                    Ok(file) => {
                        created = Some((path, file));
                        break;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(_) => return Err("无法保存拖入的图片或文件".into()),
                }
            }
            let (path, mut file) = created.ok_or("同名文件太多，请清理拖入目录")?;
            saved.push(path);
            file.write_all(&bytes).map_err(|_| "拖入文件保存失败")?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        for p in &saved {
            let _ = std::fs::remove_file(p);
        }
        return Err(e);
    }
    Ok(saved)
}
fn local_image_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file:///")?;
    let decoded = percent_decode(rest).ok()?;
    // No implicit UNC/network access. A local image path stays a reference like Explorer files.
    if decoded.len() < 3
        || decoded.as_bytes()[1] != b':'
        || !decoded.as_bytes()[0].is_ascii_alphabetic()
    {
        return None;
    }
    Some(PathBuf::from(decoded.replace('/', "\\")))
}
fn percent_decode(raw: &str) -> Result<String, String> {
    let b = raw.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = raw.get(i + 1..i + 3).ok_or("无效的图片地址")?;
            out.push(u8::from_str_radix(hex, 16).map_err(|_| "无效的图片地址")?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| "无效的图片地址".into())
}
fn data_image(url: &str) -> Result<Vec<u8>, String> {
    let (head, body) = url.split_once(',').ok_or("图片内嵌数据已损坏")?;
    if !head.ends_with(";base64") {
        return Err("暂不支持这种图片内嵌格式".into());
    }
    let mut out = Vec::new();
    let mut bits = 0u32;
    let mut n = 0;
    let mut pad = false;
    for c in body.bytes() {
        if c.is_ascii_whitespace() {
            continue;
        }
        if c == b'=' {
            pad = true;
            continue;
        }
        if pad {
            return Err("图片内嵌数据已损坏".into());
        }
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err("图片内嵌数据已损坏".into()),
        };
        bits = (bits << 6) | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
            if out.len() > MAX_BYTES {
                return Err("图片超过 64 MB".into());
            }
        }
    }
    if out.is_empty() || n >= 6 || (bits & ((1 << n) - 1)) != 0 {
        return Err("图片内嵌数据已损坏".into());
    }
    Ok(out)
}
fn normalise_dib(dib: &[u8]) -> Result<Vec<u8>, String> {
    let header = u32at(dib, 0).ok_or("图片数据无效")? as usize;
    if header < 40 || header > dib.len() || dib.len() > MAX_BYTES {
        return Err("图片数据无效或过大".into());
    }
    let bpp = u16::from_le_bytes(dib[14..16].try_into().unwrap());
    let compression = u32at(dib, 16).unwrap();
    let masks = if header == 40 {
        match compression {
            3 => 12,
            6 => 16,
            _ => 0,
        }
    } else {
        0
    };
    let used = u32at(dib, 32).unwrap() as usize;
    let palette = if used > 0 {
        used
    } else if bpp <= 8 {
        1usize << bpp
    } else {
        0
    };
    let offset = header
        .checked_add(masks)
        .and_then(|n| n.checked_add(palette.checked_mul(4)?))
        .filter(|n| *n <= dib.len())
        .ok_or("图片数据无效")?;
    let mut bmp = vec![0u8; 14];
    bmp[0..2].copy_from_slice(b"BM");
    bmp[2..6].copy_from_slice(&((dib.len() + 14) as u32).to_le_bytes());
    bmp[10..14].copy_from_slice(&((offset + 14) as u32).to_le_bytes());
    bmp.extend_from_slice(dib);
    normalise_image(&bmp)
}
fn normalise_image(bytes: &[u8]) -> Result<Vec<u8>, String> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|_| "无法初始化图片解码")?;
        let stream = SHCreateMemStream(Some(bytes)).ok_or("无法读取图片")?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
            .map_err(|_| "拖入内容不是可读取的图片")?;
        let frame = decoder.GetFrame(0).map_err(|_| "图片没有可读取的画面")?;
        let (mut w, mut h) = (0, 0);
        frame
            .GetSize(&mut w, &mut h)
            .map_err(|_| "无法读取图片大小")?;
        let len = (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(4))
            .filter(|n| *n > 0 && *n <= MAX_BYTES)
            .ok_or("图片尺寸过大")?;
        let converter = factory
            .CreateFormatConverter()
            .map_err(|_| "无法转换图片")?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(|_| "无法转换图片")?;
        let mut bgra = vec![0; len];
        converter
            .CopyPixels(std::ptr::null(), w * 4, &mut bgra)
            .map_err(|_| "无法读取图片像素")?;
        encode_png(w, h, &bgra)
    }
}
fn encode_png(w: u32, h: u32, bgra: &[u8]) -> Result<Vec<u8>, String> {
    let run = || -> windows::core::Result<Vec<u8>> {
        unsafe {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let stream =
                SHCreateMemStream(None).ok_or_else(|| windows::core::Error::from(E_FAIL))?;
            let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame = None;
            encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
            frame.Initialize(None)?;
            frame.SetSize(w, h)?;
            let mut f = GUID_WICPixelFormat32bppBGRA;
            frame.SetPixelFormat(&mut f)?;
            if f != GUID_WICPixelFormat32bppBGRA {
                return Err(E_INVALIDARG.into());
            }
            frame.WritePixels(h, w * 4, bgra)?;
            frame.Commit()?;
            encoder.Commit()?;
            stream.Seek(0, STREAM_SEEK_SET, None)?;
            read_stream(&stream, MAX_BYTES).map_err(|_| E_FAIL.into())
        }
    };
    run().map_err(|_| "图片保存为 PNG 失败".into())
}
fn log_formats(data: &IDataObject) {
    let mut names = Vec::new();
    unsafe {
        if let Ok(e) = data.EnumFormatEtc(1) {
            for _ in 0..64 {
                let mut f = [FORMATETC::default()];
                let mut n = 0;
                if e.Next(&mut f, Some(&mut n)).is_err() || n == 0 {
                    break;
                }
                let mut name = [0; 128];
                let len = GetClipboardFormatNameW(f[0].cfFormat as u32, &mut name).max(0) as usize;
                names.push(format!(
                    "{}:{}",
                    f[0].cfFormat,
                    String::from_utf16_lossy(&name[..len])
                ));
                if !f[0].ptd.is_null() {
                    windows::Win32::System::Com::CoTaskMemFree(Some(f[0].ptd.cast()));
                }
            }
        }
    }
    let path = glint_core::GlintConfig::data_dir();
    let _ = std::fs::create_dir_all(&path);
    let path = path.join("drop-formats.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 128 * 1024) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{:?} {}", std::time::SystemTime::now(), names.join(", "));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::ManuallyDrop;
    use windows::Win32::System::Com::STGMEDIUM_0;
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc};
    use windows::Win32::UI::Shell::SHCreateDataObject;
    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            static UNIQUE: AtomicUsize = AtomicUsize::new(0);
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "glint-drop-test-{}-{stamp}-{}",
                std::process::id(),
                UNIQUE.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            // Only known immediate fixture files; no recursive deletion.
            if let Ok(files) = std::fs::read_dir(&self.0) {
                for f in files.flatten() {
                    if f.file_type().is_ok_and(|t| t.is_file()) {
                        let _ = std::fs::remove_file(f.path());
                    }
                }
            }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    fn alive() -> std::sync::atomic::AtomicBool {
        std::sync::atomic::AtomicBool::new(true)
    }
    fn object() -> IDataObject {
        unsafe { SHCreateDataObject(None, None, None).unwrap() }
    }
    // Shell's empty SHCreateDataObject does not render arbitrary TYMED_ISTREAM.
    // Model a virtual-file source that renders a fresh stream on each GetData call.
    #[implement(IDataObject, IDataObjectAsyncCapability)]
    struct VirtualSource {
        data: std::cell::RefCell<std::collections::HashMap<(u16, i32), (u32, Vec<u8>)>>,
        async_mode: Cell<bool>,
        operation: Cell<bool>,
    }
    #[allow(non_snake_case)]
    impl windows::Win32::System::Com::IDataObject_Impl for VirtualSource_Impl {
        fn GetData(&self, f: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
            unsafe {
                let f = f.as_ref().ok_or(E_INVALIDARG)?;
                let data = self.data.borrow();
                let (tymed, b) = data.get(&(f.cfFormat, f.lindex)).ok_or(E_FAIL)?;
                if f.tymed & tymed == 0 {
                    return Err(E_FAIL.into());
                }
                let u = if *tymed == TYMED_ISTREAM.0 as u32 {
                    STGMEDIUM_0 {
                        pstm: ManuallyDrop::new(SHCreateMemStream(Some(b))),
                    }
                } else {
                    let h = GlobalAlloc(GMEM_MOVEABLE, b.len())?;
                    let p = GlobalLock(h) as *mut u8;
                    std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
                    let _ = GlobalUnlock(h);
                    STGMEDIUM_0 { hGlobal: h }
                };
                Ok(STGMEDIUM {
                    tymed: *tymed,
                    u,
                    pUnkForRelease: ManuallyDrop::new(None),
                })
            }
        }
        fn SetData(
            &self,
            f: *const FORMATETC,
            m: *const STGMEDIUM,
            release: windows::Win32::Foundation::BOOL,
        ) -> windows::core::Result<()> {
            unsafe {
                let f = f.as_ref().ok_or(E_INVALIDARG)?;
                let m = m.as_ref().ok_or(E_INVALIDARG)?;
                let b = if m.tymed == TYMED_ISTREAM.0 as u32 {
                    read_stream(m.u.pstm.as_ref().ok_or(E_FAIL)?, MAX_BYTES)
                        .map_err(|_| windows::core::Error::from(E_FAIL))?
                } else {
                    let h = m.u.hGlobal;
                    let p = GlobalLock(h) as *const u8;
                    let size = GlobalSize(h);
                    let b = std::slice::from_raw_parts(p, size).to_vec();
                    let _ = GlobalUnlock(h);
                    b
                };
                self.data
                    .borrow_mut()
                    .insert((f.cfFormat, f.lindex), (m.tymed, b));
                if release.as_bool() {
                    let mut owned = std::ptr::read(m);
                    ReleaseStgMedium(&mut owned);
                }
                Ok(())
            }
        }
        fn QueryGetData(&self, f: *const FORMATETC) -> HRESULT {
            unsafe {
                if let Some(f) = f.as_ref() {
                    if self
                        .data
                        .borrow()
                        .get(&(f.cfFormat, f.lindex))
                        .is_some_and(|(t, _)| f.tymed & t != 0)
                    {
                        return HRESULT(0);
                    }
                }
                E_FAIL
            }
        }
        fn EnumFormatEtc(
            &self,
            _: u32,
        ) -> windows::core::Result<windows::Win32::System::Com::IEnumFORMATETC> {
            let formats: Vec<_> = self
                .data
                .borrow()
                .iter()
                .map(|(&(id, index), (tymed, _))| format(id, index, *tymed))
                .collect();
            unsafe { windows::Win32::UI::Shell::SHCreateStdEnumFmtEtc(&formats) }
        }
        fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> windows::core::Result<()> {
            Err(E_FAIL.into())
        }
        fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
            E_FAIL
        }
        fn DAdvise(
            &self,
            _: *const FORMATETC,
            _: u32,
            _: Option<&windows::Win32::System::Com::IAdviseSink>,
        ) -> windows::core::Result<u32> {
            Err(E_FAIL.into())
        }
        fn DUnadvise(&self, _: u32) -> windows::core::Result<()> {
            Err(E_FAIL.into())
        }
        fn EnumDAdvise(&self) -> windows::core::Result<windows::Win32::System::Com::IEnumSTATDATA> {
            Err(E_FAIL.into())
        }
    }
    #[allow(non_snake_case)]
    impl windows::Win32::UI::Shell::IDataObjectAsyncCapability_Impl for VirtualSource_Impl {
        fn SetAsyncMode(&self, v: windows::Win32::Foundation::BOOL) -> windows::core::Result<()> {
            self.async_mode.set(v.as_bool());
            Ok(())
        }
        fn GetAsyncMode(&self) -> windows::core::Result<windows::Win32::Foundation::BOOL> {
            Ok(self.async_mode.get().into())
        }
        fn StartOperation(
            &self,
            _: Option<&windows::Win32::System::Com::IBindCtx>,
        ) -> windows::core::Result<()> {
            self.operation.set(true);
            Ok(())
        }
        fn InOperation(&self) -> windows::core::Result<windows::Win32::Foundation::BOOL> {
            Ok(self.operation.get().into())
        }
        fn EndOperation(
            &self,
            _: HRESULT,
            _: Option<&windows::Win32::System::Com::IBindCtx>,
            _: u32,
        ) -> windows::core::Result<()> {
            self.operation.set(false);
            Ok(())
        }
    }
    fn virtual_object() -> IDataObject {
        VirtualSource {
            data: Default::default(),
            async_mode: Cell::new(false),
            operation: Cell::new(false),
        }
        .into()
    }
    fn set_bytes(data: &IDataObject, id: u16, index: i32, b: &[u8]) {
        unsafe {
            let h = GlobalAlloc(GMEM_MOVEABLE, b.len()).unwrap();
            let p = GlobalLock(h) as *mut u8;
            assert!(!p.is_null());
            std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
            let _ = GlobalUnlock(h);
            let m = STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 { hGlobal: h },
                pUnkForRelease: ManuallyDrop::new(None),
            };
            data.SetData(&format(id, index, TYMED_HGLOBAL.0 as u32), &m, true)
                .unwrap();
        }
    }
    fn set_stream(data: &IDataObject, id: u16, index: i32, b: &[u8]) {
        unsafe {
            let s = SHCreateMemStream(Some(b)).unwrap();
            let m = STGMEDIUM {
                tymed: TYMED_ISTREAM.0 as u32,
                u: STGMEDIUM_0 {
                    pstm: ManuallyDrop::new(Some(s)),
                },
                pUnkForRelease: ManuallyDrop::new(None),
            };
            data.SetData(&format(id, index, TYMED_ISTREAM.0 as u32), &m, true)
                .unwrap();
        }
    }
    fn descriptor(name: &str, size: u64) -> Vec<u8> {
        let mut b = vec![0u8; 596];
        b[..4].copy_from_slice(&1u32.to_le_bytes());
        b[4..8].copy_from_slice(&0x40u32.to_le_bytes());
        b[68..72].copy_from_slice(&((size >> 32) as u32).to_le_bytes());
        b[72..76].copy_from_slice(&(size as u32).to_le_bytes());
        for (i, c) in name.encode_utf16().take(259).enumerate() {
            b[76 + i * 2..78 + i * 2].copy_from_slice(&c.to_le_bytes());
        }
        b
    }
    fn png() -> Vec<u8> {
        encode_png(2, 1, &[10, 20, 30, 128, 40, 50, 60, 255]).unwrap()
    }
    #[test]
    fn virtual_files_use_real_content_indexes_and_streams_not_pseudo_paths() {
        let _sta = Sta::new().unwrap();
        let dir = Folder::new();
        let data = virtual_object();
        let content = b"virtual-file-bytes";
        set_bytes(
            &data,
            fmt("FileGroupDescriptorW"),
            -1,
            &descriptor("附件.png", content.len() as u64),
        );
        set_stream(&data, fmt("FileContents"), 0, content);
        assert!(supported(&data));
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
        let payload = capture(&data).unwrap();
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
        let paths = materialise(payload, &dir.0, &alive()).unwrap();
        assert_eq!(paths.len(), 1);
        assert_eq!(std::fs::read(&paths[0]).unwrap(), content);
        assert_eq!(paths[0].file_name().unwrap(), "附件.png");
        // Medium/stream lifetime remains valid over multiple GetData/ReleaseStgMedium cycles.
        assert!(capture(&data).is_ok());
        set_bytes(
            &data,
            fmt("FileGroupDescriptorW"),
            -1,
            &descriptor("bad.png", content.len() as u64 + 1),
        );
        assert!(capture(&data).is_err());
    }
    #[test]
    fn async_virtual_images_marshal_between_apartments_and_end_on_success_and_cancel() {
        use windows::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
        };
        let _sta = Sta::new().unwrap();
        let dir = Folder::new();
        for cancel in [false, true] {
            let data = virtual_object();
            set_stream(&data, fmt("PNG"), -1, &png());
            let capability = data.cast::<IDataObjectAsyncCapability>().unwrap();
            let marshal = async_source(&data).unwrap();
            assert!(unsafe { capability.InOperation().unwrap().as_bool() });
            let on = Arc::new(std::sync::atomic::AtomicBool::new(!cancel));
            let worker_on = on.clone();
            let folder = dir.0.clone();
            let (tx, rx) = mpsc::channel();
            let worker = std::thread::spawn(move || {
                let _sta = Sta::new().unwrap();
                let _ = tx.send(marshal.extract(&folder, &worker_on));
            });
            let start = std::time::Instant::now();
            let result = loop {
                if let Ok(result) = rx.try_recv() {
                    break result;
                }
                assert!(
                    start.elapsed().as_secs() < 8,
                    "async source must remain responsive"
                );
                unsafe {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            };
            worker.join().unwrap();
            assert_eq!(result.is_err(), cancel);
            assert!(!unsafe { capability.InOperation().unwrap().as_bool() });
        }
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1);
        let data = virtual_object();
        set_bytes(&data, fmt("PNG"), -1, &png());
        let capability = data.cast::<IDataObjectAsyncCapability>().unwrap();
        drop(async_source(&data).unwrap()); // Failed launch path releases the marshal and ends operation.
        assert!(!unsafe { capability.InOperation().unwrap().as_bool() });
    }
    #[test]
    fn explorer_paths_stay_references_and_browser_pngs_keep_full_size_and_alpha() {
        let _sta = Sta::new().unwrap();
        let dir = Folder::new();
        let file = dir.0.join("existing.png");
        let p = png();
        std::fs::write(&file, &p).unwrap();
        let data = object();
        let path: Vec<u16> = file
            .to_string_lossy()
            .encode_utf16()
            .chain([0, 0])
            .collect();
        let mut hdrop = vec![0; 20];
        hdrop[..4].copy_from_slice(&20u32.to_le_bytes());
        hdrop[16..20].copy_from_slice(&1u32.to_le_bytes());
        for c in path {
            hdrop.extend_from_slice(&c.to_le_bytes());
        }
        set_bytes(&data, 15, -1, &hdrop);
        let result = materialise(capture(&data).unwrap(), &dir.0, &alive()).unwrap();
        assert_eq!(result, vec![file]);
        let data = object();
        set_bytes(&data, fmt("PNG"), -1, &p);
        let paths = materialise(capture(&data).unwrap(), &dir.0, &alive()).unwrap();
        let imported = std::fs::read(&paths[0]).unwrap();
        assert_eq!(normalise_image(&imported).unwrap(), p);
        // IHGLOBAL and IStream both supported for raw image data.
        let streamed = virtual_object();
        set_stream(&streamed, fmt("image/png"), -1, &p);
        assert!(matches!(capture(&streamed).unwrap(), Payload::Image(_)));
    }
    #[test]
    fn dib_is_full_resolution_and_invalid_dimensions_are_rejected() {
        let _sta = Sta::new().unwrap();
        let mut dib = vec![0u8; 40 + 2 * 2 * 4];
        dib[..4].copy_from_slice(&40u32.to_le_bytes());
        dib[4..8].copy_from_slice(&2u32.to_le_bytes());
        dib[8..12].copy_from_slice(&(-2i32).to_le_bytes());
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&32u16.to_le_bytes());
        dib[40..].copy_from_slice(&[0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0]);
        let image = normalise_dib(&dib).unwrap();
        assert_eq!(&image[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(u32::from_be_bytes(image[16..20].try_into().unwrap()), 2);
        assert_eq!(u32::from_be_bytes(image[20..24].try_into().unwrap()), 2);
        dib[4..8].copy_from_slice(&i32::MAX.to_le_bytes());
        assert!(normalise_dib(&dib).is_err());
        assert!(normalise_image(b"<html>not an image</html>").is_err());
    }
    #[test]
    fn descriptors_filenames_and_limits_are_checked() {
        assert_eq!(
            descriptors(&descriptor("../CON.png", 12), true).unwrap()[0],
            ("_CON.png".into(), Some(12))
        ); // traversal characters removed
        for raw in ["CON.txt", "NUL", "COM1.png", "LPT9", "..", "a/b\\c:?.jpg"] {
            let s = safe_name(raw);
            assert!(!s.contains(['/', '\\', ':', '?']));
            assert!(!s.starts_with('.'));
        }
        assert_eq!(safe_name("CON.txt"), "_CON.txt");
        assert!(descriptors(&[255, 255, 255, 255], true).is_err());
        let mut desc = descriptor("folder", 0);
        desc[4..8].copy_from_slice(&4u32.to_le_bytes());
        desc[40..44].copy_from_slice(&16u32.to_le_bytes());
        assert!(descriptors(&desc, true).is_err());
        let mut ansi = vec![0; 336];
        ansi[..4].copy_from_slice(&1u32.to_le_bytes());
        ansi[76..81].copy_from_slice(b"x.txt");
        assert_eq!(descriptors(&ansi, false).unwrap()[0].0, "x.txt");
    }
    #[test]
    fn materialised_names_are_unique_confined_and_cancelled_imports_do_not_save() {
        let dir = Folder::new();
        let on = alive();
        let a = save_files(&dir.0, vec![("../image.png".into(), vec![1, 2, 3])], &on).unwrap();
        let b = save_files(&dir.0, vec![("../image.png".into(), vec![4, 5, 6])], &on).unwrap();
        assert_ne!(a, b);
        for p in [&a[0], &b[0]] {
            assert_eq!(p.parent().unwrap(), dir.0);
        }
        assert_eq!(std::fs::read(&a[0]).unwrap(), [1, 2, 3]);
        on.store(false, Ordering::Release);
        assert!(save_files(&dir.0, vec![("cancel.png".into(), vec![7])], &on).is_err());
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 2);
    }
    #[test]
    fn browser_urls_only_import_images_and_preserve_local_unicode_paths() {
        assert_eq!(
            download_image_url(b"image/png:Photo.png:https://host/path?a=b"),
            Some("https://host/path?a=b".into())
        );
        assert!(download_image_url(b"application/zip:a.zip:https://host/path").is_none());
        assert_eq!(
            html_image_url(
                "<a href='https://page'>page</a><IMG class='x' SRC='file:///D:/image%20%E5%9B%BE.png'>"
            ),
            Some("file:///D:/image%20%E5%9B%BE.png".into())
        );
        assert_eq!(
            html_image_url("<img data-src='wrong' src=\"https://host/x?a=1&amp;b=2\">"),
            Some("https://host/x?a=1&b=2".into())
        );
        assert!(html_image_url("<a href='https://page'>link</a>").is_none());
        assert_eq!(
            local_image_path("file:///D:/image%20%E5%9B%BE.png"),
            Some(PathBuf::from("D:\\image 图.png"))
        );
        assert!(local_image_path("file:///server/path").is_none());
        assert_eq!(
            data_image("data:image/png;base64,AQIDBA==").unwrap(),
            vec![1, 2, 3, 4]
        );
        assert!(data_image("data:image/png;base64,bad!").is_err());
        assert!(
            materialise(
                Payload::ImageUrl("blob:internal-only".into()),
                &Folder::new().0,
                &alive()
            )
            .unwrap_err()
            .contains("内部")
        );
    }
    #[test]
    fn native_drop_target_registers_revokes_and_does_not_capture_outside_or_cancelled_drags() {
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_EX_TOOLWINDOW, WS_POPUP,
        };
        use windows::core::w;
        let _sta = Sta::new().unwrap();
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("Glint hidden OLE test"),
                WS_POPUP,
                100,
                100,
                160,
                100,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        };
        crate::window::test_drop_surface(hwnd, true);
        let registration = DropRegistration::new(hwnd).unwrap();
        let data = object();
        set_bytes(&data, fmt("PNG"), -1, &png());
        let mut effect = DROPEFFECT_COPY;
        unsafe {
            registration
                ._target
                .DragEnter(
                    &data,
                    MODIFIERKEYS_FLAGS(0),
                    POINTL { x: 110, y: 110 },
                    &mut effect,
                )
                .unwrap();
        }
        assert_eq!(effect, DROPEFFECT_COPY);
        assert!(registration.drain().next().is_none());
        effect = DROPEFFECT_COPY;
        unsafe {
            registration
                ._target
                .DragOver(MODIFIERKEYS_FLAGS(0), POINTL { x: 99, y: 99 }, &mut effect)
                .unwrap();
        }
        assert_eq!(effect, DROPEFFECT_NONE);
        unsafe {
            registration._target.DragLeave().unwrap();
        }
        assert!(registration.drain().next().is_none());
        drop(registration);
        // A second registration at the same HWND proves RevokeDragDrop and OLE balance.
        drop(DropRegistration::new(hwnd).unwrap());
        crate::window::test_drop_surface(hwnd, false);
        unsafe {
            DestroyWindow(hwnd).unwrap();
        }
    }
}
