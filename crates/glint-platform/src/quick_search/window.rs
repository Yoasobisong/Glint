//! Spotlight-style floating Quick Search window (upper-middle of active monitor).
//! Uses a native Win32 EDIT control for full Chinese IME support + Direct2D/DirectWrite results list.
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use windows::Win32::{
    Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{
        Direct2D::{
            Common::{D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT},
            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
            D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT,
            D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory1, ID2D1HwndRenderTarget,
            ID2D1SolidColorBrush,
        },
        DirectWrite::{
            DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING,
            DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
            DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
        },
        Dwm::{
            DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
            DWMWA_WINDOW_CORNER_PREFERENCE, DwmSetWindowAttribute,
        },
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, CreateCompatibleDC, CreateDIBSection,
            CreateFontW, CreateSolidBrush, DIB_RGB_COLORS, DeleteDC, DeleteObject, EndPaint,
            GetMonitorInfoW, HBRUSH, HDC, HFONT, HGDIOBJ, InvalidateRect, MONITOR_DEFAULTTONEAREST,
            MONITORINFO, MonitorFromPoint, PAINTSTRUCT, SelectObject, SetBkColor, SetTextColor,
        },
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{GetKeyState, SetFocus, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP},
        Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW},
        WindowsAndMessaging::{
            CS_HREDRAW, CS_VREDRAW, CallWindowProcW, CreateWindowExW, DI_NORMAL, DefWindowProcW,
            DestroyIcon, DestroyWindow, DrawIconEx, EN_CHANGE, GWLP_USERDATA, GWLP_WNDPROC,
            GetClientRect, GetCursorPos, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW,
            HICON, IDC_ARROW, LoadCursorW, RegisterClassExW, SW_HIDE, SW_SHOW, SWP_NOZORDER,
            SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, SetWindowTextW,
            ShowWindow, WA_INACTIVE, WM_ACTIVATE, WM_COMMAND, WM_CTLCOLOREDIT, WM_DESTROY,
            WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP,
            WM_SETFONT, WM_SIZE, WNDCLASSEXW, WS_CHILD, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
            WS_VISIBLE,
        },
    },
};
use windows::core::{PCWSTR, w};

use super::{QuickSearchEngine, ResultKind, SearchOptions, SearchResult, execute_result};

const WIN_W_DIP: f32 = 660.0;
const INPUT_H_DIP: f32 = 54.0;
const ROW_H_DIP: f32 = 44.0;
const FOOTER_H_DIP: f32 = 28.0;
const MAX_VISIBLE_ROWS: usize = 8;

const COL_BG: u32 = 0x16171C;
const COL_BORDER: u32 = 0x2F323C;
const COL_DIVIDER: u32 = 0x262932;
const COL_SEL: u32 = 0x27354A;
const COL_HOVER: u32 = 0x1F222A;
const COL_TEXT: u32 = 0xF3F4F8;
const COL_MUTED: u32 = 0x9499A8;
const COL_ACCENT: u32 = 0x38BDF8;
const COL_GREEN: u32 = 0x34D399;
const COL_AMBER: u32 = 0xFBBF24;
const COL_PURPLE: u32 = 0xC084FC;

const ID_EDIT: isize = 2001;
const EM_SETSEL: u32 = 0x00B1;
const ES_AUTOHSCROLL: u32 = 0x0080;

static CLASS_REG: OnceLock<()> = OnceLock::new();

pub struct QuickSearchWindow {
    hwnd: HWND,
    engine: Arc<QuickSearchEngine>,
    opts: SearchOptions,
}

