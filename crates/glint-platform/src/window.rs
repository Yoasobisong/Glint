use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT,
    POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
const WM_MOUSELEAVE: u32 = 0x02A3;
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GetWindowRect, HHOOK, HTCLIENT, HTTRANSPARENT, IDC_ARROW, LoadCursorW, MSG,
    PM_REMOVE, PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassExW, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowDisplayAffinity, SetWindowPos,
    SetWindowsHookExW, ShowWindow, TranslateMessage, UnhookWindowsHookEx, WDA_EXCLUDEFROMCAPTURE,
    WH_MOUSE_LL, WM_APP, WM_CHAR, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES,
    WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WNDCLASSEXW, WS_EX_ACCEPTFILES, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::PCWSTR;

use std::path::PathBuf;
use crate::dpi::{MonitorGeometry, primary_monitor_geometry};
use crate::drag_watch::WM_GLINT_DRAG_CHANGED;
use crate::settings_win::{WM_GLINT_SETTINGS_CHANGED, WM_GLINT_SETTINGS_CLOSED};
use crate::tray::WM_GLINT_TRAY;

const WM_GLINT_OUTSIDE_CLICK: u32 = WM_APP + 15;

#[derive(Debug, Clone)]
pub enum PlatformEvent {
    MouseMove { x_dip: f32, y_dip: f32 },
    MouseLeave,
    LeftDown { x_dip: f32, y_dip: f32 },
    LeftClick { x_dip: f32, y_dip: f32 },
    RightClick { x_dip: f32, y_dip: f32 },
    MouseWheel { delta_steps: i32 },
    DroppedFiles(Vec<PathBuf>),
    Hotkey(i32),
    EscapePressed,
    BackspacePressed,
    CharInput(char),
    OutsideClick,
    DragChanged(bool),
    SettingsChanged,
    SettingsClosed,
    TrayLeftClick,
    TrayRightClick,
    DpiOrDisplayChanged,
    Quit,
}

thread_local! {
    static EVENT_QUEUE: RefCell<VecDeque<PlatformEvent>> = RefCell::new(VecDeque::with_capacity(32));
    static TRACKING_LEAVE: RefCell<bool> = const { RefCell::new(false) };
    static CURRENT_SCALE: RefCell<f32> = const { RefCell::new(1.0) };
    static HIT_RECT_PX: RefCell<(i32, i32, i32, i32)> = const { RefCell::new((0, 0, 9999, 9999)) };
    static CROP_OFFSET_PX: RefCell<(i32, i32)> = const { RefCell::new((0, 0)) };
}

static OUTSIDE_HOOK_HWND: AtomicIsize = AtomicIsize::new(0);

