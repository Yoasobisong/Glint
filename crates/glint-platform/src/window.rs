use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    COLORREF, CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HINSTANCE, HWND, LPARAM,
    LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DWMNCRP_DISABLED, DWMSBT_NONE, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DWMWA_CLOAKED, DwmGetWindowAttribute, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetCapture, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT,
    TrackMouseEvent,
};
use windows::Win32::UI::Accessibility::{
    HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent,
};
const WM_MOUSELEAVE: u32 = 0x02A3;
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CS_DBLCLKS, CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetDesktopWindow, GetMessageW, GetWindowRect, GetWindow, GetClassNameW,
    GetWindowLongPtrW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    HTCLIENT, HTTRANSPARENT, IDC_ARROW,
    LoadCursorW, SetCursor, IDC_SIZEWE, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZENESW, IDC_SIZEALL, IDC_CROSS,
    LWA_ALPHA, MSG, PM_NOREMOVE, PM_REMOVE, PeekMessageW, PostMessageW, PostThreadMessageW,
    RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER, SWP_NOMOVE,
    SWP_NOSIZE, HWND_TOP, HWND_TOPMOST, HWND_NOTOPMOST, GW_HWNDPREV, GWL_EXSTYLE,
    EVENT_SYSTEM_FOREGROUND, EVENT_OBJECT_SHOW, EVENT_OBJECT_REORDER,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, SetLayeredWindowAttributes, SetWindowLongPtrW,
    SetWindowDisplayAffinity, SetWindowPos, SetWindowsHookExW, ShowWindow, TranslateMessage,
    UnhookWindowsHookEx, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WH_MOUSE_LL, WM_APP, WM_CAPTURECHANGED,
    WM_CHAR, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES, WM_HOTKEY, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK, WM_SETCURSOR, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOUSEHWHEEL,
    WM_NCHITTEST, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WNDCLASSEXW, WS_EX_ACCEPTFILES,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::PCWSTR;

use crate::dpi::{MonitorGeometry, primary_monitor_geometry,enumerate_displays};
use glint_core::{ScreenEdge,runtime_policy::{RectI,place_canvas}};
use glint_core::runtime_policy::InputRegion;
use crate::drag_watch::WM_GLINT_DRAG_CHANGED;
use crate::settings_win::{WM_GLINT_SETTINGS_CHANGED, WM_GLINT_SETTINGS_CLOSED};
use crate::tray::WM_GLINT_TRAY;
use std::path::PathBuf;

const WM_GLINT_OUTSIDE_CLICK: u32 = WM_APP + 15;
const WM_GLINT_CHECK_ORDER: u32 = WM_APP + 16;
pub const WM_GLINT_RAISE:u32=WM_APP+17;
pub const WM_GLINT_HOTKEY_RECORDING:u32=WM_APP+18;
pub const WM_GLINT_REOPEN:u32=WM_APP+19;
pub const WM_GLINT_AGENT_DEMO:u32=WM_APP+35;
pub const WM_GLINT_REBUILD_SEARCH:u32=WM_APP+36;

#[derive(Debug, Clone)]
pub enum PlatformEvent {
    MouseMove { x_dip: f32, y_dip: f32 },
    MouseLeave,
    PointerCaptureLost,
    LeftDown { x_dip: f32, y_dip: f32 },
    LeftClick { x_dip: f32, y_dip: f32 },
    LeftDoubleClick { x_dip: f32, y_dip: f32 },
    RightClick { x_dip: f32, y_dip: f32 },
    MouseWheel { delta_steps: i32 },
    MouseHorizontalWheel { delta_units: i32 },
    DroppedFiles(Vec<PathBuf>),
    DropImportFailed(String),
    Hotkey(i32),
    EscapePressed,
    BackspacePressed,
    EnterPressed,
    CharInput(char),
    OutsideClick,
    DragChanged(bool),
    SettingsChanged,
    SettingsClosed,
    TrayLeftClick,
    TrayRightClick,
    DpiOrDisplayChanged,
    WindowOrderChanged,
    RaiseRequested,
    ReopenRequested,
    AgentOrbDemo(u8),
    RebuildQuickSearch,
    HotkeysRecording(bool),
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PointerCursor { #[default] Arrow, Horizontal, Vertical, DiagonalDown, DiagonalUp, Move, Cross }
impl PointerCursor {
    fn resource(self)->PCWSTR {match self{Self::Arrow=>IDC_ARROW,Self::Horizontal=>IDC_SIZEWE,
        Self::Vertical=>IDC_SIZENS,Self::DiagonalDown=>IDC_SIZENWSE,Self::DiagonalUp=>IDC_SIZENESW,Self::Move=>IDC_SIZEALL,Self::Cross=>IDC_CROSS}}
}

/// Every monitor has its own input coordinates, crop and event queue. Never share these
/// between HWNDs: doing so makes the second island's scale corrupt the first one's hits.
struct NativeWindowData {
    queue: VecDeque<PlatformEvent>,
    tracking_leave: bool,
    scale: f32,
    hit: (i32, i32, i32, i32),
    crop: (i32, i32),
    click_through: bool,
    pointer_passthrough: bool,
    order_pending: bool,
    regions: Vec<InputRegion>,
    cursor: PointerCursor,
}
impl NativeWindowData {
    fn new(scale: f32) -> Self { Self { queue: VecDeque::with_capacity(32),
        tracking_leave: false, scale, hit: (0,0,0,0), crop: (0,0),
        click_through: false, pointer_passthrough: true, order_pending: false, regions:Vec::new(),cursor:PointerCursor::Arrow } }
    fn contains(&self,x:i32,y:i32)->bool {
        let px=(x+self.crop.0) as f32/self.scale;let py=(y+self.crop.1) as f32/self.scale;
        self.regions.iter().any(|r|r.contains(px,py))
    }
}
thread_local! {
    static WINDOWS: RefCell<HashMap<isize, NativeWindowData>> = RefCell::new(HashMap::new());
    static ORDER_OWNERS: RefCell<HashMap<isize, isize>> = RefCell::new(HashMap::new());
}
static OUTSIDE_WATCHERS_SHARED: OnceLock<Mutex<HashSet<isize>>> = OnceLock::new();
#[derive(Default)]
struct OutsideHookState {
    wanted: bool,
    tid: u32,
    spawning: bool,
}
static OUTSIDE_HOOK_STATE: OnceLock<Mutex<OutsideHookState>> = OnceLock::new();

fn shared_outside_watchers() -> &'static Mutex<HashSet<isize>> {
    OUTSIDE_WATCHERS_SHARED.get_or_init(|| Mutex::new(HashSet::new()))
}
fn outside_hook_state() -> &'static Mutex<OutsideHookState> {
    OUTSIDE_HOOK_STATE.get_or_init(|| Mutex::new(OutsideHookState::default()))
}