struct WindowState {
    engine: Arc<QuickSearchEngine>,
    opts: SearchOptions,
    edit_hwnd: HWND,
    orig_edit_proc: isize,
    edit_font: HFONT,
    edit_brush: HBRUSH,
    d2d_factory: ID2D1Factory1,
    dwrite: IDWriteFactory,
    rt: Option<ID2D1HwndRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    icon_cache: HashMap<String, Option<ID2D1Bitmap>>,
    fmt_title: IDWriteTextFormat,
    fmt_sub: IDWriteTextFormat,
    fmt_badge: IDWriteTextFormat,
    fmt_footer: IDWriteTextFormat,
    query: String,
    results: Vec<SearchResult>,
    selected: usize,
    hovered: Option<usize>,
    scroll: usize,
    visible: bool,
    suppress_change: bool,
    scale: f32,
}

impl QuickSearchWindow {
    pub fn new(engine: Arc<QuickSearchEngine>) -> Self {
        Self {
            hwnd: HWND::default(),
            engine,
            opts: SearchOptions::default(),
        }
    }

    pub fn set_options(&mut self, opts: SearchOptions) {
        self.opts = opts;
        if !self.hwnd.0.is_null() {
            unsafe {
                let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut WindowState;
                if !ptr.is_null() {
                    (*ptr).opts = opts;
                }
            }
        }
    }

    pub fn toggle(&mut self) {
        self.ensure_created();
        if self.hwnd.0.is_null() {
            return;
        }
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut WindowState;
            if ptr.is_null() {
                return;
            }
            if (*ptr).visible {
                self.hide();
            } else {
                show_centered(self.hwnd, &mut *ptr);
            }
        }
    }

    pub fn hide(&mut self) {
        if self.hwnd.0.is_null() {
            return;
        }
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut WindowState;
            if !ptr.is_null() {
                (*ptr).visible = false;
            }
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    fn ensure_created(&mut self) {
        if !self.hwnd.0.is_null() {
            return;
        }
        let Ok(hinst) = (unsafe { GetModuleHandleW(None) }) else {
            return;
        };
        CLASS_REG.get_or_init(|| unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wnd_proc),
                hInstance: HINSTANCE(hinst.0),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: w!("GlintQuickSearchPopup"),
                ..Default::default()
            };
            RegisterClassExW(&wc);
        });

        let Ok(d2d_factory) = (unsafe {
            D2D1CreateFactory::<ID2D1Factory1>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
        }) else {
            return;
        };
        let Ok(dwrite) = (unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) }) else {
            return;
        };
        let Ok(fmt_title) = make_fmt(&dwrite, 13.5, true, DWRITE_TEXT_ALIGNMENT_LEADING) else {
            return;
        };
        let Ok(fmt_sub) = make_fmt(&dwrite, 11.0, false, DWRITE_TEXT_ALIGNMENT_LEADING) else {
            return;
        };
        let Ok(fmt_badge) = make_fmt(&dwrite, 10.0, true, DWRITE_TEXT_ALIGNMENT_CENTER) else {
            return;
        };
        let Ok(fmt_footer) = make_fmt(&dwrite, 11.0, false, DWRITE_TEXT_ALIGNMENT_LEADING) else {
            return;
        };

        let Ok(hwnd) = (unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                w!("GlintQuickSearchPopup"),
                w!("Glint Quick Search"),
                WS_POPUP,
                0,
                0,
                660,
                84,
                None,
                None,
                HINSTANCE(hinst.0),
                None,
            )
        }) else {
            return;
        };

        unsafe {
            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&dark as *const i32).cast(),
                std::mem::size_of::<i32>() as u32,
            );
            // DWMWCP_ROUND = 2 (Windows 11 rounded corners + native drop shadow)
            let corner: u32 = 2;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&corner as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            // DWMSBT_TRANSIENTWINDOW = 3 (Windows 11 Acrylic backdrop)
            let backdrop: u32 = 3;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&backdrop as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
        }

        let scale = unsafe { (GetDpiForWindow(hwnd).max(96) as f32) / 96.0 };
        let edit_hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("EDIT"),
                w!(""),
                WS_CHILD | WS_VISIBLE | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL),
                (44.0 * scale) as i32,
                (14.0 * scale) as i32,
                ((WIN_W_DIP - 64.0) * scale) as i32,
                (26.0 * scale) as i32,
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::HMENU(ID_EDIT as *mut _),
                HINSTANCE(hinst.0),
                None,
            )
            .unwrap_or_default()
        };

        let edit_font = unsafe {
            CreateFontW(
                -(18.0 * scale).round() as i32,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                w!("Segoe UI"),
            )
        };
        let edit_brush = unsafe { CreateSolidBrush(COLORREF(rgb_to_bgr(COL_BG))) };
        let orig_edit_proc = unsafe {
            let _ = SendMessageW(
                edit_hwnd,
                WM_SETFONT,
                WPARAM(edit_font.0 as usize),
                LPARAM(1),
            );
            SetWindowLongPtrW(edit_hwnd, GWLP_WNDPROC, edit_subclass_proc as *const () as isize)
        };

        let state = Box::new(WindowState {
            engine: Arc::clone(&self.engine),
            opts: self.opts,
            edit_hwnd,
            orig_edit_proc,
            edit_font,
            edit_brush,
            d2d_factory,
            dwrite,
            rt: None,
            brush: None,
            icon_cache: HashMap::new(),
            fmt_title,
            fmt_sub,
            fmt_badge,
            fmt_footer,
            query: String::new(),
            results: Vec::new(),
            selected: 0,
            hovered: None,
            scroll: 0,
            visible: false,
            suppress_change: false,
            scale,
        });
        let raw = Box::into_raw(state);
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
            SetWindowLongPtrW(edit_hwnd, GWLP_USERDATA, hwnd.0 as isize);
        }
        self.hwnd = hwnd;
    }
}

