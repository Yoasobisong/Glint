use glint_core::{ClipLayoutKind, CompactStyle, GlintConfig, MonitorPaletteKind, ThemeKind};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT,
    D2D1CreateFactory, ID2D1Factory1, ID2D1HwndRenderTarget, ID2D1RenderTarget,
    ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_LIGHT, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA,
    GetClientRect, GetWindowLongPtrW, IDC_ARROW, LoadCursorW, PostMessageW, RegisterClassExW,
    SW_SHOW, SetWindowLongPtrW, ShowWindow, WM_APP, WM_CLOSE, WM_DESTROY, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SIZE, WNDCLASSEXW,
    WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};
use windows::core::{Interface, w};

use crate::controls::SystemControls;

pub const WM_GLINT_SETTINGS_CHANGED: u32 = WM_APP + 30;
pub const WM_GLINT_SETTINGS_CLOSED: u32 = WM_APP + 31;

// Exact BrimDeck SettingsPalette (SettingsPalette.cs dark palette)
const COL_SURFACE: u32 = 0x141416;
const COL_SIDEBAR: u32 = 0x0D0D0F;
const COL_GROUP: u32 = 0x1C1C21;
const COL_DIVIDER: u32 = 0x2D2D33;
const COL_ROW_DIV: u32 = 0x26262C;
const COL_HOVER: u32 = 0x25252B;
const COL_NAV_SEL: u32 = 0x27272D;
const COL_SEG_BG: u32 = 0x131317;
const COL_SEG_ON: u32 = 0x35353E;
const COL_ACCENT: u32 = 0x2374DE;
const COL_ACCENT_LT: u32 = 0x5B9BFF;
const COL_SWITCH_OFF: u32 = 0x4E4E58;
const COL_TRACK: u32 = 0x383842;
const COL_INK1: u32 = 0xF1F1F4;
const COL_INK2: u32 = 0xA5A5AF;
const COL_INK3: u32 = 0x8E8E9A;
const COL_CORAL: u32 = 0xE5A385;

const SIDEBAR_W: f32 = 196.0;

struct NavEntry {
    group_header: Option<&'static str>,
    title: &'static str,
    icon_kind: u8,
}

const NAV: [NavEntry; 12] = [
    NavEntry { group_header: Some("基础设置"), title: "常规", icon_kind: 0 },
    NavEntry { group_header: None, title: "收起外观", icon_kind: 1 },
    NavEntry { group_header: None, title: "展开外观", icon_kind: 2 },
    NavEntry { group_header: None, title: "面板主题", icon_kind: 3 },
    NavEntry { group_header: None, title: "快捷键", icon_kind: 4 },
    NavEntry { group_header: Some("控制台"), title: "控制台与设备", icon_kind: 5 },
    NavEntry { group_header: Some("系统监控"), title: "监控与读数", icon_kind: 6 },
    NavEntry { group_header: Some("中转站"), title: "剪贴板与中转", icon_kind: 7 },
    NavEntry { group_header: Some("AI 与 Agent"), title: "AI 用量与配额", icon_kind: 8 },
    NavEntry { group_header: None, title: "Agent 工作台", icon_kind: 9 },
    NavEntry { group_header: Some("音乐与小助手"), title: "音乐与小助手", icon_kind: 10 },
    NavEntry { group_header: Some("关于"), title: "关于 Glint", icon_kind: 11 },
];

const WAVE_SWATCHES: [(u32, &str); 6] = [
    (0x38A3FF, "海蓝"),
    (0x5CE1E6, "冰青"),
    (0x9B7BFF, "紫霞"),
    (0xF472B6, "玫红"),
    (0x3CD39A, "薄荷"),
    (0xF5B547, "琥珀"),
];

const CLOCK_SWATCHES: [(u32, &str); 5] = [
    (0xEAA4C8, "粉紫"),
    (0xF1F1F4, "纯白"),
    (0x5CE1E6, "青蓝"),
    (0xA3E635, "青柠"),
    (0xF5B547, "暖金"),
];

#[derive(Clone, Copy)]
struct RectF {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl RectF {
    fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingAction {
    SelectTab(usize),
    ResetDefaults,
    ToggleAutostart,
    ToggleHoverExpand,
    ToggleHideFullscreen,
    ToggleClickRipples,
    SetScalePct(u32),
    SetCompactStyle(CompactStyle),
    SetCollapsedWidth(u32),
    SetTopMargin(u32),
    ToggleCompactQuota,
    ToggleCompactCpu,
    ToggleCompactGpu,
    ToggleCompactMem,
    ToggleCompactNet,
    ToggleCompactBattery,
    ToggleCompactClock,
    ToggleCompactSeconds,
    SetClockColor(u32),
    ToggleMusicPage,
    ToggleExpandedRefraction,
    SetDefaultPage(u8),
    SetTheme(ThemeKind),
    SetWaveColor(u32),
    ToggleAudioWave,
    SetKeepAwakeMins(u32),
    OpenSoundSettings,
    OpenBluetoothSettings,
    OpenWifiSettings,
    SetMonitorPalette(MonitorPaletteKind),
    ToggleMonitorProcs,
    ToggleMonitorSortMem,
    ToggleClipRecord,
    ToggleClipAutoPaste,
    SetClipLayout(ClipLayoutKind),
    SetClipMaxItems(u32),
    ToggleLocalSendAuto,
    OpenDownloadsFolder,
    ToggleUsageDeepSeek,
    ToggleUsageAntigravity,
    ToggleUsageClaude,
    ToggleUsageCodex,
    ToggleUsageCursor,
    OpenDataFolder,
    ToggleAgentOrbs,
    ToggleAgentVerticalOrbs,
    ToggleAgentClaude,
    ToggleAgentCodex,
    ToggleAgentAntigravity,
}

#[derive(Clone, Copy)]
struct SliderHit {
    rect: RectF,
    min: f32,
    max: f32,
    step: f32,
    kind: SliderId,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SliderId {
    ScalePct,
    CollapsedWidth,
    TopMargin,
    ClipMaxItems,
}

#[derive(Clone, Copy)]
struct HitZone {
    rect: RectF,
    action: SettingAction,
    in_sidebar: bool,
}

struct SettingsFonts {
    brand_bold: IDWriteTextFormat,
    brand_light: IDWriteTextFormat,
    page_title: IDWriteTextFormat,
    section: IDWriteTextFormat,
    body: IDWriteTextFormat,
    body_right: IDWriteTextFormat,
    small: IDWriteTextFormat,
    small_center: IDWriteTextFormat,
    group_hdr: IDWriteTextFormat,
}

impl SettingsFonts {
    fn new(dwrite: &IDWriteFactory) -> windows::core::Result<Self> {
        let mk = |sz: f32, wgt, align, center_v| -> windows::core::Result<IDWriteTextFormat> {
            unsafe {
                let f = dwrite.CreateTextFormat(
                    w!("Microsoft YaHei UI"),
                    None,
                    wgt,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    sz,
                    w!("zh-CN"),
                )?;
                let _ = f.SetTextAlignment(align);
                let _ = f.SetParagraphAlignment(if center_v {
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER
                } else {
                    DWRITE_PARAGRAPH_ALIGNMENT_NEAR
                });
                Ok(f)
            }
        };
        Ok(Self {
            brand_bold: mk(22.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true)?,
            brand_light: mk(22.0, DWRITE_FONT_WEIGHT_LIGHT, DWRITE_TEXT_ALIGNMENT_LEADING, true)?,
            page_title: mk(22.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true)?,
            section: mk(12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true)?,
            body: mk(12.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, true)?,
            body_right: mk(12.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING, true)?,
            small: mk(11.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, true)?,
            small_center: mk(11.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, true)?,
            group_hdr: mk(10.5, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true)?,
        })
    }
}

struct SettingsState {
    owner_hwnd: HWND,
    config: GlintConfig,
    autostart: bool,
    active_tab: usize,
    scroll_y: f32,
    max_scroll_y: f32,
    sidebar_scroll_y: f32,
    hovered_pt: Option<(f32, f32)>,
    dragging_slider: Option<SliderHit>,
    hits: Vec<HitZone>,
    sliders: Vec<SliderHit>,
    rt: ID2D1HwndRenderTarget,
    fonts: SettingsFonts,
    scale: f32,
}

/// BrimDeck-grade 2-pane grouped scrollable Settings Center (Direct2D + DirectWrite).
/// Created strictly ON DEMAND and completely destroyed on close (zero idle RAM).
pub struct SettingsWindow {
    hwnd: HWND,
}

impl SettingsWindow {
    pub fn open(owner_hwnd: HWND, config: &GlintConfig) -> windows::core::Result<Self> {
        unsafe {
            let hinst: HINSTANCE = GetModuleHandleW(None)?.into();
            let cls = w!("GlintBrimSettingsClass");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(settings_wnd_proc),
                hInstance: hinst,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: cls,
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);

            let hwnd = CreateWindowExW(
                Default::default(),
                cls,
                w!("Glint 设置"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                180,
                90,
                920,
                680,
                None,
                None,
                hinst,
                None,
            )?;

            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const _ as *const _,
                std::mem::size_of::<i32>() as u32,
            );

            let dpi = GetDpiForWindow(hwnd).max(96) as f32;
            let scale = dpi / 96.0;
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let w_px = (rc.right - rc.left).max(1) as u32;
            let h_px = (rc.bottom - rc.top).max(1) as u32;

            let factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                dpiX: dpi,
                dpiY: dpi,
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
            let rt = factory.CreateHwndRenderTarget(&rt_props, &hwnd_props)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let fonts = SettingsFonts::new(&dwrite)?;

            let state = Box::new(SettingsState {
                owner_hwnd,
                config: config.clone(),
                autostart: SystemControls::is_autostart_enabled(),
                active_tab: 0,
                scroll_y: 0.0,
                max_scroll_y: 0.0,
                sidebar_scroll_y: 0.0,
                hovered_pt: None,
                dragging_slider: None,
                hits: Vec::with_capacity(64),
                sliders: Vec::with_capacity(8),
                rt,
                fonts,
                scale,
            });

            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = InvalidateRect(hwnd, None, false);
            Ok(Self { hwnd })
        }
    }

