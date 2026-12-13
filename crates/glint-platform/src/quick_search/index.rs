//! Built-in Everything-style full-disk filename index for Windows.
//! Uses Win32 `FindFirstFileExW` (`FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`)
//! with persistent binary cache in `%LOCALAPPDATA%\Glint\quick_search_index.bin`.
use std::{
    fs::{self, File},
    io::{BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE},
    Storage::FileSystem::{
        CreateFileW, FILE_ACTION_ADDED, FILE_ACTION_REMOVED, FILE_ACTION_RENAMED_NEW_NAME,
        FILE_ACTION_RENAMED_OLD_NAME, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
        FILE_NOTIFY_INFORMATION, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        FIND_FIRST_EX_LARGE_FETCH, FindClose, FindExInfoBasic, FindExSearchNameMatch,
        FindFirstFileExW, FindNextFileW, GetDriveTypeW, GetLogicalDrives, OPEN_EXISTING,
        ReadDirectoryChangesW, WIN32_FIND_DATAW,
    },
};
use windows::core::PCWSTR;

const CACHE_MAGIC: &[u8; 8] = b"GLNTIDX1";
const DRIVE_FIXED: u32 = 3;

#[derive(Debug, Clone)]
pub struct IndexedEntry {
    pub name: String,
    pub name_lower: String,
    pub dir_idx: u32,
    pub is_dir: bool,
    pub is_hidden: bool,
}

