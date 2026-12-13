//! Built-in Everything-style Quick Search (`Alt + Space`) for Glint:
//! searches full-disk files/folders, installed Start Menu apps, and evaluates math expressions.
pub mod apps;
pub mod index;
pub mod window;

use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, RwLock};

use self::apps::{AppEntry, eval_calc, scan_installed_apps};
use self::index::{FileIndexer, IndexStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultKind {
    Calc,
    App,
    Folder,
    File,
}

#[derive(Debug, Clone)]
pub struct SearchResult {
    pub kind: ResultKind,
    pub title: String,
    pub subtitle: String,
    pub path: Option<PathBuf>,
    pub score: i32,
}

#[derive(Debug, Clone, Copy)]
pub struct SearchOptions {
    pub result_limit: usize,
    pub show_hidden: bool,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            result_limit: 12,
            show_hidden: false,
        }
    }
}

pub struct QuickSearchEngine {
    indexer: FileIndexer,
    apps: Arc<RwLock<Vec<AppEntry>>>,
}

impl QuickSearchEngine {
    pub fn new(include_hdd: bool) -> Self {
        let apps = Arc::new(RwLock::new(Vec::new()));
        let apps_bg = Arc::clone(&apps);
        std::thread::Builder::new()
            .name("glint-apps-scan".into())
            .spawn(move || {
                let list = scan_installed_apps();
                if let Ok(mut g) = apps_bg.write() {
                    *g = list;
                }
            })
            .ok();
        Self {
            indexer: FileIndexer::new(include_hdd),
            apps,
        }
    }

    pub fn set_include_hdd(&self, on: bool) {
        self.indexer.set_include_hdd(on);
    }

    pub fn trigger_rebuild(&self) {
        self.indexer.trigger_rebuild();
    }

    pub fn status(&self) -> IndexStatus {
        self.indexer.status()
    }

    pub fn search(&self, query: &str, opts: SearchOptions) -> Vec<SearchResult> {
        let q = query.trim();
        if q.is_empty() {
            return Vec::new();
        }
        let mut results: Vec<SearchResult> = Vec::new();

        // 1. Instant calculator (always pinned at top)
        if let Some(ans) = eval_calc(q) {
            results.push(SearchResult {
                kind: ResultKind::Calc,
                title: format!("= {ans}"),
                subtitle: format!("{q}  ·  按 Enter 复制结果"),
                path: None,
                score: 100_000,
            });
        }

        // 2. Installed applications (up to 4 top matches)
        let q_lower = q.to_lowercase();
        let tokens: Vec<&str> = q_lower.split_whitespace().collect();
        if !tokens.is_empty() && !q_lower.starts_with("ext:") && !q_lower.contains('*') {
            if let Ok(apps) = self.apps.read() {
                let mut app_hits: Vec<SearchResult> = apps
                    .iter()
                    .filter_map(|a| {
                        let mut score = 600;
                        for &tok in &tokens {
                            let pos = a.name_lower.find(tok)?;
                            if a.name_lower == tok {
                                score += 500;
                            } else if pos == 0 {
                                score += 300;
                            } else {
                                score += 100;
                            }
                        }
                        score -= (a.name_lower.len() as i32).min(60);
                        Some(SearchResult {
                            kind: ResultKind::App,
                            title: a.name.clone(),
                            subtitle: a.subtitle.clone(),
                            path: Some(a.path.clone()),
                            score,
                        })
                    })
                    .collect();
                app_hits.sort_by(|a, b| b.score.cmp(&a.score));
                app_hits.truncate(4);
                results.extend(app_hits);
            }
        }

        // 3. Full-disk indexed files & folders
        let file_limit = opts.result_limit.clamp(4, 40);
        for hit in self.indexer.search(q, opts.show_hidden, file_limit) {
            results.push(SearchResult {
                kind: if hit.is_dir {
                    ResultKind::Folder
                } else {
                    ResultKind::File
                },
                title: hit.name,
                subtitle: hit.dir_display,
                path: Some(hit.path),
                score: hit.score,
            });
        }

        // Keep Calc first, then Apps, then Files/Folders sorted by score
        results.sort_by(|a, b| {
            let group = |k: ResultKind| match k {
                ResultKind::Calc => 0,
                ResultKind::App => 1,
                ResultKind::Folder | ResultKind::File => 2,
            };
            group(a.kind)
                .cmp(&group(b.kind))
                .then_with(|| b.score.cmp(&a.score))
        });
        results.truncate(opts.result_limit.clamp(4, 40) + 4);
        results
    }
}

/// Opens the selected search result (or copies calculator output to clipboard)
/// off the UI thread so shell extensions / COM never block or re-enter `wnd_proc`.
pub fn execute_result(item: SearchResult, reveal_in_folder: bool) {
    match item.kind {
        ResultKind::Calc => {
            let val = item.title.strip_prefix("= ").unwrap_or(&item.title).to_string();
            let _ = copy_text_to_clipboard(&val);
        }
        ResultKind::App | ResultKind::Folder | ResultKind::File => {
            let Some(path) = item.path else {
                return;
            };
            std::thread::Builder::new()
                .name("glint-qs-open".into())
                .spawn(move || {
                    if reveal_in_folder {
                        let _ = Command::new("explorer.exe")
                            .arg(format!("/select,{}", path.display()))
                            .spawn();
                    } else {
                        open_with_shell(&path);
                    }
                })
                .ok();
        }
    }
}

fn open_with_shell(path: &std::path::Path) {
    use windows::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};

    let wide: Vec<u16> = path
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let dir_wide: Option<Vec<u16>> = path.parent().map(|p| {
        p.as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .chain(Some(0))
            .collect()
    });
    let dir_ptr = dir_wide
        .as_ref()
        .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            dir_ptr,
            SW_SHOWNORMAL,
        );
        if com.is_ok() {
            CoUninitialize();
        }
    }
}

fn copy_text_to_clipboard(text: &str) -> bool {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

    const CF_UNICODETEXT: u32 = 13;
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let bytes = wide.len() * 2;
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes) else {
            let _ = CloseClipboard();
            return false;
        };
        let ptr = GlobalLock(hmem) as *mut u16;
        if !ptr.is_null() {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(hmem);
            let _ = SetClipboardData(CF_UNICODETEXT, windows::Win32::Foundation::HANDLE(hmem.0));
        } else {
            let _ = HGLOBAL(hmem.0);
        }
        let _ = CloseClipboard();
        true
    }
}

/// High-level controller owned by `glint-app` runtime.
pub struct QuickSearchHost {
    engine: Arc<QuickSearchEngine>,
    popup: window::QuickSearchWindow,
}

impl QuickSearchHost {
    pub fn new(include_hdd: bool) -> Self {
        let engine = Arc::new(QuickSearchEngine::new(include_hdd));
        let popup = window::QuickSearchWindow::new(Arc::clone(&engine));
        Self { engine, popup }
    }

    pub fn sync_config(&mut self, include_hdd: bool, show_hidden: bool, result_limit: usize) {
        self.engine.set_include_hdd(include_hdd);
        self.popup.set_options(SearchOptions {
            result_limit,
            show_hidden,
        });
    }

    pub fn toggle(&mut self) {
        self.popup.toggle();
    }

    pub fn close(&mut self) {
        self.popup.hide();
    }

    pub fn trigger_rebuild(&self) {
        self.engine.trigger_rebuild();
    }

    pub fn status(&self) -> IndexStatus {
        self.engine.status()
    }
}