fn apply_hwnd_transparent(hwnd: HWND, transparent: bool) {
    unsafe {
        let old = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        // Win32k cross-process click/drag passthrough requires BOTH WS_EX_LAYERED and
        // WS_EX_TRANSPARENT. Keeping WS_EX_LAYERED permanent (initialized with LWA_ALPHA=255)
        // and toggling only WS_EX_TRANSPARENT gives 0ms zero-flicker passthrough.
        let layered = old | WS_EX_LAYERED.0 as isize;
        let next = if transparent {
            layered | WS_EX_TRANSPARENT.0 as isize
        } else {
            layered & !(WS_EX_TRANSPARENT.0 as isize)
        };
        if old != next {
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        }
    }
}
fn with_window<T>(hwnd: HWND, f: impl FnOnce(&mut NativeWindowData) -> T) -> Option<T> {
    WINDOWS.with(|all| all.borrow_mut().get_mut(&(hwnd.0 as isize)).map(f))
}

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
                // The tray can be disabled. Reopening remains a reachable way to reveal
                // hidden islands and Settings without creating a duplicate application.
                if let Ok(hwnd)=windows::Win32::UI::WindowsAndMessaging::FindWindowW(
                    PCWSTR("GlintIslandHostClass\0".encode_utf16().collect::<Vec<_>>().as_ptr()),None) {
                    let _=PostMessageW(hwnd,WM_GLINT_REOPEN,WPARAM(0),LPARAM(0));
                }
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
    panel_scale_pct: u32,
    offset_x_dip: f32,
    screen_x: i32,
    screen_y: i32,
    px_w: u32,
    px_h: u32,
    last_region: (i32, i32, i32, i32, i32),
    outside_watch: bool,
    order_hooks: Vec<HWINEVENTHOOK>,
    always_on_top: bool,
    force_topmost: bool,
    taskbar_relative: bool,
    edge:ScreenEdge,
    selected_display_id:Option<String>,
    surface_screen:RectI,
    last_order_check: Instant,
    last_forced_raise: Option<Instant>,
    keyboard_requested:bool,
    window_capture:bool,
    /// Applied in layout only (no monitor enumeration or swap-chain resize while morphing).
    placement_distance_dip: f32,
    drop_target: Option<crate::drop_target::DropRegistration>,
}