#[derive(Debug, Default)]
pub struct FileIndexData {
    pub dirs: Vec<String>,
    pub entries: Vec<IndexedEntry>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct IndexStatus {
    pub total_entries: usize,
    pub building: bool,
    pub drives_done: usize,
    pub drives_total: usize,
}

#[derive(Debug, Clone)]
pub struct FileHit {
    pub name: String,
    pub path: PathBuf,
    pub dir_display: String,
    pub is_dir: bool,
    pub score: i32,
}

pub struct FileIndexer {
    data: Arc<RwLock<FileIndexData>>,
    building: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    rebuild_flag: Arc<AtomicBool>,
    include_hdd: Arc<AtomicBool>,
    drives_done: Arc<AtomicUsize>,
    drives_total: Arc<AtomicUsize>,
    scanned_count: Arc<AtomicUsize>,
}

impl FileIndexer {
    pub fn new(include_hdd: bool) -> Self {
        let data = Arc::new(RwLock::new(FileIndexData::default()));
        let building = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let rebuild_flag = Arc::new(AtomicBool::new(false));
        let hdd = Arc::new(AtomicBool::new(include_hdd));
        let drives_done = Arc::new(AtomicUsize::new(0));
        let drives_total = Arc::new(AtomicUsize::new(0));
        let scanned_count = Arc::new(AtomicUsize::new(0));

        let (d, b, s, rf, ih, dd, dt, sc) = (
            Arc::clone(&data),
            Arc::clone(&building),
            Arc::clone(&stop),
            Arc::clone(&rebuild_flag),
            Arc::clone(&hdd),
            Arc::clone(&drives_done),
            Arc::clone(&drives_total),
            Arc::clone(&scanned_count),
        );

        std::thread::Builder::new()
            .name("glint-file-indexer".into())
            .spawn(move || {
                // 1. Try loading persisted binary cache immediately (< 150ms)
                let cache_path = cache_file_path();
                let mut loaded_from_cache = false;
                if let Some(cached) = load_cache(&cache_path) {
                    if !cached.entries.is_empty() {
                        sc.store(cached.entries.len(), Ordering::Release);
                        if let Ok(mut g) = d.write() {
                            *g = cached;
                            loaded_from_cache = true;
                        }
                    }
                }

                // 1b. Spawn live ReadDirectoryChangesW watchers (1 per fixed drive) for instant file updates
                for drive_root in list_fixed_drives() {
                    let d_w = Arc::clone(&d);
                    let s_w = Arc::clone(&s);
                    std::thread::Builder::new()
                        .name(format!("glint-watch-{}", drive_root.chars().next().unwrap_or('x')))
                        .spawn(move || watch_drive_changes(drive_root, d_w, s_w))
                        .ok();
                }

                // 2. Delay initial background scan so Glint startup stays instant
                let delay_steps = if loaded_from_cache { 120 } else { 30 }; // 12s if cached, 3s if cold
                for _ in 0..delay_steps {
                    if s.load(Ordering::Acquire) {
                        return;
                    }
                    if rf.load(Ordering::Acquire) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }

                let mut last_scan = Instant::now() - Duration::from_secs(3600);
                while !s.load(Ordering::Acquire) {
                    let forced = rf.swap(false, Ordering::AcqRel);
                    let due = last_scan.elapsed() >= Duration::from_secs(1800); // periodic 30min refresh
                    if forced || due {
                        b.store(true, Ordering::Release);
                        let built = build_index(&s, &rf, ih.load(Ordering::Acquire), &dd, &dt, &sc);
                        b.store(false, Ordering::Release);
                        if !s.load(Ordering::Acquire) && !built.entries.is_empty() {
                            let _ = save_cache(&cache_path, &built);
                            if let Ok(mut g) = d.write() {
                                *g = built;
                            }
                            last_scan = Instant::now();
                        }
                    }
                    for _ in 0..10 {
                        if s.load(Ordering::Acquire) || rf.load(Ordering::Acquire) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            })
            .ok();

        Self {
            data,
            building,
            stop,
            rebuild_flag,
            include_hdd: hdd,
            drives_done,
            drives_total,
            scanned_count,
        }
    }

    pub fn set_include_hdd(&self, on: bool) {
        let prev = self.include_hdd.swap(on, Ordering::AcqRel);
        if prev != on {
            self.rebuild_flag.store(true, Ordering::Release);
        }
    }

    pub fn trigger_rebuild(&self) {
        self.rebuild_flag.store(true, Ordering::Release);
    }

    pub fn status(&self) -> IndexStatus {
        let building = self.building.load(Ordering::Acquire);
        let stored = self.data.read().map(|g| g.entries.len()).unwrap_or(0);
        let live = self.scanned_count.load(Ordering::Acquire);
        IndexStatus {
            total_entries: if building { live.max(stored) } else { stored },
            building,
            drives_done: self.drives_done.load(Ordering::Acquire),
            drives_total: self.drives_total.load(Ordering::Acquire),
        }
    }

    pub fn search(&self, query: &str, include_hidden: bool, limit: usize) -> Vec<FileHit> {
        let parsed = ParsedQuery::parse(query);
        if parsed.is_empty() {
            return Vec::new();
        }
        let Ok(guard) = self.data.read() else {
            return Vec::new();
        };
        let mut hits: Vec<(i32, usize)> = Vec::with_capacity(limit.min(64) * 2);
        let mut min_score = i32::MIN;
        let max_keep = limit.clamp(1, 60);

        for (idx, e) in guard.entries.iter().enumerate() {
            if !include_hidden && e.is_hidden {
                continue;
            }
            if let Some(sc) = parsed.score(&e.name_lower, e.is_dir, e.is_hidden) {
                if hits.len() < max_keep || sc > min_score {
                    hits.push((sc, idx));
                    if hits.len() >= max_keep * 3 {
                        hits.sort_unstable_by(|a, b| b.0.cmp(&a.0));
                        hits.truncate(max_keep);
                        min_score = hits.last().map(|x| x.0).unwrap_or(i32::MIN);
                    }
                }
            }
        }
        hits.sort_unstable_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| guard.entries[a.1].name_lower.len().cmp(&guard.entries[b.1].name_lower.len()))
        });
        hits.truncate(max_keep);

        hits.into_iter()
            .map(|(score, idx)| {
                let e = &guard.entries[idx];
                let dir = guard
                    .dirs
                    .get(e.dir_idx as usize)
                    .map(String::as_str)
                    .unwrap_or("");
                let full = if dir.ends_with('\\') {
                    format!("{dir}{}", e.name)
                } else {
                    format!("{dir}\\{}", e.name)
                };
                FileHit {
                    name: e.name.clone(),
                    path: PathBuf::from(full),
                    dir_display: dir.to_string(),
                    is_dir: e.is_dir,
                    score,
                }
            })
            .collect()
    }
}

impl Drop for FileIndexer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

struct ParsedQuery {
    tokens: Vec<String>,
    wildcards: Vec<String>,
    exts: Vec<String>,
}

impl ParsedQuery {
    fn parse(raw: &str) -> Self {
        let mut tokens = Vec::new();
        let mut wildcards = Vec::new();
        let mut exts = Vec::new();
        for part in raw.trim().split_whitespace() {
            let lo = part.to_lowercase();
            if let Some(rest) = lo.strip_prefix("ext:") {
                for ext in rest.split([',', ';']).filter(|s| !s.is_empty()) {
                    exts.push(format!(".{}", ext.trim_start_matches('.')));
                }
            } else if lo.contains('*') || lo.contains('?') {
                wildcards.push(lo);
            } else if !lo.is_empty() {
                tokens.push(lo);
            }
        }
        Self {
            tokens,
            wildcards,
            exts,
        }
    }