    pub fn close(self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

/// Renders any Settings page onto an arbitrary Direct2D render target (shared between live HWND & offscreen PNG audit!).
pub fn render_settings_preview_on_target(
    rt: &ID2D1RenderTarget,
    dwrite: &IDWriteFactory,
    config: &GlintConfig,
    tab: usize,
    w: f32,
    h: f32,
) -> windows::core::Result<()> {
    let fonts = SettingsFonts::new(dwrite)?;
    let mut hits = Vec::new();
    let mut sliders = Vec::new();
    let mut max_scroll = 0.0;
    paint_core(
        rt,
        &fonts,
        config,
        false,
        tab.min(NAV.len() - 1),
        0.0,
        0.0,
        None,
        w,
        h,
        &mut hits,
        &mut sliders,
        &mut max_scroll,
    );
    Ok(())
}

fn c(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xFF) as f32 / 255.0,
        g: ((hex >> 8) & 0xFF) as f32 / 255.0,
        b: (hex & 0xFF) as f32 / 255.0,
        a,
    }
}

struct Canvas<'a> {
    rt: &'a ID2D1RenderTarget,
    brush: ID2D1SolidColorBrush,
}

impl<'a> Canvas<'a> {
    fn new(rt: &'a ID2D1RenderTarget) -> Option<Self> {
        let brush = unsafe { rt.CreateSolidColorBrush(&c(0xFFFFFF, 1.0), None).ok()? };
        Some(Self { rt, brush })
    }

    fn set(&self, col: D2D1_COLOR_F) {
        unsafe { self.brush.SetColor(&col); }
    }

    fn fill_rr(&self, x: f32, y: f32, w: f32, h: f32, r: f32, col: D2D1_COLOR_F) {
        self.set(col);
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
            radiusX: r,
            radiusY: r,
        };
        unsafe { self.rt.FillRoundedRectangle(&rr, &self.brush); }
    }