impl Drop for QuickSearchWindow {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
    }
}

unsafe fn show_centered(hwnd: HWND, st: &mut WindowState) {
    let mut pt = POINT::default();
    let _ = unsafe { GetCursorPos(&mut pt) };
    let mon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mx, my, mw, mh) = if unsafe { GetMonitorInfoW(mon, &mut mi).as_bool() } {
        let r = mi.rcWork;
        (r.left, r.top, r.right - r.left, r.bottom - r.top)
    } else {
        (0, 0, 1920, 1080)
    };
    st.scale = unsafe { (GetDpiForWindow(hwnd).max(96) as f32) / 96.0 };
    st.visible = true;
    st.hovered = None;

    let total_h_dip = desired_height_dip(st);
    let w_px = (WIN_W_DIP * st.scale).round() as i32;
    let h_px = (total_h_dip * st.scale).round() as i32;
    let x = mx + (mw - w_px) / 2;
    let y = my + ((mh as f32) * 0.17).round() as i32;

    unsafe {
        let _ = SetWindowPos(hwnd, None, x, y, w_px, h_px, SWP_NOZORDER);
        layout_edit(st);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(st.edit_hwnd);
        let _ = SendMessageW(st.edit_hwnd, EM_SETSEL, WPARAM(0), LPARAM(-1));
        let _ = InvalidateRect(hwnd, None, false);
    }
}

fn desired_height_dip(st: &WindowState) -> f32 {
    let rows = st.results.len().min(MAX_VISIBLE_ROWS);
    let list_h = if rows > 0 {
        rows as f32 * ROW_H_DIP + 10.0
    } else if !st.query.trim().is_empty() {
        ROW_H_DIP + 10.0
    } else {
        0.0
    };
    INPUT_H_DIP + list_h + FOOTER_H_DIP
}

unsafe fn resize_to_results(hwnd: HWND, st: &mut WindowState) {
    let mut rc = RECT::default();
    if unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut rc) }.is_err() {
        return;
    }
    let w_px = (WIN_W_DIP * st.scale).round() as i32;
    let h_px = (desired_height_dip(st) * st.scale).round() as i32;
    if (rc.bottom - rc.top) != h_px || (rc.right - rc.left) != w_px {
        unsafe {
            let _ = SetWindowPos(hwnd, None, rc.left, rc.top, w_px, h_px, SWP_NOZORDER);
        }
    }
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
}

