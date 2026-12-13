use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use glint_core::{
    CATEGORY_SWATCHES, ClipEntry, ClipKind, ShelfCategory, StagedFile, classify_clip_text,
    count_lines, first_line_and_more, try_parse_color,
};
use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HGLOBAL, HWND};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    IWICImagingFactory, WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY,
    VK_CONTROL,
};
use windows::Win32::UI::Shell::{DROPFILES, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, SW_SHOWNORMAL,
};
use windows::core::{PCWSTR, PWSTR, w};

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod persistence_tests;

struct StoredClip {
    entry: ClipEntry,
    raw_dib: Option<Arc<Vec<u8>>>,
    image_file: Option<String>,
}

/// Zero-overhead Win32 clipboard watcher supporting text/link/code/color/image classification,
/// source-app tracking, custom categories, pause/resume, save-to-file (PNG/TXT), multi-paste,
/// CF_HDROP file copy/paste, and LocalSend export.
pub struct ClipboardHistory {
    last_seq: u32,
    next_id: u64,
    next_cat_id: u64,
    paused: bool,
    stored: Vec<StoredClip>,
    categories: Vec<ShelfCategory>,
    items_cache: Vec<ClipEntry>,
    saver: OnceLock<ShelfSaver>,
}

impl Default for ClipboardHistory {
    fn default() -> Self {
        Self {
            last_seq: 0,
            next_id: 1,
            next_cat_id: 1,
            paused: false,
            stored: Vec::with_capacity(48),
            categories: Vec::new(),
            items_cache: Vec::with_capacity(48),
            saver: OnceLock::new(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct PersistedClip {
    preview: String,
    full_text: String,
    time_label: String,
    pinned: bool,
    #[serde(default)]
    source_app: String,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    image_file: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct PersistedShelf {
    #[serde(default)]
    clips: Vec<PersistedClip>,
    #[serde(default)]
    categories: Vec<ShelfCategory>,
    #[serde(default)]
    staged_files: Vec<String>,
}

fn image_folder(path: &Path) -> PathBuf { path.with_extension("images") }
fn image_name(dib: &[u8]) -> String { format!("image-{}.dib", crate::localsend::sha256_hex(dib)) }
fn valid_image_name(name: &str) -> bool {
    name.strip_prefix("image-").and_then(|s| s.strip_suffix(".dib"))
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}
struct SaveJob { path: PathBuf, shelf: PersistedShelf, images: Vec<(String, Arc<Vec<u8>>)> }
#[derive(Default)]
struct SaveState { pending: Option<SaveJob>, submitted: u64, completed: u64, stop: bool, last_save_ok: bool, error: Option<String> }
struct ShelfSaver { shared: Arc<(Mutex<SaveState>, Condvar)> }
impl ShelfSaver {
    fn new() -> Self {
        let shared = Arc::new((Mutex::new(SaveState::default()), Condvar::new()));
        let worker = shared.clone();
        let task = std::thread::Builder::new().name("Glint clipboard saving".into()).spawn(move || {
            loop {
                let (job, revision) = {
                    let (lock, wake) = &*worker;
                    let Ok(mut state) = lock.lock() else { return; };
                    while state.pending.is_none() && !state.stop {
                        state = match wake.wait(state) { Ok(s) => s, Err(_) => return };
                    }
                    let Some(job) = state.pending.take() else { return; };
                    (job, state.submitted)
                };
                let result = write_shelf_job(job);
                let (lock, wake) = &*worker;
                if let Ok(mut state) = lock.lock() {
                    state.completed = revision;
                    state.last_save_ok = result.is_ok();
                    state.error = result.err().map(|e| format!("剪贴板保存失败：{e}"));
                    wake.notify_all();
                }
            }
        });
        if task.is_err() { if let Ok(mut state) = shared.0.lock() { state.stop = true; state.error = Some("无法启动剪贴板保存任务".into()); } }
        Self { shared }
    }
    fn schedule(&self, job: SaveJob) {
        let (lock, wake) = &*self.shared;
        if let Ok(mut state) = lock.lock() {
            if state.stop { return; }
            state.submitted += 1; state.pending = Some(job); wake.notify_one();
        }
    }
    fn flush(&self, timeout: Duration) -> bool {
        let (lock, wake) = &*self.shared;
        let Ok(state) = lock.lock() else { return false; };
        let Ok((state, _)) = wake.wait_timeout_while(state, timeout, |s| s.completed < s.submitted && !s.stop) else { return false; };
        state.completed == state.submitted && !state.stop && (state.submitted == 0 || state.last_save_ok)
    }
}
impl Drop for ShelfSaver { fn drop(&mut self) {
    if let Ok(mut state) = self.shared.0.lock() { state.stop = true; self.shared.1.notify_all(); }
} }
fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let tmp = path.with_extension(format!("tmp-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let result = (|| {
        file.write_all(bytes)?; file.sync_all()?; drop(file);
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() { let _ = std::fs::remove_file(&tmp); }
    result
}
fn write_shelf_job(job: SaveJob) -> std::io::Result<()> {
    if let Some(parent) = job.path.parent() { std::fs::create_dir_all(parent)?; }
    let folder = image_folder(&job.path);
    if !job.images.is_empty() { std::fs::create_dir_all(&folder)?; }
    for (name, dib) in &job.images {
        if !valid_image_name(name) { return Err(std::io::Error::other("invalid image reference")); }
        let path = folder.join(name);
        if !path.is_file() { atomic_write(&path, dib)?; }
    }
    let json = serde_json::to_vec(&job.shelf).map_err(std::io::Error::other)?;
    atomic_write(&job.path, &json)?;
    // No recursive deletion: only generated leaf assets below this shelf's folder,
    // and only after the new manifest has been committed successfully.
    let kept: std::collections::HashSet<_> = job.images.iter().map(|(n, _)| n.as_str()).collect();
    if let Ok(dir) = std::fs::read_dir(&folder) {
        for entry in dir.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if valid_image_name(&name) && !kept.contains(name.as_str()) && entry.file_type().is_ok_and(|t| t.is_file()) {
                let _ = std::fs::remove_file(folder.join(name));
            }
        }
    }
    Ok(())
}

impl ClipboardHistory {
    pub fn load_from_disk(&mut self, path: &Path) -> Vec<StagedFile> {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Vec::new();
        };
        let Ok(shelf) = serde_json::from_str::<PersistedShelf>(&raw) else {
            return Vec::new();
        };
        self.categories = shelf.categories;
        self.next_cat_id = self.categories.iter().filter_map(|c| c.id.strip_prefix("cat-")?.parse::<u64>().ok()).max().unwrap_or(0) + 1;
        let valid_cats: std::collections::HashSet<&str> =
            self.categories.iter().map(|c| c.id.as_str()).collect();

        self.stored.clear();
        for c in shelf.clips {
            let image = c.image_file.as_deref().and_then(|name| {
                if !valid_image_name(name) { return None; }
                let file = image_folder(path).join(name);
                if std::fs::metadata(&file).ok()?.len() > 12 * 1024 * 1024 { return None; }
                let dib = std::fs::read(file).ok()?;
                let (w,h,tw,th,thumb) = dib_thumbnail(&dib)?;
                Some((w,h,tw,th,thumb,Arc::new(dib)))
            });
            if c.image_file.is_some() && image.is_none() { continue; }
            if image.is_none() && c.full_text.trim().is_empty() {
                continue;
            }
            let kind = if image.is_some() { ClipKind::Image } else { classify_clip_text(&c.full_text) };
            let color_rgb = if kind == ClipKind::Color {
                try_parse_color(&c.full_text)
            } else {
                None
            };
            let (first, more) = first_line_and_more(&c.full_text);
            let preview = if let Some((w,h,..)) = &image { format!("图片 {w}×{h}") } else if !first.is_empty() {
                first.chars().take(120).collect()
            } else {
                c.preview
            };
            let cats = c
                .categories
                .into_iter()
                .filter(|id| valid_cats.contains(id.as_str()))
                .collect();
            let entry = ClipEntry {
                id: self.next_id,
                kind,
                preview,
                lines: (more + 1).max(count_lines(&c.full_text)),
                full_text: c.full_text,
                time_label: c.time_label,
                kind_label: kind.label().to_string(),
                source_app: c.source_app,
                pinned: c.pinned,
                categories: cats,
                color_rgb,
                is_image: image.is_some(),
                image_w: image.as_ref().map_or(0, |i| i.2),
                image_h: image.as_ref().map_or(0, |i| i.3),
                image_bgra: image.as_ref().map(|i| i.4.clone()),
            };
            self.next_id += 1;
            self.stored.push(StoredClip {
                entry,
                raw_dib: image.map(|i| i.5),
                image_file: c.image_file,
            });
        }
        self.sync_cache();

        let mut files = Vec::new();
        for (i, p_str) in shelf.staged_files.into_iter().take(60).enumerate() {
            let p = PathBuf::from(&p_str);
            files.push(StagedFile::from_path(
                (i as u64) + 1,
                p,
                String::new(),
                None,
            ));
        }
        files
    }

    pub fn save_to_disk(&self, path: &Path, staged_files: &[StagedFile]) {
        let clips = self
            .stored
            .iter()
            .filter(|s| s.entry.is_image || !s.entry.full_text.is_empty())
            .map(|s| PersistedClip {
                preview: s.entry.preview.clone(),
                full_text: s.entry.full_text.clone(),
                time_label: s.entry.time_label.clone(),
                pinned: s.entry.pinned,
                source_app: s.entry.source_app.clone(),
                categories: s.entry.categories.clone(),
                image_file: s.image_file.clone(),
            })
            .collect();
        let staged_files = staged_files
            .iter()
            .take(60)
            .map(|f| f.path.to_string_lossy().to_string())
            .collect();
        let shelf = PersistedShelf {
            clips,
            categories: self.categories.clone(),
            staged_files,
        };
        let images = self.stored.iter().filter_map(|s| Some((s.image_file.clone()?, s.raw_dib.clone()?))).collect();
        self.saver.get_or_init(ShelfSaver::new).schedule(SaveJob { path: path.to_path_buf(), shelf, images });
    }

    pub fn flush_saves(&self, timeout: Duration) -> bool {
        self.saver.get().is_none_or(|s| s.flush(timeout))
    }
    pub fn take_save_error(&self) -> Option<String> {
        self.saver.get()?.shared.0.try_lock().ok()?.error.take()
    }
    fn trim_history(&mut self, cap: usize) {
        let mut ordinary = 0; let mut images = 0;
        self.stored.retain(|s| {
            if s.entry.pinned || !s.entry.categories.is_empty() { return true; }
            ordinary += 1;
            if s.entry.is_image { images += 1; }
            ordinary <= cap && (!s.entry.is_image || images <= 8)
        });
    }

    pub fn items(&self) -> &[ClipEntry] {
        &self.items_cache
    }

    pub fn categories(&self) -> &[ShelfCategory] {
        &self.categories
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if !paused {
            // Skip any clipboard change that happened while paused
            self.last_seq = unsafe { GetClipboardSequenceNumber() };
        }
    }

    pub fn add_category(&mut self, raw_name: &str) -> Option<ShelfCategory> {
        let name: String = raw_name.trim().chars().take(12).collect();
        if name.is_empty() {
            return None;
        }
        if let Some(existing) = self
            .categories
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(&name))
        {
            return Some(existing.clone());
        }
        let color = CATEGORY_SWATCHES[self.categories.len() % CATEGORY_SWATCHES.len()];
        let cat = ShelfCategory {
            id: format!("cat-{}", self.next_cat_id),
            name,
            color_hex: color,
            keep: true,
        };
        self.next_cat_id += 1;
        self.categories.push(cat.clone());
        Some(cat)
    }

    pub fn assign_category_by_ids(&mut self, clip_ids: &[u64], cat_id: &str) -> bool {
        let mut changed = false;
        for s in &mut self.stored {
            if !clip_ids.contains(&s.entry.id) {
                continue;
            }
            if cat_id == "fav" {
                if !s.entry.pinned {
                    s.entry.pinned = true;
                    changed = true;
                }
            } else if !s.entry.categories.iter().any(|c| c == cat_id) {
                s.entry.categories.push(cat_id.to_string());
                changed = true;
            }
        }
        if changed {
            self.sync_cache();
        }
        changed
    }

    /// Inserts a text message received from LocalSend directly onto clipboard & history (BrimDeck `AcceptRemoteText`).
    pub fn accept_remote_text(&mut self, text: &str, from_peer: &str, time_hhmm: &str, max_items: usize) {
        let _ = write_clipboard_text(text);
        self.last_seq = unsafe { GetClipboardSequenceNumber() };
        self.push_text_entry(text.to_string(), format!("来自 {from_peer}"), time_hhmm, max_items);
    }

    fn push_text_entry(&mut self, text: String, source_app: String, time_hhmm: &str, max_items: usize) {
        let cap = max_items.clamp(10, 200);
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        let existing_meta = self
            .stored
            .iter()
            .find(|s| !s.entry.is_image && s.entry.full_text == text)
            .map(|s| (s.entry.pinned, s.entry.categories.clone()));
        let (was_pinned, prev_cats) = existing_meta.unwrap_or((false, Vec::new()));
        self.stored
            .retain(|s| s.entry.is_image || s.entry.full_text != text);

        let kind = classify_clip_text(&text);
        let color_rgb = if kind == ClipKind::Color {
            try_parse_color(&text)
        } else {
            None
        };
        let (first, more) = first_line_and_more(&text);
        let preview: String = first.chars().take(120).collect();
        let lines = (more + 1).max(count_lines(&text));

        let entry = ClipEntry {
            id: self.next_id,
            kind,
            preview,
            full_text: text,
            time_label: time_hhmm.to_string(),
            kind_label: kind.label().to_string(),
            source_app,
            lines,
            pinned: was_pinned,
            categories: prev_cats,
            color_rgb,
            is_image: false,
            image_w: 0,
            image_h: 0,
            image_bgra: None,
        };
        self.next_id += 1;
        let insert_pos = if was_pinned {
            0
        } else {
            self.stored.iter().take_while(|s| s.entry.pinned).count()
        };
        self.stored.insert(
            insert_pos,
            StoredClip {
                entry,
                raw_dib: None,
                image_file: None,
            },
        );
        self.trim_history(cap);
        self.sync_cache();
    }

    fn sync_cache(&mut self) {
        self.items_cache = self.stored.iter().map(|s| s.entry.clone()).collect();
    }

    pub fn poll(&mut self, time_hhmm: &str) -> bool {
        self.poll_with_limit(time_hhmm, 40)
    }
    fn acknowledge_sequence(&mut self, seq:u32, success:bool, supported:bool) {
        if success || !supported { self.last_seq=seq; }
    }

    pub fn poll_with_limit(&mut self, time_hhmm: &str, max_items: usize) -> bool {
        if self.paused {
            return false;
        }
        let cap = max_items.clamp(10, 200);
        let seq = unsafe { GetClipboardSequenceNumber() };
        if seq == self.last_seq {
            return false;
        }
        // Probe busy separately: do not acknowledge a sequence we could not open.
        if unsafe { OpenClipboard(HWND::default()) }.is_err() { return false; }
        unsafe { let _ = CloseClipboard(); }

        let source_app = foreground_source_label();

        // 1. Try CF_UNICODETEXT first
        if let Some(text) = read_clipboard_text() {
            if !text.trim().is_empty() {
                self.acknowledge_sequence(seq,true,true);
                self.push_text_entry(text, source_app, time_hhmm, cap);
                return true;
            }
        }

        // 2. Try CF_DIB image thumbnail
        if let Some((w, h, thumb_w, thumb_h, thumb_bgra, raw_dib)) = read_clipboard_dib_thumbnail()
        {
            let entry = ClipEntry {
                id: self.next_id,
                kind: ClipKind::Image,
                preview: format!("图片 {w}×{h}"),
                full_text: String::new(),
                time_label: time_hhmm.to_string(),
                kind_label: "图片".to_string(),
                source_app,
                lines: 1,
                pinned: false,
                categories: Vec::new(),
                color_rgb: None,
                is_image: true,
                image_w: thumb_w,
                image_h: thumb_h,
                image_bgra: Some(thumb_bgra),
            };
            self.next_id += 1;
            let insert_pos = self.stored.iter().take_while(|s| s.entry.pinned).count();
            self.stored.insert(
                insert_pos,
                StoredClip {
                    entry,
                    image_file: Some(image_name(&raw_dib)),
                    raw_dib: Some(Arc::new(raw_dib)),
                },
            );
            self.acknowledge_sequence(seq,true,true);
            self.trim_history(cap);
            self.sync_cache();
            return true;
        }

        // Unsupported formats may be acknowledged; supported formats that could
        // not be read (including delayed rendering) remain pending for retry.
        if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) }.is_err() && unsafe { IsClipboardFormatAvailable(CF_DIB) }.is_err() {
            self.acknowledge_sequence(seq,false,false);
        }
        false
    }

    pub fn index_of_id(&self, id: u64) -> Option<usize> {
        self.stored.iter().position(|s| s.entry.id == id)
    }

    pub fn copy_back(&mut self, index: usize) -> bool {
        let Some(stored) = self.stored.get(index) else {
            return false;
        };
        let ok = if stored.entry.is_image {
            if let Some(dib) = stored.raw_dib.as_deref() {
                write_clipboard_dib(dib)
            } else {
                false
            }
        } else {
            write_clipboard_text(&stored.entry.full_text)
        };
        if ok {
            self.last_seq = unsafe { GetClipboardSequenceNumber() };
        }
        ok
    }

    pub fn copy_text_direct(&mut self, text: &str) -> bool {
        let ok = write_clipboard_text(text);
        if ok {
            self.last_seq = unsafe { GetClipboardSequenceNumber() };
        }
        ok
    }

    pub fn paste_text_direct(&mut self, text: &str, auto_paste: bool) -> bool {
        if !self.copy_text_direct(text) {
            return false;
        }
        if auto_paste {
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(35));
                send_ctrl_v();
            });
        }
        true
    }

    pub fn copy_files_hdrop(&mut self, paths: &[PathBuf]) -> bool {
        let ok = write_clipboard_hdrop(paths);
        if ok {
            self.last_seq = unsafe { GetClipboardSequenceNumber() };
        }
        ok
    }

    pub fn paste_files_hdrop(&mut self, paths: &[PathBuf], auto_paste: bool) -> bool {
        if !self.copy_files_hdrop(paths) {
            return false;
        }
        if auto_paste {
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(35));
                send_ctrl_v();
            });
        }
        true
    }

    /// Writes item back to clipboard and sends Ctrl+V to the foreground app (BrimDeck PasteInput).
    pub fn paste_back(&mut self, index: usize) -> bool {
        if !self.copy_back(index) {
            return false;
        }
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(35));
            send_ctrl_v();
        });
        true
    }

    pub fn paste_merged_by_ids(&mut self, ids: &[u64], auto_paste: bool) -> bool {
        let mut parts = Vec::new();
        for &id in ids {
            if let Some(s) = self.stored.iter().find(|s| s.entry.id == id) {
                if !s.entry.is_image && !s.entry.full_text.is_empty() {
                    parts.push(s.entry.full_text.as_str());
                }
            }
        }
        if parts.is_empty() {
            return false;
        }
        let merged = parts.join("\n");
        self.paste_text_direct(&merged, auto_paste)
    }

    /// Exports one clipboard entry (image -> PNG, text -> TXT) into `save_dir` and returns the created path.
    pub fn save_clip_to_file(&self, id: u64, save_dir: &Path) -> Option<PathBuf> {
        let stored = self.stored.iter().find(|s| s.entry.id == id)?;
        let _ = std::fs::create_dir_all(save_dir);
        let taken = std::collections::HashSet::new();
        if stored.entry.is_image {
            let png = self.clip_png_bytes(id)?;
            let name = format!("剪贴板图片 {}×{}.png", stored.entry.image_w, stored.entry.image_h);
            let dest = crate::localsend::free_path(save_dir, Path::new(&name), &taken);
            std::fs::write(&dest, &png).ok()?;
            Some(dest)
        } else {
            let snippet: String = stored
                .entry
                .preview
                .chars()
                .filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
                .take(16)
                .collect::<String>()
                .trim()
                .to_string();
            let stem = if snippet.is_empty() {
                "剪贴板文本".to_string()
            } else {
                format!("剪贴板 {snippet}")
            };
            let dest = crate::localsend::free_path(save_dir, Path::new(&format!("{stem}.txt")), &taken);
            std::fs::write(&dest, stored.entry.full_text.as_bytes()).ok()?;
            Some(dest)
        }
    }

    /// Encodes a stored clipboard image (CF_DIB) as lossless PNG bytes via Windows Imaging Component (WIC).
    pub fn clip_png_bytes(&self, id: u64) -> Option<Vec<u8>> {
        let stored = self.stored.iter().find(|s| s.entry.id == id)?;
        if !stored.entry.is_image {
            return None;
        }
        if let Some(dib) = stored.raw_dib.as_deref() {
            if let Some((w, h, bgra)) = decode_dib_full_bgra(dib) {
                return encode_bgra_to_png(w, h, &bgra);
            }
        }
        if let Some(thumb) = stored.entry.image_bgra.as_deref() {
            return encode_bgra_to_png(stored.entry.image_w, stored.entry.image_h, thumb);
        }
        None
    }

    /// Extracts `(text, optional_png_bytes)` payload pairs for LocalSend transfer.
    pub fn export_for_localsend(&self, ids: &[u64]) -> Vec<(String, Option<Vec<u8>>)> {
        let mut out = Vec::new();
        for &id in ids {
            let Some(stored) = self.stored.iter().find(|s| s.entry.id == id) else {
                continue;
            };
            if stored.entry.is_image {
                if let Some(png) = self.clip_png_bytes(id) {
                    out.push((String::new(), Some(png)));
                }
            } else if !stored.entry.full_text.is_empty() {
                out.push((stored.entry.full_text.clone(), None));
            }
        }
        out
    }

    pub fn toggle_pin(&mut self, index: usize) -> bool {
        if index >= self.stored.len() {
            return false;
        }
        let mut item = self.stored.remove(index);
        item.entry.pinned = !item.entry.pinned;
        let pos = if item.entry.pinned {
            0
        } else {
            self.stored.iter().take_while(|s| s.entry.pinned).count()
        };
        self.stored.insert(pos, item);
        self.sync_cache();
        true
    }

    pub fn remove(&mut self, index: usize) -> bool {
        if index < self.stored.len() {
            self.stored.remove(index);
            self.sync_cache();
            true
        } else {
            false
        }
    }

    pub fn remove_by_ids(&mut self, ids: &[u64]) -> bool {
        let before = self.stored.len();
        self.stored.retain(|s| !ids.contains(&s.entry.id));
        if self.stored.len() != before {
            self.sync_cache();
            true
        } else {
            false
        }
    }

    pub fn clear(&mut self) {
        // Keep favorites and entries filed into persistent categories (BrimDeck `ShelfData.Kept`)
        self.stored
            .retain(|s| s.entry.pinned || !s.entry.categories.is_empty());
        self.sync_cache();
    }
}