    fn stroke_rr(&self, x: f32, y: f32, w: f32, h: f32, r: f32, sw: f32, col: D2D1_COLOR_F) {
        self.set(col);
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
            radiusX: r,
            radiusY: r,
        };
        unsafe { self.rt.DrawRoundedRectangle(&rr, &self.brush, sw, None); }
    }

    fn fill_circle(&self, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
        self.set(col);
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: r, radiusY: r };
        unsafe { self.rt.FillEllipse(&e, &self.brush); }
    }

    fn stroke_circle(&self, cx: f32, cy: f32, r: f32, sw: f32, col: D2D1_COLOR_F) {
        self.set(col);
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: r, radiusY: r };
        unsafe { self.rt.DrawEllipse(&e, &self.brush, sw, None); }
    }

    fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, sw: f32, col: D2D1_COLOR_F) {
        self.set(col);
        unsafe {
            self.rt.DrawLine(
                D2D_POINT_2F { x: x1, y: y1 },
                D2D_POINT_2F { x: x2, y: y2 },
                &self.brush,
                sw,
                None,
            );
        }
    }

    fn text(&self, fmt: &IDWriteTextFormat, s: &str, x: f32, y: f32, w: f32, h: f32, col: D2D1_COLOR_F) {
        if s.is_empty() {
            return;
        }
        self.set(col);
        let wide: Vec<u16> = s.encode_utf16().collect();
        let rect = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
        unsafe {
            self.rt.DrawText(&wide, fmt, &rect, &self.brush, Default::default(), Default::default());
        }
    }

    fn nav_icon(&self, kind: u8, x: f32, y: f32, col: D2D1_COLOR_F) {
        let s = 14.0 / 16.0;
        let ln = |a: (f32, f32), b: (f32, f32)| {
            self.line(x + a.0 * s, y + a.1 * s, x + b.0 * s, y + b.1 * s, 1.35, col);
        };
        match kind {
            0 => { // General sliders
                ln((1.0, 4.5), (15.0, 4.5)); ln((5.5, 2.0), (5.5, 7.0));
                ln((1.0, 11.5), (15.0, 11.5)); ln((10.5, 9.0), (10.5, 14.0));
            }
            1 => { // Collapsed notch
                self.stroke_rr(x + 1.0, y + 2.5, 12.0, 9.0, 2.0, 1.3, col);
                self.fill_rr(x + 4.5, y + 2.5, 5.0, 3.0, 1.0, col);
            }
            2 => { // Expanded corners
                ln((1.5, 5.5), (1.5, 1.5)); ln((1.5, 1.5), (5.5, 1.5));
                ln((10.5, 1.5), (14.5, 1.5)); ln((14.5, 1.5), (14.5, 5.5));
                ln((14.5, 10.5), (14.5, 14.5)); ln((14.5, 14.5), (10.5, 14.5));
                ln((5.5, 14.5), (1.5, 14.5)); ln((1.5, 14.5), (1.5, 10.5));
            }
            3 => { // Theme palette
                self.stroke_circle(x + 7.0, y + 7.0, 5.8, 1.3, col);
                self.fill_circle(x + 5.0, y + 5.5, 1.1, col);
                self.fill_circle(x + 9.0, y + 5.5, 1.1, col);
                self.fill_circle(x + 6.5, y + 9.5, 1.1, col);
            }
            4 => { // Hotkeys keyboard
                self.stroke_rr(x + 1.0, y + 3.0, 12.0, 8.5, 2.0, 1.3, col);
                ln((4.0, 10.5), (12.0, 10.5));
            }
            5 => { // Control grid
                self.stroke_rr(x + 1.0, y + 1.0, 5.5, 5.5, 1.4, 1.25, col);
                self.stroke_rr(x + 8.0, y + 1.0, 5.0, 3.0, 1.0, 1.25, col);
                self.stroke_rr(x + 8.0, y + 5.5, 5.0, 7.5, 1.4, 1.25, col);
                self.stroke_rr(x + 1.0, y + 8.0, 5.5, 5.0, 1.4, 1.25, col);
            }
            6 => { // Monitor pulse
                ln((1.0, 8.5), (4.5, 8.5)); ln((4.5, 8.5), (6.5, 3.0));
                ln((6.5, 3.0), (9.5, 13.0)); ln((9.5, 13.0), (11.5, 8.5));
                ln((11.5, 8.5), (15.0, 8.5));
            }
            7 => { // Shelf clipboard
                self.stroke_rr(x + 2.5, y + 2.5, 9.0, 10.5, 1.5, 1.3, col);
                self.stroke_rr(x + 5.0, y + 1.0, 4.0, 2.5, 0.8, 1.2, col);
            }
            8 => { // Usage bars
                ln((3.0, 13.5), (3.0, 9.0)); ln((7.5, 13.5), (7.5, 5.5));
                ln((12.0, 13.5), (12.0, 2.5));
            }
            9 => { // Agent bot
                self.stroke_rr(x + 1.5, y + 4.0, 11.0, 8.5, 2.0, 1.3, col);
                ln((8.0, 4.0), (8.0, 1.5));
                self.fill_circle(x + 5.0, y + 8.0, 1.0, col);
                self.fill_circle(x + 9.0, y + 8.0, 1.0, col);
            }
            10 => { // Music & Assistant sparkle
                ln((8.0, 1.5), (10.0, 6.0)); ln((10.0, 6.0), (14.5, 8.0));
                ln((14.5, 8.0), (10.0, 10.0)); ln((10.0, 10.0), (8.0, 14.5));
                ln((8.0, 14.5), (6.0, 10.0)); ln((6.0, 10.0), (1.5, 8.0));
                ln((1.5, 8.0), (6.0, 6.0)); ln((6.0, 6.0), (8.0, 1.5));
            }
            _ => { // About info circle
                self.stroke_circle(x + 7.0, y + 7.0, 5.8, 1.3, col);
                ln((8.0, 7.0), (8.0, 11.5));
                self.fill_circle(x + 7.0, y + 4.2, 0.9, col);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_core(
    rt: &ID2D1RenderTarget,
    fonts: &SettingsFonts,
    cfg: &GlintConfig,
    autostart: bool,
    active_tab: usize,
    scroll_y: f32,
    sidebar_scroll_y: f32,
    hovered_pt: Option<(f32, f32)>,
    w: f32,
    h: f32,
    hits: &mut Vec<HitZone>,
    sliders: &mut Vec<SliderHit>,
    max_scroll_y: &mut f32,
) {
    hits.clear();
    sliders.clear();
    let Some(cv) = Canvas::new(rt) else { return; };

    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&c(COL_SURFACE, 1.0)));
    }

    // ==================== 1. LEFT SIDEBAR (BrimDeck #0D0D0F, 196px) ====================
    cv.fill_rr(0.0, 0.0, SIDEBAR_W, h, 0.0, c(COL_SIDEBAR, 1.0));
    cv.line(SIDEBAR_W, 0.0, SIDEBAR_W, h, 1.0, c(COL_DIVIDER, 1.0));

    // Brand Wordmark: "Glint" + light "浮光" + signature coral status dot + hairline
    cv.text(&fonts.brand_bold, "Glint", 22.0, 22.0, 60.0, 30.0, c(COL_INK1, 1.0));
    cv.text(&fonts.brand_light, "浮光", 76.0, 22.0, 54.0, 30.0, c(COL_INK2, 1.0));
    cv.fill_circle(124.0, 27.0, 3.2, c(COL_CORAL, 1.0));
    cv.fill_rr(23.0, 58.0, 30.0, 1.2, 0.6, c(COL_INK3, 0.65));

    // Clipped Sidebar nav list (tight spacing so all 7 groups / 12 items fit cleanly in 680px)
    let nav_clip = D2D_RECT_F { left: 0.0, top: 66.0, right: SIDEBAR_W - 1.0, bottom: h };
    unsafe { rt.PushAxisAlignedClip(&nav_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE); }
    let mut ny = 68.0 - sidebar_scroll_y;
    for (idx, item) in NAV.iter().enumerate() {
        if let Some(grp) = item.group_header {
            if idx > 0 {
                ny += 9.0;
            }
            cv.text(&fonts.group_hdr, grp, 22.0, ny, SIDEBAR_W - 32.0, 16.0, c(COL_INK3, 1.0));
            ny += 18.0;
        }
        let r = RectF::new(10.0, ny, SIDEBAR_W - 20.0, 30.0);
        let sel = idx == active_tab;
        let hov = hovered_pt.is_some_and(|(px, py)| py >= 66.0 && r.contains(px, py));
        if sel {
            cv.fill_rr(r.x, r.y, r.w, r.h, 7.0, c(COL_NAV_SEL, 1.0));
        } else if hov {
            cv.fill_rr(r.x, r.y, r.w, r.h, 7.0, c(COL_HOVER, 1.0));
        }
        let ink = if sel { c(COL_INK1, 1.0) } else { c(COL_INK2, 1.0) };
        cv.nav_icon(item.icon_kind, r.x + 11.0, r.y + 8.0, ink);
        cv.text(&fonts.body, item.title, r.x + 33.0, r.y, r.w - 38.0, r.h, ink);
        hits.push(HitZone { rect: r, action: SettingAction::SelectTab(idx), in_sidebar: true });
        ny += 32.0;
    }
    unsafe { rt.PopAxisAlignedClip(); }

    // ==================== 2. RIGHT SCROLLABLE CONTENT AREA ====================
    let content_x = SIDEBAR_W + 32.0;
    let content_w = (w - SIDEBAR_W - 64.0).clamp(320.0, 760.0);
    let content_clip = D2D_RECT_F { left: SIDEBAR_W + 1.0, top: 0.0, right: w, bottom: h };
    unsafe { rt.PushAxisAlignedClip(&content_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE); }

    let mut y = 26.0 - scroll_y;

    // Page Heading + top-right "恢复默认" link button (matching BrimDeck SettingsWindow.cs L359!)
    cv.text(&fonts.page_title, NAV[active_tab].title, content_x, y, content_w - 90.0, 34.0, c(COL_INK1, 1.0));
    let reset_r = RectF::new(content_x + content_w - 76.0, y + 4.0, 76.0, 26.0);
    let reset_hov = hovered_pt.is_some_and(|(px, py)| reset_r.contains(px, py));
    if reset_hov {
        cv.fill_rr(reset_r.x, reset_r.y, reset_r.w, reset_r.h, 6.0, c(COL_HOVER, 1.0));
    }
    cv.text(&fonts.small_center, "恢复默认", reset_r.x, reset_r.y, reset_r.w, reset_r.h, if reset_hov { c(COL_INK1, 1.0) } else { c(COL_INK2, 1.0) });
    hits.push(HitZone { rect: reset_r, action: SettingAction::ResetDefaults, in_sidebar: false });
    y += 50.0;

    // Helper closures for BrimDeck-style grouped cards + rows
    let draw_section = |y: &mut f32, title: &str| {
        cv.text(&fonts.section, title, content_x + 2.0, *y, content_w, 22.0, c(COL_INK2, 1.0));
        *y += 28.0;
    };

    let draw_group = |y: &mut f32,
                          hits: &mut Vec<HitZone>,
                          sliders: &mut Vec<SliderHit>,
                          rows: &[GroupRow<'_>]| {
        let row_h = 48.0;
        let total_h = rows.len() as f32 * row_h;
        cv.fill_rr(content_x, *y, content_w, total_h, 10.0, c(COL_GROUP, 1.0));
        cv.stroke_rr(content_x + 0.5, *y + 0.5, content_w - 1.0, total_h - 1.0, 9.5, 1.0, c(COL_DIVIDER, 0.85));

        for (i, row) in rows.iter().enumerate() {
            let ry = *y + i as f32 * row_h;
            if i > 0 {
                cv.line(content_x + 16.0, ry, content_x + content_w - 16.0, ry, 1.0, c(COL_ROW_DIV, 1.0));
            }
            let row_rect = RectF::new(content_x, ry, content_w, row_h);
            let hov = hovered_pt.is_some_and(|(px, py)| row_rect.contains(px, py));

            // Title & optional subtitle
            if row.sub.is_empty() {
                cv.text(&fonts.body, row.title, content_x + 16.0, ry, content_w * 0.54, row_h, c(COL_INK1, 1.0));
            } else {
                cv.text(&fonts.body, row.title, content_x + 16.0, ry + 5.0, content_w * 0.54, 20.0, c(COL_INK1, 1.0));
                cv.text(&fonts.small, row.sub, content_x + 16.0, ry + 25.0, content_w * 0.58, 18.0, c(COL_INK3, 1.0));
            }

            match row.ctrl {
                RowCtrl::Toggle { on, action } => {
                    if hov {
                        cv.fill_rr(content_x + 2.0, ry + 2.0, content_w - 4.0, row_h - 4.0, 8.0, c(COL_HOVER, 0.55));
                    }
                    let sx = content_x + content_w - 58.0;
                    let sy = ry + (row_h - 22.0) * 0.5;
                    cv.fill_rr(sx, sy, 42.0, 22.0, 11.0, if on { c(COL_ACCENT, 1.0) } else { c(COL_SWITCH_OFF, 1.0) });
                    let kx = if on { sx + 31.0 } else { sx + 11.0 };
                    cv.fill_circle(kx, sy + 11.0, 8.0, c(0xFFFFFF, 1.0));
                    hits.push(HitZone { rect: row_rect, action, in_sidebar: false });
                }
                RowCtrl::Slider { val, min, max, step, unit, id } => {
                    let track_w = 180.0;
                    let tx = content_x + content_w - track_w - 64.0;
                    let ty = ry + row_h * 0.5;
                    let frac = ((val - min) / (max - min).max(1.0)).clamp(0.0, 1.0);
                    cv.fill_rr(tx, ty - 2.0, track_w, 4.0, 2.0, c(COL_TRACK, 1.0));
                    cv.fill_rr(tx, ty - 2.0, (track_w * frac).max(4.0), 4.0, 2.0, c(COL_ACCENT_LT, 1.0));
                    cv.fill_circle(tx + track_w * frac, ty, 7.0, c(0xF5F6FA, 1.0));
                    cv.stroke_circle(tx + track_w * frac, ty, 7.0, 1.0, c(COL_ACCENT, 0.8));
                    let lbl = format!("{:.0}{unit}", val);
                    cv.text(&fonts.body_right, &lbl, tx + track_w + 8.0, ry, 42.0, row_h, c(COL_INK2, 1.0));
                    sliders.push(SliderHit {
                        rect: RectF::new(tx - 8.0, ry + 6.0, track_w + 16.0, row_h - 12.0),
                        min,
                        max,
                        step,
                        kind: id,
                    });
                }
                RowCtrl::Segments { items, active_idx } => {
                    let seg_w = (items.len() as f32 * 64.0).min(276.0);
                    let sx = content_x + content_w - seg_w - 16.0;
                    let sy = ry + 9.0;
                    let sh = 30.0;
                    cv.fill_rr(sx, sy, seg_w, sh, 7.0, c(COL_SEG_BG, 1.0));
                    cv.stroke_rr(sx + 0.5, sy + 0.5, seg_w - 1.0, sh - 1.0, 6.5, 0.8, c(COL_DIVIDER, 0.9));
                    let bw = (seg_w - 4.0) / items.len() as f32;
                    for (si, &(lbl, act)) in items.iter().enumerate() {
                        let br = RectF::new(sx + 2.0 + si as f32 * bw, sy + 2.0, bw, sh - 4.0);
                        let on = si == active_idx;
                        let shov = hovered_pt.is_some_and(|(px, py)| br.contains(px, py));
                        if on {
                            cv.fill_rr(br.x, br.y, br.w, br.h, 5.5, c(COL_SEG_ON, 1.0));
                        } else if shov {
                            cv.fill_rr(br.x, br.y, br.w, br.h, 5.5, c(COL_HOVER, 1.0));
                        }
                        cv.text(&fonts.small_center, lbl, br.x, br.y, br.w, br.h, if on { c(COL_INK1, 1.0) } else { c(COL_INK2, 1.0) });
                        hits.push(HitZone { rect: br, action: act, in_sidebar: false });
                    }
                }
                RowCtrl::Button { label, action, primary } => {
                    let bw = 110.0;
                    let br = RectF::new(content_x + content_w - bw - 16.0, ry + 10.0, bw, 28.0);
                    let bhov = hovered_pt.is_some_and(|(px, py)| br.contains(px, py));
                    let fill = if primary {
                        if bhov { c(0x1964C7, 1.0) } else { c(COL_ACCENT, 1.0) }
                    } else if bhov {
                        c(COL_HOVER, 1.0)
                    } else {
                        c(0x202026, 1.0)
                    };
                    cv.fill_rr(br.x, br.y, br.w, br.h, 6.0, fill);
                    if !primary {
                        cv.stroke_rr(br.x + 0.5, br.y + 0.5, br.w - 1.0, br.h - 1.0, 5.5, 0.9, c(COL_DIVIDER, 1.0));
                    }
                    cv.text(&fonts.small_center, label, br.x, br.y, br.w, br.h, c(COL_INK1, 1.0));
                    hits.push(HitZone { rect: br, action, in_sidebar: false });
                }
                RowCtrl::Value(val) => {
                    cv.text(&fonts.body_right, val, content_x + content_w * 0.5, ry, content_w * 0.5 - 16.0, row_h, c(COL_INK2, 1.0));
                }
            }
        }
        *y += total_h + 22.0;
    };

    // ==================== RENDER ACTIVE PAGE ====================
    match active_tab {
        0 => {
            // 常规
            draw_section(&mut y, "启动与交互");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::toggle("开机自启动", "随 Windows 静默启动（当前用户 Run 项）", autostart, SettingAction::ToggleAutostart),
                    GroupRow::toggle("鼠标悬停自动展开", "停留 140ms 展开，移出 300ms 自动收起", cfg.hover_to_expand, SettingAction::ToggleHoverExpand),
                    GroupRow::toggle("全屏应用自动隐藏", "游戏或全屏视频时自动隐藏并降至 0% 渲染", cfg.hide_in_fullscreen, SettingAction::ToggleHideFullscreen),
                    GroupRow::toggle("点击水波纹反馈", "仅点击触发物理波纹，切页始终无波纹", cfg.click_ripples_enabled, SettingAction::ToggleClickRipples),
                ],
            );
            draw_section(&mut y, "界面缩放");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[GroupRow::slider("界面缩放比例", "同时调整收起胶囊与展开面板显示比例", cfg.panel_scale_pct as f32, 85.0, 125.0, 5.0, "%", SliderId::ScalePct)],
            );
        }
        1 => {
            // 收起外观 — with 3 REAL drawn BrimDeck CompactStylePreview cards!
            draw_section(&mut y, "收起样式");
            let card_gap = 12.0;
            let card_w = (content_w - card_gap * 2.0) / 3.0;
            let card_h = 104.0;
            let styles = [
                (CompactStyle::Notch, "刘海（凹肩）"),
                (CompactStyle::Capsule, "悬浮胶囊"),
                (CompactStyle::Line, "极简指示条"),
            ];
            for (i, (st_kind, lbl)) in styles.iter().enumerate() {
                let cx = content_x + i as f32 * (card_w + card_gap);
                let cr = RectF::new(cx, y, card_w, card_h);
                let on = cfg.compact_style == *st_kind;
                let hov = hovered_pt.is_some_and(|(px, py)| cr.contains(px, py));
                // Miniature desktop backdrop preview
                cv.fill_rr(cr.x, cr.y, cr.w, 76.0, 10.0, c(if hov { 0x262936 } else { 0x1F222C }, 1.0));
                cv.stroke_rr(
                    cr.x + 0.5,
                    cr.y + 0.5,
                    cr.w - 1.0,
                    75.0,
                    9.5,
                    if on { 1.8 } else { 0.9 },
                    if on { c(COL_ACCENT_LT, 1.0) } else { c(COL_DIVIDER, 0.9) },
                );
                // Draw real miniature island silhouette inside preview card!
                let mx = cr.x + cr.w * 0.5;
                match st_kind {
                    CompactStyle::Notch => {
                        cv.fill_rr(mx - 48.0, cr.y + 1.0, 96.0, 20.0, 6.0, c(0x050507, 1.0));
                        cv.fill_rr(mx - 54.0, cr.y + 1.0, 108.0, 6.0, 0.0, c(0x050507, 1.0));
                        cv.fill_circle(mx - 26.0, cr.y + 11.0, 4.0, c(0x4ADE80, 1.0));
                        cv.fill_circle(mx - 12.0, cr.y + 11.0, 4.0, c(0x5B9BFF, 1.0));
                        cv.fill_rr(mx + 12.0, cr.y + 8.5, 22.0, 5.0, 2.5, c(COL_CORAL, 0.9));
                    }
                    CompactStyle::Capsule => {
                        cv.fill_rr(mx - 48.0, cr.y + 9.0, 96.0, 20.0, 10.0, c(0x050507, 1.0));
                        cv.fill_circle(mx - 28.0, cr.y + 19.0, 4.0, c(0x4ADE80, 1.0));
                        cv.fill_circle(mx - 14.0, cr.y + 19.0, 4.0, c(0x5B9BFF, 1.0));
                        cv.fill_rr(mx + 10.0, cr.y + 16.5, 24.0, 5.0, 2.5, c(COL_CORAL, 0.9));
                    }
                    CompactStyle::Line => {
                        cv.fill_rr(mx - 36.0, cr.y + 4.0, 72.0, 4.5, 2.2, c(0x88B0EE, 0.95));
                    }
                }
                cv.text(&fonts.small_center, lbl, cr.x, cr.y + 80.0, cr.w, 22.0, if on { c(COL_INK1, 1.0) } else { c(COL_INK2, 1.0) });
                hits.push(HitZone { rect: cr, action: SettingAction::SetCompactStyle(*st_kind), in_sidebar: false });
            }
            y += card_h + 18.0;

            draw_section(&mut y, "尺寸与位置");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::slider("收起态宽度", "调整胶囊或刘海的水平宽度", cfg.collapsed_width_dip, 220.0, 460.0, 8.0, " px", SliderId::CollapsedWidth),
                    GroupRow::slider("顶部悬浮边距", "胶囊模式距离屏幕上沿的距离", cfg.top_margin_dip, 0.0, 20.0, 1.0, " px", SliderId::TopMargin),
                ],
            );

            draw_section(&mut y, "收起态显示内容");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::toggle("显示 AI 配额环", "", cfg.compact_show_quota, SettingAction::ToggleCompactQuota),
                    GroupRow::toggle("显示 CPU 占用环", "", cfg.compact_show_cpu, SettingAction::ToggleCompactCpu),
                    GroupRow::toggle("显示 GPU 占用环", "", cfg.compact_show_gpu, SettingAction::ToggleCompactGpu),
                    GroupRow::toggle("显示内存占用环", "", cfg.compact_show_mem, SettingAction::ToggleCompactMem),
                    GroupRow::toggle("显示实时下行网速", "", cfg.compact_show_net, SettingAction::ToggleCompactNet),
                    GroupRow::toggle("显示外设电量环", "", cfg.compact_show_battery, SettingAction::ToggleCompactBattery),
                    GroupRow::toggle("显示数字时钟", "", cfg.compact_show_clock, SettingAction::ToggleCompactClock),
                    GroupRow::toggle("时钟显示秒数 (HH:mm:ss)", "", cfg.compact_clock_seconds, SettingAction::ToggleCompactSeconds),
                ],
            );

            draw_section(&mut y, "时钟配色");
            cv.fill_rr(content_x, y, content_w, 60.0, 10.0, c(COL_GROUP, 1.0));
            cv.stroke_rr(content_x + 0.5, y + 0.5, content_w - 1.0, 59.0, 9.5, 1.0, c(COL_DIVIDER, 0.85));
            for (i, (hex, name)) in CLOCK_SWATCHES.iter().enumerate() {
                let sx = content_x + 36.0 + i as f32 * 86.0;
                let sy = y + 23.0;
                let on = cfg.clock_color_hex == *hex;
                cv.fill_circle(sx, sy, 10.0, c(*hex, 1.0));
                if on {
                    cv.stroke_circle(sx, sy, 13.5, 1.8, c(0xFFFFFF, 0.95));
                }
                cv.text(&fonts.small_center, name, sx - 24.0, sy + 14.0, 48.0, 18.0, c(COL_INK2, 1.0));
                hits.push(HitZone { rect: RectF::new(sx - 24.0, y + 4.0, 48.0, 52.0), action: SettingAction::SetClockColor(*hex), in_sidebar: false });
            }
            y += 78.0;
        }
        2 => {
            // 展开外观
            draw_section(&mut y, "展开页面管理");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::value("默认启用 6 大模块", "控制台 · 硬件监控 · 中转站 · 用量 · Agent · 小助手"),
                    GroupRow::toggle("独立音乐页面", "在顶栏页签中显示完整音乐页（默认关闭，控制台已内置音乐卡）", cfg.music_page_enabled, SettingAction::ToggleMusicPage),
                    GroupRow::toggle("展开态液态玻璃折射", "DXGI 显存直通零延迟折射（默认开启）", cfg.expanded_refraction, SettingAction::ToggleExpandedRefraction),
                ],
            );
            draw_section(&mut y, "默认打开页面");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[GroupRow::segments(
                    "启动默认页",
                    "首次展开时优先展示的模块",
                    &[
                        ("控制台", SettingAction::SetDefaultPage(0)),
                        ("监控", SettingAction::SetDefaultPage(1)),
                        ("中转站", SettingAction::SetDefaultPage(2)),
                        ("用量", SettingAction::SetDefaultPage(3)),
                    ],
                    (cfg.default_page_idx as usize).min(3),
                )],
            );
        }
        3 => {
            // 面板主题 — 3 real live preview cards (Dark / Light / Glass) matching BrimDeck SettingsThemes.cs!
            draw_section(&mut y, "面板主题（严格保留 3 套）");
            let card_gap = 12.0;
            let card_w = (content_w - card_gap * 2.0) / 3.0;
            let card_h = 114.0;
            let themes = [
                (ThemeKind::Dark, "深色 Dark", 0x050507u32, 0x18181Cu32, 0xF1F1F4u32),
                (ThemeKind::Light, "浅色 Light", 0xF8F8FAu32, 0xE8E8EEu32, 0x16161Au32),
                (ThemeKind::Glass, "液态玻璃 Glass", 0x0A101Au32, 0x1D2B3Eu32, 0xF5F8FFu32),
            ];
            for (i, (tk, lbl, bg_hex, card_hex, ink_hex)) in themes.iter().enumerate() {
                let cx = content_x + i as f32 * (card_w + card_gap);
                let cr = RectF::new(cx, y, card_w, card_h);
                let on = cfg.theme == *tk;
                // Colorful wallpaper behind miniature so Glass looks distinctly frosted/refractive!
                cv.fill_rr(cr.x, cr.y, cr.w, 84.0, 10.0, c(if *tk == ThemeKind::Glass { 0x243B5E } else { 0x20222A }, 1.0));
                if *tk == ThemeKind::Glass {
                    cv.fill_circle(cr.x + cr.w * 0.3, cr.y + 52.0, 26.0, c(0x3B82F6, 0.55));
                    cv.fill_circle(cr.x + cr.w * 0.72, cr.y + 58.0, 22.0, c(0xA855F7, 0.45));
                }
                // Miniature collapsed pill + expanded panel corner inside preview
                cv.fill_rr(cr.x + (cr.w - 86.0) * 0.5, cr.y + 8.0, 86.0, 15.0, 7.5, c(*bg_hex, if *tk == ThemeKind::Glass { 0.82 } else { 1.0 }));
                cv.fill_rr(cr.x + 14.0, cr.y + 30.0, cr.w - 28.0, 46.0, 10.0, c(*bg_hex, if *tk == ThemeKind::Glass { 0.72 } else { 0.98 }));
                cv.fill_rr(cr.x + 22.0, cr.y + 38.0, 44.0, 28.0, 6.0, c(*card_hex, if *tk == ThemeKind::Glass { 0.55 } else { 1.0 }));
                cv.fill_rr(cr.x + 72.0, cr.y + 38.0, cr.w - 94.0, 12.0, 4.0, c(COL_ACCENT_LT, 0.85));
                cv.fill_rr(cr.x + 72.0, cr.y + 54.0, cr.w - 110.0, 10.0, 4.0, c(*ink_hex, 0.35));
                cv.stroke_rr(
                    cr.x + 0.5,
                    cr.y + 0.5,
                    cr.w - 1.0,
                    83.0,
                    9.5,
                    if on { 1.9 } else { 0.9 },
                    if on { c(COL_ACCENT_LT, 1.0) } else { c(COL_DIVIDER, 0.9) },
                );
                cv.text(&fonts.small_center, lbl, cr.x, cr.y + 88.0, cr.w, 22.0, if on { c(COL_INK1, 1.0) } else { c(COL_INK2, 1.0) });
                hits.push(HitZone { rect: cr, action: SettingAction::SetTheme(*tk), in_sidebar: false });
            }
            y += card_h + 18.0;

            draw_section(&mut y, "折射与声波视觉");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::toggle("展开态实时折射", "收起胶囊、展开面板、独立 Agent 水滴球均启用 GPU 折射", cfg.expanded_refraction, SettingAction::ToggleExpandedRefraction),
                    GroupRow::toggle("收起态声波律动", "仅收起有声时呈现，展开 180ms 平滑淡出", cfg.audio_wave_enabled, SettingAction::ToggleAudioWave),
                ],
            );

            draw_section(&mut y, "声波配色（LocalSend 风格）");
            cv.fill_rr(content_x, y, content_w, 60.0, 10.0, c(COL_GROUP, 1.0));
            cv.stroke_rr(content_x + 0.5, y + 0.5, content_w - 1.0, 59.0, 9.5, 1.0, c(COL_DIVIDER, 0.85));
            for (i, (hex, name)) in WAVE_SWATCHES.iter().enumerate() {
                let sx = content_x + 34.0 + i as f32 * 78.0;
                let sy = y + 23.0;
                let on = cfg.wave_color_hex == *hex;
                cv.fill_circle(sx, sy, 10.0, c(*hex, 1.0));
                if on {
                    cv.stroke_circle(sx, sy, 13.5, 1.8, c(0xFFFFFF, 0.95));
                }
                cv.text(&fonts.small_center, name, sx - 24.0, sy + 14.0, 48.0, 18.0, c(COL_INK2, 1.0));
                hits.push(HitZone { rect: RectF::new(sx - 24.0, y + 4.0, 48.0, 52.0), action: SettingAction::SetWaveColor(*hex), in_sidebar: false });
            }
            y += 78.0;
        }
        4 => {
            // 快捷键
            draw_section(&mut y, "全局快捷键");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::value("展开 / 收起灵动岛", "Alt + G"),
                    GroupRow::value("快速唤起小助手（语音入口预留）", "Alt + A"),
                    GroupRow::value("返回上一级 / 关闭面板", "Esc"),
                    GroupRow::value("切换展开页面", "鼠标滚轮（非列表区）"),
                ],
            );
        }
        5 => {
            // 控制台与设备
            draw_section(&mut y, "保持唤醒默认时长");
            let idx = match cfg.keep_awake_minutes {
                30 => 1,
                60 => 2,
                120 => 3,
                _ => 0,
            };
            draw_group(
                &mut y,
                hits,
                sliders,
                &[GroupRow::segments(
                    "点按保持唤醒时长",
                    "选择开启保持唤醒后的默认时长",
                    &[
                        ("持续", SettingAction::SetKeepAwakeMins(0)),
                        ("30分", SettingAction::SetKeepAwakeMins(30)),
                        ("1小时", SettingAction::SetKeepAwakeMins(60)),
                        ("2小时", SettingAction::SetKeepAwakeMins(120)),
                    ],
                    idx,
                )],
            );
            draw_section(&mut y, "系统设置直达");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::button("Windows 声音与输出设备", "配置默认扬声器与麦克风", "打开设置", SettingAction::OpenSoundSettings, false),
                    GroupRow::button("蓝牙与外设连接", "管理耳机、鼠标等电量设备", "打开设置", SettingAction::OpenBluetoothSettings, false),
                    GroupRow::button("WLAN 网络配置", "管理已保存的无线网络", "打开设置", SettingAction::OpenWifiSettings, false),
                ],
            );
        }
        6 => {
            // 监控与读数
            draw_section(&mut y, "监控配色方案");
            let pidx = match cfg.monitor_palette {
                MonitorPaletteKind::Ocean => 0,
                MonitorPaletteKind::Forest => 1,
                MonitorPaletteKind::Amber => 2,
                MonitorPaletteKind::Theme => 3,
            };
            draw_group(
                &mut y,
                hits,
                sliders,
                &[GroupRow::segments(
                    "图表与微条配色",
                    "实时应用于总览卡片、核心柱图与详情折线",
                    &[
                        ("海洋", SettingAction::SetMonitorPalette(MonitorPaletteKind::Ocean)),
                        ("森林", SettingAction::SetMonitorPalette(MonitorPaletteKind::Forest)),
                        ("琥珀", SettingAction::SetMonitorPalette(MonitorPaletteKind::Amber)),
                        ("主题", SettingAction::SetMonitorPalette(MonitorPaletteKind::Theme)),
                    ],
                    pidx,
                )],
            );
            draw_section(&mut y, "进程列表");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::toggle("显示右侧双列进程列表", "同时展示 CPU 与内存占用，带真实程序图标", cfg.monitor_show_processes, SettingAction::ToggleMonitorProcs),
                    GroupRow::toggle("默认按内存排序", "关闭时默认按 CPU 占用排序", cfg.monitor_default_sort_mem, SettingAction::ToggleMonitorSortMem),
                ],
            );
        }
        7 => {
            // 剪贴板与中转
            draw_section(&mut y, "剪贴板历史");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::toggle("记录剪贴板历史", "自动记录复制的文本与截图（仅保存在本机）", cfg.clipboard_record, SettingAction::ToggleClipRecord),
                    GroupRow::toggle("单击自动粘贴 (Ctrl+V)", "点击条目后自动回填并粘贴到原前台窗口", cfg.clipboard_auto_paste, SettingAction::ToggleClipAutoPaste),
                    GroupRow::segments(
                        "剪贴板显示样式",
                        "切换 3 列卡片网格或紧凑单行列表",
                        &[
                            ("卡片网格", SettingAction::SetClipLayout(ClipLayoutKind::Blocks)),
                            ("单行列表", SettingAction::SetClipLayout(ClipLayoutKind::List)),
                        ],
                        if cfg.clipboard_layout == ClipLayoutKind::Blocks { 0 } else { 1 },
                    ),
                    GroupRow::slider("最大保留条数", "超出后自动清理最早的非常用记录", cfg.clipboard_max_items as f32, 12.0, 100.0, 4.0, " 条", SliderId::ClipMaxItems),
                ],
            );
            draw_section(&mut y, "LocalSend 局域网互传");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::toggle("启动时自动开启 LocalSend 监听", "UDP 224.0.0.167:53317 / HTTP v2 局域网直收", cfg.localsend_auto_start, SettingAction::ToggleLocalSendAuto),
                    GroupRow::button("接收文件保存目录", "默认保存至 Downloads\\Glint", "打开目录", SettingAction::OpenDownloadsFolder, false),
                ],
            );
        }
        8 => {
            // AI 用量与配额
            draw_section(&mut y, "显示的 AI 平台");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::toggle("DeepSeek", "读取本机缓存 / 余额配置（账户余额 + 赠送余额）", cfg.usage_show_deepseek, SettingAction::ToggleUsageDeepSeek),
                    GroupRow::toggle("Antigravity", "读取 5 小时 / 每周配额与本地用量", cfg.usage_show_antigravity, SettingAction::ToggleUsageAntigravity),
                    GroupRow::toggle("Claude Code", "扫描 ~/.claude/projects 本地会话 JSONL", cfg.usage_show_claude, SettingAction::ToggleUsageClaude),
                    GroupRow::toggle("Codex", "扫描 ~/.codex/sessions 本地会话日志", cfg.usage_show_codex, SettingAction::ToggleUsageCodex),
                    GroupRow::toggle("Cursor", "扫描本地 Cursor 会话记录", cfg.usage_show_cursor, SettingAction::ToggleUsageCursor),
                ],
            );
            draw_section(&mut y, "配置文件与缓存");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[GroupRow::button("打开 Glint 配置目录", "可在 config.json 中填写 deepseek_api_key", "打开目录", SettingAction::OpenDataFolder, false)],
            );
        }
        9 => {
            // Agent 工作台
            draw_section(&mut y, "独立水滴球");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::toggle("启用悬浮独立圆形水滴球", "活跃 Agent 在胶囊右侧以独立圆形玻璃球呈现（永不合并操场形）", cfg.agent_show_orbs, SettingAction::ToggleAgentOrbs),
                    GroupRow::toggle("展开态切换为右侧竖排球", "面板展开时平滑变形为 52×52 竖排独立水滴球", cfg.agent_expanded_vertical_orbs, SettingAction::ToggleAgentVerticalOrbs),
                ],
            );
            draw_section(&mut y, "监听来源");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::toggle("监听 Claude Code 会话", "", cfg.agent_watch_claude, SettingAction::ToggleAgentClaude),
                    GroupRow::toggle("监听 Codex 会话", "", cfg.agent_watch_codex, SettingAction::ToggleAgentCodex),
                    GroupRow::toggle("监听 Antigravity 会话", "", cfg.agent_watch_antigravity, SettingAction::ToggleAgentAntigravity),
                ],
            );
        }
        10 => {
            // 音乐与小助手
            draw_section(&mut y, "音乐模块");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::toggle("在顶栏显示独立音乐页", "默认关闭；控制台左上角始终内置 2×2 音乐卡片", cfg.music_page_enabled, SettingAction::ToggleMusicPage),
                    GroupRow::toggle("收起态系统音频声波律动", "独立于音乐页开关，有声音即平滑律动", cfg.audio_wave_enabled, SettingAction::ToggleAudioWave),
                ],
            );
            draw_section(&mut y, "小助手（空壳占位）");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::value("当前状态", "已保留独立空壳页面与 Alt+A 入口"),
                    GroupRow::value("语音能力插槽", "已预留 VoiceProvider（面向 deepseek-voice）"),
                ],
            );
        }
        _ => {
            // 关于 Glint
            draw_section(&mut y, "应用信息");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::value("版本", "Glint 浮光 v1.0.0 (Rust Native)"),
                    GroupRow::value("渲染引擎", "Win32 + DirectComposition + D3D11 HLSL + Direct2D"),
                    GroupRow::value("设置窗生命周期", "按需创建 · 关闭即彻底销毁释放内存"),
                    GroupRow::button("本地数据与配置目录", "config.json / shelf.json / glint.log", "打开目录", SettingAction::OpenDataFolder, false),
                    GroupRow::button("恢复全部默认设置", "将所有选项重置为出厂推荐值", "恢复默认", SettingAction::ResetDefaults, true),
                ],
            );
        }
    }

    let content_bottom = y + scroll_y + 24.0;
    *max_scroll_y = (content_bottom - h).max(0.0);

    // Sleek BrimDeck right scrollbar thumb when scrollable
    if *max_scroll_y > 1.0 {
        let track_h = (h - 24.0).max(40.0);
        let thumb_h = ((h / content_bottom) * track_h).clamp(36.0, track_h);
        let thumb_y = 12.0 + (scroll_y / *max_scroll_y) * (track_h - thumb_h);
        cv.fill_rr(w - 9.0, thumb_y, 5.0, thumb_h, 2.5, c(0x62626D, 0.85));
    }

    unsafe {
        rt.PopAxisAlignedClip();
        let _ = rt.EndDraw(None, None);
    }
}

