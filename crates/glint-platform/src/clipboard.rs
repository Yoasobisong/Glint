use glint_core::ClipEntry;
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

const CF_UNICODETEXT: u32 = 13;

/// Zero-overhead Win32 clipboard watcher supporting history, pin/unpin, single delete, and writeback.
pub struct ClipboardHistory {
    last_seq: u32,
    next_id: u64,
    items: Vec<ClipEntry>,
}

impl Default for ClipboardHistory {
    fn default() -> Self {
        Self {
            last_seq: 0,
            next_id: 1,
            items: Vec::with_capacity(48),
        }
    }
}

impl ClipboardHistory {
    pub fn items(&self) -> &[ClipEntry] {
        &self.items
    }

    pub fn poll(&mut self, time_hhmm: &str) -> bool {
        let seq = unsafe { GetClipboardSequenceNumber() };
        if seq == self.last_seq {
            return false;
        }
        self.last_seq = seq;
        let Some(text) = read_clipboard_text() else {
            return false;
        };
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return false;
        }
        let was_pinned = self
            .items
            .iter()
            .find(|e| e.full_text == text)
            .is_some_and(|e| e.pinned);
        self.items.retain(|e| e.full_text != text);
        let preview: String = trimmed
            .replace(['\r', '\n', '\t'], " ")
            .chars()
            .take(64)
            .collect();
        let entry = ClipEntry {
            id: self.next_id,
            preview,
            full_text: text,
            time_label: time_hhmm.to_string(),
            kind_label: "文本".to_string(),
            pinned: was_pinned,
        };
        self.next_id += 1;
        let insert_pos = if was_pinned {
            0
        } else {
            self.items.iter().take_while(|e| e.pinned).count()
        };
        self.items.insert(insert_pos, entry);
        self.items.truncate(40);
        true
    }

    pub fn copy_back(&mut self, index: usize) -> bool {
        let Some(text) = self.items.get(index).map(|e| e.full_text.clone()) else {
            return false;
        };
        let ok = write_clipboard_text(&text);
        if ok {
            self.last_seq = unsafe { GetClipboardSequenceNumber() };
        }
        ok
    }

    pub fn toggle_pin(&mut self, index: usize) -> bool {
        if index >= self.items.len() {
            return false;
        }
        let mut item = self.items.remove(index);
        item.pinned = !item.pinned;
        let pos = if item.pinned {
            0
        } else {
            self.items.iter().take_while(|e| e.pinned).count()
        };
        self.items.insert(pos, item);
        true
    }

    pub fn remove(&mut self, index: usize) -> bool {
        if index < self.items.len() {
            self.items.remove(index);
            true
        } else {
            false
        }
    }

    pub fn clear(&mut self) {
        self.items.retain(|e| e.pinned);
    }
}

fn read_clipboard_text() -> Option<String> {
    unsafe {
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