pub fn open_url_in_browser(url: &str) {
    let trimmed = url.trim();
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return;
    }
    let mut wide: Vec<u16> = trimmed.encode_utf16().collect();
    wide.push(0);
    unsafe {
        ShellExecuteW(
            HWND::default(),
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

fn foreground_source_label() -> String {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return String::new();
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return String::new();
        }
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if !ok || len == 0 {
            return String::new();
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let stem = Path::new(&path)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        friendly_app_name(&stem)
    }
}

fn friendly_app_name(stem: &str) -> String {
    match stem.to_ascii_lowercase().as_str() {
        "msedge" => "Edge".into(),
        "chrome" => "Chrome".into(),
        "firefox" => "Firefox".into(),
        "wechat" | "weixin" => "微信".into(),
        "qq" => "QQ".into(),
        "code" => "VS Code".into(),
        "windowsterminal" | "wt" | "powershell" | "pwsh" | "cmd" => "终端".into(),
        "notepad" => "记事本".into(),
        "explorer" => "资源管理器".into(),
        "screenclippinghost" | "snippingtool" => "截图工具".into(),
        "figma" => "Figma".into(),
        "rider64" => "Rider".into(),
        "cursor" => "Cursor".into(),
        "antigravity" => "Antigravity".into(),
        _ => stem.chars().take(18).collect(),
    }
}

pub fn send_ctrl_v() {
    let make_key = |vk: VIRTUAL_KEY, flags: windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let vk_v = VIRTUAL_KEY(0x56);
    let inputs = [
        make_key(VK_CONTROL, Default::default()),
        make_key(vk_v, Default::default()),
        make_key(vk_v, KEYEVENTF_KEYUP),
        make_key(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn read_clipboard_text() -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() {
            return None;
        }
        if OpenClipboard(HWND::default()).is_err() {
            return None;
        }
        let result = (|| {
            let h: HANDLE = GetClipboardData(CF_UNICODETEXT).ok()?;
            let ptr = GlobalLock(HGLOBAL(h.0)) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while len < 65536 && *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let s = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(HGLOBAL(h.0));
            Some(s)
        })();
        let _ = CloseClipboard();
        result
    }
}

fn decode_dib_full_bgra(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if bytes.len() < 40 {
        return None;
    }
    let header_size = u32::from_le_bytes(bytes[0..4].try_into().ok()?) as usize;
    if header_size < 40 || header_size > bytes.len() {
        return None;
    }
    let width = i32::from_le_bytes(bytes[4..8].try_into().ok()?);
    let height_raw = i32::from_le_bytes(bytes[8..12].try_into().ok()?);
    let bpp = u16::from_le_bytes(bytes[14..16].try_into().ok()?);
    let compression = u32::from_le_bytes(bytes[16..20].try_into().ok()?);
    if width <= 0 || height_raw == 0 || (bpp != 24 && bpp != 32) {
        return None;
    }
    if compression != 0 && compression != 3 {
        return None;
    }
    let w = width as u32;
    let h = height_raw.unsigned_abs();
    let top_down = height_raw < 0;
    let mask_extra = if compression == 3 && header_size == 40 {
        12
    } else {
        0
    };
    let pixel_offset = header_size + mask_extra;
    let bytes_per_px = (bpp / 8) as usize;
    let stride = ((w as usize * bytes_per_px) + 3) & !3;
    if pixel_offset + stride * h as usize > bytes.len() {
        return None;
    }
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let src_row = if top_down { y } else { h - 1 - y } as usize;
        let row_base = pixel_offset + src_row * stride;
        for x in 0..w {
            let off = row_base + x as usize * bytes_per_px;
            let dst = ((y * w + x) * 4) as usize;
            out[dst] = bytes[off];
            out[dst + 1] = bytes[off + 1];
            out[dst + 2] = bytes[off + 2];
            out[dst + 3] = 255;
        }
    }
    Some((w, h, out))
}

fn encode_bgra_to_png(w: u32, h: u32, bgra: &[u8]) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || bgra.len() < (w * h * 4) as usize {
        return None;
    }
    let tmp = std::env::temp_dir().join(format!(
        "glint_clip_png_{}_{}.png",
        std::process::id(),
        w ^ (h << 16)
    ));
    let wide: Vec<u16> = tmp.to_string_lossy().encode_utf16().chain(Some(0)).collect();
    let ok = unsafe {
        (|| -> Option<()> {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let stream = factory.CreateStream().ok()?;
            stream
                .InitializeFromFilename(PCWSTR(wide.as_ptr()), 0x4000_0000) // GENERIC_WRITE
                .ok()?;
            let encoder = factory
                .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())
                .ok()?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache).ok()?;
            let mut frame = None;
            encoder
                .CreateNewFrame(&mut frame, std::ptr::null_mut())
                .ok()?;
            let frame = frame?;
            frame.Initialize(None).ok()?;
            frame.SetSize(w, h).ok()?;
            let mut fmt = GUID_WICPixelFormat32bppBGRA;
            frame.SetPixelFormat(&mut fmt).ok()?;
            frame
                .WritePixels(h, w * 4, &bgra[..(w * h * 4) as usize])
                .ok()?;
            frame.Commit().ok()?;
            encoder.Commit().ok()?;
            Some(())
        })()
        .is_some()
    };
    let bytes = if ok { std::fs::read(&tmp).ok() } else { None };
    let _ = std::fs::remove_file(&tmp);
    bytes
}