enum RowCtrl<'a> {
    Toggle { on: bool, action: SettingAction },
    Slider { val: f32, min: f32, max: f32, step: f32, unit: &'a str, id: SliderId },
    Segments { items: &'a [(&'a str, SettingAction)], active_idx: usize },
    Button { label: &'a str, action: SettingAction, primary: bool },
    Value(&'a str),
}

struct GroupRow<'a> {
    title: &'a str,
    sub: &'a str,
    ctrl: RowCtrl<'a>,
}

impl<'a> GroupRow<'a> {
    fn toggle(title: &'a str, sub: &'a str, on: bool, action: SettingAction) -> Self {
        Self { title, sub, ctrl: RowCtrl::Toggle { on, action } }
    }
    fn slider(title: &'a str, sub: &'a str, val: f32, min: f32, max: f32, step: f32, unit: &'a str, id: SliderId) -> Self {
        Self { title, sub, ctrl: RowCtrl::Slider { val, min, max, step, unit, id } }
    }
    fn segments(title: &'a str, sub: &'a str, items: &'a [(&'a str, SettingAction)], active_idx: usize) -> Self {
        Self { title, sub, ctrl: RowCtrl::Segments { items, active_idx } }
    }
    fn button(title: &'a str, sub: &'a str, label: &'a str, action: SettingAction, primary: bool) -> Self {
        Self { title, sub, ctrl: RowCtrl::Button { label, action, primary } }
    }
    fn value(title: &'a str, val: &'a str) -> Self {
        Self { title, sub: "", ctrl: RowCtrl::Value(val) }
    }
}