    fn is_empty(&self) -> bool {
        self.tokens.is_empty() && self.wildcards.is_empty() && self.exts.is_empty()
    }

    fn score(&self, name_lower: &str, is_dir: bool, is_hidden: bool) -> Option<i32> {
        if !self.exts.is_empty() {
            if is_dir || !self.exts.iter().any(|ext| name_lower.ends_with(ext)) {
                return None;
            }
        }
        for wc in &self.wildcards {
            if !wildcard_match(wc, name_lower) {
                return None;
            }
        }
        let mut score = 400;
        for tok in &self.tokens {
            let pos = name_lower.find(tok.as_str())?;
            if name_lower == tok {
                score += 400;
            } else if pos == 0 {
                score += 240;
            } else {
                let prev = name_lower.as_bytes().get(pos - 1).copied().unwrap_or(b' ');
                if matches!(prev, b' ' | b'_' | b'-' | b'.' | b'(' | b'[') {
                    score += 140;
                } else {
                    score += 60;
                }
            }
        }
        if is_dir {
            score += 20;
        }
        if is_hidden {
            score -= 60;
        }
        score -= (name_lower.len() as i32).min(120);
        Some(score)
    }
}

fn wildcard_match(pat: &str, text: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = Some(pi);
            pi += 1;
            star_t = ti;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn list_fixed_drives() -> Vec<String> {
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if (mask & (1 << i)) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = format!("{letter}:\\");
        let w: Vec<u16> = root.encode_utf16().chain(Some(0)).collect();
        let kind = unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) };
        if kind == DRIVE_FIXED {
            out.push(root);
        }
    }
    out
}

fn should_skip_dir(name_lower: &str, depth: usize) -> bool {
    if depth == 0 {
        return matches!(
            name_lower,
            "$recycle.bin"
                | "system volume information"
                | "recovery"
                | "$windows.~bt"
                | "$windows.~ws"
                | "config.msi"
                | "perflogs"
        );
    }
    matches!(
        name_lower,
        "winsxs"
            | "servicing"
            | "installer"
            | "assembly"
            | "node_modules"
            | ".git"
            | "cache"
            | "code cache"
            | "gpucache"
    )
}