/// Reads CF_DIB from clipboard and creates a compact <=160x104 premultiplied BGRA thumbnail.
fn dib_thumbnail(bytes: &[u8]) -> Option<(u32, u32, u32, u32, Vec<u8>)> {
    if bytes.len() < 40 || bytes.len() > 12 * 1024 * 1024 { return None; }
    let header_size = u32::from_le_bytes(bytes[0..4].try_into().ok()?) as usize;
    if header_size < 40 || header_size > bytes.len() {
        return None;
    }
    let width = i32::from_le_bytes(bytes[4..8].try_into().ok()?);
    let height_raw = i32::from_le_bytes(bytes[8..12].try_into().ok()?);
    let bpp = u16::from_le_bytes(bytes[14..16].try_into().ok()?);
    let compression = u32::from_le_bytes(bytes[16..20].try_into().ok()?);
    if width <= 0 || height_raw == 0 || (bpp != 24 && bpp != 32) {
        return None;
    }
    if compression != 0 && compression != 3 {
        return None;
    }
    let w = width as u32;
    let h = height_raw.unsigned_abs();
    let top_down = height_raw < 0;
    let mask_extra = if compression == 3 && header_size == 40 {
        12
    } else {
        0
    };
    let pixel_offset = header_size + mask_extra;
    let bytes_per_px = (bpp / 8) as usize;
    let stride = ((w as usize * bytes_per_px) + 3) & !3;
    if pixel_offset.checked_add(stride.checked_mul(h as usize)?)? > bytes.len() {
        return None;
    }

    let scale = (160.0 / w as f32).min(104.0 / h as f32).min(1.0);
    let tw = ((w as f32 * scale).round() as u32).clamp(1, 160);
    let th = ((h as f32 * scale).round() as u32).clamp(1, 104);
    let mut thumb = vec![0u8; (tw * th * 4) as usize];

    for dy in 0..th {
        let sy = (((dy as f32 + 0.5) / th as f32 * h as f32) as u32).min(h - 1);
        let src_row = if top_down { sy } else { h - 1 - sy } as usize;
        let row_base = pixel_offset + src_row * stride;
        for dx in 0..tw {
            let sx =
                (((dx as f32 + 0.5) / tw as f32 * w as f32) as u32).min(w - 1) as usize;
            let off = row_base + sx * bytes_per_px;
            let dst = ((dy * tw + dx) * 4) as usize;
            thumb[dst] = bytes[off];
            thumb[dst + 1] = bytes[off + 1];
            thumb[dst + 2] = bytes[off + 2];
            thumb[dst + 3] = 255;
        }
    }
    Some((w, h, tw, th, thumb))
}