fn paint(st: &mut SettingsState) {
    let sz = unsafe { st.rt.GetSize() };
    let base: ID2D1RenderTarget = st.rt.cast().unwrap();
    paint_core(
        &base,
        &st.fonts,
        &st.config,
        st.autostart,
        st.active_tab,
        st.scroll_y,
        st.sidebar_scroll_y,
        st.hovered_pt,
        sz.width,
        sz.height,
        &mut st.hits,
        &mut st.sliders,
        &mut st.max_scroll_y,
    );
}

fn apply_slider(st: &mut SettingsState, sl: SliderHit, x: f32) -> bool {
    let track_x = sl.rect.x + 8.0;
    let track_w = (sl.rect.w - 16.0).max(1.0);
    let t = ((x - track_x) / track_w).clamp(0.0, 1.0);
    let raw = sl.min + t * (sl.max - sl.min);
    let snapped = ((raw / sl.step).round() * sl.step).clamp(sl.min, sl.max);
    let v = snapped.round() as u32;
    let act = match sl.kind {
        SliderId::ScalePct => SettingAction::SetScalePct(v),
        SliderId::CollapsedWidth => SettingAction::SetCollapsedWidth(v),
        SliderId::TopMargin => SettingAction::SetTopMargin(v),
        SliderId::ClipMaxItems => SettingAction::SetClipMaxItems(v),
    };
    apply_setting_action(st, act)
}

