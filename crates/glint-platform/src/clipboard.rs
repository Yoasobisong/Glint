use std::path::{Path, PathBuf};

use glint_core::{ClipEntry, StagedFile};
use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY,
    VK_CONTROL,
};

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;

struct StoredClip {
    entry: ClipEntry,
    raw_dib: Option<Vec<u8>>,
}

/// Zero-overhead Win32 clipboard watcher supporting text + CF_DIB image thumbnails,
/// favorites/pin, single delete, writeback, and BrimDeck-style Ctrl+V auto-paste.
pub struct ClipboardHistory {
    last_seq: u32,
    next_id: u64,
    stored: Vec<StoredClip>,
    items_cache: Vec<ClipEntry>,
}

impl Default for ClipboardHistory {
    fn default() -> Self {
        Self {
            last_seq: 0,
            next_id: 1,
            stored: Vec::with_capacity(48),
            items_cache: Vec::with_capacity(48),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct PersistedClip {
    preview: String,
    full_text: String,
    time_label: String,
    pinned: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct PersistedShelf {
    #[serde(default)]
    clips: Vec<PersistedClip>,
    #[serde(default)]
    staged_files: Vec<String>,
}

impl ClipboardHistory {
    pub fn load_from_disk(&mut self, path: &Path) -> Vec<StagedFile> {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Vec::new();
        };
        let Ok(shelf) = serde_json::from_str::<PersistedShelf>(&raw) else {
            return Vec::new();
        };
        self.stored.clear();
        for c in shelf.clips.into_iter().take(100) {
            if c.full_text.trim().is_empty() {
                continue;
            }
            let entry = ClipEntry {
                id: self.next_id,
                preview: c.preview,
                full_text: c.full_text,
                time_label: c.time_label,
                kind_label: "文本".to_string(),
                pinned: c.pinned,
                is_image: false,
                image_w: 0,
                image_h: 0,
                image_bgra: None,
            };
            self.next_id += 1;
            self.stored.push(StoredClip {
                entry,
                raw_dib: None,
            });
        }
        self.sync_cache();
        let mut files = Vec::new();
        for p_str in shelf.staged_files.into_iter().take(40) {
            let p = PathBuf::from(&p_str);
            if let Ok(meta) = std::fs::metadata(&p) {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| p_str.clone());
                files.push(StagedFile {
                    path: p,
                    name,
                    size_bytes: meta.len(),
                });
            }
        }
        files
    }

    pub fn save_to_disk(&self, path: &Path, staged_files: &[StagedFile]) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let clips = self
            .stored
            .iter()
            .filter(|s| !s.entry.is_image && !s.entry.full_text.is_empty())
            .take(100)
            .map(|s| PersistedClip {
                preview: s.entry.preview.clone(),
                full_text: s.entry.full_text.clone(),
                time_label: s.entry.time_label.clone(),
                pinned: s.entry.pinned,
            })
            .collect();
        let staged_files = staged_files
            .iter()
            .take(40)
            .map(|f| f.path.to_string_lossy().to_string())
            .collect();
        let shelf = PersistedShelf {
            clips,
            staged_files,
        };
        if let Ok(json) = serde_json::to_string_pretty(&shelf) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn items(&self) -> &[ClipEntry] {
        &self.items_cache
    }

    fn sync_cache(&mut self) {
        self.items_cache = self.stored.iter().map(|s| s.entry.clone()).collect();
    }

    pub fn poll(&mut self, time_hhmm: &str) -> bool {
        self.poll_with_limit(time_hhmm, 36)
    }

    pub fn poll_with_limit(&mut self, time_hhmm: &str, max_items: usize) -> bool {
        let cap = max_items.clamp(10, 200);
        let seq = unsafe { GetClipboardSequenceNumber() };
        if seq == self.last_seq {
            return false;
        }
        self.last_seq = seq;

        // 1. Try CF_UNICODETEXT first
        if let Some(text) = read_clipboard_text() {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                let was_pinned = self
                    .stored
                    .iter()
                    .find(|s| !s.entry.is_image && s.entry.full_text == text)
                    .is_some_and(|s| s.entry.pinned);
                self.stored
                    .retain(|s| s.entry.is_image || s.entry.full_text != text);
                let preview: String = trimmed
                    .replace(['\r', '\n', '\t'], " ")
                    .chars()
                    .take(96)
                    .collect();
                let entry = ClipEntry {
                    id: self.next_id,
                    preview,
                    full_text: text,
                    time_label: time_hhmm.to_string(),
                    kind_label: "文本".to_string(),
                    pinned: was_pinned,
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
                    },
                );
                self.stored.truncate(cap);
                self.sync_cache();
                return true;
            }
        }

        // 2. Try CF_DIB image thumbnail (matches BrimDeck screenshot cards in Transfer Hub!)
        if let Some((w, h, thumb_w, thumb_h, thumb_bgra, raw_dib)) = read_clipboard_dib_thumbnail()
        {
            let entry = ClipEntry {
                id: self.next_id,
                preview: format!("图片 {w}×{h}"),
                full_text: String::new(),
                time_label: time_hhmm.to_string(),
                kind_label: "图片".to_string(),
                pinned: false,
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
                    raw_dib: Some(raw_dib),
                },
            );
            // Cap total stored images to keep RAM tiny (< 15 MB budget!)
            let mut img_count = 0usize;
            self.stored.retain(|s| {
                if s.entry.is_image {
                    img_count += 1;
                    img_count <= 8
                } else {
                    true
                }
            });
            self.stored.truncate(cap);
            self.sync_cache();
            return true;
        }

