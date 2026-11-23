use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect};

use crate::dpi::MonitorGeometry;

pub const HOTKEY_TOGGLE_ISLAND: i32 = 0x5101;
pub const HOTKEY_ASSISTANT_QUICK: i32 = 0x5102;

/// Registers global hotkeys:
/// - `Alt + G`: Toggle Glint expand/collapse
/// - `Alt + Space` (or `Alt + A`): Reserved quick Assistant launch hook
pub fn register_global_hotkeys(hwnd: HWND) {
    unsafe {
        // Alt + G
        let _ = RegisterHotKey(hwnd, HOTKEY_TOGGLE_ISLAND, MOD_ALT | MOD_NOREPEAT, 0x47);
        // Alt + A (safe non-conflicting assistant trigger)
        let _ = RegisterHotKey(hwnd, HOTKEY_ASSISTANT_QUICK, MOD_ALT | MOD_NOREPEAT, 0x41);
    }
}

pub fn unregister_global_hotkeys(hwnd: HWND) {
    unsafe {
        let _ = UnregisterHotKey(hwnd, HOTKEY_TOGGLE_ISLAND);
        let _ = UnregisterHotKey(hwnd, HOTKEY_ASSISTANT_QUICK);
    }
}

pub fn local_clock_hhmm() -> String {
    let st = unsafe { GetLocalTime() };
    format!("{:02}:{:02}", st.wHour, st.wMinute)
}

pub fn local_clock_hhmmss() -> String {
    let st = unsafe { GetLocalTime() };
    format!("{:02}:{:02}:{:02}", st.wHour, st.wMinute, st.wSecond)
}

/// Checks whether a foreign foreground window covers the entire primary monitor (fullscreen game/video).
pub fn is_foreground_fullscreen(own_hwnd: HWND, mon: MonitorGeometry) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg == own_hwnd {
            return false;
        }
        let mut rc = RECT::default();
        if GetWindowRect(fg, &mut rc).is_err() {
            return false;
        }
        rc.left <= mon.monitor_left + 1
            && rc.top <= mon.monitor_top + 1
            && rc.right >= mon.monitor_right - 1
            && rc.bottom >= mon.monitor_bottom - 1
    }
}