fn apply_setting_action(st: &mut SettingsState, act: SettingAction) -> bool {
    match act {
        SettingAction::SelectTab(i) => {
            if st.active_tab != i {
                st.active_tab = i;
                st.scroll_y = 0.0;
            }
            return false;
        }
        SettingAction::ResetDefaults => {
            st.config = GlintConfig::default();
        }
        SettingAction::ToggleAutostart => {
            st.autostart = !st.autostart;
            SystemControls::set_autostart(st.autostart);
        }
        SettingAction::ToggleHoverExpand => st.config.hover_to_expand = !st.config.hover_to_expand,
        SettingAction::ToggleHideFullscreen => st.config.hide_in_fullscreen = !st.config.hide_in_fullscreen,
        SettingAction::ToggleClickRipples => st.config.click_ripples_enabled = !st.config.click_ripples_enabled,
        SettingAction::SetScalePct(v) => st.config.panel_scale_pct = v.clamp(85, 125),
        SettingAction::SetCompactStyle(s) => {
            st.config.compact_style = s;
            st.config.notch_mode = s == CompactStyle::Notch;
        }
        SettingAction::SetCollapsedWidth(v) => st.config.collapsed_width_dip = (v as f32).clamp(220.0, 460.0),
        SettingAction::SetTopMargin(v) => st.config.top_margin_dip = (v as f32).clamp(0.0, 20.0),
        SettingAction::ToggleCompactQuota => st.config.compact_show_quota = !st.config.compact_show_quota,
        SettingAction::ToggleCompactCpu => st.config.compact_show_cpu = !st.config.compact_show_cpu,
        SettingAction::ToggleCompactGpu => st.config.compact_show_gpu = !st.config.compact_show_gpu,
        SettingAction::ToggleCompactMem => st.config.compact_show_mem = !st.config.compact_show_mem,
        SettingAction::ToggleCompactNet => st.config.compact_show_net = !st.config.compact_show_net,
        SettingAction::ToggleCompactBattery => st.config.compact_show_battery = !st.config.compact_show_battery,
        SettingAction::ToggleCompactClock => st.config.compact_show_clock = !st.config.compact_show_clock,
        SettingAction::ToggleCompactSeconds => st.config.compact_clock_seconds = !st.config.compact_clock_seconds,
        SettingAction::SetClockColor(hex) => st.config.clock_color_hex = hex,
        SettingAction::ToggleMusicPage => st.config.music_page_enabled = !st.config.music_page_enabled,
        SettingAction::ToggleExpandedRefraction => st.config.expanded_refraction = !st.config.expanded_refraction,
        SettingAction::SetDefaultPage(p) => st.config.default_page_idx = p,
        SettingAction::SetTheme(t) => st.config.theme = t,
        SettingAction::SetWaveColor(hex) => st.config.wave_color_hex = hex,
        SettingAction::ToggleAudioWave => st.config.audio_wave_enabled = !st.config.audio_wave_enabled,
        SettingAction::SetKeepAwakeMins(m) => st.config.keep_awake_minutes = m,
        SettingAction::OpenSoundSettings => { SystemControls::open_uri("ms-settings:sound"); return false; }
        SettingAction::OpenBluetoothSettings => { SystemControls::open_uri("ms-settings:bluetooth"); return false; }
        SettingAction::OpenWifiSettings => { SystemControls::open_uri("ms-settings:network-wifi"); return false; }
        SettingAction::SetMonitorPalette(p) => st.config.monitor_palette = p,
        SettingAction::ToggleMonitorProcs => st.config.monitor_show_processes = !st.config.monitor_show_processes,
        SettingAction::ToggleMonitorSortMem => st.config.monitor_default_sort_mem = !st.config.monitor_default_sort_mem,
        SettingAction::ToggleClipRecord => st.config.clipboard_record = !st.config.clipboard_record,
        SettingAction::ToggleClipAutoPaste => st.config.clipboard_auto_paste = !st.config.clipboard_auto_paste,
        SettingAction::SetClipLayout(l) => st.config.clipboard_layout = l,
        SettingAction::SetClipMaxItems(v) => st.config.clipboard_max_items = (v as usize).clamp(12, 100),
        SettingAction::ToggleLocalSendAuto => st.config.localsend_auto_start = !st.config.localsend_auto_start,
        SettingAction::OpenDownloadsFolder => {
            if let Ok(profile) = std::env::var("USERPROFILE") {
                let dir = format!("{profile}\\Downloads\\Glint");
                let _ = std::fs::create_dir_all(&dir);
                SystemControls::open_uri(&dir);
            }
            return false;
        }
        SettingAction::ToggleUsageDeepSeek => st.config.usage_show_deepseek = !st.config.usage_show_deepseek,
        SettingAction::ToggleUsageAntigravity => st.config.usage_show_antigravity = !st.config.usage_show_antigravity,
        SettingAction::ToggleUsageClaude => st.config.usage_show_claude = !st.config.usage_show_claude,
        SettingAction::ToggleUsageCodex => st.config.usage_show_codex = !st.config.usage_show_codex,
        SettingAction::ToggleUsageCursor => st.config.usage_show_cursor = !st.config.usage_show_cursor,
        SettingAction::OpenDataFolder => {
            let dir = GlintConfig::data_dir();
            let _ = std::fs::create_dir_all(&dir);
            SystemControls::open_uri(&dir.to_string_lossy());
            return false;
        }
        SettingAction::ToggleAgentOrbs => st.config.agent_show_orbs = !st.config.agent_show_orbs,
        SettingAction::ToggleAgentVerticalOrbs => st.config.agent_expanded_vertical_orbs = !st.config.agent_expanded_vertical_orbs,
        SettingAction::ToggleAgentClaude => st.config.agent_watch_claude = !st.config.agent_watch_claude,
        SettingAction::ToggleAgentCodex => st.config.agent_watch_codex = !st.config.agent_watch_codex,
        SettingAction::ToggleAgentAntigravity => st.config.agent_watch_antigravity = !st.config.agent_watch_antigravity,
    }
    true
}