fn build_index(
    stop: &AtomicBool,
    rebuild_flag: &AtomicBool,
    _include_hdd: bool,
    drives_done: &AtomicUsize,
    drives_total: &AtomicUsize,
    scanned_count: &AtomicUsize,
) -> FileIndexData {
    let drives = list_fixed_drives();
    drives_total.store(drives.len(), Ordering::Release);
    drives_done.store(0, Ordering::Release);
    scanned_count.store(0, Ordering::Release);

    let mut out = FileIndexData {
        dirs: Vec::with_capacity(32_768),
        entries: Vec::with_capacity(262_144),
    };

    for root in drives {
        if stop.load(Ordering::Acquire) || rebuild_flag.load(Ordering::Acquire) {
            break;
        }
        let mut stack: Vec<(String, usize, bool)> = vec![(root, 0, false)];
        while let Some((dir, depth, parent_hidden)) = stack.pop() {
            if stop.load(Ordering::Acquire) || rebuild_flag.load(Ordering::Acquire) {
                break;
            }
            if depth > 24 {
                continue;
            }
            let dir_idx = out.dirs.len() as u32;
            out.dirs.push(dir.clone());
            let pattern = if dir.ends_with('\\') {
                format!("{dir}*")
            } else {
                format!("{dir}\\*")
            };
            let wide: Vec<u16> = pattern.encode_utf16().chain(Some(0)).collect();
            let mut find_data = WIN32_FIND_DATAW::default();
            let handle = unsafe {
                FindFirstFileExW(
                    PCWSTR(wide.as_ptr()),
                    FindExInfoBasic,
                    (&mut find_data as *mut WIN32_FIND_DATAW).cast(),
                    FindExSearchNameMatch,
                    None,
                    FIND_FIRST_EX_LARGE_FETCH,
                )
            };
            let Ok(handle) = handle else {
                continue;
            };
            if handle == HANDLE(-1isize as *mut _) {
                continue;
            }
            loop {
                let len = find_data
                    .cFileName
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(find_data.cFileName.len());
                if len > 0 {
                    let name = String::from_utf16_lossy(&find_data.cFileName[..len]);
                    if name != "." && name != ".." {
                        let attrs = find_data.dwFileAttributes;
                        let is_dir = (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
                        let is_reparse = (attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0;
                        let is_hidden = parent_hidden
                            || (attrs & (FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0)) != 0;
                        let name_lower = name.to_lowercase();
                        out.entries.push(IndexedEntry {
                            name: name.clone(),
                            name_lower: name_lower.clone(),
                            dir_idx,
                            is_dir,
                            is_hidden,
                        });
                        if (out.entries.len() & 0x3FF) == 0 {
                            scanned_count.store(out.entries.len(), Ordering::Release);
                        }
                        if is_dir && !is_reparse && !should_skip_dir(&name_lower, depth) {
                            let child = if dir.ends_with('\\') {
                                format!("{dir}{name}")
                            } else {
                                format!("{dir}\\{name}")
                            };
                            stack.push((child, depth + 1, is_hidden));
                        }
                    }
                }
                if unsafe { FindNextFileW(handle, &mut find_data) }.is_err() {
                    break;
                }
            }
            unsafe {
                let _ = FindClose(handle);
            }
        }
        drives_done.fetch_add(1, Ordering::AcqRel);
        scanned_count.store(out.entries.len(), Ordering::Release);
    }
    out
}

fn cache_file_path() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    base.join("Glint").join("quick_search_index.bin")
}

fn save_cache(path: &Path, data: &FileIndexData) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("bin.tmp");
    let file = File::create(&tmp)?;
    let mut w = BufWriter::with_capacity(64 * 1024, file);
    w.write_all(CACHE_MAGIC)?;
    w.write_all(&(data.dirs.len() as u32).to_le_bytes())?;
    for d in &data.dirs {
        let b = d.as_bytes();
        w.write_all(&(b.len() as u16).to_le_bytes())?;
        w.write_all(b)?;
    }
    w.write_all(&(data.entries.len() as u32).to_le_bytes())?;
    for e in &data.entries {
        let b = e.name.as_bytes();
        let flags = (e.is_dir as u8) | ((e.is_hidden as u8) << 1);
        w.write_all(&e.dir_idx.to_le_bytes())?;
        w.write_all(&[flags])?;
        w.write_all(&(b.len() as u16).to_le_bytes())?;
        w.write_all(b)?;
    }
    w.flush()?;
    drop(w);
    let _ = fs::remove_file(path);
    fs::rename(tmp, path)?;
    Ok(())
}

fn load_cache(path: &Path) -> Option<FileIndexData> {
    let file = File::open(path).ok()?;
    let mut r = BufReader::with_capacity(64 * 1024, file);
    let mut magic = [0u8; 8];
    r.read_exact(&mut magic).ok()?;
    if &magic != CACHE_MAGIC {
        return None;
    }
    let dir_count = read_u32(&mut r)? as usize;
    if dir_count > 5_000_000 {
        return None;
    }
    let mut dirs = Vec::with_capacity(dir_count.min(65536));
    let mut str_buf = Vec::new();
    for _ in 0..dir_count {
        let len = read_u16(&mut r)? as usize;
        str_buf.resize(len, 0);
        r.read_exact(&mut str_buf).ok()?;
        dirs.push(String::from_utf8_lossy(&str_buf).into_owned());
    }
    let entry_count = read_u32(&mut r)? as usize;
    if entry_count > 20_000_000 {
        return None;
    }
    let mut entries = Vec::with_capacity(entry_count.min(262_144));
    for _ in 0..entry_count {
        let dir_idx = read_u32(&mut r)?;
        let mut fl = [0u8; 1];
        r.read_exact(&mut fl).ok()?;
        let len = read_u16(&mut r)? as usize;
        str_buf.resize(len, 0);
        r.read_exact(&mut str_buf).ok()?;
        let name = String::from_utf8_lossy(&str_buf).into_owned();
        let name_lower = name.to_lowercase();
        entries.push(IndexedEntry {
            name,
            name_lower,
            dir_idx,
            is_dir: (fl[0] & 1) != 0,
            is_hidden: (fl[0] & 2) != 0,
        });
    }
    Some(FileIndexData { dirs, entries })
}

fn read_u32(r: &mut impl Read) -> Option<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).ok()?;
    Some(u32::from_le_bytes(b))
}

fn read_u16(r: &mut impl Read) -> Option<u16> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b).ok()?;
    Some(u16::from_le_bytes(b))
}