unsafe fn layout_edit(st: &WindowState) {
    let s = st.scale;
    unsafe {
        let _ = SetWindowPos(
            st.edit_hwnd,
            None,
            (46.0 * s).round() as i32,
            (15.0 * s).round() as i32,
            ((WIN_W_DIP - 64.0) * s).round() as i32,
            (25.0 * s).round() as i32,
            SWP_NOZORDER,
        );
    }
}

unsafe fn update_query_from_edit(hwnd: HWND, st: &mut WindowState) {
    let len = unsafe { GetWindowTextLengthW(st.edit_hwnd) };
    let mut buf = vec![0u16; (len.max(0) as usize) + 1];
    let read = unsafe { GetWindowTextW(st.edit_hwnd, &mut buf) } as usize;
    st.query = String::from_utf16_lossy(&buf[..read]);
    st.results = st.engine.search(&st.query, st.opts);
    st.selected = 0;
    st.scroll = 0;
    st.hovered = None;
    unsafe { resize_to_results(hwnd, st) };
}

unsafe fn trigger_selected(hwnd: HWND, st_ptr: *mut WindowState, reveal: bool) {
    let (item, edit_hwnd) = unsafe {
        let st = &mut *st_ptr;
        let Some(item) = st.results.get(st.selected).cloned() else {
            return;
        };
        st.visible = false;
        st.suppress_change = true;
        st.query.clear();
        st.results.clear();
        st.selected = 0;
        st.scroll = 0;
        st.hovered = None;
        (item, st.edit_hwnd)
    };
    // No `&mut WindowState` is live across synchronous Win32 callbacks (`ShowWindow`/`SetWindowTextW`).
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
        let _ = SetWindowTextW(edit_hwnd, w!(""));
        (*st_ptr).suppress_change = false;
    }
    execute_result(item, reveal);
}