fn read_clipboard_dib_thumbnail() -> Option<(u32, u32, u32, u32, Vec<u8>, Vec<u8>)> {
    unsafe {
        if IsClipboardFormatAvailable(CF_DIB).is_err() {
            return None;
        }
        if OpenClipboard(HWND::default()).is_err() {
            return None;
        }
        let result = (|| {
            let h: HANDLE = GetClipboardData(CF_DIB).ok()?;
            let size = GlobalSize(HGLOBAL(h.0));
            if size < 40 || size > 12 * 1024 * 1024 {
                return None;
            }
            let ptr = GlobalLock(HGLOBAL(h.0)) as *const u8;
            if ptr.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
            let _ = GlobalUnlock(HGLOBAL(h.0));

            let (w,h,tw,th,thumb) = dib_thumbnail(&bytes)?;
            Some((w, h, tw, th, thumb, bytes))
        })();
        let _ = CloseClipboard();
        result
    }
}

pub fn write_clipboard_text(text: &str) -> bool {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let byte_len = wide.len() * 2;
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return false;
        }
        let ok = (|| {
            let _ = EmptyClipboard();
            let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
                return false;
            };
            let dst = GlobalLock(hmem) as *mut u16;
            if dst.is_null() {
                return false;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            let _ = GlobalUnlock(hmem);
            SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0)).is_ok()
        })();
        let _ = CloseClipboard();
        ok
    }
}

