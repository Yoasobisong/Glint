//! A native EDIT owns text input: caret, selection, clipboard shortcuts and IME.
//! The surrounding chrome remains Direct2D. This module is never used by previews.
use super::*;
use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CreateFontIndirectW, CreateSolidBrush, DeleteObject, HBRUSH, HDC, HFONT,
    LOGFONTW, SetBkColor, SetTextColor,
};
use windows::Win32::UI::Controls::{EM_SETLIMITTEXT, EM_SETMARGINS, EM_SETSEL};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    ES_AUTOHSCROLL, GetWindowTextLengthW, GetWindowTextW, SendMessageW, WINDOW_STYLE,
    WM_CHAR, WM_GETDLGCODE, WM_IME_ENDCOMPOSITION, WM_IME_STARTCOMPOSITION, WM_KEYDOWN,
    WM_KILLFOCUS, WM_SETFONT, WS_CHILD, WS_TABSTOP,
};

pub(super) const WM_FINISH_ENTRY: u32 = WM_APP + 41;
const SUBCLASS_ID: usize = 0x474c4544;

struct EntryData { parent: HWND, composing: bool }
pub(super) struct NativeEntry {
    hwnd: HWND,
    font: HFONT,
    brush: HBRUSH,
    background: COLORREF,
    foreground: COLORREF,
    _data: Box<EntryData>,
    rect: RectF,
    scale: f32,
    family: String,
    light: bool,
}

fn color(hex: u32) -> COLORREF {
    COLORREF(((hex & 0xff) << 16) | (hex & 0xff00) | ((hex >> 16) & 0xff))
}
impl NativeEntry {
    pub fn new(parent: HWND, edit: &basics::Edit, family: &str, scale: f32, light: bool) -> windows::core::Result<Self> {
        unsafe {
            let mut data = Box::new(EntryData { parent, composing: false });
            let r = edit.rect;
            let text: Vec<u16> = edit.text.encode_utf16().chain(Some(0)).collect();
            let hwnd = CreateWindowExW(Default::default(), w!("EDIT"), windows::core::PCWSTR(text.as_ptr()),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                ((r.x + 3.0) * scale).round() as i32, ((r.y + 4.0) * scale).round() as i32,
                ((r.w - 6.0) * scale).round().max(10.0) as i32, ((r.h - 8.0) * scale).round().max(18.0) as i32,
                parent, None, GetModuleHandleW(None)?, None)?;
            if !SetWindowSubclass(hwnd, Some(entry_proc), SUBCLASS_ID, &mut *data as *mut EntryData as usize).as_bool() {
                let _ = DestroyWindow(hwnd);
                return Err(windows::core::Error::from_win32());
            }
            let mut lf = LOGFONTW { lfHeight: -(12.0 * scale).round() as i32,
                lfQuality: CLEARTYPE_QUALITY, ..Default::default() };
            for (a, b) in lf.lfFaceName.iter_mut().take(31).zip(family.encode_utf16()) { *a = b; }
            let font = CreateFontIndirectW(&lf);
            let max = match edit.target { basics::EditTarget::ProfileName(_) | basics::EditTarget::ThemeName(_) => 80,
                basics::EditTarget::Color(_) => 9, basics::EditTarget::Number(_) => 32, _ => 2048 };
            let _ = SendMessageW(hwnd, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            let _ = SendMessageW(hwnd, EM_SETLIMITTEXT, WPARAM(max), LPARAM(0));
            let margin = (5.0 * scale).round() as isize;
            let _ = SendMessageW(hwnd, EM_SETMARGINS, WPARAM(3), LPARAM(margin | (margin << 16)));
            let _ = SendMessageW(hwnd, EM_SETSEL, WPARAM(0), LPARAM(-1));
            let background = color(if light { 0xffffff } else { 0x202026 });
            let foreground = color(if light { 0x202027 } else { 0xf5f5f7 });
            Ok(Self { hwnd, font, brush: CreateSolidBrush(background), background, foreground,
                _data: data, rect: r, scale, family: family.into(), light })
        }
    }
    pub fn id(&self) -> isize { self.hwnd.0 as isize }
    pub fn focus(&self) { unsafe { let _ = SetFocus(self.hwnd); } }
    pub fn text(&self) -> String {
        unsafe {
            let length = GetWindowTextLengthW(self.hwnd).max(0) as usize;
            let mut text = vec![0; length + 1];
            let count = GetWindowTextW(self.hwnd, &mut text).max(0) as usize;
            String::from_utf16_lossy(&text[..count])
        }
    }
    pub fn compatible(&self, family: &str, scale: f32, light: bool) -> bool {
        self.family == family && (self.scale - scale).abs() < 0.001 && self.light == light
    }
    pub fn position(&mut self, r: RectF) {
        if self.rect == r { return; } self.rect = r;
        unsafe { let _ = SetWindowPos(self.hwnd, None,
            ((r.x + 3.0) * self.scale).round() as i32, ((r.y + 4.0) * self.scale).round() as i32,
            ((r.w - 6.0) * self.scale).round().max(10.0) as i32, ((r.h - 8.0) * self.scale).round().max(18.0) as i32,
            SWP_NOACTIVATE | SWP_NOZORDER); }
    }
    pub fn paint_colors(&self, dc: HDC) -> LRESULT {
        unsafe { SetTextColor(dc, self.foreground); SetBkColor(dc, self.background); }
        LRESULT(self.brush.0 as isize)
    }
}
impl Drop for NativeEntry {
    fn drop(&mut self) {
        unsafe {
            let _ = RemoveWindowSubclass(self.hwnd, Some(entry_proc), SUBCLASS_ID);
            let _ = DestroyWindow(self.hwnd);
            let _ = DeleteObject(self.font);
            let _ = DeleteObject(self.brush);
        }
    }
}
unsafe extern "system" fn entry_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _: usize, reference: usize) -> LRESULT {
    let data = unsafe { &mut *(reference as *mut EntryData) };
    let finish = |reason: usize| unsafe {
        // Tag notifications with the editor HWND: a stale blur cannot commit a new field.
        let _ = PostMessageW(data.parent, WM_FINISH_ENTRY, WPARAM(reason), LPARAM(hwnd.0 as isize));
    };
    match msg {
        WM_IME_STARTCOMPOSITION => data.composing = true,
        WM_IME_ENDCOMPOSITION => data.composing = false,
        WM_KEYDOWN if !data.composing && matches!(wparam.0, 0x0d | 0x1b | 0x09) => {
            finish(usize::from(wparam.0 != 0x1b)); return LRESULT(0);
        }
        WM_CHAR if !data.composing && matches!(wparam.0, 0x0d | 0x1b | 0x09) => return LRESULT(0),
        WM_KILLFOCUS => finish(2), // accept without stealing focus from another window
        WM_GETDLGCODE => return LRESULT(0x0004 | 0x0080), // WANTALLKEYS | WANTCHARS
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}