unsafe extern "system" fn edit_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let parent = HWND(unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut _);
    let st_ptr = unsafe { GetWindowLongPtrW(parent, GWLP_USERDATA) } as *mut WindowState;
    if st_ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let orig_proc = unsafe { (*st_ptr).orig_edit_proc };
    if msg == WM_KEYDOWN {
        let vk = wparam.0 as u16;
        if vk == VK_ESCAPE.0 {
            unsafe {
                (*st_ptr).visible = false;
                let _ = ShowWindow(parent, SW_HIDE);
            }
            return LRESULT(0);
        } else if vk == VK_DOWN.0 {
            let need_paint = unsafe {
                let st = &mut *st_ptr;
                if !st.results.is_empty() {
                    st.selected = (st.selected + 1).min(st.results.len() - 1);
                    if st.selected >= st.scroll + MAX_VISIBLE_ROWS {
                        st.scroll = st.selected + 1 - MAX_VISIBLE_ROWS;
                    }
                    true
                } else {
                    false
                }
            };
            if need_paint {
                unsafe {
                    let _ = InvalidateRect(parent, None, false);
                }
            }
            return LRESULT(0);
        } else if vk == VK_UP.0 {
            let need_paint = unsafe {
                let st = &mut *st_ptr;
                if !st.results.is_empty() {
                    st.selected = st.selected.saturating_sub(1);
                    if st.selected < st.scroll {
                        st.scroll = st.selected;
                    }
                    true
                } else {
                    false
                }
            };
            if need_paint {
                unsafe {
                    let _ = InvalidateRect(parent, None, false);
                }
            }
            return LRESULT(0);
        } else if vk == VK_RETURN.0 {
            let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
            unsafe { trigger_selected(parent, st_ptr, ctrl) };
            return LRESULT(0);
        }
    }
    let orig: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
        unsafe { std::mem::transmute(orig_proc) };
    unsafe { CallWindowProcW(Some(orig), hwnd, msg, wparam, lparam) }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut WindowState;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &mut *ptr };

    match msg {
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE && st.visible {
                st.visible = false;
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
            }
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut _);
            unsafe {
                SetTextColor(hdc, COLORREF(rgb_to_bgr(COL_TEXT)));
                SetBkColor(hdc, COLORREF(rgb_to_bgr(COL_BG)));
            }
            LRESULT(st.edit_brush.0 as isize)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as isize;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if id == ID_EDIT && code == EN_CHANGE && !st.suppress_change {
                unsafe { update_query_from_edit(hwnd, st) };
            }
            LRESULT(0)
        }
        WM_SIZE => {
            if let Some(rt) = st.rt.as_ref() {
                let mut rc = RECT::default();
                if unsafe { GetClientRect(hwnd, &mut rc) }.is_ok() {
                    let _ = unsafe {
                        rt.Resize(&D2D_SIZE_U {
                            width: (rc.right - rc.left).max(1) as u32,
                            height: (rc.bottom - rc.top).max(1) as u32,
                        })
                    };
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let y_dip = ((lparam.0 >> 16) as i16) as f32 / st.scale;
            let next = row_at_y(st, y_dip);
            if next != st.hovered {
                st.hovered = next;
                unsafe {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            let y_dip = ((lparam.0 >> 16) as i16) as f32 / st.scale;
            let hit = row_at_y(st, y_dip);
            if let Some(idx) = hit {
                st.selected = idx;
                let reveal = msg == WM_RBUTTONUP
                    || unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                // Release `st` reference before calling `trigger_selected` (which triggers Win32 messages)
                let _ = st;
                unsafe { trigger_selected(hwnd, ptr, reveal) };
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            if st.results.len() > MAX_VISIBLE_ROWS {
                let max_scroll = st.results.len() - MAX_VISIBLE_ROWS;
                if delta < 0 {
                    st.scroll = (st.scroll + 1).min(max_scroll);
                } else if delta > 0 {
                    st.scroll = st.scroll.saturating_sub(1);
                }
                unsafe {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            unsafe {
                let _ = BeginPaint(hwnd, &mut ps);
                paint(hwnd, st);
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let boxed = Box::from_raw(ptr);
                let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(boxed.edit_font.0));
                let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(boxed.edit_brush.0));
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn row_at_y(st: &WindowState, y_dip: f32) -> Option<usize> {
    if st.results.is_empty() || y_dip < INPUT_H_DIP + 5.0 {
        return None;
    }
    let rel = ((y_dip - (INPUT_H_DIP + 5.0)) / ROW_H_DIP).floor() as isize;
    if rel < 0 || (rel as usize) >= MAX_VISIBLE_ROWS {
        return None;
    }
    let idx = st.scroll + rel as usize;
    (idx < st.results.len()).then_some(idx)
}

unsafe fn paint(hwnd: HWND, st: &mut WindowState) {
    let mut rc = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut rc) }.is_err() {
        return;
    }
    let w_px = (rc.right - rc.left).max(1) as u32;
    let h_px = (rc.bottom - rc.top).max(1) as u32;
    let w = w_px as f32 / st.scale;
    let h = h_px as f32 / st.scale;

    if st.rt.is_none() {
        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            dpiX: 96.0 * st.scale,
            dpiY: 96.0 * st.scale,
            ..Default::default()
        };
        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U {
                width: w_px,
                height: h_px,
            },
            ..Default::default()
        };
        if let Ok(rt) = unsafe { st.d2d_factory.CreateHwndRenderTarget(&rt_props, &hwnd_props) } {
            unsafe { rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
            let brush = unsafe { rt.CreateSolidColorBrush(&color_f(COL_TEXT, 1.0), None) }.ok();
            st.rt = Some(rt);
            st.brush = brush;
        }
    }
    let (Some(rt), Some(brush)) = (st.rt.as_ref(), st.brush.as_ref()) else {
        return;
    };

    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&color_f(COL_BG, 1.0)));

        // Outer crisp hairline border
        brush.SetColor(&color_f(COL_BORDER, 1.0));
        rt.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 0.5,
                    top: 0.5,
                    right: w - 0.5,
                    bottom: h - 0.5,
                },
                radiusX: 10.0,
                radiusY: 10.0,
            },
            brush,
            1.0,
            None,
        );

        // Magnifying glass glyph on left of input bar
        brush.SetColor(&color_f(COL_ACCENT, 0.92));
        rt.DrawEllipse(
            &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: 24.0, y: 25.5 },
                radiusX: 6.5,
                radiusY: 6.5,
            },
            brush,
            1.8,
            None,
        );
        rt.DrawLine(
            D2D_POINT_2F { x: 29.0, y: 30.5 },
            D2D_POINT_2F { x: 33.5, y: 35.0 },
            brush,
            1.8,
            None,
        );

        // Divider below input
        brush.SetColor(&color_f(COL_DIVIDER, 1.0));
        rt.DrawLine(
            D2D_POINT_2F {
                x: 12.0,
                y: INPUT_H_DIP,
            },
            D2D_POINT_2F {
                x: w - 12.0,
                y: INPUT_H_DIP,
            },
            brush,
            1.0,
            None,
        );

        // Results list
        if st.results.is_empty() && !st.query.trim().is_empty() {
            brush.SetColor(&color_f(COL_MUTED, 0.85));
            draw_text(
                rt,
                "未找到匹配的文件或应用",
                &st.fmt_title,
                20.0,
                INPUT_H_DIP + 10.0,
                w - 40.0,
                ROW_H_DIP,
                brush,
            );
        } else {
            let end = (st.scroll + MAX_VISIBLE_ROWS).min(st.results.len());
            for (slot, idx) in (st.scroll..end).enumerate() {
                let item = st.results[idx].clone();
                let ry = INPUT_H_DIP + 5.0 + slot as f32 * ROW_H_DIP;
                let is_sel = idx == st.selected;
                let is_hov = st.hovered == Some(idx);
                if is_sel || is_hov {
                    brush.SetColor(&color_f(if is_sel { COL_SEL } else { COL_HOVER }, 1.0));
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: 8.0,
                                top: ry + 2.0,
                                right: w - 8.0,
                                bottom: ry + ROW_H_DIP - 2.0,
                            },
                            radiusX: 8.0,
                            radiusY: 8.0,
                        },
                        brush,
                    );
                }

                let (badge_txt, badge_col) = match item.kind {
                    ResultKind::Calc => ("计算", COL_AMBER),
                    ResultKind::App => ("应用", COL_PURPLE),
                    ResultKind::Folder => ("目录", COL_ACCENT),
                    ResultKind::File => ("文件", COL_GREEN),
                };
                if let Some(bmp) = get_or_load_icon(rt, &mut st.icon_cache, &item) {
                    rt.DrawBitmap(
                        &bmp,
                        Some(&D2D_RECT_F {
                            left: 18.0,
                            top: ry + 10.0,
                            right: 42.0,
                            bottom: ry + 34.0,
                        }),
                        1.0,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        None,
                    );
                } else {
                    brush.SetColor(&color_f(badge_col, 0.20));
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: 16.0,
                                top: ry + 10.0,
                                right: 44.0,
                                bottom: ry + 34.0,
                            },
                            radiusX: 7.0,
                            radiusY: 7.0,
                        },
                        brush,
                    );
                    brush.SetColor(&color_f(badge_col, 0.96));
                    let glyph = match item.kind {
                        ResultKind::Calc => "=",
                        ResultKind::App => "A",
                        ResultKind::Folder => "D",
                        ResultKind::File => "F",
                    };
                    draw_text(rt, glyph, &st.fmt_badge, 16.0, ry + 10.0, 28.0, 24.0, brush);
                }

                brush.SetColor(&color_f(COL_TEXT, 1.0));
                draw_text(rt, &item.title, &st.fmt_title, 54.0, ry + 4.0, w - 118.0, 20.0, brush);

                brush.SetColor(&color_f(COL_MUTED, 0.9));
                draw_text(rt, &item.subtitle, &st.fmt_sub, 54.0, ry + 23.0, w - 118.0, 17.0, brush);

                // Subtle right-aligned type pill
                brush.SetColor(&color_f(badge_col, if is_sel { 0.24 } else { 0.14 }));
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: w - 56.0,
                            top: ry + 12.0,
                            right: w - 18.0,
                            bottom: ry + 32.0,
                        },
                        radiusX: 6.0,
                        radiusY: 6.0,
                    },
                    brush,
                );
                brush.SetColor(&color_f(badge_col, 0.95));
                draw_text(rt, badge_txt, &st.fmt_badge, w - 56.0, ry + 12.0, 38.0, 20.0, brush);
            }
        }

        // Status footer
        let fy = h - FOOTER_H_DIP;
        brush.SetColor(&color_f(COL_DIVIDER, 1.0));
        rt.DrawLine(
            D2D_POINT_2F { x: 12.0, y: fy },
            D2D_POINT_2F { x: w - 12.0, y: fy },
            brush,
            1.0,
            None,
        );
        let status = st.engine.status();
        let left_msg = if status.building {
            format!(
                "正在索引全盘 ({}/{}) · 已收录 {} 项",
                status.drives_done, status.drives_total, status.total_entries
            )
        } else {
            format!(
                "已索引 {} 项 · 支持 *.pdf / ext:docx / 算式",
                status.total_entries
            )
        };
        brush.SetColor(&color_f(COL_MUTED, 0.85));
        draw_text(rt, &left_msg, &st.fmt_footer, 16.0, fy, w - 260.0, FOOTER_H_DIP, brush);

        if let Ok(fmt_right) = make_fmt(&st.dwrite, 11.0, false, DWRITE_TEXT_ALIGNMENT_TRAILING) {
            draw_text(
                rt,
                "Enter 打开 · Ctrl+Enter 定位 · Esc 关闭",
                &fmt_right,
                w - 255.0,
                fy,
                240.0,
                FOOTER_H_DIP,
                brush,
            );
        }

        if rt.EndDraw(None, None).is_err() {
            st.rt = None;
            st.brush = None;
            st.icon_cache.clear();
        }
    }
}