pub fn write_clipboard_hdrop(paths: &[PathBuf]) -> bool {
    if paths.is_empty() {
        return false;
    }
    let mut wide: Vec<u16> = Vec::new();
    for p in paths {
        wide.extend(p.to_string_lossy().encode_utf16());
        wide.push(0);
    }
    wide.push(0); // double null terminator
    let hdr_size = std::mem::size_of::<DROPFILES>();
    let total_bytes = hdr_size + wide.len() * 2;
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return false;
        }
        let ok = (|| {
            let _ = EmptyClipboard();
            let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total_bytes) else {
                return false;
            };
            let dst = GlobalLock(hmem) as *mut u8;
            if dst.is_null() {
                return false;
            }
            let df = DROPFILES {
                pFiles: hdr_size as u32,
                pt: Default::default(),
                fNC: false.into(),
                fWide: true.into(),
            };
            std::ptr::copy_nonoverlapping(&df as *const DROPFILES as *const u8, dst, hdr_size);
            std::ptr::copy_nonoverlapping(
                wide.as_ptr() as *const u8,
                dst.add(hdr_size),
                wide.len() * 2,
            );
            let _ = GlobalUnlock(hmem);
            SetClipboardData(CF_HDROP, HANDLE(hmem.0)).is_ok()
        })();
        let _ = CloseClipboard();
        ok
    }
}

fn write_clipboard_dib(dib: &[u8]) -> bool {
    if dib.is_empty() {
        return false;
    }
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return false;
        }
        let ok = (|| {
            let _ = EmptyClipboard();
            let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, dib.len()) else {
                return false;
            };
            let dst = GlobalLock(hmem) as *mut u8;
            if dst.is_null() {
                return false;
            }
            std::ptr::copy_nonoverlapping(dib.as_ptr(), dst, dib.len());
            let _ = GlobalUnlock(hmem);
            SetClipboardData(CF_DIB, HANDLE(hmem.0)).is_ok()
        })();
        let _ = CloseClipboard();
        ok
    }
}