        false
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

    pub fn clear(&mut self) {
        self.stored.retain(|s| s.entry.pinned);
        self.sync_cache();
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
            while len < 16384 && *ptr.add(len) != 0 {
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

/// Reads CF_DIB from clipboard and creates a compact <=160x120 premultiplied BGRA thumbnail.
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
            // Bound raw DIB to 12 MB to protect RAM budget
            if size < 40 || size > 12 * 1024 * 1024 {
                return None;
            }
            let ptr = GlobalLock(HGLOBAL(h.0)) as *const u8;
            if ptr.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
            let _ = GlobalUnlock(HGLOBAL(h.0));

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
            // BI_RGB (0) or BI_BITFIELDS (3)
            if compression != 0 && compression != 3 {
                return None;
            }
            let w = width as u32;
            let h = height_raw.unsigned_abs();
            let top_down = height_raw < 0;
            let mask_extra = if compression == 3 && header_size == 40 { 12 } else { 0 };
            let pixel_offset = header_size + mask_extra;
            let bytes_per_px = (bpp / 8) as usize;
            let stride = ((w as usize * bytes_per_px) + 3) & !3;
            if pixel_offset + stride * h as usize > bytes.len() {
                return None;
            }

            // Downsample cleanly to max 160x104 thumbnail
            let scale = (160.0 / w as f32).min(104.0 / h as f32).min(1.0);
            let tw = ((w as f32 * scale).round() as u32).clamp(1, 160);
            let th = ((h as f32 * scale).round() as u32).clamp(1, 104);
            let mut thumb = vec![0u8; (tw * th * 4) as usize];

            for dy in 0..th {
                let sy_norm = ((dy as f32 + 0.5) / th as f32 * h as f32) as u32;
                let sy = sy_norm.min(h - 1);
                let src_row = if top_down { sy } else { h - 1 - sy } as usize;
                let row_base = pixel_offset + src_row * stride;
                for dx in 0..tw {
                    let sx = (((dx as f32 + 0.5) / tw as f32 * w as f32) as u32).min(w - 1) as usize;
                    let off = row_base + sx * bytes_per_px;
                    let b = bytes[off];
                    let g = bytes[off + 1];
                    let r = bytes[off + 2];
                    let dst = ((dy * tw + dx) * 4) as usize;
                    thumb[dst] = b;
                    thumb[dst + 1] = g;
                    thumb[dst + 2] = r;
                    thumb[dst + 3] = 255;
                }
            }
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