fn get_or_load_icon(
    rt: &ID2D1HwndRenderTarget,
    cache: &mut HashMap<String, Option<ID2D1Bitmap>>,
    item: &SearchResult,
) -> Option<ID2D1Bitmap> {
    if item.kind == ResultKind::Calc {
        return None;
    }
    let path = item.path.as_ref()?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let (key, use_file_attrs, attrs) = match item.kind {
        ResultKind::Folder => ("<folder>".to_string(), true, 0x10u32), // FILE_ATTRIBUTE_DIRECTORY
        ResultKind::App => (path.to_string_lossy().into_owned(), false, 0),
        ResultKind::File if matches!(ext.as_str(), "exe" | "lnk" | "ico") => {
            (path.to_string_lossy().into_owned(), false, 0)
        }
        ResultKind::File => (format!(".{ext}"), true, 0x80u32), // FILE_ATTRIBUTE_NORMAL
        ResultKind::Calc => return None,
    };
    if let Some(cached) = cache.get(&key) {
        return cached.clone();
    }
    if cache.len() >= 256 {
        cache.clear();
    }
    let query_str = if use_file_attrs {
        if item.kind == ResultKind::Folder {
            "folder".to_string()
        } else {
            format!("file.{ext}")
        }
    } else {
        path.to_string_lossy().into_owned()
    };
    let bmp = load_shell_icon_bitmap(rt, &query_str, use_file_attrs, attrs);
    cache.insert(key, bmp.clone());
    bmp
}

