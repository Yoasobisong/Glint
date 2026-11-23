use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZESTART, PostMessageW, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_APP,
};

pub const WM_GLINT_DRAG_CHANGED: u32 = WM_APP + 12;

static DRAG_ACTIVE: AtomicBool = AtomicBool::new(false);
static NOTIFY_HWND: AtomicIsize = AtomicIsize::new(0);

/// Watches system-wide window move/size operations so Glint can smoothly blend out
/// live desktop capture during window drags (eliminating Win11 DWM readback black blocks).
pub struct DragWatcher {
    hook: HWINEVENTHOOK,
}

impl DragWatcher {
    pub fn install(notify_hwnd: HWND) -> Self {
        NOTIFY_HWND.store(notify_hwnd.0 as isize, Ordering::Release);
        DRAG_ACTIVE.store(false, Ordering::Release);
        let hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_MOVESIZESTART,
                EVENT_SYSTEM_MOVESIZEEND,
                None,
                Some(win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        Self { hook }
    }

    pub fn is_dragging() -> bool {
        DRAG_ACTIVE.load(Ordering::Acquire)
    }
}

impl Drop for DragWatcher {
    fn drop(&mut self) {
        NOTIFY_HWND.store(0, Ordering::Release);
        if !self.hook.is_invalid() {
            unsafe {
                let _ = UnhookWinEvent(self.hook);
            }
        }
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    let dragging = match event {
        EVENT_SYSTEM_MOVESIZESTART => true,
        EVENT_SYSTEM_MOVESIZEEND => false,
        _ => return,
    };
    let prev = DRAG_ACTIVE.swap(dragging, Ordering::AcqRel);
    if prev != dragging {
        let raw = NOTIFY_HWND.load(Ordering::Acquire);
        if raw != 0 {
            let hwnd = HWND(raw as *mut _);
            unsafe {
                let _ = PostMessageW(hwnd, WM_GLINT_DRAG_CHANGED, WPARAM(dragging as usize), LPARAM(0));
            }
        }
    }
}