/// Named mutex preventing duplicate Glint instances.
pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl SingleInstanceGuard {
    pub fn acquire() -> Option<Self> {
        let name: Vec<u16> = "Local\\Glint.DynamicIsland.SingleInstance\0"
            .encode_utf16()
            .collect();
        unsafe {
            let handle = CreateMutexW(None, true, PCWSTR(name.as_ptr())).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                return None;
            }
            Some(Self { handle })
        }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

/// Top-most frameless DirectComposition host window (`WS_EX_NOREDIRECTIONBITMAP`).
pub struct WindowHost {
    hwnd: HWND,
    monitor: MonitorGeometry,
    canvas_w_dip: f32,
    canvas_h_dip: f32,
    top_margin_dip: f32,
    screen_x: i32,
    screen_y: i32,
    px_w: u32,
    px_h: u32,
    last_region: (i32, i32, i32, i32, i32),
    outside_hook: Option<HHOOK>,
}

impl WindowHost {
    pub fn create(
        canvas_w_dip: f32,
        canvas_h_dip: f32,
        top_margin_dip: f32,
    ) -> windows::core::Result<Self> {
        unsafe {
            let hinst: HINSTANCE = GetModuleHandleW(None)?.into();
            let class_name: Vec<u16> = "GlintIslandHostClass\0".encode_utf16().collect();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinst,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);

            let monitor = primary_monitor_geometry(None);
            CURRENT_SCALE.with(|s| *s.borrow_mut() = monitor.scale);
            let px_w = monitor.dip_to_px(canvas_w_dip).max(64);
            let px_h = monitor.dip_to_px(canvas_h_dip).max(32);
            let screen_x = monitor.monitor_left + (monitor.monitor_width() - px_w) / 2;
            let screen_y = monitor.monitor_top + monitor.dip_to_px(top_margin_dip);

            let title: Vec<u16> = "Glint\0".encode_utf16().collect();
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_ACCEPTFILES,
                PCWSTR(class_name.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                screen_x,
                screen_y,
                px_w,
                px_h,
                None,
                None,
                hinst,
                None,
            )?;

            // Exclude Glint from DXGI Desktop Duplication so glass never refracts itself!
            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            DragAcceptFiles(hwnd, true);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);

            Ok(Self {
                hwnd,
                monitor,
                canvas_w_dip,
                canvas_h_dip,
                top_margin_dip,
                screen_x,
                screen_y,
                px_w: px_w as u32,
                px_h: px_h as u32,
                last_region: (0, 0, 0, 0, 0),
                outside_hook: None,
            })
        }
    }

    pub fn set_visible(&self, visible: bool) {
        unsafe {
            let _ = ShowWindow(
                self.hwnd,
                if visible { SW_SHOWNOACTIVATE } else { SW_HIDE },
            );
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn monitor(&self) -> MonitorGeometry {
        self.monitor
    }

    pub fn screen_origin(&self) -> (i32, i32) {
        (self.screen_x, self.screen_y)
    }

    pub fn pixel_size(&self) -> (u32, u32) {
        (self.px_w, self.px_h)
    }

    pub fn set_top_margin(&mut self, top_margin_dip: f32) {
        if (self.top_margin_dip - top_margin_dip).abs() < 0.1 {
            return;
        }
        self.top_margin_dip = top_margin_dip;
        let _ = self.refresh_monitor_placement();
    }

    pub fn refresh_monitor_placement(&mut self) -> bool {
        let mon = primary_monitor_geometry(Some(self.hwnd));
        CURRENT_SCALE.with(|s| *s.borrow_mut() = mon.scale);
        let px_w = mon.dip_to_px(self.canvas_w_dip).max(64);
        let px_h = mon.dip_to_px(self.canvas_h_dip).max(32);
        let screen_x = mon.monitor_left + (mon.monitor_width() - px_w) / 2;
        let screen_y = mon.monitor_top + mon.dip_to_px(self.top_margin_dip);
        let size_changed = self.px_w != px_w as u32 || self.px_h != px_h as u32;
        self.monitor = mon;
        self.screen_x = screen_x;
        self.screen_y = screen_y;
        self.px_w = px_w as u32;
        self.px_h = px_h as u32;
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                None,
                screen_x,
                screen_y,
                px_w,
                px_h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
        self.last_region = (0, 0, 0, 0, 0);
        size_changed
    }

    /// Tightly crops the Win32 HWND around the live island + Agent orbs while keeping the
    /// underlying DirectComposition SwapChain fixed at full canvas size (zero reallocation).
    /// Returns `Some((offset_x_px, offset_y_px))` to pass to `RenderContext::set_visual_offset`
    /// whenever the crop changed so transparent space outside the pill is 100% click-through
    /// to ALL other Windows applications!
    pub fn update_hit_region(
        &mut self,
        left_dip: f32,
        top_dip: f32,
        w_dip: f32,
        h_dip: f32,
        _radius_dip: f32,
    ) -> Option<(f32, f32)> {
        let s = self.monitor.scale;
        let pad_px = (12.0 * s).ceil() as i32;
        let max_w = self.px_w as i32;
        let max_h = self.px_h as i32;
        let crop_l = ((left_dip * s).floor() as i32 - pad_px).clamp(0, max_w - 32);
        let crop_t = ((top_dip * s).floor() as i32 - pad_px).clamp(0, max_h - 16);
        let crop_r = (((left_dip + w_dip) * s).ceil() as i32 + pad_px).clamp(crop_l + 32, max_w);
        let crop_b = (((top_dip + h_dip) * s).ceil() as i32 + pad_px).clamp(crop_t + 16, max_h);
        let crop_w = crop_r - crop_l;
        let crop_h = crop_b - crop_t;

        let local_l = (left_dip * s).floor() as i32 - crop_l;
        let local_t = (top_dip * s).floor() as i32 - crop_t;
        let local_r = ((left_dip + w_dip) * s).ceil() as i32 - crop_l;
        let local_b = ((top_dip + h_dip) * s).ceil() as i32 - crop_t;

        let key = (crop_l, crop_t, crop_w, crop_h, local_r);
        if key == self.last_region {
            return None;
        }
        self.last_region = key;
        HIT_RECT_PX.with(|hr| *hr.borrow_mut() = (local_l, local_t, local_r, local_b));
        CROP_OFFSET_PX.with(|co| *co.borrow_mut() = (crop_l, crop_t));

        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                None,
                self.screen_x + crop_l,
                self.screen_y + crop_t,
                crop_w,
                crop_h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
        Some((-(crop_l as f32), -(crop_t as f32)))
    }

    /// Installs a lightweight low-level mouse hook ONLY while the island is expanded
    /// so clicking anywhere outside collapses it immediately, with zero cost when collapsed.
    pub fn set_outside_click_watch(&mut self, active: bool) {
        if active && self.outside_hook.is_none() {
            OUTSIDE_HOOK_HWND.store(self.hwnd.0 as isize, Ordering::Release);
            unsafe {
                if let Ok(hook) = SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), None, 0) {
                    self.outside_hook = Some(hook);
                }
            }
        } else if !active {
            if let Some(hook) = self.outside_hook.take() {
                unsafe {
                    let _ = UnhookWindowsHookEx(hook);
                }
            }
            OUTSIDE_HOOK_HWND.store(0, Ordering::Release);
        }
    }

    pub fn pump_events(&self, out: &mut Vec<PlatformEvent>) -> bool {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == windows::Win32::UI::WindowsAndMessaging::WM_QUIT {
                    out.push(PlatformEvent::Quit);
                    return false;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        EVENT_QUEUE.with(|q| {
            let mut q = q.borrow_mut();
            while let Some(ev) = q.pop_front() {
                out.push(ev);
            }
        });
        true
    }
}