fn load_shell_icon_bitmap(
    rt: &ID2D1HwndRenderTarget,
    query: &str,
    use_attrs: bool,
    file_attrs: u32,
) -> Option<ID2D1Bitmap> {
    let wide: Vec<u16> = query.encode_utf16().chain(Some(0)).collect();
    let mut sfi = SHFILEINFOW::default();
    let mut flags = SHGFI_ICON | SHGFI_LARGEICON;
    if use_attrs {
        flags |= SHGFI_USEFILEATTRIBUTES;
    }
    let ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(file_attrs),
            Some(&mut sfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            flags,
        )
    };
    if ok == 0 || sfi.hIcon.0.is_null() {
        return None;
    }
    let bmp = hicon_to_d2d_bitmap(rt, sfi.hIcon, 32);
    unsafe {
        let _ = DestroyIcon(sfi.hIcon);
    }
    bmp
}

fn hicon_to_d2d_bitmap(rt: &ID2D1HwndRenderTarget, hicon: HICON, size: i32) -> Option<ID2D1Bitmap> {
    unsafe {
        let hdc = CreateCompatibleDC(None);
        if hdc.0.is_null() {
            return None;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(hbmp) = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(hdc);
            return None;
        };
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(hbmp.0));
            let _ = DeleteDC(hdc);
            return None;
        }
        let byte_len = (size * size * 4) as usize;
        std::ptr::write_bytes(bits as *mut u8, 0, byte_len);
        let old = SelectObject(hdc, HGDIOBJ(hbmp.0));
        let _ = DrawIconEx(hdc, 0, 0, hicon, size, size, 0, None, DI_NORMAL);
        let raw = std::slice::from_raw_parts(bits as *const u8, byte_len);
        let mut premul = vec![0u8; byte_len];
        for (src, dst) in raw.chunks_exact(4).zip(premul.chunks_exact_mut(4)) {
            let a = src[3] as u32;
            dst[0] = ((src[0] as u32 * a + 127) / 255) as u8;
            dst[1] = ((src[1] as u32 * a + 127) / 255) as u8;
            dst[2] = ((src[2] as u32 * a + 127) / 255) as u8;
            dst[3] = src[3];
        }
        SelectObject(hdc, old);
        let _ = DeleteObject(HGDIOBJ(hbmp.0));
        let _ = DeleteDC(hdc);

        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        rt.CreateBitmap(
            D2D_SIZE_U {
                width: size as u32,
                height: size as u32,
            },
            Some(premul.as_ptr().cast()),
            (size * 4) as u32,
            &props,
        )
        .ok()
    }
}