fn commit_and_redraw(hwnd: HWND, st: &SettingsState, changed: bool) {
    if changed {
        let _ = st.config.save(&GlintConfig::default_path());
        unsafe {
            let _ = PostMessageW(st.owner_hwnd, WM_GLINT_SETTINGS_CHANGED, WPARAM(0), LPARAM(0));
        }
    }
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut SettingsState;
    match msg {
        WM_SIZE => {
            if !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                let w = (lparam.0 & 0xFFFF) as u32;
                let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
                if w > 0 && h > 0 {
                    unsafe {
                        let _ = st.rt.Resize(&D2D_SIZE_U { width: w, height: h });
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            unsafe {
                let _ = BeginPaint(hwnd, &mut ps);
                if !ptr.is_null() {
                    paint(&mut *ptr);
                }
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                let x = ((lparam.0 & 0xFFFF) as i16 as f32) / st.scale;
                let y = (((lparam.0 >> 16) & 0xFFFF) as i16 as f32) / st.scale;
                st.hovered_pt = Some((x, y));
                if let Some(sl) = st.dragging_slider {
                    let changed = apply_slider(st, sl, x);
                    commit_and_redraw(hwnd, st, changed);
                } else {
                    unsafe { let _ = InvalidateRect(hwnd, None, false); }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                let x = ((lparam.0 & 0xFFFF) as i16 as f32) / st.scale;
                let y = (((lparam.0 >> 16) & 0xFFFF) as i16 as f32) / st.scale;
                if let Some(&sl) = st.sliders.iter().find(|s| s.rect.contains(x, y)) {
                    st.dragging_slider = Some(sl);
                    unsafe { SetCapture(hwnd); }
                    let changed = apply_slider(st, sl, x);
                    commit_and_redraw(hwnd, st, changed);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                if st.dragging_slider.take().is_some() {
                    unsafe { let _ = ReleaseCapture(); }
                    return LRESULT(0);
                }
                let x = ((lparam.0 & 0xFFFF) as i16 as f32) / st.scale;
                let y = (((lparam.0 >> 16) & 0xFFFF) as i16 as f32) / st.scale;
                let hit = st
                    .hits
                    .iter()
                    .rev()
                    .find(|hz| {
                        if hz.in_sidebar {
                            x < SIDEBAR_W && y >= 72.0 && hz.rect.contains(x, y)
                        } else {
                            x >= SIDEBAR_W && hz.rect.contains(x, y)
                        }
                    })
                    .copied();
                if let Some(hz) = hit {
                    let changed = apply_setting_action(st, hz.action);
                    commit_and_redraw(hwnd, st, changed);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            if !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32;
                let step = -(delta / 120.0) * 44.0;
                let in_sidebar = st.hovered_pt.is_some_and(|(x, _)| x < SIDEBAR_W);
                if in_sidebar {
                    st.sidebar_scroll_y = (st.sidebar_scroll_y + step).clamp(0.0, 220.0);
                } else {
                    st.scroll_y = (st.scroll_y + step).clamp(0.0, st.max_scroll_y);
                }
                unsafe { let _ = InvalidateRect(hwnd, None, false); }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            unsafe { let _ = DestroyWindow(hwnd); }
            LRESULT(0)
        }
        WM_DESTROY => {
            if !ptr.is_null() {
                let boxed = unsafe { Box::from_raw(ptr) };
                unsafe {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    let _ = PostMessageW(boxed.owner_hwnd, WM_GLINT_SETTINGS_CLOSED, WPARAM(0), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