impl WindowHost {
    pub fn create(
        canvas_w_dip: f32,
        canvas_h_dip: f32,
        top_margin_dip: f32,
    ) -> windows::core::Result<Self> {
        unsafe {
            let hinst: HINSTANCE = GetModuleHandleW(None)?.into();
            let (large_icon,small_icon)=crate::app_icon::class_icons();
            let class_name: Vec<u16> = "GlintIslandHostClass\0".encode_utf16().collect();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinst,
                hIcon: large_icon,
                hIconSm: small_icon,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);

            let monitor = primary_monitor_geometry(None);
            let px_w = monitor.dip_to_px(canvas_w_dip).max(64);
            let px_h = monitor.dip_to_px(canvas_h_dip).max(32);
            let screen_x = monitor.monitor_left + (monitor.monitor_width() - px_w) / 2;
            let screen_y = monitor.monitor_top + monitor.dip_to_px(top_margin_dip);

            let title: Vec<u16> = "Glint\0".encode_utf16().collect();
            // Start with WS_EX_LAYERED | WS_EX_TRANSPARENT enabled so transparent regions NEVER
            // block cross-process clicks or window title-bar drags. On Windows, WS_EX_TRANSPARENT
            // only passes hits across processes when paired with WS_EX_LAYERED; keeping WS_EX_LAYERED
            // permanent (with LWA_ALPHA=255) and toggling only WS_EX_TRANSPARENT avoids DWM flicker.
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_LAYERED
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_ACCEPTFILES
                    | WS_EX_TRANSPARENT,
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
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            WINDOWS.with(|all| { all.borrow_mut().insert(hwnd.0 as isize, NativeWindowData::new(monitor.scale)); });

            // Strictly disable ALL Windows 11 automatic DWM popup shadow, border, corner rounding, and backdrop blur!
            let ncrp = DWMNCRP_DISABLED.0 as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY,
                &ncrp as *const _ as *const _,
                4,
            );
            let corner = DWMWCP_DONOTROUND.0 as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                4,
            );
            let border = DWMWA_COLOR_NONE;
            let _ =
                DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &border as *const _ as *const _, 4);
            let backdrop = DWMSBT_NONE.0 as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const _ as *const _,
                4,
            );

            // Exclude Glint from DXGI Desktop Duplication so glass never refracts itself!
            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            DragAcceptFiles(hwnd, true);
            // OLE adds virtual files, browser images and image bytes; WM_DROPFILES remains a fallback.
            let drop_target=crate::drop_target::DropRegistration::new(hwnd).ok();
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);

            let order_hooks = [EVENT_SYSTEM_FOREGROUND, EVENT_OBJECT_SHOW, EVENT_OBJECT_REORDER]
                .into_iter()
                .filter_map(|event| {
                    let hook = SetWinEventHook(event, event, None, Some(order_event_proc), 0, 0,
                        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
                    if !hook.0.is_null() { ORDER_OWNERS.with(|owners| { owners.borrow_mut().insert(hook.0 as isize, hwnd.0 as isize); }); }
                    (!hook.0.is_null()).then_some(hook)
                })
                .collect();
            Ok(Self {
                hwnd,
                drop_target,
                monitor,
                canvas_w_dip,
                canvas_h_dip,
                top_margin_dip,
                panel_scale_pct: 100,
                offset_x_dip: 0.0,
                screen_x,
                screen_y,
                px_w: px_w as u32,
                px_h: px_h as u32,
                last_region: (0, 0, 0, 0, 0),
                outside_watch: false,
                order_hooks,
                always_on_top: true,
                force_topmost: false,
                taskbar_relative: false,
                edge:ScreenEdge::Top,selected_display_id:None,surface_screen:RectI::default(),
                last_order_check: Instant::now() - Duration::from_secs(1),
                last_forced_raise: None,
                keyboard_requested:false,window_capture:false,placement_distance_dip:top_margin_dip,
            })
        }
    }

    pub fn set_visible(&self, visible: bool) {
        unsafe {
            let _ = ShowWindow(self.hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }

    /// The capsule is measured from the taskbar's inner edge unless Screen edge was chosen.
    /// Keep saved distances intact when the taskbar moves or the monitor changes.
    pub fn set_taskbar_relative(&mut self, relative: bool) {
        if self.taskbar_relative != relative {
            self.taskbar_relative = relative;
        }
    }

    pub fn set_window_policy(&mut self, always_on_top: bool, force_topmost: bool,
        window_capture: bool) {
        let order_changed = self.always_on_top != always_on_top;
        self.always_on_top = always_on_top;
        self.force_topmost = force_topmost;
        self.window_capture = window_capture;
        unsafe {
            // Keep WS_EX_TOOLWINDOW and WS_EX_NOACTIVATE intact regardless of screen-capture mode:
            // stripping WS_EX_NOACTIVATE caused Glint to steal activation from foreground apps and
            // broke dragging windows near the top edge. Screen capture is governed cleanly by
            // SetWindowDisplayAffinity (`set_allow_screen_capture`).
            let old = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let mut style = old | WS_EX_TOOLWINDOW.0 as isize;
            if self.keyboard_requested {
                style &= !(WS_EX_NOACTIVATE.0 as isize);
            } else {
                style |= WS_EX_NOACTIVATE.0 as isize;
            }
            if style != old { SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, style); }
            if order_changed {
                let _ = SetWindowPos(self.hwnd, if always_on_top { HWND_TOPMOST } else { HWND_NOTOPMOST },
                    0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        self.maintain_z_order(true);
    }

    pub fn set_click_through(&self, enabled: bool) {
        let effective = with_window(self.hwnd, |data| {
            data.click_through = enabled;
            data.click_through || data.pointer_passthrough
        })
        .unwrap_or(enabled);
        apply_hwnd_transparent(self.hwnd, effective);
    }

    /// Dynamically toggles `WS_EX_TRANSPARENT` based on whether the pointer is directly over a
    /// visible island/orb region (`inside_surface`) and NOT engaged in a foreign window drag or
    /// mouse-button hold outside Glint (`suppress_capture`).
    /// This guarantees 100% native cross-process click & window-drag passthrough across every
    /// transparent pixel of the fixed DirectComposition canvas without ever resizing the HWND.
    pub fn sync_pointer_passthrough(&self, inside_surface: bool, suppress_capture: bool) {
        let want_passthrough = suppress_capture || !inside_surface;
        let effective = with_window(self.hwnd, |data| {
            data.pointer_passthrough = want_passthrough;
            data.click_through || data.pointer_passthrough
        })
        .unwrap_or(want_passthrough);
        apply_hwnd_transparent(self.hwnd, effective);
    }

    /// Returns true if a mouse button (Left/Right) is currently depressed globally.
    pub fn any_mouse_button_down() -> bool {
        unsafe { (GetAsyncKeyState(0x01) < 0) || (GetAsyncKeyState(0x02) < 0) }
    }

    /// Returns true if Ctrl is currently depressed (for Ctrl+Click multi-select in Transfer Hub).
    pub fn is_ctrl_down() -> bool {
        unsafe { GetAsyncKeyState(0x11) < 0 }
    }

    /// Euclidean pixel distance from the current OS cursor to the visible island rect (`0.0` when inside).
    pub fn pointer_distance_px(&self) -> f32 {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return 1000.0;
        }
        let r = self.surface_screen;
        if r.right <= r.left || r.bottom <= r.top {
            return 1000.0;
        }
        let dx = if pt.x < r.left {
            (r.left - pt.x) as f32
        } else if pt.x > r.right {
            (pt.x - r.right) as f32
        } else {
            0.0
        };
        let dy = if pt.y < r.top {
            (r.top - pt.y) as f32
        } else if pt.y > r.bottom {
            (pt.y - r.bottom) as f32
        } else {
            0.0
        };
        (dx * dx + dy * dy).sqrt()
    }

    pub fn raise_once(&self) {
        unsafe {
            let _ = SetWindowPos(self.hwnd,
                if self.always_on_top { HWND_TOPMOST } else { HWND_TOP },
                0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
    pub fn force_raise_once(&self) {unsafe {let _=SetWindowPos(self.hwnd,HWND_TOPMOST,0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE);} }

    /// Recover an actual z-order anomaly, never steal focus and never continuously raise
    /// over application menus. Explorer's primary and secondary taskbars are always repaired.
    pub fn maintain_z_order(&mut self, immediate: bool) {
        let now = Instant::now();
        if !immediate && now.duration_since(self.last_order_check) < Duration::from_millis(400) {
            return;
        }
        self.last_order_check = now;
        if !self.always_on_top || crate::drag_watch::DragWatcher::is_dragging() { return; }
        unsafe {
            if !IsWindowVisible(self.hwnd).as_bool() || IsIconic(self.hwnd).as_bool() { return; }
            let island = RECT {left:self.surface_screen.left,top:self.surface_screen.top,right:self.surface_screen.right,bottom:self.surface_screen.bottom};
            if island.right<=island.left {return;}
            let style_lost = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as isize == 0;
            let mut recover = false;
            let mut menu_covers=false;
            let mut other_topmost_covers=false;
            let mut forced = false;
            let mut above = GetWindow(self.hwnd, GW_HWNDPREV).unwrap_or_default();
            for _ in 0..1024 {
                if above.0.is_null() { break; }
                if IsWindowVisible(above).as_bool() && !IsIconic(above).as_bool() {
                    let mut pid = 0;
                    GetWindowThreadProcessId(above, Some(&mut pid));
                    let mut cloaked = 0u32;
                    let _ = DwmGetWindowAttribute(above, DWMWA_CLOAKED,
                        &mut cloaked as *mut _ as *mut _, std::mem::size_of::<u32>() as u32);
                    if pid != std::process::id() && cloaked == 0 {
                        let topmost = GetWindowLongPtrW(above, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as isize != 0;
                        let mut rect = RECT::default();
                        let covers = GetWindowRect(above, &mut rect).is_ok() && rects_overlap(rect, island);
                        let mut name = [0u16; 128];
                        let len = GetClassNameW(above, &mut name).max(0) as usize;
                        let class = String::from_utf16_lossy(&name[..len]);
                        menu_covers|=covers&&class=="#32768";
                        other_topmost_covers|=topmost&&covers&&!is_taskbar_class(&class)&&class!="#32768";
                        let repair=recover_z_order(true,self.force_topmost,topmost,covers,&class);
                        recover|=repair;
                        forced|=repair&&topmost&&!is_taskbar_class(&class);
                    }
                }
                above = GetWindow(above, GW_HWNDPREV).unwrap_or_default();
            }
            recover=finish_z_order_recovery(style_lost,recover,self.force_topmost,other_topmost_covers,menu_covers);
            if recover && (!forced || self.last_forced_raise.is_none_or(|at|
                now.duration_since(at) >= Duration::from_millis(500))) {
                self.raise_once();
                if forced { self.last_forced_raise = Some(now); }
            }
        }
    }

    pub fn set_allow_screen_capture(&self, allow_capture: bool) {
        unsafe {
            let _ = SetWindowDisplayAffinity(
                self.hwnd,
                if allow_capture {
                    WDA_NONE
                } else {
                    WDA_EXCLUDEFROMCAPTURE
                },
            );
        }
    }

    /// Reads exact OS physical cursor position via `GetCursorPos` mapped into canvas DIP coordinates.
    /// Completely immune to missed `WM_MOUSELEAVE` or `HTTRANSPARENT` edge transitions!
    pub fn cursor_dip(&self) -> Option<(f32, f32)> {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return None;
        }
        let s = self.ui_scale();
        Some((
            (pt.x - self.screen_x) as f32 / s,
            (pt.y - self.screen_y) as f32 / s,
        ))
    }
    pub fn pointer_screen(&self)->Option<(f32,f32)> {
        let mut p=POINT::default();unsafe{GetCursorPos(&mut p)}.ok().map(|_|(p.x as f32,p.y as f32))
    }
    pub fn set_pointer_cursor(&self,cursor:PointerCursor) {
        let changed=with_window(self.hwnd,|data|{if data.cursor==cursor{false}else{data.cursor=cursor;true}}).unwrap_or(false);
        if changed && (self.cursor_reaches_surface()||unsafe{GetCapture()}==self.hwnd) {
            unsafe {if let Ok(c)=LoadCursorW(None,cursor.resource()){let _=SetCursor(c);}}
        }
    }
    pub fn set_input_regions(&self,regions:&[InputRegion]) {
        with_window(self.hwnd,|data|{if data.regions!=regions{data.regions=regions.to_vec();}});
    }

    /// Checks whether the island surface at the current cursor point is NOT occluded by any
    /// visible foreign window above `self.hwnd` in z-order (BrimDeck `WindowsHost.CoveredAt` parity).
    /// Works identically whether `WS_EX_TRANSPARENT` is currently enabled or disabled.
    pub fn cursor_reaches_surface(&self) -> bool {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return false;
        }
        let own_pid = std::process::id();
        unsafe {
            let mut above = GetWindow(self.hwnd, GW_HWNDPREV).unwrap_or_default();
            for _ in 0..64 {
                if above.0.is_null() {
                    break;
                }
                if IsWindowVisible(above).as_bool() && !IsIconic(above).as_bool() {
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(above, Some(&mut pid));
                    if pid != own_pid {
                        let ex = GetWindowLongPtrW(above, GWL_EXSTYLE);
                        if (ex & WS_EX_TRANSPARENT.0 as isize) == 0 {
                            let mut cloaked = 0u32;
                            let _ = DwmGetWindowAttribute(
                                above,
                                DWMWA_CLOAKED,
                                &mut cloaked as *mut _ as *mut _,
                                std::mem::size_of::<u32>() as u32,
                            );
                            if cloaked == 0 {
                                let mut rc = RECT::default();
                                if GetWindowRect(above, &mut rc).is_ok()
                                    && pt.x >= rc.left
                                    && pt.x < rc.right
                                    && pt.y >= rc.top
                                    && pt.y < rc.bottom
                                {
                                    return false;
                                }
                            }
                        }
                    }
                }
                above = GetWindow(above, GW_HWNDPREV).unwrap_or_default();
            }
        }
        true
    }
    pub fn request_keyboard_focus(&mut self) {
        use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
        use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
        self.keyboard_requested=true;
        unsafe {let style=GetWindowLongPtrW(self.hwnd,GWL_EXSTYLE);SetWindowLongPtrW(self.hwnd,GWL_EXSTYLE,style&!(WS_EX_NOACTIVATE.0 as isize));
            let _=SetForegroundWindow(self.hwnd);let _=SetFocus(self.hwnd);}
    }
    pub fn end_keyboard_focus(&mut self) {
        if !self.keyboard_requested{return;}self.keyboard_requested=false;
        unsafe{let style=GetWindowLongPtrW(self.hwnd,GWL_EXSTYLE);SetWindowLongPtrW(self.hwnd,GWL_EXSTYLE,style|WS_EX_NOACTIVATE.0 as isize);}
    }
    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn release_pointer_capture(&self) {
        unsafe {
            if GetCapture() == self.hwnd {
                let _ = ReleaseCapture();
            }
        }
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

    pub fn ui_scale(&self) -> f32 {
        let desired = self.monitor.scale * self.panel_scale_pct as f32 / 100.0;
        (desired.max(0.5) * 96.0).round() / 96.0
    }

    pub fn render_dpi(&self) -> u32 {
        (self.ui_scale() * 96.0).round() as u32
    }

    pub fn set_layout_prefs(&mut self, scale_pct: u32, offset_x_dip: f32) -> bool {
        let scale_pct = scale_pct.clamp(80, 200);
        if self.panel_scale_pct == scale_pct && (self.offset_x_dip - offset_x_dip).abs() < 0.1 {
            return false;
        }
        let scale_changed=self.panel_scale_pct!=scale_pct;
        self.panel_scale_pct = scale_pct;
        self.offset_x_dip = offset_x_dip;
        // Offset-only changes are applied by update_hit_region. A drag must not
        // re-enumerate monitors or reset the HWND crop on every pointer message.
        scale_changed && self.refresh_monitor_placement()
    }

    pub fn set_top_margin(&mut self, top_margin_dip: f32) {
        if (self.top_margin_dip - top_margin_dip).abs() < 0.1 {
            return;
        }
        self.top_margin_dip = top_margin_dip;
        self.placement_distance_dip = top_margin_dip;
    }

    pub fn set_display(&mut self,id:Option<String>)->bool {
        if self.selected_display_id==id {return false;}
        self.selected_display_id=id;self.refresh_monitor_placement()
    }
    pub fn set_edge(&mut self,edge:ScreenEdge) {
        if self.edge!=edge {self.edge=edge;self.last_region=(0,0,0,0,0);}
    }
    pub fn set_canvas_size(&mut self,width:f32,height:f32)->bool {
        if (self.canvas_w_dip-width).abs()<0.1&&(self.canvas_h_dip-height).abs()<0.1{return false;}
        self.canvas_w_dip=width;self.canvas_h_dip=height;self.refresh_monitor_placement()
    }
    pub fn visible_screen_rect(&self)->RectI {self.surface_screen}
    pub fn set_placement_distance(&mut self, distance: f32) { self.placement_distance_dip = distance; }
    pub fn base_placement_distance(&self)->f32 {self.top_margin_dip}
    pub fn collapsed_rule_rect(&self, edge: ScreenEdge, taskbar: bool, width: f32, height: f32, distance: f32, offset: f32) -> RectI {
        let mon=self.monitor; let s=self.ui_scale();
        let across=matches!(edge,ScreenEdge::Left|ScreenEdge::Right);
        let axis=if across {(mon.monitor_bottom-mon.monitor_top) as f32}else{mon.monitor_width() as f32};
        let length=(width*s).min(axis).max(1.0);
        let (w,h)=if across {((height*s).max(1.0),length)}else{(length,(height*s).max(1.0))};
        let screen=RectI{left:mon.monitor_left,top:mon.monitor_top,right:mon.monitor_right,bottom:mon.monitor_bottom};
        let work=RectI{left:mon.work_left,top:mon.work_top,right:mon.work_right,bottom:mon.work_bottom};
        let (x,y)=place_canvas(screen,work,edge,taskbar,mon.scale,1.0,(w,h),(0.0,0.0,w,h),offset,distance);
        RectI{left:x,top:y,right:x+w.ceil() as i32,bottom:y+h.ceil() as i32}
    }
    pub fn refresh_monitor_placement(&mut self) -> bool {
        let displays=enumerate_displays();
        let mon = self.selected_display_id.as_ref().and_then(|id|displays.iter().find(|d|d.id==*id))
            .or_else(||displays.iter().find(|d|d.primary)).or(displays.first()).map(|d|d.geometry)
            .unwrap_or_else(||primary_monitor_geometry(None));
        self.monitor = mon;
        let s = self.ui_scale();
        with_window(self.hwnd, |data| data.scale = s);
        let px_w = (self.canvas_w_dip * s).round().max(64.0) as i32;
        let px_h = (self.canvas_h_dip * s).round().max(32.0) as i32;
        // The transparent canvas may extend off-screen: clamp the live surface below,
        // never the invisible canvas, or 200% scaling shifts the island away from center.
        let screen_x = mon.monitor_left + (mon.monitor_width() - px_w) / 2
            + (self.offset_x_dip * mon.scale).round() as i32;
        let origin_top = anchor_top(mon, self.taskbar_relative);
        let screen_y = origin_top + (self.top_margin_dip * mon.scale).round() as i32;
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
        with_window(self.hwnd, |data| data.crop = (0,0));
        size_changed
    }

    pub fn update_hit_region(
        &mut self,
        surface: (f32, f32, f32, f32),
        left_dip: f32,
        top_dip: f32,
        w_dip: f32,
        h_dip: f32,
        radius_dip: f32,
    ) -> Option<(f32, f32)> {
        self.update_hit_region_ex(surface, left_dip, top_dip, w_dip, h_dip, radius_dip, false)
    }

    /// Keeps the DirectComposition HWND fixed at full canvas geometry (`crop = (0, 0)`,
    /// visual offset `(0, 0)`) so expand/collapse/page-switch animations NEVER call `SetWindowPos`
    /// or shift DirectComposition visual offsets (eliminating the 1-frame collapse/expand flash).
    /// Transparent pixels outside the exact island/orb shapes pass clicks & drags natively via
    /// dynamic `WS_EX_TRANSPARENT` (`sync_pointer_passthrough`).
    #[allow(clippy::too_many_arguments)]
    pub fn update_hit_region_ex(
        &mut self,
        surface: (f32, f32, f32, f32),
        left_dip: f32,
        top_dip: f32,
        w_dip: f32,
        h_dip: f32,
        _radius_dip: f32,
        _freeze_shrink: bool,
    ) -> Option<(f32, f32)> {
        let s = self.ui_scale();
        let mon = self.monitor;
        let screen = RectI {
            left: mon.monitor_left,
            top: mon.monitor_top,
            right: mon.monitor_right,
            bottom: mon.monitor_bottom,
        };
        let work = RectI {
            left: mon.work_left,
            top: mon.work_top,
            right: mon.work_right,
            bottom: mon.work_bottom,
        };
        let (x, y) = place_canvas(
            screen,
            work,
            self.edge,
            self.taskbar_relative,
            mon.scale,
            s,
            (self.canvas_w_dip, self.canvas_h_dip),
            surface,
            self.offset_x_dip,
            self.placement_distance_dip,
        );
        self.screen_x = x;
        self.screen_y = y;
        self.surface_screen = RectI {
            left: x + (surface.0 * s).floor() as i32,
            top: y + (surface.1 * s).floor() as i32,
            right: x + ((surface.0 + surface.2) * s).ceil() as i32,
            bottom: y + ((surface.1 + surface.3) * s).ceil() as i32,
        };

        let local_l = (left_dip * s).floor() as i32;
        let local_t = (top_dip * s).floor() as i32;
        let local_r = ((left_dip + w_dip) * s).ceil() as i32;
        let local_b = ((top_dip + h_dip) * s).ceil() as i32;
        with_window(self.hwnd, |data| {
            data.hit = (local_l, local_t, local_r, local_b);
            data.crop = (0, 0);
        });

        let w_px = self.px_w as i32;
        let h_px = self.px_h as i32;
        let key = (x, y, w_px, h_px, 0);
        if key == self.last_region {
            return None;
        }
        self.last_region = key;
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                None,
                x,
                y,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
        Some((0.0, 0.0))
    }

    /// Runs the low-level outside-click hook on its own dedicated background thread (matching BrimDeck
    /// `PointerPressObserver`), so rendering/DWM/audio work on the UI thread can NEVER stall global mouse input.
    pub fn set_outside_click_watch(&mut self, active: bool) {
        if active == self.outside_watch {
            return;
        }
        self.outside_watch = active;
        let should_run = if let Ok(mut set) = shared_outside_watchers().lock() {
            if active {
                set.insert(self.hwnd.0 as isize);
            } else {
                set.remove(&(self.hwnd.0 as isize));
            }
            !set.is_empty()
        } else {
            false
        };
        sync_outside_hook_thread(should_run);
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
        with_window(self.hwnd, |data| out.extend(data.queue.drain(..)));
        if let Some(target)=&self.drop_target {
            for result in target.drain(){out.push(match result {
                Ok(paths)=>PlatformEvent::DroppedFiles(paths),
                Err(message)=>PlatformEvent::DropImportFailed(message),
            });}
        }
        true
    }
}

impl Drop for WindowHost {
    fn drop(&mut self) {
        self.set_outside_click_watch(false);
        for hook in self.order_hooks.drain(..) {
            ORDER_OWNERS.with(|owners| { owners.borrow_mut().remove(&(hook.0 as isize)); });
            unsafe { let _ = UnhookWinEvent(hook); }
        }
        if !self.hwnd.0.is_null() {
            self.drop_target.take();
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
            WINDOWS.with(|all| { all.borrow_mut().remove(&(self.hwnd.0 as isize)); });
        }
    }
}

fn anchor_top(monitor: MonitorGeometry, taskbar_relative: bool) -> i32 {
    if taskbar_relative { monitor.work_top.max(monitor.monitor_top) }
    else { monitor.monitor_top }
}

fn rects_overlap(a: RECT, b: RECT) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

fn is_taskbar_class(class: &str) -> bool {
    matches!(class, "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

fn recover_z_order(always_on_top: bool, force: bool, covering_is_topmost: bool,
    covers: bool, class: &str) -> bool {
    always_on_top && covers && class != "#32768" &&
        (!covering_is_topmost || is_taskbar_class(class) || force)
}
fn finish_z_order_recovery(style_lost:bool,repair:bool,force:bool,other_topmost:bool,menu:bool)->bool {
    (style_lost||repair)&&!menu&&(force||!other_topmost)
}

unsafe extern "system" fn order_event_proc(hook: HWINEVENTHOOK, event: u32,
    window: HWND, object: i32, child: i32, _thread: u32, _time: u32) {
    // Match BrimDeck `WindowsHost.OnOrderEvent`: EVENT_OBJECT_REORDER only for top-level desktop window!
    if event == EVENT_OBJECT_REORDER {
        if window != unsafe { GetDesktopWindow() } {
            return;
        }
    } else if event != EVENT_SYSTEM_FOREGROUND && (object != 0 || child != 0) {
        return;
    }
    let Some(raw)=ORDER_OWNERS.with(|owners| owners.borrow().get(&(hook.0 as isize)).copied()) else { return; };
    let hwnd=HWND(raw as *mut _);
    if with_window(hwnd, |data| std::mem::replace(&mut data.order_pending,true)).unwrap_or(true) {return;}
    unsafe {
        if PostMessageW(HWND(raw as *mut _), WM_GLINT_CHECK_ORDER, WPARAM(0), LPARAM(0)).is_err() {
            with_window(hwnd, |data| data.order_pending=false);
        }
    }
}

fn push_event(hwnd: HWND, ev: PlatformEvent) {
    with_window(hwnd, |data| data.queue.push_back(ev));
}
pub(crate) fn ole_drop_contains(hwnd:HWND,screen_x:i32,screen_y:i32)->bool {
    let mut p=POINT{x:screen_x,y:screen_y};
    unsafe{if !ScreenToClient(hwnd,&mut p).as_bool(){return false;}}
    with_window(hwnd,|data|!data.click_through && data.contains(p.x,p.y)).unwrap_or(false)
}
#[cfg(test)]pub(crate) fn test_drop_surface(hwnd:HWND,add:bool) {
    WINDOWS.with(|all|{let mut all=all.borrow_mut();if add {
        let mut data=NativeWindowData::new(1.0);
        data.regions=vec![InputRegion::Rect{x:0.0,y:0.0,w:160.0,h:100.0}];
        all.insert(hwnd.0 as isize,data);
    }else{all.remove(&(hwnd.0 as isize));}});
}

fn lparam_to_dip(hwnd: HWND, lp: LPARAM) -> (f32, f32) {
    let x = (lp.0 & 0xFFFF) as i16 as f32;
    let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
    let ((ox,oy),scale)=with_window(hwnd, |data| (data.crop,data.scale)).unwrap_or(((0,0),1.0));
    ((x + ox as f32) / scale, (y + oy as f32) / scale)
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_GLINT_REOPEN=>{push_event(hwnd,PlatformEvent::ReopenRequested);LRESULT(0)},
        WM_GLINT_AGENT_DEMO=>{push_event(hwnd,PlatformEvent::AgentOrbDemo(wparam.0 as u8));LRESULT(0)},
        WM_GLINT_REBUILD_SEARCH=>{push_event(hwnd,PlatformEvent::RebuildQuickSearch);LRESULT(0)},
        WM_GLINT_RAISE=>{push_event(hwnd, PlatformEvent::RaiseRequested);LRESULT(0)},
        WM_GLINT_HOTKEY_RECORDING=>{push_event(hwnd, PlatformEvent::HotkeysRecording(wparam.0!=0));LRESULT(0)},
        WM_GLINT_CHECK_ORDER => {
            with_window(hwnd, |data| data.order_pending=false);
            push_event(hwnd, PlatformEvent::WindowOrderChanged);
            LRESULT(0)
        }
        WM_NCHITTEST => {
            if with_window(hwnd, |data| data.click_through).unwrap_or(false) {
                return LRESULT(HTTRANSPARENT as isize);
            }
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
            }
            let captured = unsafe { GetCapture() == hwnd };
            let inside = with_window(hwnd, |data| {
                data.contains(pt.x,pt.y)
            }).unwrap_or(false);
            if inside {
                LRESULT(HTCLIENT as isize)
            } else {
                // On WS_EX_NOREDIRECTIONBITMAP, returning HTTRANSPARENT alone does NOT pass
                // clicks/drags across processes. Flip WS_EX_TRANSPARENT ON immediately so the
                // underlying window's titlebar or body receives mouse input with 0ms latency.
                if !captured {
                    with_window(hwnd, |data| {
                        data.tracking_leave = false;
                        data.pointer_passthrough = true;
                    });
                    apply_hwnd_transparent(hwnd, true);
                }
                LRESULT(HTTRANSPARENT as isize)
            }
        }
        WM_SETCURSOR => {
            let cursor=with_window(hwnd,|data|data.cursor).unwrap_or_default();
            unsafe{if let Ok(c)=LoadCursorW(None,cursor.resource()){let _=SetCursor(c);}}
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let captured = unsafe { GetCapture() == hwnd };
            let inside = with_window(hwnd, |data| data.contains(x_px, y_px)).unwrap_or(false);
            if !inside && !captured {
                // Immediately restore WS_EX_TRANSPARENT on the exact millisecond the cursor exits the
                // visible island so underlying window title bars are instantly clickable/draggable.
                with_window(hwnd, |data| {
                    data.tracking_leave = false;
                    data.pointer_passthrough = true;
                });
                apply_hwnd_transparent(hwnd, true);
                push_event(hwnd, PlatformEvent::MouseLeave);
                return LRESULT(0);
            }
            if with_window(hwnd, |data| !std::mem::replace(&mut data.tracking_leave,true)).unwrap_or(false) {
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
            let (x_dip, y_dip) = lparam_to_dip(hwnd, lparam);
            push_event(hwnd, PlatformEvent::MouseMove { x_dip, y_dip });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let captured = unsafe { GetCapture() == hwnd };
            with_window(hwnd, |data| {
                data.tracking_leave = false;
                if !captured {
                    data.pointer_passthrough = true;
                }
            });
            if !captured {
                apply_hwnd_transparent(hwnd, true);
            }
            push_event(hwnd, PlatformEvent::MouseLeave);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            unsafe {
                SetCapture(hwnd);
            }
            let (x_dip, y_dip) = lparam_to_dip(hwnd, lparam);
            push_event(hwnd, PlatformEvent::LeftDown { x_dip, y_dip });
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            unsafe{SetCapture(hwnd);}
            let (x_dip,y_dip)=lparam_to_dip(hwnd,lparam);
            push_event(hwnd,PlatformEvent::LeftDoubleClick{x_dip,y_dip});LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x_dip, y_dip) = lparam_to_dip(hwnd, lparam);
            push_event(hwnd, PlatformEvent::LeftClick { x_dip, y_dip });
            unsafe {
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            push_event(hwnd, PlatformEvent::PointerCaptureLost);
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
                push_event(hwnd, PlatformEvent::DroppedFiles(paths));
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            push_event(hwnd, PlatformEvent::Hotkey(wparam.0 as i32));
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == 0x1B {
                push_event(hwnd, PlatformEvent::EscapePressed);
            } else if wparam.0 == 0x08 {
                push_event(hwnd, PlatformEvent::BackspacePressed);
            } else if wparam.0 == 0x0D {
                push_event(hwnd, PlatformEvent::EnterPressed);
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                if !ch.is_control() {
                    push_event(hwnd, PlatformEvent::CharInput(ch));
                }
            }
            LRESULT(0)
        }
        WM_GLINT_SETTINGS_CHANGED => {
            push_event(hwnd, PlatformEvent::SettingsChanged);
            LRESULT(0)
        }
        WM_GLINT_SETTINGS_CLOSED => {
            push_event(hwnd, PlatformEvent::SettingsClosed);
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x_dip, y_dip) = lparam_to_dip(hwnd, lparam);
            push_event(hwnd, PlatformEvent::RightClick { x_dip, y_dip });
            LRESULT(0)
        }
        WM_MOUSEHWHEEL=>{let delta=((wparam.0>>16) as u16 as i16) as i32;
            if delta!=0{push_event(hwnd,PlatformEvent::MouseHorizontalWheel{delta_units:delta});}return LRESULT(0);},
        WM_MOUSEWHEEL => {
            let wheel_delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let steps = if wheel_delta > 0 {
                -1
            } else if wheel_delta < 0 {
                1
            } else {
                0
            };
            if steps != 0 {
                push_event(hwnd, PlatformEvent::MouseWheel { delta_steps: steps });
            }
            LRESULT(0)
        }
        WM_GLINT_OUTSIDE_CLICK => {
            let px = wparam.0 as isize as i32;
            let py = lparam.0 as i32;
            let mut rc = RECT::default();
            let inside = unsafe { GetWindowRect(hwnd, &mut rc) }.is_ok()
                && with_window(hwnd, |data| data.contains(px - rc.left, py - rc.top)).unwrap_or(false);
            if !inside {
                push_event(hwnd, PlatformEvent::OutsideClick);
            }
            LRESULT(0)
        }
        WM_GLINT_DRAG_CHANGED => {
            push_event(hwnd, PlatformEvent::DragChanged(wparam.0 != 0));
            LRESULT(0)
        }
        WM_GLINT_TRAY => {
            let ev = lparam.0 as u32;
            if ev == WM_LBUTTONUP {
                push_event(hwnd, PlatformEvent::TrayLeftClick);
            } else if ev == WM_RBUTTONUP {
                push_event(hwnd, PlatformEvent::TrayRightClick);
            }
            LRESULT(0)
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            push_event(hwnd, PlatformEvent::DpiOrDisplayChanged);
            LRESULT(0)
        }
        WM_DESTROY => {
            push_event(hwnd, PlatformEvent::Quit);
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

fn sync_outside_hook_thread(wanted: bool) {
    let mut spawn_now = false;
    let mut stop_tid = 0u32;
    if let Ok(mut st) = outside_hook_state().lock() {
        st.wanted = wanted;
        if wanted {
            if st.tid == 0 && !st.spawning {
                st.spawning = true;
                spawn_now = true;
            }
        } else if st.tid != 0 {
            stop_tid = st.tid;
            st.tid = 0;
        }
    }
    if stop_tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(stop_tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
    if !spawn_now {
        return;
    }
    if std::thread::Builder::new()
        .name("glint-outside-hook".into())
        .spawn(|| unsafe {
            let my_tid = GetCurrentThreadId();
            loop {
                let mut init_msg = MSG::default();
                let _ = PeekMessageW(&mut init_msg, None, 0, 0, PM_NOREMOVE);
                let proceed = if let Ok(mut st) = outside_hook_state().lock() {
                    st.spawning = false;
                    if st.wanted {
                        st.tid = my_tid;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if !proceed {
                    return;
                }
                let Ok(hook) = SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), None, 0) else {
                    if let Ok(mut st) = outside_hook_state().lock() {
                        if st.tid == my_tid {
                            st.tid = 0;
                        }
                    }
                    return;
                };
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    if msg.message == WM_QUIT {
                        break;
                    }
                }
                let _ = UnhookWindowsHookEx(hook);
                let restart = if let Ok(mut st) = outside_hook_state().lock() {
                    if st.tid == my_tid {
                        st.tid = 0;
                    }
                    if st.wanted && st.tid == 0 && !st.spawning {
                        st.spawning = true;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if !restart {
                    return;
                }
            }
        })
        .is_err()
    {
        if let Ok(mut st) = outside_hook_state().lock() {
            st.spawning = false;
        }
    }
}

unsafe extern "system" fn low_level_mouse_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code >= 0 {
        let m = wparam.0 as u32;
        if m == WM_LBUTTONDOWN || m == WM_RBUTTONDOWN {
            let info = unsafe { &*(lparam.0 as *const MsllHookStruct) };
            let px = info.pt.x as isize as usize;
            let py = info.pt.y as isize;
            if let Ok(set) = shared_outside_watchers().try_lock() {
                for &raw in set.iter() {
                    let hwnd = HWND(raw as *mut _);
                    unsafe {
                        let _ = PostMessageW(hwnd, WM_GLINT_OUTSIDE_CLICK, WPARAM(px), LPARAM(py));
                    }
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn both_taskbars_recover_without_enabling_force_topmost() {
        for class in ["Shell_TrayWnd","Shell_SecondaryTrayWnd"] {
            let repair=recover_z_order(true,false,true,true,class);
            assert!(repair);assert!(finish_z_order_recovery(false,repair,false,false,false));
        }
        assert!(!recover_z_order(false,true,true,true,"Shell_TrayWnd"));
        assert!(!recover_z_order(true,false,true,false,"Shell_TrayWnd"));
    }
    #[test] fn menus_and_other_topmost_windows_are_not_fought() {
        assert!(!recover_z_order(true,true,true,true,"#32768"));
        assert!(!finish_z_order_recovery(true,true,true,false,true));
        assert!(!finish_z_order_recovery(false,true,false,true,false));
        assert!(finish_z_order_recovery(false,true,true,true,false));
        assert!(finish_z_order_recovery(true,false,false,false,false));
    }
    #[test] fn per_window_crop_scale_and_shape_data_are_independent() {
        let mut a=NativeWindowData::new(2.0);a.crop=(100,20);
        a.regions=vec![InputRegion::Rect{x:50.0,y:10.0,w:20.0,h:20.0}];
        let mut b=NativeWindowData::new(1.0);b.regions=vec![InputRegion::Circle{x:100.0,y:40.0,r:12.0}];
        assert!(a.contains(10,10));assert!(!b.contains(10,10));assert!(b.contains(100,40));
    }
}