fn make_fmt(
    dw: &IDWriteFactory,
    dip: f32,
    semibold: bool,
    align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
) -> windows::core::Result<IDWriteTextFormat> {
    unsafe {
        let fmt = dw.CreateTextFormat(
            w!("Segoe UI"),
            None,
            if semibold {
                DWRITE_FONT_WEIGHT_SEMI_BOLD
            } else {
                DWRITE_FONT_WEIGHT_NORMAL
            },
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            dip,
            w!("zh-CN"),
        )?;
        fmt.SetTextAlignment(align)?;
        fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        let trim = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            delimiter: 0,
            delimiterCount: 0,
        };
        let sign = dw.CreateEllipsisTrimmingSign(&fmt)?;
        fmt.SetTrimming(&trim, Some(&sign))?;
        Ok(fmt)
    }
}

unsafe fn draw_text(
    rt: &ID2D1HwndRenderTarget,
    text: &str,
    fmt: &IDWriteTextFormat,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        rt.DrawText(
            &wide,
            fmt,
            &D2D_RECT_F {
                left: x,
                top: y,
                right: x + w.max(1.0),
                bottom: y + h.max(1.0),
            },
            brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

fn color_f(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xFF) as f32 / 255.0,
        g: ((hex >> 8) & 0xFF) as f32 / 255.0,
        b: (hex & 0xFF) as f32 / 255.0,
        a,
    }
}

fn rgb_to_bgr(hex: u32) -> u32 {
    let r = (hex >> 16) & 0xFF;
    let g = (hex >> 8) & 0xFF;
    let b = hex & 0xFF;
    (b << 16) | (g << 8) | r
}