fn watch_drive_changes(root: String, data: Arc<RwLock<FileIndexData>>, stop: Arc<AtomicBool>) {
    let wide: Vec<u16> = root.encode_utf16().chain(Some(0)).collect();
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    };
    let Ok(handle) = handle else {
        return;
    };
    let mut buf = vec![0u8; 64 * 1024];
    while !stop.load(Ordering::Acquire) {
        let mut bytes_ret = 0u32;
        let ok = unsafe {
            ReadDirectoryChangesW(
                handle,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                true,
                FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME,
                Some(&mut bytes_ret),
                None,
                None,
            )
        };
        if ok.is_err() || bytes_ret == 0 {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        let mut offset = 0usize;
        let mut added: Vec<(String, String, bool)> = Vec::new();
        let mut removed: Vec<(String, String)> = Vec::new();
        while offset + std::mem::size_of::<FILE_NOTIFY_INFORMATION>() <= bytes_ret as usize {
            let info = unsafe { &*(buf.as_ptr().add(offset) as *const FILE_NOTIFY_INFORMATION) };
            let name_bytes = info.FileNameLength as usize;
            let name_ptr = info.FileName.as_ptr();
            let name_u16_len = (name_bytes / 2).min(2048);
            let rel = if name_u16_len > 0 {
                let slice = unsafe { std::slice::from_raw_parts(name_ptr, name_u16_len) };
                String::from_utf16_lossy(slice)
            } else {
                String::new()
            };
            if !rel.is_empty() {
                let rel_lo = rel.to_ascii_lowercase();
                let noisy = rel_lo.contains("\\.git\\")
                    || rel_lo.contains("\\node_modules\\")
                    || rel_lo.contains("\\$recycle.bin\\")
                    || rel_lo.contains("\\cache\\")
                    || rel_lo.contains("\\gpucache\\")
                    || rel_lo.contains("\\appdata\\local\\temp\\");
                if !noisy {
                    let full = format!("{root}{rel}");
                    let path = Path::new(&full);
                    if let (Some(parent), Some(fname)) = (
                        path.parent().and_then(|p| p.to_str()),
                        path.file_name().and_then(|n| n.to_str()),
                    ) {
                        if info.Action == FILE_ACTION_ADDED || info.Action == FILE_ACTION_RENAMED_NEW_NAME {
                            let is_dir = path.is_dir();
                            added.push((parent.to_string(), fname.to_string(), is_dir));
                        } else if info.Action == FILE_ACTION_REMOVED
                            || info.Action == FILE_ACTION_RENAMED_OLD_NAME
                        {
                            removed.push((parent.to_string(), fname.to_string()));
                        }
                    }
                }
            }
            if info.NextEntryOffset == 0 {
                break;
            }
            offset += info.NextEntryOffset as usize;
        }
        if (!added.is_empty() || !removed.is_empty()) && !stop.load(Ordering::Acquire) {
            if let Ok(mut g) = data.write() {
                for (dir, fname) in removed {
                    let fname_lo = fname.to_lowercase();
                    if let Some(d_idx) = g.dirs.iter().position(|d| d.eq_ignore_ascii_case(&dir)) {
                        let d_u32 = d_idx as u32;
                        g.entries
                            .retain(|e| !(e.dir_idx == d_u32 && e.name_lower == fname_lo));
                    }
                }
                for (dir, fname, is_dir) in added {
                    let fname_lo = fname.to_lowercase();
                    let d_idx = if let Some(i) = g.dirs.iter().position(|d| d.eq_ignore_ascii_case(&dir)) {
                        i as u32
                    } else {
                        let i = g.dirs.len() as u32;
                        g.dirs.push(dir);
                        i
                    };
                    let exists = g
                        .entries
                        .iter()
                        .any(|e| e.dir_idx == d_idx && e.name_lower == fname_lo);
                    if !exists {
                        g.entries.push(IndexedEntry {
                            name: fname,
                            name_lower: fname_lo,
                            dir_idx: d_idx,
                            is_dir,
                            is_hidden: false,
                        });
                    }
                }
            }
        }
    }
    unsafe {
        let _ = CloseHandle(handle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsed_query_handles_tokens_wildcards_and_extensions() {
        let q = ParsedQuery::parse("glint ext:rs,toml");
        assert!(q.score("glint_core.rs", false, false).is_some());
        assert!(q.score("glint.toml", false, false).is_some());
        assert!(q.score("glint.txt", false, false).is_none());
        assert!(q.score("glint.rs", true, false).is_none());

        let wc = ParsedQuery::parse("*.pdf");
        assert!(wc.score("report_2026.pdf", false, false).is_some());
        assert!(wc.score("report_2026.docx", false, false).is_none());
    }
}