impl Drop for WindowHost {
    fn drop(&mut self) {
        self.set_outside_click_watch(false);
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

fn push_event(ev: PlatformEvent) {
    EVENT_QUEUE.with(|q| q.borrow_mut().push_back(ev));
}

fn lparam_to_dip(lp: LPARAM) -> (f32, f32) {
    let x = (lp.0 & 0xFFFF) as i16 as f32;
    let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
    let (ox, oy) = CROP_OFFSET_PX.with(|co| *co.borrow());
    let scale = CURRENT_SCALE.with(|s| *s.borrow());
    ((x + ox as f32) / scale, (y + oy as f32) / scale)
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => {
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
            }
            let inside = HIT_RECT_PX.with(|hr| {
                let (l, t, r, b) = *hr.borrow();
                pt.x >= l && pt.x <= r && pt.y >= t && pt.y <= b
            });
            LRESULT(if inside {
                HTCLIENT as isize
            } else {
                HTTRANSPARENT as isize
            })
        }
        WM_MOUSEMOVE => {
            TRACKING_LEAVE.with(|t| {
                if !*t.borrow() {
                    *t.borrow_mut() = true;
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        let _ = TrackMouseEvent(&mut tme);
                    }
                }
            });
            let (x_dip, y_dip) = lparam_to_dip(lparam);
            push_event(PlatformEvent::MouseMove { x_dip, y_dip });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            TRACKING_LEAVE.with(|t| *t.borrow_mut() = false);
            push_event(PlatformEvent::MouseLeave);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x_dip, y_dip) = lparam_to_dip(lparam);
            push_event(PlatformEvent::LeftDown { x_dip, y_dip });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x_dip, y_dip) = lparam_to_dip(lparam);
            push_event(PlatformEvent::LeftClick { x_dip, y_dip });
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut _);
            let count = unsafe { DragQueryFileW(hdrop, 0xFFFF_FFFF, None) };
            let mut paths = Vec::new();
            for i in 0..count.min(32) {
                let len = unsafe { DragQueryFileW(hdrop, i, None) };
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    unsafe {
                        let _ = DragQueryFileW(hdrop, i, Some(&mut buf));
                    }
                    let s = String::from_utf16_lossy(&buf[..len as usize]);
                    paths.push(PathBuf::from(s));
                }
            }
            unsafe {
                DragFinish(hdrop);
            }
            if !paths.is_empty() {
                push_event(PlatformEvent::DroppedFiles(paths));
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            push_event(PlatformEvent::Hotkey(wparam.0 as i32));
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == 0x1B {
                push_event(PlatformEvent::EscapePressed);
            } else if wparam.0 == 0x08 {
                push_event(PlatformEvent::BackspacePressed);
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                if !ch.is_control() {
                    push_event(PlatformEvent::CharInput(ch));
                }
            }
            LRESULT(0)
        }
        WM_GLINT_SETTINGS_CHANGED => {
            push_event(PlatformEvent::SettingsChanged);
            LRESULT(0)
        }
        WM_GLINT_SETTINGS_CLOSED => {
            push_event(PlatformEvent::SettingsClosed);
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x_dip, y_dip) = lparam_to_dip(lparam);
            push_event(PlatformEvent::RightClick { x_dip, y_dip });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let wheel_delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let steps = if wheel_delta > 0 { -1 } else if wheel_delta < 0 { 1 } else { 0 };
            if steps != 0 {
                push_event(PlatformEvent::MouseWheel { delta_steps: steps });
            }
            LRESULT(0)
        }
        WM_GLINT_OUTSIDE_CLICK => {
            push_event(PlatformEvent::OutsideClick);
            LRESULT(0)
        }
        WM_GLINT_DRAG_CHANGED => {
            push_event(PlatformEvent::DragChanged(wparam.0 != 0));
            LRESULT(0)
        }
        WM_GLINT_TRAY => {
            let ev = lparam.0 as u32;
            if ev == WM_LBUTTONUP {
                push_event(PlatformEvent::TrayLeftClick);
            } else if ev == WM_RBUTTONUP {
                push_event(PlatformEvent::TrayRightClick);
            }
            LRESULT(0)
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            push_event(PlatformEvent::DpiOrDisplayChanged);
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[repr(C)]
struct MsllHookStruct {
    pt: POINT,
    mouse_data: u32,
    flags: u32,
    time: u32,
    extra_info: usize,
}

unsafe extern "system" fn low_level_mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let m = wparam.0 as u32;
        if m == WM_LBUTTONDOWN || m == WM_RBUTTONDOWN {
            let raw = OUTSIDE_HOOK_HWND.load(Ordering::Acquire);
            if raw != 0 {
                let hwnd = HWND(raw as *mut _);
                let info = unsafe { &*(lparam.0 as *const MsllHookStruct) };
                let mut rc = RECT::default();
                if unsafe { GetWindowRect(hwnd, &mut rc) }.is_ok() {
                    let pt = info.pt;
                    if pt.x < rc.left || pt.x > rc.right || pt.y < rc.top || pt.y > rc.bottom {
                        unsafe {
                            let _ = PostMessageW(hwnd, WM_GLINT_OUTSIDE_CLICK, WPARAM(0), LPARAM(0));
                        }
                    }
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
