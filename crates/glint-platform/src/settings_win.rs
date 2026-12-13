use glint_core::{
    CompactStyle, ControlSnapshot, ControlTileKind, DeviceKind, GlintConfig,
    MonitorPaletteKind, PageKind, ThemeKind,
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U, D2D1_COLOR_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT, D2D1CreateFactory, ID2D1Factory1,
    ID2D1HwndRenderTarget, ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA,
    GetClientRect, GetWindowLongPtrW, IDC_ARROW, IDOK, LoadCursorW, MB_ICONQUESTION, MB_OKCANCEL,
    MINMAXINFO, MessageBoxW, PostMessageW, RegisterClassExW, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER,
    SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY,
    WM_DPICHANGED, WM_GETMINMAXINFO, WM_KEYDOWN, WM_CHAR, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_PAINT, WM_SIZE, WM_TIMER, WNDCLASSEXW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};
use windows::core::{Interface, PCWSTR, w};

use crate::controls::SystemControls;
#[path = "settings_win/basics.rs"]
mod basics;
#[path = "settings_win/colors.rs"]
mod colors;
#[path = "settings_win/entry.rs"]
mod entry;
#[path = "settings_win/hsv_picker.rs"]
mod hsv_picker;
#[path = "settings_win/monitor.rs"]
mod monitor;
#[path = "settings_win/music.rs"]
mod music;
#[path = "settings_win/segments.rs"]
mod segments;
#[path = "settings_win/usage.rs"]
mod usage;

pub const WM_GLINT_SETTINGS_CHANGED: u32 = WM_APP + 30;
pub const WM_GLINT_SETTINGS_CLOSED: u32 = WM_APP + 31;

// Exact BrimDeck SettingsPalette (SettingsPalette.cs dark palette)
const COL_SURFACE: u32 = 0x141416;
const COL_SIDEBAR: u32 = 0x0D0D0F;
const COL_GROUP: u32 = 0x1C1C21;
const COL_DIVIDER: u32 = 0x2D2D33;
const COL_ROW_DIV: u32 = 0x242429;
const COL_HOVER: u32 = 0x25252B;
const COL_NAV_SEL: u32 = 0x27272D;
const COL_SEG_BG: u32 = 0x25252B;
const COL_SEG_ON: u32 = 0x41414A;
const COL_ACCENT: u32 = 0x348AEB;
const COL_ACCENT_LT: u32 = 0x88B0EE;
const COL_SWITCH_OFF: u32 = 0x6F6F79;
const COL_TRACK: u32 = 0x42424A;
const COL_INK1: u32 = 0xF1F1F4;
const COL_INK2: u32 = 0xA5A5AF;
const COL_INK3: u32 = 0x8E8E9A;
const COL_CORAL: u32 = 0xE5A385;

const SIDEBAR_W: f32 = 190.0;
const NAV_TOP: f32 = 100.0;

struct NavEntry {
    page: usize,
    group_header: Option<&'static str>,
    title: &'static str,
    icon_kind: u8,
}

const NAV: [NavEntry; 18] = [
    NavEntry {
        page: 0,
        group_header: Some("基础设置"),
        title: "常规",
        icon_kind: 0,
    },
    NavEntry {
        page: 1,
        group_header: None,
        title: "收起外观",
        icon_kind: 1,
    },
    NavEntry {
        page: 2,
        group_header: None,
        title: "展开外观",
        icon_kind: 2,
    },
    NavEntry {
        page: 3,
        group_header: None,
        title: "面板主题",
        icon_kind: 3,
    },
    NavEntry {
        page: 4,
        group_header: None,
        title: "快捷键",
        icon_kind: 4,
    },
    NavEntry {
        page: 14,
        group_header: None,
        title: "显示器与配置",
        icon_kind: 14,
    },
    NavEntry {
        page: 8,
        group_header: Some("AI 用量"),
        title: "配额与统计",
        icon_kind: 8,
    },
    NavEntry {
        page: 15,
        group_header: None,
        title: "模型价格",
        icon_kind: 15,
    },
    NavEntry {
        page: 9,
        group_header: None,
        title: "Agent",
        icon_kind: 9,
    },
    NavEntry {
        page: 10,
        group_header: None,
        title: "小助手",
        icon_kind: 10,
    },
    NavEntry {
        page: 13,
        group_header: Some("音乐"),
        title: "样式",
        icon_kind: 13,
    },
    NavEntry {page:16,group_header:None,title:"播放器",icon_kind:13},
    NavEntry {page:17,group_header:None,title:"快捷操作",icon_kind:13},
    NavEntry {
        page: 6,
        group_header: Some("系统监控"),
        title: "显示与读数",
        icon_kind: 6,
    },
    NavEntry {
        page: 7,
        group_header: Some("中转站"),
        title: "剪贴板与文件中转",
        icon_kind: 7,
    },
    NavEntry {
        page: 5,
        group_header: Some("控制台"),
        title: "磁贴布局",
        icon_kind: 5,
    },
    NavEntry {
        page: 12,
        group_header: None,
        title: "显示与设备",
        icon_kind: 12,
    },
    NavEntry {
        page: 11,
        group_header: Some("关于"),
        title: "Glint",
        icon_kind: 11,
    },
];

fn page_title(page: usize) -> &'static str {
    NAV.iter()
        .find(|n| n.page == page)
        .map_or("常规", |n| n.title)
}

fn settings_is_light(config: &GlintConfig, controls: &ControlSnapshot) -> bool {
    config.ui_theme_mode == 1 || (config.ui_theme_mode == 0 && !controls.dark_mode_on)
}

fn sync_caption_theme(hwnd: HWND, config: &GlintConfig, controls: &ControlSnapshot) {
    let dark = i32::from(!settings_is_light(config, controls));
    let title: Vec<u16> = glint_core::locale::label("Glint 设置", &config.language)
        .encode_utf16().chain(Some(0)).collect();
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(title.as_ptr()));
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

fn confirm_settings(hwnd: HWND, locale: &str, prompt: &str, title: &str) -> bool {
    let prompt: Vec<u16> = glint_core::locale::label(prompt, locale).encode_utf16().chain(Some(0)).collect();
    let title: Vec<u16> = glint_core::locale::label(title, locale).encode_utf16().chain(Some(0)).collect();
    unsafe { MessageBoxW(hwnd, PCWSTR(prompt.as_ptr()), PCWSTR(title.as_ptr()), MB_OKCANCEL | MB_ICONQUESTION) == IDOK }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChoiceId {
    Basic(basics::Choice),
    Monitor(monitor::Choice),
    Music(music::Choice),
    Usage(usage::Choice),
    KeepAwake,
    Warning,
    Critical,
    OpenPage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeviceColor {
    Normal,
    Charge,
    Warning,
    Critical,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DeviceFlag {
    Collapsed,
    Expanded,
    Read,
}

#[derive(Clone, Copy)]
enum PopupKind {
    ThemeColor(basics::ColorTarget),
    Help(&'static str),
    Choice(ChoiceId),
}

#[derive(Clone, Copy)]
struct Popup {
    anchor: RectF,
    kind: PopupKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ListKind {
    ProfileRules,
    CompactParts,
    MonitorReadings,
    UsageApps,
    Tiles,
    Pages,
    Devices,
}

#[derive(Clone, Copy)]
struct ListDrag {
    kind: ListKind,
    index: usize,
    changed: bool,
}

const WAVE_SWATCHES: [(u32, &str); 6] = [
    (0x38A3FF, "海蓝"),
    (0x5CE1E6, "冰青"),
    (0x9B7BFF, "紫霞"),
    (0xF472B6, "玫红"),
    (0x3CD39A, "薄荷"),
    (0xF5B547, "琥珀"),
];

#[derive(Debug, Clone, Copy, PartialEq)]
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
    Basic(basics::Action),
    BeginNumberEdit(SliderId),
    ShowHelp(&'static str),
    SelectTab(usize),
    ClosePopup,
    Noop,
    ResetDefaults,
    ToggleAutostart,
    ToggleTrayIcon,
    SetResourceMode(u8),
    SetSettingsTheme(u8),
    SetHoverExpand(bool),
    SetScalePct(u32),
    SetExpandDelay(u32),
    SetCollapseDelay(u32),
    SetAnimationDuration(u32),
    ToggleAnimations,
    SetCompactStyle(CompactStyle),
    SetCollapsedWidth(u32),
    SetCollapsedHeight(u32),
    SetHorizontalOffset(i32),
    ToggleCompactAutoWidth,
    SetTopMargin(u32),
    ToggleCompactSeconds,
    ToggleMusicPage,
    SetOpenPage(u8),
    SetWheelAction(u8),
    TogglePage(PageKind),
    ToggleSizeLock,
    ToggleTile(ControlTileKind),
    BeginListDrag(ListKind, usize),
    OpenChoice(ChoiceId),
    SetWarning(u8),
    SetCritical(u8),
    ToggleDeviceFigures,
    ToggleDevice(DeviceFlag, usize),
    OpenDeviceColor(usize, DeviceColor),
    SetDeviceColor(usize, DeviceColor, u32),
    SetTheme(ThemeKind),
    SetWaveColor(u32),
    ToggleAudioWave,
    SetKeepAwakeMins(u32),
    OpenBluetoothSettings,
    SetMonitorPalette(MonitorPaletteKind),
    ToggleMonitorProcs,
    ToggleMonitorSortMem,
    ToggleMonitorFlag(monitor::Flag),
    Monitor(monitor::Action),
    Music(music::Action),
    SetMonitorChoice(monitor::Choice,usize),
    SetMonitorGpu(u64),
    GrantMonitorFrames,
    ToggleClipRecord,
    ToggleClipAutoPaste,
    SetClipMaxItems(u32),
    ToggleLocalSendAuto,
    ChooseLocalSendFolder,
    ResetLocalSendFolder,
    OpenDownloadsFolder,
    ToggleUsageDeepSeek,
    ToggleUsageAntigravity,
    ToggleUsageClaude,
    ToggleUsageCodex,
    ToggleUsageCursor,
    Usage(usage::Action),
    OpenDataFolder,
    ToggleAgentOrbs,
    ToggleAgentDsh,
    ToggleAgentAutoHide,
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
    MusicOffset,
    Basic(basics::Number),
    ScalePct,
    CollapsedWidth,
    TopMargin,
    ClipMaxItems,
    ExpandDelay,
    CollapseDelay,
    AnimationDuration,
    CollapsedHeight,
    HorizontalOffset,
    UsageRefreshSeconds,
}

#[derive(Clone, Copy)]
struct HitZone {
    rect: RectF,
    action: SettingAction,
    in_sidebar: bool,
}

struct SettingsFonts {
    factory:IDWriteFactory,
    family:String,
    sample:IDWriteTextFormat,
    plain_body:IDWriteTextFormat,
    plain_right:IDWriteTextFormat,
    body_wrap: IDWriteTextFormat,
    body_bold_wrap: IDWriteTextFormat,
    brand_bold: IDWriteTextFormat,
    page_title: IDWriteTextFormat,
    section: IDWriteTextFormat,
    body: IDWriteTextFormat,
    body_right: IDWriteTextFormat,
    small: IDWriteTextFormat,
    small_center: IDWriteTextFormat,
    group_hdr: IDWriteTextFormat,
}

impl SettingsFonts {
    fn new(dwrite: &IDWriteFactory,config:&GlintConfig) -> windows::core::Result<Self> {
        let family=crate::fonts::ui_family(dwrite,if config.font_apply_settings {&config.ui_font}else{""},"Microsoft YaHei UI");
        let name:Vec<u16>=family.encode_utf16().chain(Some(0)).collect();

        let mk = |sz: f32, wgt, align, center_v| -> windows::core::Result<IDWriteTextFormat> {
            unsafe {
                let f = dwrite.CreateTextFormat(
                    windows::core::PCWSTR(name.as_ptr()),
                    None,
                    wgt,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    sz,
                    w!("zh-CN"),
                )?;
                let _ = f.SetTextAlignment(align);
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let sign = dwrite.CreateEllipsisTrimmingSign(&f)?;
                let _ = f.SetTrimming(
                    &DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    },
                    &sign,
                );
                let _ = f.SetParagraphAlignment(if center_v {
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER
                } else {
                    DWRITE_PARAGRAPH_ALIGNMENT_NEAR
                });
                Ok(f)
            }
        };
        let body_wrap = mk(12.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, false)?;
        let body_bold_wrap = mk(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, true)?;
        unsafe { let _ = body_wrap.SetWordWrapping(windows::Win32::Graphics::DirectWrite::DWRITE_WORD_WRAPPING_WRAP); }
        unsafe { let _ = body_bold_wrap.SetWordWrapping(windows::Win32::Graphics::DirectWrite::DWRITE_WORD_WRAPPING_WRAP); }
        let sample_family=crate::fonts::ui_family(dwrite,&config.ui_font,"Microsoft YaHei UI");
        let sample_name:Vec<u16>=sample_family.encode_utf16().chain(Some(0)).collect();
        let sample=unsafe{dwrite.CreateTextFormat(windows::core::PCWSTR(sample_name.as_ptr()),None,DWRITE_FONT_WEIGHT_NORMAL,DWRITE_FONT_STYLE_NORMAL,DWRITE_FONT_STRETCH_NORMAL,12.0,w!("zh-CN"))}?;
        unsafe{let _=sample.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING);let _=sample.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);}
        let plain_body=unsafe{dwrite.CreateTextFormat(w!("Microsoft YaHei UI"),None,DWRITE_FONT_WEIGHT_NORMAL,DWRITE_FONT_STYLE_NORMAL,DWRITE_FONT_STRETCH_NORMAL,12.5,w!("zh-CN"))}?;
        let plain_right=unsafe{dwrite.CreateTextFormat(w!("Microsoft YaHei UI"),None,DWRITE_FONT_WEIGHT_NORMAL,DWRITE_FONT_STYLE_NORMAL,DWRITE_FONT_STRETCH_NORMAL,12.0,w!("zh-CN"))}?;
        unsafe{let _=plain_body.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);let _=plain_right.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);let _=plain_right.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING);}
        Ok(Self {
            factory:dwrite.clone(),family,sample,plain_body,plain_right,
            body_wrap,body_bold_wrap,
            brand_bold: mk(
                22.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                true,
            )?,
            page_title: mk(
                24.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                true,
            )?,
            section: mk(
                11.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                true,
            )?,
            body: mk(
                12.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                true,
            )?,
            body_right: mk(
                12.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                true,
            )?,
            small: mk(
                11.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                true,
            )?,
            small_center: mk(
                11.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                true,
            )?,
            group_hdr: mk(
                10.5,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                true,
            )?,
        })
    }
}

struct SettingsState {
    basic_ui: basics::UiState,
    hwnd: HWND,
    native_entry: Option<entry::NativeEntry>,
    owner_hwnd: HWND,
    config: GlintConfig,
    autostart: bool,
    active_tab: usize,
    scroll_y: f32,
    max_scroll_y: f32,
    sidebar_scroll_y: f32,
    hovered_pt: Option<(f32, f32)>,
    dragging_slider: Option<SliderHit>,
    dragging_list: Option<ListDrag>,
    drag_config_before: Option<GlintConfig>,
    pressed_action: Option<SettingAction>,
    popup: Option<Popup>,
    controls: ControlSnapshot,
    max_sidebar_scroll_y: f32,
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
        Self::open_with_controls(owner_hwnd, config, &ControlSnapshot::default())
    }

    pub fn open_with_controls(
        owner_hwnd: HWND,
        config: &GlintConfig,
        controls: &ControlSnapshot,
    ) -> windows::core::Result<Self> {
        Self::create_with_controls(owner_hwnd, config, controls, true)
    }

    // Hidden creation exercises the same native STA initialization in regression
    // tests without displaying a window or interacting with the user's desktop.
    fn create_with_controls(
        owner_hwnd: HWND,
        config: &GlintConfig,
        controls: &ControlSnapshot,
        visible: bool,
    ) -> windows::core::Result<Self> {
        unsafe {
            let hinst: HINSTANCE = GetModuleHandleW(None)?.into();
            let (large_icon,small_icon)=crate::app_icon::class_icons();
            let cls = w!("GlintBrimSettingsClass");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(settings_wnd_proc),
                hInstance: hinst,
                hIcon: large_icon,
                hIconSm: small_icon,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: cls,
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);

            let mon = crate::dpi::primary_monitor_geometry(Some(owner_hwnd));
            let width = (960.0 * mon.scale)
                .round()
                .min((mon.work_width() - 24).max(400) as f32) as i32;
            let height = (780.0 * mon.scale)
                .round()
                .min((mon.work_bottom - mon.work_top - 24).max(400) as f32)
                as i32;
            let hwnd = CreateWindowExW(
                Default::default(),
                cls,
                w!("Glint 设置"),
                WS_OVERLAPPEDWINDOW,
                mon.work_left + (mon.work_width() - width) / 2,
                mon.work_top + (mon.work_bottom - mon.work_top - height) / 2,
                width,
                height,
                None,
                None,
                hinst,
                None,
            )?;

            sync_caption_theme(hwnd, config, controls);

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
            let fonts = SettingsFonts::new(&dwrite,config)?;

            let mut settings_config = config.clone();
            remember_devices(&mut settings_config, controls);
            let state = Box::new(SettingsState {
                basic_ui: basics::UiState::live(owner_hwnd),
                hwnd,
                native_entry: None,
                owner_hwnd,
                config: settings_config,
                autostart: SystemControls::is_autostart_enabled(),
                active_tab: 0,
                scroll_y: 0.0,
                max_scroll_y: 0.0,
                sidebar_scroll_y: 0.0,
                hovered_pt: None,
                dragging_slider: None,
                dragging_list: None,
                drag_config_before: None,
                pressed_action: None,
                popup: None,
                controls: controls.clone(),
                max_sidebar_scroll_y: 0.0,
                hits: Vec::with_capacity(64),
                sliders: Vec::with_capacity(8),
                rt,
                fonts,
                scale,
            });

            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
            // Show only after the state and renderer are ready to handle messages.
            if visible { let _ = ShowWindow(hwnd, SW_SHOW); }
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

    pub fn set_event_owner(&self,owner:HWND) {
        let ptr=unsafe{GetWindowLongPtrW(self.hwnd,GWLP_USERDATA)} as *mut SettingsState;
        if !ptr.is_null(){unsafe{(*ptr).owner_hwnd=owner;}}
    }
    pub fn set_theme_errors(&self,errors:&[String]) {
        let ptr=unsafe{GetWindowLongPtrW(self.hwnd,GWLP_USERDATA)} as *mut SettingsState;if ptr.is_null(){return;}
        let st=unsafe{&mut *ptr};if st.basic_ui.theme_errors!=errors{st.basic_ui.theme_errors=errors.to_vec();unsafe{let _=InvalidateRect(self.hwnd,None,false);}}
    }
    pub fn editing_profile(&self)->Option<u64> {
        let ptr=unsafe{GetWindowLongPtrW(self.hwnd,GWLP_USERDATA)} as *mut SettingsState;
        if ptr.is_null(){return None;}let c=unsafe{&(*ptr).config};
        c.runtime_scope.as_ref().and_then(|s|s.profile_id).or(c.basic.current_profile)
    }
    pub fn show_page(&self,page:usize) {
        let ptr=unsafe{GetWindowLongPtrW(self.hwnd,GWLP_USERDATA)} as *mut SettingsState;
        if ptr.is_null(){return;}let st=unsafe{&mut *ptr};
        if page_title(page).is_empty(){return;}basics::finish_edit(st,false);st.popup=None;st.active_tab=page;st.scroll_y=0.0;unsafe{let _=InvalidateRect(self.hwnd,None,false);}
    }
    pub fn activate(&self) {unsafe{let _=ShowWindow(self.hwnd,SW_SHOW);let _=windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(self.hwnd);}}

    pub fn set_hotkey_problems(&self,problems:&[(glint_core::HotkeyKind,String)]) {
        let ptr=unsafe{GetWindowLongPtrW(self.hwnd,GWLP_USERDATA)} as *mut SettingsState;if ptr.is_null(){return;}
        let st=unsafe{&mut *ptr};let map=problems.iter().map(|(kind,note)|(*kind as usize,note.clone())).collect();
        if st.basic_ui.hotkey_problems!=map {st.basic_ui.hotkey_problems=map;unsafe{let _=InvalidateRect(self.hwnd,None,false);}}
    }
    pub fn reload_config(&self,config:&GlintConfig) {
        let ptr=unsafe{GetWindowLongPtrW(self.hwnd,GWLP_USERDATA)} as *mut SettingsState;if ptr.is_null(){return;}
        let st=unsafe{&mut *ptr};
        let external_change=basics::visible_reload_changed(&st.config,config);
        let old_theme=st.config.current_theme_document().id;let new_theme=config.current_theme_document().id;
        if old_theme!=new_theme{if let Some(draft)=st.basic_ui.theme_draft.take(){st.basic_ui.theme_drafts.insert(old_theme,draft);}
            st.basic_ui.theme_draft=st.basic_ui.theme_drafts.remove(&new_theme);}
        if st.basic_ui.edit.as_mut().is_some_and(|edit|!basics::remap_edit(edit,&st.config,config)) {
            basics::finish_edit(st,false);st.basic_ui.status="设置内容已变化，已取消该输入，未覆盖其他项目".into();
        }
        if external_change {
            st.popup=None;st.pressed_action=None;st.dragging_slider=None;st.dragging_list=None;st.drag_config_before=None;
            unsafe{if windows::Win32::UI::Input::KeyboardAndMouse::GetCapture()==self.hwnd{let _=windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();}}
        }
        st.config=config.clone();
        if let Ok(fonts)=SettingsFonts::new(&st.fonts.factory,&st.config){st.fonts=fonts;}
        unsafe{let _=InvalidateRect(self.hwnd,None,false);}
    }
    pub fn refresh_displays(&self) {
        let ptr=unsafe{GetWindowLongPtrW(self.hwnd,GWLP_USERDATA)} as *mut SettingsState;if ptr.is_null(){return;}
        let st=unsafe{&mut *ptr};st.basic_ui.displays=crate::dpi::enumerate_displays();
        unsafe{let _=InvalidateRect(self.hwnd,None,false);}
    }
    pub fn update_devices(&self, controls: &ControlSnapshot) {
        let ptr = unsafe { GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) } as *mut SettingsState;
        if ptr.is_null() {
            return;
        }
        let st = unsafe { &mut *ptr };
        let changed = st.controls.batteries.len() != controls.batteries.len()
            || st
                .controls
                .batteries
                .iter()
                .zip(&controls.batteries)
                .any(|(a, b)| {
                    a.name != b.name
                        || a.percent != b.percent
                        || a.charging != b.charging
                        || a.kind_label != b.kind_label
                });
        let theme_changed = st.controls.dark_mode_on != controls.dark_mode_on;
        if changed || theme_changed {
            remember_devices(&mut st.config, controls);
            st.controls = controls.clone();
            sync_caption_theme(self.hwnd, &st.config, controls);
            if st.active_tab == 12 || theme_changed {
                unsafe {
                    let _ = InvalidateRect(self.hwnd, None, false);
                }
            }
        }
    }
    pub fn update_monitor(&self, monitor: &glint_core::MonitorSnapshot) {
        let ptr=unsafe{GetWindowLongPtrW(self.hwnd,GWLP_USERDATA)} as *mut SettingsState;
        if ptr.is_null(){return;}let st=unsafe{&mut*ptr};
        let gpus:Vec<_>=monitor.gpus.iter().map(|g|(g.key.clone(),format!("{} {}",g.kind.label(),g.name))).collect();
        let drives:Vec<_>=monitor.disks.iter().filter_map(|d|glint_core::normalize_drive(&d.mount)).collect();
        if (!gpus.is_empty()&&st.basic_ui.monitor_gpus!=gpus)||(monitor.disk_state.ready()&&st.basic_ui.monitor_drives!=drives) {
            if !gpus.is_empty(){st.basic_ui.monitor_gpus=gpus;}
            if monitor.disk_state.ready(){st.basic_ui.monitor_drives=drives;}
            if st.active_tab==6{unsafe{let _=InvalidateRect(self.hwnd,None,false);}}
        }
    }
    pub fn update_usage(&self, usage: &glint_core::UsageSnapshot) {
        let ptr = unsafe { GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) } as *mut SettingsState;
        if ptr.is_null() {
            return;
        }
        let st = unsafe { &mut *ptr };
        st.basic_ui.usage.snapshots = usage.providers_v2.clone();
        if !st.basic_ui.usage.pricing_loaded {
            st.basic_ui.usage.pricing = if usage.pricing.model_count() > 0 {
                usage.pricing.clone()
            } else {
                crate::usage::pricing::load_pricing_table()
            };
            st.basic_ui.usage.pricing_loaded = true;
        }
        if matches!(st.active_tab, 8 | 15) {
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }
    pub fn update_music_sources(&self,sources:&[glint_core::music::MediaSource]) {
        let ptr=unsafe{GetWindowLongPtrW(self.hwnd,GWLP_USERDATA)} as *mut SettingsState;
        if ptr.is_null(){return;}let st=unsafe{&mut*ptr};
        // Choice indices remain tied to the list the user opened, even if sessions change.
        if st.popup.as_ref().is_some_and(|p|matches!(p.kind,PopupKind::Choice(ChoiceId::Music(_)))){return;}
        if st.basic_ui.music_sources!=sources {st.basic_ui.music_sources=sources.to_vec();
            if st.active_tab==16{unsafe{let _=InvalidateRect(self.hwnd,None,false);}}
        }
    }
}

fn remember_devices(cfg: &mut GlintConfig, controls: &ControlSnapshot) {
    for device in &controls.batteries {
        if !cfg
            .device_prefs
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(&device.name))
        {
            cfg.device_prefs
                .push(glint_core::DevicePref::new_default(&device.name));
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
    render_settings_preview_with_controls(
        rt,
        dwrite,
        config,
        &ControlSnapshot::default(),
        tab,
        0.0,
        w,
        h,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings_preview_with_controls(
    rt: &ID2D1RenderTarget,
    dwrite: &IDWriteFactory,
    config: &GlintConfig,
    controls: &ControlSnapshot,
    tab: usize,
    scroll_y: f32,
    w: f32,
    h: f32,
) -> windows::core::Result<()> {
    render_settings_preview_with_options(rt,dwrite,config,controls,tab,scroll_y,w,h,&SettingsPreviewOptions::default()).map(|_|())
}

#[derive(Debug,Clone,Copy)]
pub enum SettingsPreviewPopup { ThemeColor(usize), ClockColor, GradientColor(usize), WaveColor, DeviceColor(usize,u8), DayBegin, Help,
    MonitorGpu,MonitorFigures(glint_core::CompactMonitorItem),MonitorDrives,MonitorColor(glint_core::MonitorRole),UsageAppTheme(u64) }
#[derive(Debug,Clone,Default)]
pub struct SettingsPreviewOptions {
    pub monitor_gpus:Vec<(String,String)>,pub monitor_drives:Vec<String>,pub open_monitor_readings:Vec<glint_core::CompactMonitorItem>,
    pub monitor_frame_access:Option<String>,
    pub open_pages:Vec<PageKind>,
    pub open_parts:Vec<glint_core::CompactPart>,
    pub advanced:bool,
    pub readability_open:bool,
    pub show_window_rules:bool,
    pub open_rules:Vec<u64>,
    pub displays:Vec<crate::dpi::DisplayInfo>,
    pub reference_display:Option<String>,
    pub theme_draft:Option<glint_core::PanelThemeDocument>,
    pub popup:Option<SettingsPreviewPopup>,
    pub expanded_usage_app:Option<u64>,
}
#[derive(Debug,Clone,Copy)]
pub struct SettingsPreviewReport {pub max_scroll:f32,pub interactive_controls:usize,pub sliders:usize}
/// All expanded sections, displays and popup state come from fixtures. Never opens an
/// HWND, native text editor, file dialog or desktop capture for visual verification.
#[allow(clippy::too_many_arguments)]
pub fn render_settings_preview_with_options(rt:&ID2D1RenderTarget,dwrite:&IDWriteFactory,config:&GlintConfig,controls:&ControlSnapshot,
    tab:usize,scroll_y:f32,w:f32,h:f32,options:&SettingsPreviewOptions)->windows::core::Result<SettingsPreviewReport> {
    let fonts = SettingsFonts::new(dwrite,config)?;
    let mut hits = Vec::new();
    let mut sliders = Vec::new();
    let mut max_scroll = 0.0;
    let mut max_sidebar_scroll = 0.0;
    let mut cfg = config.clone();
    remember_devices(&mut cfg, controls);
    let mut ui=basics::UiState::default();ui.open_pages.extend(&options.open_pages);ui.open_parts.extend(&options.open_parts);
    ui.monitor_gpus=options.monitor_gpus.clone();ui.monitor_drives=options.monitor_drives.clone();ui.monitor_open.extend(&options.open_monitor_readings);
    ui.monitor_frame_access=Some(options.monitor_frame_access.clone().unwrap_or_else(||"未授权".into()));
    ui.advanced=options.advanced;ui.readability_open=options.readability_open;ui.show_rules=options.show_window_rules;ui.open_rules.extend(&options.open_rules);
    ui.displays=options.displays.clone();ui.reference_display=options.reference_display.clone();ui.theme_draft=options.theme_draft.clone();
    ui.usage.ensure_pricing_loaded();
    ui.usage.expanded_app=options.expanded_usage_app;
    paint_core(
        rt,
        &fonts,
        &cfg,
        controls,
        &ui,
        false,
        tab.min(NAV.len() - 1),
        scroll_y,
        0.0,
        None,
        None,
        w,
        h,
        &mut hits,
        &mut sliders,
        &mut max_scroll,
        &mut max_sidebar_scroll,
    );
    if let Some(popup)=options.popup {
        let hit=hits.iter().find(|hit|match popup {
            SettingsPreviewPopup::MonitorGpu=>hit.action==SettingAction::OpenChoice(ChoiceId::Monitor(monitor::Choice::Gpu)),
            SettingsPreviewPopup::MonitorFigures(item)=>hit.action==SettingAction::OpenChoice(ChoiceId::Monitor(monitor::Choice::CompactFigures(item))),
            SettingsPreviewPopup::MonitorDrives=>hit.action==SettingAction::OpenChoice(ChoiceId::Monitor(monitor::Choice::CompactDrives)),
            SettingsPreviewPopup::MonitorColor(role)=>hit.action==SettingAction::Basic(basics::Action::EditColor(basics::ColorTarget::Monitor(role))),
            SettingsPreviewPopup::ThemeColor(i)=>hit.action==SettingAction::Basic(basics::Action::EditColor(basics::ColorTarget::Theme(i))),
            SettingsPreviewPopup::ClockColor=>hit.action==SettingAction::Basic(basics::Action::Choose(basics::Choice::ClockColor,5)),
            SettingsPreviewPopup::GradientColor(i)=>hit.action==SettingAction::Basic(basics::Action::EditColor(basics::ColorTarget::Gradient(i))),
            SettingsPreviewPopup::WaveColor=>hit.action==SettingAction::Basic(basics::Action::EditColor(basics::ColorTarget::Wave)),
            SettingsPreviewPopup::DeviceColor(i,field)=>hit.action==SettingAction::OpenDeviceColor(i,preview_device_color(field)),
            SettingsPreviewPopup::UsageAppTheme(id)=>hit.action==SettingAction::Basic(basics::Action::EditColor(basics::ColorTarget::UsageAppTheme(id))),
            SettingsPreviewPopup::DayBegin=>hit.action==SettingAction::OpenChoice(ChoiceId::Basic(basics::Choice::DayBegin)),
            SettingsPreviewPopup::Help=>matches!(hit.action,SettingAction::ShowHelp(_)),
        }).copied();
        if let Some(hit)=hit {
            let kind=match (popup,hit.action) {
                (SettingsPreviewPopup::MonitorGpu,_)=>PopupKind::Choice(ChoiceId::Monitor(monitor::Choice::Gpu)),
                (SettingsPreviewPopup::MonitorFigures(item),_)=>PopupKind::Choice(ChoiceId::Monitor(monitor::Choice::CompactFigures(item))),
                (SettingsPreviewPopup::MonitorDrives,_)=>PopupKind::Choice(ChoiceId::Monitor(monitor::Choice::CompactDrives)),
                (SettingsPreviewPopup::MonitorColor(role),_)=>PopupKind::ThemeColor(basics::ColorTarget::Monitor(role)),
                (SettingsPreviewPopup::ThemeColor(i),_)=>PopupKind::ThemeColor(basics::ColorTarget::Theme(i)),
                (SettingsPreviewPopup::ClockColor,_)=>PopupKind::ThemeColor(basics::ColorTarget::Clock),
                (SettingsPreviewPopup::GradientColor(i),_)=>PopupKind::ThemeColor(basics::ColorTarget::Gradient(i)),
                (SettingsPreviewPopup::WaveColor,_)=>PopupKind::ThemeColor(basics::ColorTarget::Wave),
                (SettingsPreviewPopup::DeviceColor(i,field),_)=>PopupKind::ThemeColor(basics::ColorTarget::Device(i,preview_device_color(field))),
                (SettingsPreviewPopup::UsageAppTheme(id),_)=>PopupKind::ThemeColor(basics::ColorTarget::UsageAppTheme(id)),
                (SettingsPreviewPopup::DayBegin,_)=>{ui.popup_scroll=basics::chosen_choice_index(basics::Choice::DayBegin,&cfg,&ui).saturating_sub(3);PopupKind::Choice(ChoiceId::Basic(basics::Choice::DayBegin))},
                (_,SettingAction::ShowHelp(text))=>PopupKind::Help(text),_=>unreachable!(),
            };
            paint_core(rt,&fonts,&cfg,controls,&ui,false,tab,scroll_y,0.0,None,Some(Popup{anchor:hit.rect,kind}),w,h,
                &mut hits,&mut sliders,&mut max_scroll,&mut max_sidebar_scroll);
        }
    }
    Ok(SettingsPreviewReport{max_scroll,interactive_controls:hits.len(),sliders:sliders.len()})
}

fn preview_device_color(field:u8)->DeviceColor {
    match field {1=>DeviceColor::Charge,2=>DeviceColor::Warning,3=>DeviceColor::Critical,_=>DeviceColor::Normal}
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
    light: bool,
    locale: String,
}

impl<'a> Canvas<'a> {
    fn new(rt: &'a ID2D1RenderTarget, light: bool, locale: &str) -> Option<Self> {
        let brush = unsafe { rt.CreateSolidColorBrush(&c(0xFFFFFF, 1.0), None).ok()? };
        Some(Self { rt, brush, light, locale: locale.into() })
    }

    fn color(&self, hex: u32, alpha: f32) -> D2D1_COLOR_F {
        let hex = if self.light {
            match hex {
                COL_SURFACE => 0xFCFCFD,
                COL_SIDEBAR => 0xF3F3F5,
                COL_INK1 => 0x202027,
                COL_INK2 => 0x62626F,
                COL_INK3 => 0x6B6B78,
                COL_DIVIDER => 0xE0E0E6,
                COL_ROW_DIV => 0xEDEDF1,
                COL_NAV_SEL => 0xFFFFFF,
                COL_SEG_ON => 0xFFFFFF,
                COL_HOVER => 0xEFF0F4,
                COL_GROUP => 0xF3F3F5,
                COL_SWITCH_OFF => 0x848997,
                COL_TRACK => 0xD3D6DF,
                COL_ACCENT_LT => 0x347BDF,
                0x202026 => 0xFFFFFF,
                _ => hex,
            }
        } else {
            hex
        };
        c(hex, alpha)
    }

    fn set(&self, col: D2D1_COLOR_F) {
        unsafe {
            self.brush.SetColor(&col);
        }
    }

    fn fill_rr(&self, x: f32, y: f32, w: f32, h: f32, r: f32, col: D2D1_COLOR_F) {
        self.set(col);
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.rt.FillRoundedRectangle(&rr, &self.brush);
        }
    }

    fn stroke_rr(&self, x: f32, y: f32, w: f32, h: f32, r: f32, sw: f32, col: D2D1_COLOR_F) {
        self.set(col);
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.rt.DrawRoundedRectangle(&rr, &self.brush, sw, None);
        }
    }

    fn fill_circle(&self, cx: f32, cy: f32, r: f32, col: D2D1_COLOR_F) {
        self.set(col);
        let e = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.rt.FillEllipse(&e, &self.brush);
        }
    }

    fn stroke_circle(&self, cx: f32, cy: f32, r: f32, sw: f32, col: D2D1_COLOR_F) {
        self.set(col);
        let e = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.rt.DrawEllipse(&e, &self.brush, sw, None);
        }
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

    fn clock(&self,fonts:&SettingsFonts,face:&glint_core::clock_face::ClockFace,x:f32,y:f32,scale:f32,colors:&[glint_core::Color4],preferred:&str) {
        use glint_core::clock_face::{ClockMark,clock_gradient};
        for mark in &face.marks {match mark {
            ClockMark::Text{text,font,size,bold,italic,x:dx,y:dy,w,h,opacity}=>{
                let color=clock_gradient(colors,(*dx+*w*0.5)/face.width);
                if let Ok(fmt)=crate::fonts::clock_format(&fonts.factory,font,size*scale,*bold,*italic,preferred){self.text(&fmt,text,x+dx*scale,y+dy*scale,w*scale,h*scale,D2D1_COLOR_F{r:color.r,g:color.g,b:color.b,a:color.a*opacity});}
            },
            ClockMark::Dot{x:dx,y:dy,r,square,opacity}=>{let color=clock_gradient(colors,*dx/face.width);let col=D2D1_COLOR_F{r:color.r,g:color.g,b:color.b,a:color.a*opacity};
                if *square{self.fill_rr(x+(dx-r)*scale,y+(dy-r)*scale,r*2.0*scale,r*2.0*scale,0.0,col);}else{self.fill_circle(x+dx*scale,y+dy*scale,r*scale,col);}},
            ClockMark::Line{x1,y1,x2,y2,width,opacity}=>{let color=clock_gradient(colors,*x1/face.width);self.line(x+x1*scale,y+y1*scale,x+x2*scale,y+y2*scale,width*scale,D2D1_COLOR_F{r:color.r,g:color.g,b:color.b,a:color.a*opacity});},
        }}
    }
    fn text(
        &self,
        fmt: &IDWriteTextFormat,
        s: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        col: D2D1_COLOR_F,
    ) {
        let s=glint_core::locale::label(s,&self.locale);
        self.text_raw(fmt,&s,x,y,w,h,col);
    }

    fn text_raw(&self,fmt:&IDWriteTextFormat,s:&str,x:f32,y:f32,w:f32,h:f32,col:D2D1_COLOR_F) {
        if s.is_empty() {
            return;
        }
        self.set(col);
        let wide: Vec<u16> = s.encode_utf16().collect();
        let rect = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        unsafe {
            self.rt.DrawText(
                &wide,
                fmt,
                &rect,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                Default::default(),
            );
        }
    }

    fn measure(&self, fonts:&SettingsFonts, fmt:&IDWriteTextFormat, text:&str, width:f32)->(f32,f32) {
        let text=glint_core::locale::label(text,&self.locale);self.measure_raw(fonts,fmt,&text,width)
    }
    fn measure_raw(&self, fonts:&SettingsFonts, fmt:&IDWriteTextFormat, text:&str, width:f32)->(f32,f32) {
        let text:Vec<u16>=text.encode_utf16().collect();
        unsafe{let Ok(layout)=fonts.factory.CreateTextLayout(&text,fmt,width.max(1.0),10000.0)else{return (width,18.0);};
            let mut metrics=windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut metrics).is_err(){return (width,18.0);}(metrics.widthIncludingTrailingWhitespace,metrics.height)
        }
    }

    fn nav_icon(&self, kind: u8, x: f32, y: f32, col: D2D1_COLOR_F) {
        let s = 14.0 / 16.0;
        let ln = |a: (f32, f32), b: (f32, f32)| {
            self.line(
                x + a.0 * s,
                y + a.1 * s,
                x + b.0 * s,
                y + b.1 * s,
                1.35,
                col,
            );
        };
        match kind {
            0 => {
                // General sliders
                ln((1.0, 4.5), (15.0, 4.5));
                ln((5.5, 2.0), (5.5, 7.0));
                ln((1.0, 11.5), (15.0, 11.5));
                ln((10.5, 9.0), (10.5, 14.0));
            }
            1 => {
                // Collapsed notch
                self.stroke_rr(x + 1.0, y + 2.5, 12.0, 9.0, 2.0, 1.3, col);
                self.fill_rr(x + 4.5, y + 2.5, 5.0, 3.0, 1.0, col);
            }
            2 => {
                // Expanded corners
                ln((1.5, 5.5), (1.5, 1.5));
                ln((1.5, 1.5), (5.5, 1.5));
                ln((10.5, 1.5), (14.5, 1.5));
                ln((14.5, 1.5), (14.5, 5.5));
                ln((14.5, 10.5), (14.5, 14.5));
                ln((14.5, 14.5), (10.5, 14.5));
                ln((5.5, 14.5), (1.5, 14.5));
                ln((1.5, 14.5), (1.5, 10.5));
            }
            3 => {
                // Theme palette
                self.stroke_circle(x + 7.0, y + 7.0, 5.8, 1.3, col);
                self.fill_circle(x + 5.0, y + 5.5, 1.1, col);
                self.fill_circle(x + 9.0, y + 5.5, 1.1, col);
                self.fill_circle(x + 6.5, y + 9.5, 1.1, col);
            }
            4 => {
                // Hotkeys keyboard
                self.stroke_rr(x + 1.0, y + 3.0, 12.0, 8.5, 2.0, 1.3, col);
                ln((4.0, 10.5), (12.0, 10.5));
            }
            5 => {
                // Control grid
                self.stroke_rr(x + 1.0, y + 1.0, 5.5, 5.5, 1.4, 1.25, col);
                self.stroke_rr(x + 8.0, y + 1.0, 5.0, 3.0, 1.0, 1.25, col);
                self.stroke_rr(x + 8.0, y + 5.5, 5.0, 7.5, 1.4, 1.25, col);
                self.stroke_rr(x + 1.0, y + 8.0, 5.5, 5.0, 1.4, 1.25, col);
            }
            6 => {
                // Monitor pulse
                ln((1.0, 8.5), (4.5, 8.5));
                ln((4.5, 8.5), (6.5, 3.0));
                ln((6.5, 3.0), (9.5, 13.0));
                ln((9.5, 13.0), (11.5, 8.5));
                ln((11.5, 8.5), (15.0, 8.5));
            }
            7 => {
                // Shelf clipboard
                self.stroke_rr(x + 2.5, y + 2.5, 9.0, 10.5, 1.5, 1.3, col);
                self.stroke_rr(x + 5.0, y + 1.0, 4.0, 2.5, 0.8, 1.2, col);
            }
            8 => {
                // Usage bars
                ln((3.0, 13.5), (3.0, 9.0));
                ln((7.5, 13.5), (7.5, 5.5));
                ln((12.0, 13.5), (12.0, 2.5));
            }
            9 => {
                // Agent bot
                self.stroke_rr(x + 1.5, y + 4.0, 11.0, 8.5, 2.0, 1.3, col);
                ln((8.0, 4.0), (8.0, 1.5));
                self.fill_circle(x + 5.0, y + 8.0, 1.0, col);
                self.fill_circle(x + 9.0, y + 8.0, 1.0, col);
            }
            10 => {
                // Music & Assistant sparkle
                ln((8.0, 1.5), (10.0, 6.0));
                ln((10.0, 6.0), (14.5, 8.0));
                ln((14.5, 8.0), (10.0, 10.0));
                ln((10.0, 10.0), (8.0, 14.5));
                ln((8.0, 14.5), (6.0, 10.0));
                ln((6.0, 10.0), (1.5, 8.0));
                ln((1.5, 8.0), (6.0, 6.0));
                ln((6.0, 6.0), (8.0, 1.5));
            }
            12 => {
                self.stroke_rr(x + 1.0, y + 4.0, 11.0, 6.0, 1.5, 1.3, col);
                ln((14.0, 6.0), (14.0, 10.0));
                ln((4.0, 6.0), (4.0, 10.0));
                ln((7.0, 6.0), (7.0, 10.0));
            }
            13 => {
                ln((6.0, 13.0), (6.0, 3.0));
                ln((6.0, 3.0), (14.0, 1.5));
                ln((14.0, 1.5), (14.0, 11.0));
                self.fill_circle(x + 3.4, y + 11.0, 2.2, col);
                self.fill_circle(x + 10.4, y + 9.5, 2.2, col);
            }
            15 => {
                // Model prices tag ($)
                self.stroke_rr(x + 1.5, y + 2.5, 13.0, 11.0, 2.5, 1.25, col);
                ln((8.0, 4.5), (8.0, 11.5));
                ln((5.5, 6.2), (10.5, 6.2));
                ln((5.5, 9.8), (10.5, 9.8));
            }
            _ => {
                // About info circle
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
    controls: &ControlSnapshot,
    basic_ui: &basics::UiState,
    autostart: bool,
    active_tab: usize,
    scroll_y: f32,
    sidebar_scroll_y: f32,
    hovered_pt: Option<(f32, f32)>,
    popup: Option<Popup>,
    w: f32,
    h: f32,
    hits: &mut Vec<HitZone>,
    sliders: &mut Vec<SliderHit>,
    max_scroll_y: &mut f32,
    max_sidebar_scroll_y: &mut f32,
) {
    hits.clear();
    sliders.clear();
    let Some(cv) = Canvas::new(rt, settings_is_light(cfg, controls), &cfg.language) else {
        return;
    };
    let c = |hex, alpha| cv.color(hex, alpha);

    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&c(COL_SURFACE, 1.0)));
    }

    // ==================== 1. LEFT SIDEBAR (BrimDeck #0D0D0F, 196px) ====================
    cv.fill_rr(0.0, 0.0, SIDEBAR_W, h, 0.0, c(COL_SIDEBAR, 1.0));
    cv.line(SIDEBAR_W, 0.0, SIDEBAR_W, h, 1.0, c(COL_DIVIDER, 1.0));

    cv.text(
        &fonts.brand_bold,
        "Glint",
        24.0,
        30.0,
        66.0,
        30.0,
        c(COL_INK1, 1.0),
    );
    cv.fill_circle(84.0, 34.0, 3.0, c(COL_CORAL, 1.0));
    cv.fill_rr(25.0, 64.0, 30.0, 1.0, 0.5, c(COL_INK3, 0.65));

    // Clipped Sidebar nav list (tight spacing so all 7 groups / 12 items fit cleanly in 680px)
    let nav_clip = D2D_RECT_F {
        left: 0.0,
        top: NAV_TOP,
        right: SIDEBAR_W - 1.0,
        bottom: h,
    };
    unsafe {
        rt.PushAxisAlignedClip(&nav_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }
    let mut ny = NAV_TOP - sidebar_scroll_y;
    for (idx, item) in NAV.iter().enumerate() {
        if let Some(grp) = item.group_header {
            if idx > 0 {
                ny += 24.0;
            }
            cv.text(
                &fonts.group_hdr,
                grp,
                22.0,
                ny,
                SIDEBAR_W - 32.0,
                16.0,
                c(COL_INK3, 1.0),
            );
            ny += 24.0;
        }
        let r = RectF::new(12.0, ny, SIDEBAR_W - 24.0, 34.0);
        let sel = item.page == active_tab;
        let hov = hovered_pt.is_some_and(|(px, py)| py >= NAV_TOP && r.contains(px, py));
        if sel {
            cv.fill_rr(r.x, r.y, r.w, r.h, 7.0, c(COL_NAV_SEL, 1.0));
            cv.fill_rr(r.x + 2.0, r.y + 9.0, 3.0, 16.0, 1.5, c(COL_ACCENT, 1.0));
        } else if hov {
            cv.fill_rr(r.x, r.y, r.w, r.h, 7.0, c(COL_HOVER, 1.0));
        }
        let ink = if sel {
            c(COL_INK1, 1.0)
        } else {
            c(COL_INK2, 1.0)
        };
        cv.nav_icon(item.icon_kind, r.x + 10.0, r.y + 10.0, ink);
        cv.text(
            &fonts.body,
            item.title,
            r.x + 33.0,
            r.y,
            r.w - 38.0,
            r.h,
            ink,
        );
        hits.push(HitZone {
            rect: r,
            action: SettingAction::SelectTab(item.page),
            in_sidebar: true,
        });
        ny += 38.0;
    }
    *max_sidebar_scroll_y = (ny + sidebar_scroll_y + 12.0 - h).max(0.0);
    unsafe {
        rt.PopAxisAlignedClip();
    }

    // ==================== 2. RIGHT SCROLLABLE CONTENT AREA ====================
    let room_w = (w - SIDEBAR_W - 72.0).max(200.0);
    let content_w = room_w.min(850.0);
    let content_x = SIDEBAR_W + 36.0 + (room_w - content_w) * 0.5;
    let content_clip = D2D_RECT_F {
        left: SIDEBAR_W + 1.0,
        top: 0.0,
        right: w,
        bottom: h,
    };
    unsafe {
        rt.PushAxisAlignedClip(&content_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }

    let mut y = 34.0 - scroll_y;

    // Measure the localized reset label rather than clipping English into a Chinese-sized link.
    let reset_w=(cv.measure(fonts,&fonts.small_center,"恢复默认",content_w).0+16.0).max(76.0).min(content_w*0.4);
    // Page Heading + top-right "恢复默认" link button (matching BrimDeck SettingsWindow.cs L359!)
    cv.text(
        &fonts.page_title,
        page_title(active_tab),
        content_x,
        y,
        content_w - reset_w - 14.0,
        34.0,
        c(COL_INK1, 1.0),
    );
    if !matches!(active_tab, 10 | 11 | 14 | 15) {
        let reset_r = RectF::new(content_x + content_w - reset_w, y + 4.0, reset_w, 26.0);
        let reset_hov = hovered_pt.is_some_and(|(px, py)| reset_r.contains(px, py));
        if reset_hov {
            cv.fill_rr(
                reset_r.x,
                reset_r.y,
                reset_r.w,
                reset_r.h,
                6.0,
                c(COL_HOVER, 1.0),
            );
        }
        cv.text(
            &fonts.small_center,
            "恢复默认",
            reset_r.x,
            reset_r.y,
            reset_r.w,
            reset_r.h,
            if reset_hov {
                c(COL_INK1, 1.0)
            } else {
                c(COL_INK2, 1.0)
            },
        );
        hits.push(HitZone {
            rect: reset_r,
            action: SettingAction::ResetDefaults,
            in_sidebar: false,
        });
    }
    y += 54.0;

    // Helper closures for BrimDeck-style grouped cards + rows
    let draw_section = |y: &mut f32, title: &str| {
        cv.text(
            &fonts.section,
            title,
            content_x,
            *y,
            content_w,
            18.0,
            c(COL_INK2, 1.0),
        );
        *y += 24.0;
    };

    let draw_group = |y: &mut f32,
                      hits: &mut Vec<HitZone>,
                      sliders: &mut Vec<SliderHit>,
                      rows: &[GroupRow<'_>]| {
        let mut row_y=*y;
        cv.line(
            content_x,
            *y,
            content_x + content_w,
            *y,
            1.0,
            c(COL_DIVIDER, 1.0),
        );

        for (i, row) in rows.iter().enumerate() {
            let ry = row_y;
            let alpha = if row.enabled {1.0} else {0.4};
            let disclosure_w=if row.disclosure.is_some(){30.0}else{0.0};
            let available=(content_w-150.0-disclosure_w).max(120.0);
            let color_dots=match row.ctrl{RowCtrl::Colors(source)=>Some(colors::dots(source,cfg,basic_ui)),RowCtrl::AgentSource(provider)=>Some(colors::dots(colors::ColorSource::Target(basics::ColorTarget::Agent(provider)),cfg,basic_ui)),_=>None};
            let color_layout=color_dots.as_ref().map(|dots|colors::layout(dots,available));
            let segment_options=match row.ctrl {
                RowCtrl::Segments{items,active_idx}=>Some(segments::Options::fixed(items,active_idx,&cfg.language)),
                RowCtrl::Choice{id,..}=>segments::Options::choice(id,cfg,basic_ui),
                _=>None,
            };
            let segment_layout=segment_options.as_ref().and_then(|options|{
                let widths:Vec<_>=options.items.iter().map(|(s,_)|cv.measure_raw(fonts,&fonts.small_center,s,1000.0).0).collect();
                segments::layout(&widths,available,matches!(row.ctrl,RowCtrl::Segments{..}))
            });
            let control_w=match row.ctrl {
                RowCtrl::Toggle{..}=>38.0,RowCtrl::AgentSource(_)=>96.0,
                RowCtrl::Slider{..}=>(content_w*0.58).max(218.0).min(available),
                RowCtrl::Segments{..}=>segment_layout.as_ref().map_or(0.0,|l|l.width),
                RowCtrl::Button{label,action,..}=>if matches!(action,SettingAction::Basic(basics::Action::EditHotkey(_))){200.0_f32.min(available)}else{(cv.measure(fonts,&fonts.small_center,label,1000.0).0+24.0).clamp(100.0,available.min(240.0))},
                RowCtrl::Choice{width,..}=>segment_layout.as_ref().map_or(width.min(available),|l|l.width),
                RowCtrl::Value(_)|RowCtrl::LiteralValue(_)=>(content_w*0.68).min(available),
                RowCtrl::Profile{..}=>140.0,
                RowCtrl::Colors(_)=>color_layout.as_ref().unwrap().width,
            };
            let control_x=content_x+content_w-disclosure_w-control_w;
            let label_x=content_x+if row.grip.is_some(){28.0}else{0.0};
            let label_w=(control_x-label_x-12.0-if row.help.is_some(){24.0}else{0.0}).max(60.0);
            let literal_title=matches!(row.ctrl,RowCtrl::AgentSource(_)|RowCtrl::Profile{..}|RowCtrl::Button{action:SettingAction::Basic(basics::Action::ChooseOwnTheme(_)|basics::Action::RemoveDisplay(_)),..}|
                RowCtrl::Toggle{action:SettingAction::Basic(basics::Action::ToggleAvoidApp(_)|basics::Action::ToggleProfileRule(_)),..}|
                RowCtrl::Choice{id:ChoiceId::Basic(basics::Choice::RuleDisplay(..)),..});
            let title=if literal_title{std::borrow::Cow::Borrowed(row.title)}else{glint_core::locale::label(row.title,&cfg.language)};
            // Draw and measure the same weight/size; otherwise the help glyph overlaps bold labels.
            let title_font=if matches!(row.title,"界面字体"|"字体应用到设置窗口"){&fonts.plain_body}
                else if row.sub.is_empty(){&fonts.body_bold_wrap}else{&fonts.body_wrap};
            let (title_w,title_h)=cv.measure_raw(fonts,title_font,&title,label_w);
            let mut row_h=(title_h+16.0).max(44.0);
            if !row.sub.is_empty(){row_h=row_h.max(title_h+cv.measure(fonts,&fonts.body_wrap,row.sub,label_w).1+16.0);}
            if let RowCtrl::Value(val)=row.ctrl {row_h=row_h.max(cv.measure(fonts,&fonts.body_wrap,val,control_w).1+16.0);}
            if let RowCtrl::LiteralValue(val)=row.ctrl {row_h=row_h.max(cv.measure_raw(fonts,&fonts.body_wrap,val,control_w).1+16.0);}
            if let Some(layout)=&color_layout{row_h=row_h.max(layout.height+4.0);}
            row_y+=row_h;
            let hit_start = hits.len();
            let slider_start = sliders.len();
            if i > 0 {
                cv.line(
                    content_x,
                    ry,
                    content_x + content_w,
                    ry,
                    1.0,
                    c(COL_ROW_DIV, 1.0),
                );
            }
            if let Some(action) = row.grip {
                draw_grip(&cv, content_x + 6.0, ry + (row_h-14.0)*0.5);
                hits.push(HitZone {
                    rect: RectF::new(content_x, ry, 24.0, row_h),
                    action,
                    in_sidebar: false,
                });
            }

            // Title & optional subtitle
            if row.sub.is_empty() {
                cv.text_raw(
                    title_font,
                    &title,
                    label_x,
                    if title_h>20.0{ry+(row_h-title_h)*0.5}else{ry},
                    label_w,
                    if title_h>20.0{title_h}else{row_h},
                    c(COL_INK1, alpha),
                );
            } else {
                cv.text_raw(
                    title_font,
                    &title,
                    label_x,
                    ry + 3.0,
                    label_w,
                    title_h+2.0,
                    c(COL_INK1, 1.0),
                );
                cv.text(
                    &fonts.small,
                    row.sub,
                    label_x,
                    ry + title_h+7.0,
                    label_w,
                    row_h-title_h-7.0,
                    c(COL_INK3, 1.0),
                );
            }

            match row.ctrl {
                RowCtrl::AgentSource(provider)=>{
                    let action=match provider{glint_core::AgentProvider::Codex=>SettingAction::ToggleAgentCodex,glint_core::AgentProvider::Claude=>SettingAction::ToggleAgentClaude,glint_core::AgentProvider::Dsh=>SettingAction::ToggleAgentDsh,glint_core::AgentProvider::Antigravity=>SettingAction::ToggleAgentAntigravity};
                    draw_toggle(&cv,RectF::new(control_x,ry+(row_h-22.0)*0.5,38.0,22.0),cfg.watches_agent(provider));
                    hits.push(HitZone{rect:RectF::new(label_x,ry,control_x+44.0-label_x,row_h),action,in_sidebar:false});
                    let layout=color_layout.as_ref().unwrap();colors::paint(&cv,color_dots.as_ref().unwrap(),layout,content_x+content_w-layout.width,ry+(row_h-layout.height)*0.5,hovered_pt,alpha,hits);
                }
                RowCtrl::Toggle { on, action } => {
                    let sx = content_x + content_w - 38.0 - if row.disclosure.is_some(){30.0}else{0.0};
                    let sy = ry + (row_h - 22.0) * 0.5;
                    draw_toggle(&cv, RectF::new(sx, sy, 38.0, 22.0), on);
                    hits.push(HitZone {
                        rect: if row.disclosure.is_some(){RectF::new(sx-5.0,ry,48.0,row_h)}else{RectF::new(label_x, ry, content_x + content_w - label_x, row_h)},
                        action,
                        in_sidebar: false,
                    });
                }
                RowCtrl::Slider {
                    val,
                    min,
                    max,
                    step,
                    unit,
                    id,
                } => {
                    let number_w = 124.0;
                    let tx = control_x;
                    let track_w = (control_w - number_w - 18.0).max(40.0);
                    let ty = ry + row_h * 0.5;
                    let frac = ((val - min) / (max - min).max(f32::EPSILON)).clamp(0.0, 1.0);
                    cv.fill_rr(tx, ty - 1.5, track_w, 3.0, 1.5, c(COL_TRACK, 1.0));
                    cv.fill_rr(
                        tx,
                        ty - 1.5,
                        (track_w * frac).max(1.0),
                        3.0,
                        1.5,
                        c(COL_ACCENT_LT, 1.0),
                    );
                    cv.fill_circle(tx + track_w * frac, ty, 7.0, c(0xF5F6FA, 1.0));
                    cv.stroke_circle(tx + track_w * frac, ty, 7.0, 0.6, c(0xB6BCC6, 1.0));
                    let nx = content_x + content_w - number_w-disclosure_w;
                    let num_y=ry+(row_h-28.0)*0.5;
                    cv.fill_rr(nx, num_y, number_w, 28.0, 6.0, c(0x202026, 1.0));
                    cv.stroke_rr(
                        nx + 0.5,
                        num_y + 0.5,
                        number_w - 1.0,
                        27.0,
                        5.5,
                        0.8,
                        c(COL_SWITCH_OFF, 0.8),
                    );
                    let unit=glint_core::locale::label(unit,&cfg.language);
                    let lbl = if step < 1.0 {format!("{val:.2} {unit}")} else {format!("{val:.0} {unit}")};
                    cv.text_raw(
                        &fonts.small_center,
                        &lbl,
                        nx,
                        num_y,
                        number_w - 44.0,
                        28.0,
                        c(COL_INK2, 1.0),
                    );
                    hits.push(HitZone {rect:RectF::new(nx,num_y,number_w-44.0,28.0),
                        action:SettingAction::BeginNumberEdit(id),in_sidebar:false});
                    for (j, (symbol, amount)) in [("−", -step), ("+", step)].into_iter().enumerate()
                    {
                        let br = RectF::new(
                            nx + number_w - 44.0 + j as f32 * 22.0,
                            num_y,
                            22.0,
                            28.0,
                        );
                        cv.text(
                            &fonts.small_center,
                            symbol,
                            br.x,
                            br.y,
                            br.w,
                            br.h,
                            c(COL_INK2, 1.0),
                        );
                        hits.push(HitZone {
                            rect: br,
                            action: slider_action(id, (val + amount).clamp(min, max)),
                            in_sidebar: false,
                        });
                    }
                    sliders.push(SliderHit {
                        rect: RectF::new(tx - 8.0, ry + 6.0, track_w + 16.0, row_h - 12.0),
                        min,
                        max,
                        step,
                        kind: id,
                    });
                }
                RowCtrl::Segments { .. } => {
                    if let (Some(options),Some(layout))=(&segment_options,&segment_layout){
                        segments::paint(&cv,fonts,options,layout,RectF::new(control_x,ry+(row_h-32.0)*0.5,control_w,32.0),hovered_pt,alpha,hits);
                    }
                }
                RowCtrl::Button {
                    label,
                    action,
                    primary,
                } => {
                    let br = RectF::new(control_x, ry + (row_h-28.0)*0.5, control_w, 28.0);
                    let bhov = hovered_pt.is_some_and(|(px, py)| br.contains(px, py));
                    let fill = if primary {
                        if bhov {
                            c(0x1964C7, 1.0)
                        } else {
                            c(COL_ACCENT, 1.0)
                        }
                    } else if bhov {
                        c(COL_HOVER, 1.0)
                    } else {
                        c(0x202026, 1.0)
                    };
                    cv.fill_rr(br.x, br.y, br.w, br.h, 6.0, fill);
                    if !primary {
                        cv.stroke_rr(
                            br.x + 0.5,
                            br.y + 0.5,
                            br.w - 1.0,
                            br.h - 1.0,
                            5.5,
                            0.9,
                            c(COL_DIVIDER, 1.0),
                        );
                    }
                    cv.text(
                        &fonts.small_center,
                        label,
                        br.x,
                        br.y,
                        br.w,
                        br.h,
                        c(COL_INK1, 1.0),
                    );
                    hits.push(HitZone {
                        rect: br,
                        action,
                        in_sidebar: false,
                    });
                }
                RowCtrl::Value(val)|RowCtrl::LiteralValue(val) => {
                    let val=if matches!(row.ctrl,RowCtrl::LiteralValue(_)){std::borrow::Cow::Borrowed(val)}else{glint_core::locale::label(val,&cfg.language)};
                    cv.text_raw(
                        if row.title=="字体预览"{&fonts.sample}else if cv.measure_raw(fonts,&fonts.body_wrap,&val,control_w).1<=20.0{&fonts.body_right}else{&fonts.body_wrap},
                        &val,
                        control_x,
                        ry+8.0,
                        control_w,
                        row_h-16.0,
                        c(COL_INK2, 1.0),
                    );
                }
                RowCtrl::Choice { label, id, .. } => {
                    if let (Some(options),Some(layout))=(&segment_options,&segment_layout){
                        segments::paint(&cv,fonts,options,layout,RectF::new(control_x,ry+(row_h-32.0)*0.5,control_w,32.0),hovered_pt,alpha,hits);
                    }else{
                    let literal=if let ChoiceId::Basic(id)=id{basics::choice_is_literal(id,cfg,basic_ui,basics::chosen_choice_index(id,cfg,basic_ui))}else{false};
                    let label=if literal{std::borrow::Cow::Borrowed(label)}else{glint_core::locale::label(label,&cfg.language)};
                    let br = RectF::new(control_x, ry + (row_h-28.0)*0.5, control_w, 28.0);
                    cv.fill_rr(br.x, br.y, br.w, br.h, 6.0, c(0x202026, 1.0));
                    cv.stroke_rr(
                        br.x + 0.5,
                        br.y + 0.5,
                        br.w - 1.0,
                        br.h - 1.0,
                        5.5,
                        0.8,
                        c(COL_SWITCH_OFF, 0.8),
                    );
                    cv.text_raw(
                        if row.title=="界面字体"{&fonts.plain_right}else{&fonts.small},
                        &label,
                        br.x + 10.0,
                        br.y,
                        br.w - 34.0,
                        br.h,
                        c(COL_INK1, 1.0),
                    );
                    cv.line(
                        br.x + br.w - 19.0,
                        br.y + 12.0,
                        br.x + br.w - 15.0,
                        br.y + 16.0,
                        1.0,
                        c(COL_INK2, 1.0),
                    );
                    cv.line(
                        br.x + br.w - 15.0,
                        br.y + 16.0,
                        br.x + br.w - 11.0,
                        br.y + 12.0,
                        1.0,
                        c(COL_INK2, 1.0),
                    );
                    hits.push(HitZone {
                        rect: br,
                        action: SettingAction::OpenChoice(id),
                        in_sidebar: false,
                    });
                    }
                }
                RowCtrl::Profile{index,current}=>{
                    hits.push(HitZone{rect:RectF::new(label_x,ry,label_w,row_h),action:SettingAction::Basic(basics::Action::RenameProfile(index)),in_sidebar:false});
                    let r=RectF::new(control_x,ry+(row_h-28.0)*0.5,100.0,28.0);
                    cv.text(&fonts.small_center,if current{"使用中"}else{"使用"},r.x,r.y,r.w,r.h,cv.color(COL_ACCENT_LT,1.0));
                    if !current{cv.stroke_rr(r.x+0.5,r.y+0.5,r.w-1.0,r.h-1.0,5.5,0.8,cv.color(COL_DIVIDER,1.0));
                        hits.push(HitZone{rect:r,action:SettingAction::Basic(basics::Action::ActivateProfile(index)),in_sidebar:false});}
                    let r=RectF::new(control_x+110.0,ry+(row_h-28.0)*0.5,28.0,28.0);
                    for i in 0..3{cv.fill_circle(r.x+8.0+i as f32*6.0,r.y+14.0,1.2,cv.color(COL_INK2,1.0));}
                    hits.push(HitZone{rect:r,action:SettingAction::OpenChoice(ChoiceId::Basic(basics::Choice::ProfileActions(index))),in_sidebar:false});
                }
                RowCtrl::Colors(_)=>{
                    let layout=color_layout.as_ref().unwrap();
                    colors::paint(&cv,color_dots.as_ref().unwrap(),layout,control_x,ry+(row_h-layout.height)*0.5,hovered_pt,alpha,hits);
                }
            }
            if let Some(action)=row.disclosure {
                let r=RectF::new(content_x+content_w-24.0,ry+(row_h-24.0)*0.5,24.0,24.0);
                let remove=matches!(action,SettingAction::Basic(basics::Action::ClearHotkey(_)|basics::Action::RemoveProfile(_)|basics::Action::RemoveTheme(_)|basics::Action::RemoveApp(..)));
                let open=match action {SettingAction::Basic(basics::Action::ExpandPage(page))=>basic_ui.open_pages.contains(&page),SettingAction::Basic(basics::Action::ExpandPart(part))=>basic_ui.open_parts.contains(&part),SettingAction::Basic(basics::Action::ExpandRule(id))=>basic_ui.open_rules.contains(&id),_=>false};
                if remove {cv.line(r.x+8.0,r.y+8.0,r.x+16.0,r.y+16.0,1.2,c(COL_INK2,alpha));cv.line(r.x+8.0,r.y+16.0,r.x+16.0,r.y+8.0,1.2,c(COL_INK2,alpha));}
                else {let (a,b)=if open{(15.0,9.0)}else{(9.0,15.0)};cv.line(r.x+7.0,r.y+a,r.x+12.0,r.y+b,1.2,c(COL_INK2,alpha));cv.line(r.x+12.0,r.y+b,r.x+17.0,r.y+a,1.2,c(COL_INK2,alpha));}
                hits.push(HitZone{rect:r,action,in_sidebar:false});
                if matches!(row.ctrl,RowCtrl::Toggle{..}) && !remove {
                    hits.push(HitZone{rect:RectF::new(label_x,ry,(control_x-label_x-6.0).max(50.0),row_h),action,in_sidebar:false});
                }
            }
            if !row.enabled {hits.truncate(hit_start);sliders.truncate(slider_start);}
            if let Some(help) = row.help {
                let r=RectF::new(label_x+title_w.min(label_w)+4.0,ry+(row_h-20.0)*0.5,20.0,20.0);
                cv.stroke_circle(r.x+10.0,r.y+10.0,7.0,0.8,c(COL_INK3,alpha));
                cv.text(&fonts.small_center,"?",r.x,r.y,r.w,r.h,c(COL_INK3,alpha));
                hits.push(HitZone{rect:r,action:SettingAction::ShowHelp(help),in_sidebar:false});
            }
        }
        *y = row_y + 28.0;
    };

    // ==================== RENDER ACTIVE PAGE ====================
    if !basics::paint_page(&cv,fonts,cfg,controls,basic_ui,autostart,active_tab,
        content_x,content_w,&mut y,hits,sliders,&draw_section,&draw_group) {
    match active_tab {
        5 => {
            draw_section(&mut y, "磁贴");
            let rows: Vec<_> = cfg
                .control_tiles
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    GroupRow::toggle(
                        p.kind.label(),
                        "",
                        p.visible,
                        SettingAction::ToggleTile(p.kind),
                    )
                    .draggable(SettingAction::BeginListDrag(ListKind::Tiles, i))
                })
                .collect();
            draw_group(&mut y, hits, sliders, &rows);
            draw_section(&mut y, "保持唤醒");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[GroupRow::choice(
                    "默认唤醒时长",
                    awake_label(cfg.keep_awake_minutes),
                    ChoiceId::KeepAwake,
                    170.0,
                )],
            );
        }
        12 => {
            draw_section(&mut y, "收起时");
            draw_device_preview(
                &cv,
                fonts,
                cfg,
                controls,
                RectF::new(content_x, y, content_w, 96.0),
            );
            y += 108.0;
            draw_group(
                &mut y,
                hits,
                sliders,
                &[GroupRow::toggle(
                    "显示数字",
                    "",
                    cfg.device_show_figures,
                    SettingAction::ToggleDeviceFigures,
                ),GroupRow::toggle("连接时提示","新设备连接时短暂显示电量",cfg.device_connect_notice,SettingAction::Music(music::Action::Toggle(music::Flag::ConnectNotice)))],
            );
            draw_section(&mut y, "电量阈值");
            let warn = format!("{}%", cfg.device_warn_pct);
            let critical = format!("{}%", cfg.device_low_pct);
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::choice("预警阈值", &warn, ChoiceId::Warning, 110.0),
                    GroupRow::choice("告警阈值", &critical, ChoiceId::Critical, 110.0),
                ],
            );
            draw_section(&mut y, "设备");
            draw_device_table(
                &cv, fonts, cfg, controls, content_x, content_w, &mut y, hits, hovered_pt, popup,
            );
            draw_group(
                &mut y,
                hits,
                sliders,
                &[GroupRow::button(
                    "蓝牙与设备",
                    "",
                    "打开系统设置",
                    SettingAction::OpenBluetoothSettings,
                    false,
                )],
            );
        }
        6 => {
            monitor::render(cfg,basic_ui,&mut y,hits,sliders,&draw_section,&draw_group);
        }
        7 => {
            // 中转站（剪贴板与文件中转）
            draw_section(&mut y, "剪贴板历史");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::toggle(
                        "记录剪贴板历史",
                        "自动记录复制的文本、链接、代码、色值与截图（仅保存在本机）",
                        cfg.clipboard_record,
                        SettingAction::ToggleClipRecord,
                    ),
                    GroupRow::toggle(
                        "单击自动粘贴 (Ctrl+V)",
                        "点击条目后自动回填并粘贴到原前台窗口",
                        cfg.clipboard_auto_paste,
                        SettingAction::ToggleClipAutoPaste,
                    ),
                    GroupRow::slider(
                        "最大保留条数",
                        "超出后自动清理最早的非常用与未分类记录",
                        cfg.clipboard_max_items as f32,
                        12.0,
                        100.0,
                        4.0,
                        " 条",
                        SliderId::ClipMaxItems,
                    ),
                ],
            );
            draw_section(&mut y, "LocalSend 局域网互传");
            let save_folder_text = crate::localsend::resolve_save_folder(&cfg.localsend_folder)
                .to_string_lossy()
                .into_owned();
            let mut ls_rows = vec![
                GroupRow::toggle(
                    "启动时自动开启 LocalSend 监听",
                    "UDP 224.0.0.167:53317 · HTTPS/HTTP v2.1 局域网直传",
                    cfg.localsend_auto_start,
                    SettingAction::ToggleLocalSendAuto,
                ),
                GroupRow::button(
                    "接收文件保存目录",
                    &save_folder_text,
                    "选择目录…",
                    SettingAction::ChooseLocalSendFolder,
                    false,
                ),
                GroupRow::button(
                    "打开接收目录",
                    "查看通过 LocalSend 收到的文件",
                    "打开目录",
                    SettingAction::OpenDownloadsFolder,
                    false,
                ),
            ];
            if !cfg.localsend_folder.trim().is_empty() {
                ls_rows.push(GroupRow::button(
                    "恢复默认接收目录",
                    "还原为系统下载文件夹",
                    "恢复默认",
                    SettingAction::ResetLocalSendFolder,
                    false,
                ));
            }
            draw_group(&mut y, hits, sliders, &ls_rows);
        }
        8 => {
            usage::render_quotas_page(
                &cv,
                fonts,
                cfg,
                basic_ui,
                content_x,
                content_w,
                hovered_pt,
                &mut y,
                hits,
                sliders,
                &draw_section,
                &draw_group,
            );
        }
        15 => {
            usage::render_pricing_page(
                &cv,
                fonts,
                cfg,
                basic_ui,
                content_x,
                content_w,
                hovered_pt,
                &mut y,
                hits,
            );
        }
        10 => {
            draw_section(&mut y, "小助手");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::value("当前状态", "页面占位，功能暂未接入"),
                    GroupRow::value("快捷入口", "Alt + A"),
                ],
            );
        }
        13 | 16 | 17 => music::render(cfg,basic_ui,active_tab,&mut y,hits,sliders,&draw_section,&draw_group),
        _ => {
            // 关于 Glint
            draw_section(&mut y, "应用信息");
            draw_group(
                &mut y,
                hits,
                sliders,
                &[
                    GroupRow::value(
                        "版本",
                        concat!("Glint 浮光 v", env!("CARGO_PKG_VERSION"), " (Rust Native)"),
                    ),
                    GroupRow::value(
                        "渲染引擎",
                        "Win32 + DirectComposition + D3D11 HLSL + Direct2D",
                    ),
                    GroupRow::value("设置窗生命周期", "按需创建 · 关闭即彻底销毁释放内存"),
                    GroupRow::button(
                        "本地数据与配置目录",
                        "config.json / shelf.json / glint.log",
                        "打开目录",
                        SettingAction::OpenDataFolder,
                        false,
                    ),
                    GroupRow::button(
                        "恢复全部默认设置",
                        "将所有选项重置为出厂推荐值",
                        "恢复默认",
                        SettingAction::ResetDefaults,
                        true,
                    ),
                ],
            );
        }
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
    }
    if let Some(popup) = popup {
        draw_popup(&cv, fonts, cfg, basic_ui, popup, hovered_pt, w, h, hits);
    }
    if basic_ui.edit.is_none(){colors::hover_hint(&cv,fonts,cfg,basic_ui,hovered_pt,w,h,hits);}
    if let Some(edit)=&basic_ui.edit {
        let r=basics::edit_rect(edit,hits).unwrap_or(edit.rect);
        cv.fill_rr(r.x,r.y,r.w,r.h,5.0,c(0x202026,1.0));
        cv.stroke_rr(r.x+0.5,r.y+0.5,r.w-1.0,r.h-1.0,4.5,1.5,c(COL_ACCENT_LT,1.0));
        let label=if matches!(edit.target,basics::EditTarget::Hotkey(_)){if edit.text.is_empty(){"请按快捷键…"}else{edit.text.as_str()}}else{edit.text.as_str()};
        if matches!(edit.target,basics::EditTarget::Hotkey(_)) {
            cv.text(&fonts.small,label,r.x+6.0,r.y,r.w-12.0,r.h,c(COL_INK1,1.0));
        } else {
            cv.text_raw(&fonts.small,label,r.x+6.0,r.y,r.w-12.0,r.h,c(COL_INK1,1.0));
        }
    }
    if !basic_ui.status.is_empty() {
        cv.fill_rr(SIDEBAR_W+12.0,h-48.0,w-SIDEBAR_W-24.0,38.0,7.0,c(0x202026,1.0));
        cv.text(&fonts.small,&basic_ui.status,SIDEBAR_W+24.0,h-48.0,w-SIDEBAR_W-48.0,38.0,c(COL_ACCENT_LT,1.0));
    }
    unsafe {
        let _ = rt.EndDraw(None, None);
    }
}

fn draw_grip(cv: &Canvas<'_>, x: f32, y: f32) {
    for row in 0..3 {
        for col in 0..2 {
            cv.fill_circle(
                x + col as f32 * 4.5,
                y + row as f32 * 4.5,
                1.1,
                cv.color(COL_INK3, 0.75),
            );
        }
    }
}

fn draw_toggle(cv: &Canvas<'_>, r: RectF, on: bool) {
    cv.fill_rr(
        r.x,
        r.y,
        r.w,
        r.h,
        r.h * 0.5,
        cv.color(if on { COL_ACCENT } else { COL_SWITCH_OFF }, 1.0),
    );
    cv.fill_circle(
        r.x + if on { r.w - r.h * 0.5 } else { r.h * 0.5 },
        r.y + r.h * 0.5,
        r.h * 0.5 - 2.0,
        c(0xFFFFFF, 1.0),
    );
}

fn draw_battery_ring(
    cv: &Canvas<'_>,
    cx: f32,
    cy: f32,
    radius: f32,
    fraction: f32,
    ink: u32,
    alpha: f32,
) {
    cv.stroke_circle(cx, cy, radius, 2.4, cv.color(COL_TRACK, alpha));
    let count = (fraction.clamp(0.0, 1.0) * 80.0).round() as usize;
    for i in 0..count {
        let a = i as f32 / 80.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let b = (i + 1) as f32 / 80.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        cv.line(
            cx + a.cos() * radius,
            cy + a.sin() * radius,
            cx + b.cos() * radius,
            cy + b.sin() * radius,
            2.4,
            c(ink, alpha),
        );
    }
}

fn draw_device_icon(cv: &Canvas<'_>, kind: DeviceKind, cx: f32, cy: f32, alpha: f32) {
    let ink = cv.color(COL_INK1, alpha);
    match kind {
        DeviceKind::Mouse => {
            cv.stroke_rr(cx - 4.8, cy - 7.0, 9.6, 14.0, 4.8, 1.3, ink);
            cv.line(cx, cy - 6.5, cx, cy - 0.8, 1.3, ink);
            cv.line(cx - 4.6, cy - 0.8, cx + 4.6, cy - 0.8, 1.1, ink);
        }
        DeviceKind::Headphones => {
            cv.stroke_circle(cx, cy, 6.0, 1.6, ink);
            cv.fill_rr(cx - 8.0, cy - 2.0, 4.0, 7.0, 2.0, ink);
            cv.fill_rr(cx + 4.0, cy - 2.0, 4.0, 7.0, 2.0, ink);
            cv.fill_rr(
                cx - 3.5,
                cy + 1.0,
                7.0,
                7.0,
                0.0,
                cv.color(COL_SURFACE, 1.0),
            );
        }
        DeviceKind::Keyboard => {
            cv.stroke_rr(cx - 8.0, cy - 4.5, 16.0, 9.0, 2.0, 1.2, ink);
            for i in 0..4 {
                cv.fill_circle(cx - 5.0 + i as f32 * 3.3, cy - 1.5, 0.6, ink);
            }
            cv.line(cx - 4.5, cy + 2.0, cx + 4.5, cy + 2.0, 1.0, ink);
        }
        DeviceKind::Speaker => {
            cv.stroke_rr(cx - 5.5, cy - 7.0, 11.0, 14.0, 2.2, 1.3, ink);
            cv.fill_circle(cx, cy - 3.2, 1.5, ink);
            cv.stroke_circle(cx, cy + 2.2, 2.8, 1.3, ink);
        }
        _ => {
            cv.stroke_rr(cx - 7.0, cy - 5.5, 14.0, 9.0, 1.5, 1.2, ink);
            cv.line(cx - 9.0, cy + 5.5, cx + 9.0, cy + 5.5, 1.5, ink);
        }
    }
}

fn draw_device_preview(
    cv: &Canvas<'_>,
    fonts: &SettingsFonts,
    cfg: &GlintConfig,
    controls: &ControlSnapshot,
    r: RectF,
) {
    cv.fill_rr(r.x, r.y, r.w, r.h, 8.0, cv.color(COL_HOVER, 1.0));
    cv.stroke_rr(
        r.x + 0.5,
        r.y + 0.5,
        r.w - 1.0,
        r.h - 1.0,
        7.5,
        0.8,
        cv.color(COL_DIVIDER, 1.0),
    );
    let devices: Vec<_> = cfg
        .visible_batteries(&controls.batteries, true)
        .into_iter()
        .take(4)
        .collect();
    if devices.is_empty() {
        cv.text(
            &fonts.small_center,
            "没有要显示的设备",
            r.x,
            r.y,
            r.w,
            r.h,
            cv.color(COL_INK2, 1.0),
        );
        return;
    }
    let slot = if cfg.device_show_figures { 76.0 } else { 38.0 };
    let pw = devices.len() as f32 * slot + 28.0;
    let px = r.x + (r.w - pw) * 0.5;
    let cy = r.y + r.h * 0.5;
    cv.fill_rr(
        px,
        cy - 24.0,
        pw,
        48.0,
        24.0,
        c(
            if cfg.theme == ThemeKind::Light {
                0xF5F5F7
            } else {
                0x000000
            },
            1.0,
        ),
    );
    for (i, d) in devices.into_iter().enumerate() {
        let cx = px + 14.0 + slot * i as f32 + 19.0;
        draw_battery_ring(
            cv,
            cx,
            cy,
            11.0,
            if d.percent<=100{d.percent as f32/100.0}else{0.0},
            cfg.battery_color(&d.name, d.percent, d.charging),
            1.0,
        );
        draw_device_icon(cv, d.inferred_kind(), cx, cy, 1.0);
        if cfg.device_show_figures {
            cv.text(
                &fonts.small,
                &if d.percent<=100{format!("{}%",d.percent)}else{"—".into()},
                cx + 17.0,
                cy - 12.0,
                36.0,
                24.0,
                cv.color(COL_INK1, 1.0),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_device_table(
    cv: &Canvas<'_>,
    fonts: &SettingsFonts,
    cfg: &GlintConfig,
    controls: &ControlSnapshot,
    x: f32,
    width: f32,
    y: &mut f32,
    hits: &mut Vec<HitZone>,
    hovered: Option<(f32,f32)>,
    popup: Option<Popup>,
) {
    let right = x + width - 336.0;
    cv.line(x, *y, x + width, *y, 1.0, cv.color(COL_DIVIDER, 1.0));
    cv.text(
        &fonts.small,
        "名称",
        x + 72.0,
        *y,
        (right - x - 78.0).max(60.0),
        34.0,
        cv.color(COL_INK2, 1.0),
    );
    for (i, label) in ["主题", "充电", "预警", "告警"].iter().enumerate() {
        cv.text(
            &fonts.small_center,
            label,
            right + i as f32 * 40.0,
            *y,
            40.0,
            34.0,
            cv.color(COL_INK2, 1.0),
        );
    }
    for (label, start, span) in [
        ("收起时", 160.0, 64.0),
        ("展开页", 224.0, 60.0),
        ("读取", 284.0, 52.0),
    ] {
        cv.text(
            &fonts.small_center,
            label,
            right + start,
            *y,
            span,
            34.0,
            cv.color(COL_INK2, 1.0),
        );
    }
    *y += 34.0;
    if cfg.device_prefs.is_empty() {
        cv.text(
            &fonts.body,
            "没有已连接的设备，连接后会自动出现在这里。",
            x,
            *y,
            width,
            56.0,
            cv.color(COL_INK2, 1.0),
        );
        *y += 84.0;
        return;
    }
    for (i, pref) in cfg.device_prefs.iter().enumerate() {
        cv.line(x, *y, x + width, *y, 1.0, cv.color(COL_ROW_DIV, 1.0));
        let device = controls
            .batteries
            .iter()
            .find(|d| d.name.eq_ignore_ascii_case(&pref.name));
        let alpha = if device.is_some() { 1.0 } else { 0.55 };
        draw_grip(cv, x + 6.0, *y + 22.0);
        hits.push(HitZone {
            rect: RectF::new(x, *y, 24.0, 56.0),
            action: SettingAction::BeginListDrag(ListKind::Devices, i),
            in_sidebar: false,
        });
        let cx = x + 44.0;
        let cy = *y + 28.0;
        draw_battery_ring(
            cv,
            cx,
            cy,
            14.0,
            device.map_or(1.0, |d| d.percent as f32 / 100.0),
            device.map_or(pref.color_hex, |d| {
                cfg.battery_color(&d.name, d.percent, d.charging)
            }),
            alpha,
        );
        draw_device_icon(
            cv,
            device.map_or(DeviceKind::Other, |d| d.inferred_kind()),
            cx,
            cy,
            alpha,
        );
        let name_w = (right - x - 80.0).max(60.0);
        cv.text(
            &fonts.body,
            &pref.name,
            x + 72.0,
            *y + 7.0,
            name_w,
            21.0,
            cv.color(COL_INK1, alpha),
        );
        let detail = if !pref.read_enabled {
            "读取已关闭".to_string()
        } else {
            device.map_or_else(
                || "未连接".to_string(),
                |d| if d.percent<=100{format!("{} · {}%",d.kind_label,d.percent)}else{format!("{} · 已连接",d.kind_label)},
            )
        };
        cv.text(
            &fonts.small,
            &detail,
            x + 72.0,
            *y + 28.0,
            name_w,
            19.0,
            cv.color(COL_INK2, alpha),
        );
        for (j, (field, hex)) in [
            (DeviceColor::Normal, pref.color_hex),
            (DeviceColor::Charge, pref.charge_hex),
            (DeviceColor::Warning, pref.warn_hex),
            (DeviceColor::Critical, pref.low_hex),
        ]
        .into_iter()
        .enumerate()
        {
            let sx = right + j as f32 * 40.0 + 20.0;
            let rect=RectF::new(sx-16.0,cy-16.0,32.0,32.0);
            let active=popup.is_some_and(|p|matches!(p.kind,PopupKind::ThemeColor(basics::ColorTarget::Device(index,color)) if index==i&&color==field));
            colors::device_dot(cv,hex,rect,active,hovered.is_some_and(|(px,py)|rect.contains(px,py)),1.0);
            hits.push(HitZone {
                rect,
                action: SettingAction::OpenDeviceColor(i, field),
                in_sidebar: false,
            });
        }
        for (field, on, start, span) in [
            (DeviceFlag::Collapsed, pref.show_collapsed, 160.0, 64.0),
            (DeviceFlag::Expanded, pref.show_expanded, 224.0, 60.0),
            (DeviceFlag::Read, pref.read_enabled, 284.0, 52.0),
        ] {
            let rect = RectF::new(right + start + (span - 38.0) * 0.5, cy - 11.0, 38.0, 22.0);
            draw_toggle(cv, rect, on);
            hits.push(HitZone {
                rect: RectF::new(rect.x - 4.0, *y, rect.w + 8.0, 56.0),
                action: SettingAction::ToggleDevice(field, i),
                in_sidebar: false,
            });
        }
        *y += 56.0;
    }
    *y += 28.0;
}

fn awake_label(minutes: u32) -> &'static str {
    match minutes {
        15 => "15 分钟",
        30 => "30 分钟",
        60 => "1 小时",
        120 => "2 小时",
        240 => "4 小时",
        _ => "始终",
    }
}

fn choice_items(id: ChoiceId, cfg: &GlintConfig) -> Vec<(String, SettingAction)> {
    match id {
        ChoiceId::Basic(id)=>basics::choice_options(id,cfg,&basics::UiState::default()),
        ChoiceId::Monitor(id)=>monitor::choices(id,cfg,&basics::UiState::default()),
        ChoiceId::Music(id)=>music::choices(id,cfg,&basics::UiState::default()),
        ChoiceId::Usage(id)=>usage::choice_options(id,cfg,&basics::UiState::default()),
        ChoiceId::KeepAwake => [15, 30, 60, 120, 240, 0]
            .into_iter()
            .map(|v| (awake_label(v).into(), SettingAction::SetKeepAwakeMins(v)))
            .collect(),
        ChoiceId::Warning => [10, 15, 20, 25, 30, 35, 40, 50]
            .into_iter()
            .filter(|v| *v > cfg.device_low_pct)
            .map(|v| (format!("{v}%"), SettingAction::SetWarning(v)))
            .collect(),
        ChoiceId::Critical => [5, 10, 15, 20, 25, 30]
            .into_iter()
            .map(|v| (format!("{v}%"), SettingAction::SetCritical(v)))
            .collect(),
        ChoiceId::OpenPage => {
            let mut items = vec![("上次停留的页面".into(), SettingAction::SetOpenPage(0))];
            for page in cfg.ordered_visible_pages() {
                let i = [
                    PageKind::Controls,
                    PageKind::Monitor,
                    PageKind::Hub,
                    PageKind::Usage,
                    PageKind::Agents,
                    PageKind::Assistant,
                    PageKind::Music,
                ]
                .iter()
                .position(|p| *p == page)
                .unwrap();
                items.push((page.label().into(), SettingAction::SetOpenPage(i as u8 + 1)));
            }
            items
        }
    }
}

fn choice_popup_visible(height: f32) -> usize {
    (((height - 48.0) / 32.0).floor().max(1.0) as usize).min(10)
}

fn draw_popup(
    cv: &Canvas<'_>,
    fonts: &SettingsFonts,
    cfg: &GlintConfig,
    basic_ui: &basics::UiState,
    popup: Popup,
    hovered: Option<(f32, f32)>,
    w: f32,
    h: f32,
    hits: &mut Vec<HitZone>,
) {
    hits.push(HitZone {
        rect: RectF::new(SIDEBAR_W, 0.0, w - SIDEBAR_W, h),
        action: SettingAction::ClosePopup,
        in_sidebar: false,
    });
    match popup.kind {
        PopupKind::ThemeColor(target)=>{
            hsv_picker::paint_color_popup(cv,fonts,popup.anchor,target,cfg,basic_ui,w,h,hovered,hits);
        },
        PopupKind::Help(text)=>{
            let pw=420.0_f32.min(w-SIDEBAR_W-24.0);let ph=(cv.measure(fonts,&fonts.body_wrap,text,pw-28.0).1+28.0).min(h-24.0);
            let x=popup.anchor.x.clamp(SIDEBAR_W+12.0,(w-pw-12.0).max(SIDEBAR_W+12.0));
            let y=(popup.anchor.y+popup.anchor.h+6.0).min(h-ph-12.0).max(12.0);
            cv.fill_rr(x,y,pw,ph,8.0,cv.color(0x202026,1.0));
            cv.stroke_rr(x+0.5,y+0.5,pw-1.0,ph-1.0,7.5,0.9,cv.color(COL_SWITCH_OFF,1.0));
            cv.text(&fonts.body_wrap,text,x+14.0,y+12.0,pw-28.0,ph-24.0,cv.color(COL_INK1,1.0));
        },
        PopupKind::Choice(id) => {
            let items = match id {ChoiceId::Basic(id)=>basics::choice_options(id,cfg,basic_ui),ChoiceId::Monitor(id)=>monitor::choices(id,cfg,basic_ui),ChoiceId::Music(id)=>music::choices(id,cfg,basic_ui),ChoiceId::Usage(id)=>usage::choice_options(id,cfg,basic_ui),_=>choice_items(id,cfg)};
            let visible=choice_popup_visible(h);
            let offset=basic_ui.popup_scroll.min(items.len().saturating_sub(visible));
            let ph = items.len().min(visible) as f32 * 32.0 + 8.0;
            let widest=items.iter().enumerate().map(|(i,(label,_))|{
                let literal=if let ChoiceId::Basic(id)=id{basics::choice_is_literal(id,cfg,basic_ui,i)}else{false};
                let label=if literal{std::borrow::Cow::Borrowed(label.as_str())}else{glint_core::locale::label(label,&cfg.language)};
                cv.measure_raw(fonts,&fonts.body,&label,10000.0).0+36.0
            }).fold(170.0,f32::max);
            let pw = popup.anchor.w.max(widest.min(420.0)).min(w-SIDEBAR_W-24.0);
            let x = popup.anchor.x.min(w - pw - 12.0).max(SIDEBAR_W + 12.0);
            let y = if popup.anchor.y + popup.anchor.h + ph + 8.0 <= h {
                popup.anchor.y + popup.anchor.h + 6.0
            } else {
                (popup.anchor.y - ph - 6.0).max(8.0)
            };
            cv.fill_rr(x, y, pw, ph, 6.0, cv.color(0x202026, 1.0));
            cv.stroke_rr(
                x + 0.5,
                y + 0.5,
                pw - 1.0,
                ph - 1.0,
                5.5,
                1.0,
                cv.color(COL_SWITCH_OFF, 0.9),
            );
            let count=items.len();
            let chosen=if let ChoiceId::Basic(id)=id{Some(basics::chosen_choice_index(id,cfg,basic_ui))}else{None};
            for (i, (label, action)) in items.into_iter().skip(offset).take(visible).enumerate() {
                let literal=if let ChoiceId::Basic(id)=id{basics::choice_is_literal(id,cfg,basic_ui,offset+i)}else{false};
                let label=if literal{std::borrow::Cow::Borrowed(label.as_str())}else{glint_core::locale::label(&label,&cfg.language)};
                let r = RectF::new(x + 4.0, y + 4.0 + i as f32 * 32.0, pw - 8.0, 32.0);
                if chosen==Some(offset+i) {
                    cv.fill_rr(r.x, r.y, r.w, r.h, 4.0, cv.color(COL_NAV_SEL, 1.0));
                    cv.fill_rr(r.x+2.0,r.y+8.0,2.0,16.0,1.0,cv.color(COL_ACCENT,1.0));
                } else if hovered.is_some_and(|(px, py)| r.contains(px, py)) {
                    cv.fill_rr(r.x, r.y, r.w, r.h, 4.0, cv.color(COL_HOVER, 1.0));
                }
                cv.text_raw(
                    &fonts.body,
                    &label,
                    r.x + 8.0,
                    r.y,
                    r.w - 16.0,
                    r.h,
                    cv.color(COL_INK1, 1.0),
                );
                hits.push(HitZone {
                    rect: r,
                    action,
                    in_sidebar: false,
                });
            }
            if count>visible {
                let track=ph-16.0;let thumb=(track*visible as f32/count as f32).max(18.0).min(track);
                let sy=y+8.0+(track-thumb)*offset as f32/(count-visible) as f32;
                cv.fill_rr(x+pw-6.0,sy,2.0,thumb,1.0,cv.color(COL_INK3,0.7));
            }
        }
    }
}

enum RowCtrl<'a> {
    AgentSource(glint_core::AgentProvider),
    Colors(colors::ColorSource),
    Profile{index:usize,current:bool},
    Toggle {
        on: bool,
        action: SettingAction,
    },
    Slider {
        val: f32,
        min: f32,
        max: f32,
        step: f32,
        unit: &'a str,
        id: SliderId,
    },
    Segments {
        items: &'a [(&'a str, SettingAction)],
        active_idx: usize,
    },
    Button {
        label: &'a str,
        action: SettingAction,
        primary: bool,
    },
    Value(&'a str),
    LiteralValue(&'a str),
    Choice {
        label: &'a str,
        id: ChoiceId,
        width: f32,
    },
}

struct GroupRow<'a> {
    title: &'a str,
    sub: &'a str,
    ctrl: RowCtrl<'a>,
    grip: Option<SettingAction>,
    enabled: bool,
    help: Option<&'static str>,
    disclosure: Option<SettingAction>,
}

impl<'a> GroupRow<'a> {
    fn agent_source(title:&'a str,provider:glint_core::AgentProvider)->Self {Self{title,sub:"",ctrl:RowCtrl::AgentSource(provider),grip:None,enabled:true,help:None,disclosure:None}}
    fn colors(title:&'a str,sub:&'a str,source:colors::ColorSource)->Self {
        Self{title,sub,ctrl:RowCtrl::Colors(source),grip:None,enabled:true,help:None,disclosure:None}
    }
    fn enabled(mut self, enabled:bool)->Self {self.enabled=enabled;self}
    fn help(mut self, help:&'static str)->Self {self.help=Some(help);self}
    fn disclosure(mut self, action:SettingAction)->Self {self.disclosure=Some(action);self}
    fn toggle(title: &'a str, sub: &'a str, on: bool, action: SettingAction) -> Self {
        Self {
            title,
            sub,
            ctrl: RowCtrl::Toggle { on, action },
            grip: None, enabled: true, help: None, disclosure: None,
        }
    }
    fn slider(
        title: &'a str,
        sub: &'a str,
        val: f32,
        min: f32,
        max: f32,
        step: f32,
        unit: &'a str,
        id: SliderId,
    ) -> Self {
        Self {
            title,
            sub,
            ctrl: RowCtrl::Slider {
                val,
                min,
                max,
                step,
                unit,
                id,
            },
            grip: None, enabled: true, help: None, disclosure: None,
        }
    }
    fn segments(
        title: &'a str,
        sub: &'a str,
        items: &'a [(&'a str, SettingAction)],
        active_idx: usize,
    ) -> Self {
        Self {
            title,
            sub,
            ctrl: RowCtrl::Segments { items, active_idx },
            grip: None, enabled: true, help: None, disclosure: None,
        }
    }
    fn button(
        title: &'a str,
        sub: &'a str,
        label: &'a str,
        action: SettingAction,
        primary: bool,
    ) -> Self {
        Self {
            title,
            sub,
            ctrl: RowCtrl::Button {
                label,
                action,
                primary,
            },
            grip: None, enabled: true, help: None, disclosure: None,
        }
    }
    fn value(title: &'a str, val: &'a str) -> Self {
        Self {
            title,
            sub: "",
            ctrl: RowCtrl::Value(val),
            grip: None, enabled: true, help: None, disclosure: None,
        }
    }
    fn literal_value(title:&'a str,val:&'a str)->Self{let mut row=Self::value(title,val);row.ctrl=RowCtrl::LiteralValue(val);row}
    fn choice(title: &'a str, label: &'a str, id: ChoiceId, width: f32) -> Self {
        Self {
            title,
            sub: "",
            ctrl: RowCtrl::Choice { label, id, width },
            grip: None, enabled: true, help: None, disclosure: None,
        }
    }
    fn draggable(mut self, action: SettingAction) -> Self {
        self.grip = Some(action);
        self
    }
}

fn paint(st: &mut SettingsState) {
    let sz = unsafe { st.rt.GetSize() };
    let base: ID2D1RenderTarget = st.rt.cast().unwrap();
    for _ in 0..2 {
    paint_core(
        &base,
        &st.fonts,
        &st.config,
        &st.controls,
        &st.basic_ui,
        st.autostart,
        st.active_tab,
        st.scroll_y,
        st.sidebar_scroll_y,
        st.hovered_pt,
        st.popup,
        sz.width,
        sz.height,
        &mut st.hits,
        &mut st.sliders,
        &mut st.max_scroll_y,
        &mut st.max_sidebar_scroll_y,
    );
        let mut again=false;
        if let Some(edit)=&mut st.basic_ui.edit && let Some(r)=basics::edit_rect(edit,&st.hits){edit.rect=r;
            if st.basic_ui.bring_edit_into_view&&!matches!(edit.target,basics::EditTarget::Color(_)) {
                let next=bring_into_view(st.scroll_y,r,sz.height,st.max_scroll_y);
                again=(next-st.scroll_y).abs()>0.5;st.scroll_y=next;
            }
        }
        if !again{break;}
    }
    st.basic_ui.bring_edit_into_view=false;
    if let Some(edit)=&mut st.basic_ui.edit {
        if let Some(r)=basics::edit_rect(edit,&st.hits) {edit.rect=r;}
        if !matches!(edit.target,basics::EditTarget::Hotkey(_)) {
            let compatible=st.native_entry.as_ref().is_none_or(|editor|editor.compatible(&st.fonts.family,st.scale,settings_is_light(&st.config,&st.controls)));
            if !compatible {
                if let Some(editor)=st.native_entry.take(){edit.text=editor.text();}
            }
            if st.native_entry.is_none() {
                match entry::NativeEntry::new(st.hwnd,edit,&st.fonts.family,st.scale,settings_is_light(&st.config,&st.controls)) {
                    Ok(editor)=>{st.native_entry=Some(editor);st.native_entry.as_ref().unwrap().focus();},
                    Err(error)=>st.basic_ui.status=format!("无法打开输入框：{error}"),
                }
            } else if let Some(editor)=st.native_entry.as_mut(){editor.position(edit.rect);}
        }
    }
    if let Some(edit)=&mut st.basic_ui.edit && let Some(rect)=basics::edit_rect(edit,&st.hits){edit.rect=rect;}
}

fn bring_into_view(scroll:f32,r:RectF,height:f32,max:f32)->f32 {
    let delta=if r.y<12.0{r.y-12.0}else if r.y+r.h>height-56.0{r.y+r.h-height+56.0}else{0.0};
    (scroll+delta).clamp(0.0,max)
}

fn apply_slider(st: &mut SettingsState, sl: SliderHit, x: f32) -> bool {
    let track_x = sl.rect.x + 8.0;
    let track_w = (sl.rect.w - 16.0).max(1.0);
    let t = ((x - track_x) / track_w).clamp(0.0, 1.0);
    let raw = sl.min + t * (sl.max - sl.min);
    let snapped = ((raw / sl.step).round() * sl.step).clamp(sl.min, sl.max);
    apply_setting_action(st, slider_action(sl.kind, snapped))
}

fn slider_action(kind: SliderId, value: f32) -> SettingAction {
    let v = value.round() as u32;
    match kind {
        SliderId::MusicOffset=>SettingAction::Music(music::Action::Offset(value.round() as i32)),
        SliderId::Basic(id) => SettingAction::Basic(basics::Action::SetNumber(id,
            (value * match id {basics::Number::LineThickness=>2.0,basics::Number::ThemeEffect(index) if glint_core::theme_settings::theme_effect_is_percent(index)=>1.0,basics::Number::ThemeEffect(_)=>100.0,_=>1.0}).round() as i32)),
        SliderId::ScalePct => SettingAction::SetScalePct(v),
        SliderId::CollapsedWidth => SettingAction::SetCollapsedWidth(v),
        SliderId::TopMargin => SettingAction::SetTopMargin(v),
        SliderId::ClipMaxItems => SettingAction::SetClipMaxItems(v),
        SliderId::ExpandDelay => SettingAction::SetExpandDelay(v),
        SliderId::CollapseDelay => SettingAction::SetCollapseDelay(v),
        SliderId::AnimationDuration => SettingAction::SetAnimationDuration(v),
        SliderId::CollapsedHeight => SettingAction::SetCollapsedHeight(v),
        SliderId::HorizontalOffset => SettingAction::SetHorizontalOffset(value.round() as i32),
        SliderId::UsageRefreshSeconds => SettingAction::Usage(usage::Action::SetRefreshSeconds(v)),
    }
}

fn apply_setting_action(st: &mut SettingsState, act: SettingAction) -> bool {
    if matches!(act,SettingAction::Monitor(_)|SettingAction::ToggleMonitorFlag(_)|SettingAction::SetMonitorChoice(..)|SettingAction::SetMonitorGpu(_)|SettingAction::GrantMonitorFrames){return monitor::apply(st,act);}
    if let SettingAction::Usage(uact)=act {st.popup=None;return usage::apply(st,uact);}
    macro_rules! set {
        ($field:expr, $value:expr) => {{
            let value = $value;
            if $field == value {
                return false;
            }
            $field = value;
        }};
    }
    if !matches!(
        act,
        SettingAction::OpenChoice(_)
            | SettingAction::OpenDeviceColor(..)
            | SettingAction::Noop
            | SettingAction::Basic(basics::Action::ColorHex(_))
    ) {
        st.popup = None;
        if !matches!(act, SettingAction::Basic(basics::Action::CommitPicker(_))) {
            st.basic_ui.color_picker = None;
        }
    }
    match act {
        SettingAction::Music(a)=>{st.popup=None;return music::apply(st,a);},
        SettingAction::Basic(action)=>return basics::apply(st,action),
        SettingAction::BeginNumberEdit(id)=>{
            let value=match id {SliderId::MusicOffset=>st.config.lyrics_offset_ms as f32,SliderId::Basic(id)=>basics::number_value(id,&st.config,&st.basic_ui),
                SliderId::ScalePct=>st.config.panel_scale_pct as f32,SliderId::CollapsedWidth=>st.config.collapsed_width_dip,
                SliderId::CollapsedHeight=>st.config.collapsed_height_dip,SliderId::TopMargin=>st.config.top_margin_dip,
                SliderId::HorizontalOffset=>st.config.offset_x_dip,SliderId::ExpandDelay=>st.config.expand_delay_ms as f32,
                SliderId::CollapseDelay=>st.config.collapse_delay_ms as f32,SliderId::AnimationDuration=>st.config.anim_duration_ms as f32,
                SliderId::ClipMaxItems=>st.config.clipboard_max_items as f32,
                SliderId::UsageRefreshSeconds=>st.config.usage_settings.refresh_seconds as f32};
            basics::begin_edit(st,basics::EditTarget::Number(id),format!("{value}"));return false;
        },
        SettingAction::ShowHelp(text)=>{let anchor=st.hits.iter().find(|h|h.action==act).map(|h|h.rect);
            st.popup=anchor.map(|anchor|Popup{anchor,kind:PopupKind::Help(text)});return false;},
        SettingAction::SelectTab(i) => {
            if st.active_tab != i {
                st.active_tab = i;
                st.scroll_y = 0.0;
            }
            return false;
        }
        SettingAction::ResetDefaults => {
            basics::finish_edit(st,false);
            st.basic_ui.theme_draft=None;
            if matches!(st.active_tab,3|11){st.basic_ui.theme_drafts.clear();}
            if matches!(st.active_tab,0|11) {
                if let Err(error)=SystemControls::set_autostart(false) {st.basic_ui.status=format!("无法恢复自启动设置：{error}");return false;}
                st.autostart=false;
            }
            reset_page_config(&mut st.config, st.active_tab);
        }
        SettingAction::ClosePopup => {
            st.basic_ui.color_picker = None;
            return false;
        }
        SettingAction::Noop => return false,
        SettingAction::OpenChoice(id) => {
            if id==ChoiceId::Basic(basics::Choice::Font){basics::load_fonts(&mut st.basic_ui);}
            let index=if let ChoiceId::Basic(id)=id {basics::chosen_choice_index(id,&st.config,&st.basic_ui)}else{0};
            st.basic_ui.popup_scroll=index.saturating_sub(3);
            let anchor = st.hits.iter().find(|h| h.action == act).map(|h| h.rect);
            st.popup = if st
                .popup
                .is_some_and(|p| matches!(p.kind, PopupKind::Choice(old) if old == id))
            {
                None
            } else {
                anchor.map(|anchor| Popup {
                    anchor,
                    kind: PopupKind::Choice(id),
                })
            };
            return false;
        }
        SettingAction::OpenDeviceColor(index, field) => {
            if let Some(anchor) = st.hits.iter().find(|h| h.action == act).map(|h| h.rect) {
                hsv_picker::open_picker(st, basics::ColorTarget::Device(index, field), anchor);
            }
            return false;
        }
        SettingAction::BeginListDrag(_, _) => return false,
        SettingAction::ToggleAutostart => {
            if let Err(error)=SystemControls::set_autostart(!st.autostart){st.basic_ui.status=format!("无法设置自启动：{error}");return false;}
            st.autostart = !st.autostart;
        }
        SettingAction::SetHoverExpand(on) => set!(st.config.hover_to_expand, on),
        SettingAction::ToggleTrayIcon => st.config.show_tray_icon = !st.config.show_tray_icon,
        SettingAction::SetResourceMode(v) => set!(st.config.resource_mode, v.min(2)),
        SettingAction::SetSettingsTheme(v) => set!(st.config.ui_theme_mode, v.min(2)),
        SettingAction::SetScalePct(v) => set!(st.config.panel_scale_pct, v.clamp(80, 200)),
        SettingAction::SetExpandDelay(v) => set!(st.config.expand_delay_ms, v.min(2000)),
        SettingAction::SetCollapseDelay(v) => set!(st.config.collapse_delay_ms, v.min(2000)),
        SettingAction::SetAnimationDuration(v) => {
            set!(st.config.anim_duration_ms, v.clamp(100, 1000))
        }
        SettingAction::ToggleAnimations => {
            st.config.animations_enabled = !st.config.animations_enabled
        }
        SettingAction::SetCompactStyle(s) => {
            st.config.select_compact_style(s);
        }
        SettingAction::SetCollapsedWidth(v) => set!(
            st.config.collapsed_width_dip,
            (v as f32).clamp(st.config.collapsed_pref().limits().0,st.config.collapsed_pref().limits().1)
        ),
        SettingAction::SetCollapsedHeight(v) => {
            set!(st.config.collapsed_height_dip, (v as f32).clamp(st.config.collapsed_pref().limits().2,st.config.collapsed_pref().limits().3))
        }
        SettingAction::SetTopMargin(v) => {
            set!(st.config.top_margin_dip, (v as f32).clamp(0.0,st.config.collapsed_pref().limits().5))
        }
        SettingAction::SetHorizontalOffset(v) => set!(st.config.offset_x_dip, v as f32),
        SettingAction::ToggleCompactAutoWidth => {
            st.config.compact_auto_width = !st.config.compact_auto_width
        }
        SettingAction::ToggleCompactSeconds => {
            st.config.compact_clock_seconds = !st.config.compact_clock_seconds
        }
        SettingAction::ToggleMusicPage => {
            return st
                .config
                .set_page_visible(PageKind::Music, !st.config.music_page_enabled);
        }
        SettingAction::TogglePage(page) => {
            let visible = st.config.page_is_visible(page);
            return st.config.set_page_visible(page, !visible);
        }
        SettingAction::ToggleSizeLock => st.config.lock_size = !st.config.lock_size,
        SettingAction::SetOpenPage(v) => {
            st.config.open_page_mode = if v == 0 { 0 } else { 1 };
            if v > 0 {
                st.config.default_page_idx = v - 1;
            }
        }
        SettingAction::SetWheelAction(v) => set!(st.config.wheel_action, v.min(2)),
        SettingAction::ToggleTile(kind) => {
            if let Some(tile) = st.config.control_tiles.iter_mut().find(|t| t.kind == kind) {
                tile.visible = !tile.visible;
            }
        }
        SettingAction::ToggleDeviceFigures => {
            st.config.device_show_figures = !st.config.device_show_figures
        }
        SettingAction::SetWarning(v) => st.config.device_warn_pct = v,
        SettingAction::SetCritical(v) => st.config.device_low_pct = v,
        SettingAction::ToggleDevice(flag, i) => {
            let Some(pref) = st.config.device_prefs.get_mut(i) else {
                return false;
            };
            let v = match flag {
                DeviceFlag::Collapsed => &mut pref.show_collapsed,
                DeviceFlag::Expanded => &mut pref.show_expanded,
                DeviceFlag::Read => &mut pref.read_enabled,
            };
            *v = !*v;
        }
        SettingAction::SetDeviceColor(i, field, hex) => {
            return basics::apply(st,basics::Action::PickColor(basics::ColorTarget::Device(i,field),hex));
        }
        SettingAction::SetTheme(t) => {st.basic_ui.switch_theme(&mut st.config,match t{ThemeKind::Dark=>"dark",ThemeKind::Light=>"light",ThemeKind::Glass=>"glass"});},
        SettingAction::SetWaveColor(hex) => return basics::apply(st,basics::Action::PickColor(basics::ColorTarget::Wave,hex)),
        SettingAction::ToggleAudioWave => {
            st.config.audio_wave_enabled = !st.config.audio_wave_enabled
        }
        SettingAction::SetKeepAwakeMins(m) => st.config.keep_awake_minutes = m,
        SettingAction::OpenBluetoothSettings => {
            SystemControls::open_uri("ms-settings:bluetooth");
            return false;
        }
        SettingAction::SetMonitorPalette(p) => {st.config.monitor_palette = p;st.config.monitor_options.custom=glint_core::MonitorCustomColors {base:p,..Default::default()};},
        SettingAction::ToggleMonitorProcs => {
            st.config.monitor_show_processes = !st.config.monitor_show_processes
        }
        SettingAction::ToggleMonitorSortMem => {
            st.config.monitor_default_sort_mem = !st.config.monitor_default_sort_mem
        }
        SettingAction::Monitor(_)|SettingAction::ToggleMonitorFlag(_)|SettingAction::SetMonitorChoice(..)|SettingAction::SetMonitorGpu(_)|SettingAction::GrantMonitorFrames=>unreachable!(),
        SettingAction::ToggleClipRecord => st.config.clipboard_record = !st.config.clipboard_record,
        SettingAction::ToggleClipAutoPaste => {
            st.config.clipboard_auto_paste = !st.config.clipboard_auto_paste
        }
        SettingAction::SetClipMaxItems(v) => {
            st.config.clipboard_max_items = (v as usize).clamp(12, 100)
        }
        SettingAction::ToggleLocalSendAuto => {
            st.config.localsend_auto_start = !st.config.localsend_auto_start
        }
        SettingAction::ChooseLocalSendFolder => {
            if let Some(dir) = crate::settings_files::choose_folder(st.hwnd, "选择 LocalSend 接收文件保存目录") {
                st.config.localsend_folder = dir.to_string_lossy().into_owned();
            } else {
                return false;
            }
        }
        SettingAction::ResetLocalSendFolder => {
            st.config.localsend_folder.clear();
        }
        SettingAction::OpenDownloadsFolder => {
            let dir = crate::localsend::resolve_save_folder(&st.config.localsend_folder);
            let _ = std::fs::create_dir_all(&dir);
            SystemControls::open_uri(&dir.to_string_lossy());
            return false;
        }
        SettingAction::ToggleUsageDeepSeek => {
            st.config.usage_show_deepseek = !st.config.usage_show_deepseek
        }
        SettingAction::ToggleUsageAntigravity => {
            st.config.usage_show_antigravity = !st.config.usage_show_antigravity
        }
        SettingAction::ToggleUsageClaude => {
            st.config.usage_show_claude = !st.config.usage_show_claude
        }
        SettingAction::ToggleUsageCodex => st.config.usage_show_codex = !st.config.usage_show_codex,
        SettingAction::ToggleUsageCursor => {
            st.config.usage_show_cursor = !st.config.usage_show_cursor
        }
        SettingAction::Usage(_) => unreachable!(),
        SettingAction::OpenDataFolder => {
            let dir = GlintConfig::data_dir();
            let _ = std::fs::create_dir_all(&dir);
            SystemControls::open_uri(&dir.to_string_lossy());
            return false;
        }
        SettingAction::ToggleAgentDsh => st.config.agent_watch_dsh = !st.config.agent_watch_dsh,
        SettingAction::ToggleAgentAutoHide => st.config.agent_dock_auto_hide = !st.config.agent_dock_auto_hide,
        SettingAction::ToggleAgentOrbs => st.config.agent_show_orbs = !st.config.agent_show_orbs,
        SettingAction::ToggleAgentVerticalOrbs => {
            st.config.agent_expanded_vertical_orbs = !st.config.agent_expanded_vertical_orbs
        }
        SettingAction::ToggleAgentClaude => {
            st.config.agent_watch_claude = !st.config.agent_watch_claude
        }
        SettingAction::ToggleAgentCodex => {
            st.config.agent_watch_codex = !st.config.agent_watch_codex
        }
        SettingAction::ToggleAgentAntigravity => {
            st.config.agent_watch_antigravity = !st.config.agent_watch_antigravity
        }
    }
    st.config.normalize_limits();
    true
}

fn reset_page_config(cfg: &mut GlintConfig, page: usize) {
    let d = GlintConfig::default();
    match page {
        0 => {
            cfg.show_tray_icon = d.show_tray_icon;
            cfg.resource_mode = d.resource_mode;
            cfg.ui_theme_mode = d.ui_theme_mode;
            cfg.panel_scale_pct = d.panel_scale_pct;
            cfg.hover_to_expand = d.hover_to_expand;
            cfg.expand_delay_ms = d.expand_delay_ms;
            cfg.collapse_delay_ms = d.collapse_delay_ms;
            cfg.animations_enabled = d.animations_enabled;
            cfg.anim_duration_ms = d.anim_duration_ms;
            cfg.hide_in_fullscreen = d.hide_in_fullscreen;
            cfg.click_ripples_enabled = d.click_ripples_enabled;
            cfg.background_opacity_pct = d.background_opacity_pct;
            cfg.ui_font = d.ui_font;
            cfg.font_apply_settings = d.font_apply_settings;
            cfg.language = d.language;
            cfg.always_on_top = d.always_on_top;
            cfg.force_topmost = d.force_topmost;
            cfg.on_maximized = d.on_maximized;
            cfg.on_borderless_fs = d.on_borderless_fs;
            cfg.on_exclusive_fs = d.on_exclusive_fs;
            cfg.on_overlap = d.on_overlap;
            cfg.check_behind_windows = d.check_behind_windows;
            cfg.auto_avoid = d.auto_avoid;
            cfg.basic.avoid_apps = d.basic.avoid_apps;
            cfg.basic.fullscreen_rules.clear();
            cfg.click_through = d.click_through;
            cfg.click_through_panel = d.click_through_panel;
            cfg.click_through_keyboard = d.click_through_keyboard;
            cfg.window_capture = d.window_capture;
        }
        1 => {
            cfg.compact_style = d.compact_style;
            cfg.notch_mode = d.notch_mode;
            cfg.compact_auto_width = d.compact_auto_width;
            cfg.collapsed_width_dip = d.collapsed_width_dip;
            cfg.collapsed_height_dip = d.collapsed_height_dip;
            cfg.top_margin_dip = d.top_margin_dip;
            cfg.offset_x_dip = d.offset_x_dip;
            cfg.compact_show_quota = d.compact_show_quota;
            cfg.compact_show_music = d.compact_show_music;
            cfg.compact_show_cpu = d.compact_show_cpu;
            cfg.compact_show_gpu = d.compact_show_gpu;
            cfg.compact_show_mem = d.compact_show_mem;
            cfg.compact_show_net = d.compact_show_net;
            cfg.compact_show_transfer = d.compact_show_transfer;
            cfg.compact_show_battery = d.compact_show_battery;
            cfg.compact_show_clock = d.compact_show_clock;
            cfg.compact_clock_seconds = d.compact_clock_seconds;
            cfg.clock_color_hex = d.clock_color_hex;
            cfg.basic.collapsed = d.basic.collapsed;
            cfg.basic.shape_style = d.basic.shape_style;
            cfg.basic.clock_style = d.basic.clock_style;
            cfg.basic.clock_color_mode = d.basic.clock_color_mode;
            cfg.basic.clock_24hour = d.basic.clock_24hour;
            cfg.basic.clock_gradient = cfg.clock_gradient_presets()[0].1.clone();
            cfg.double_click_grip = d.double_click_grip;
            cfg.dock_taskbar_edge = d.dock_taskbar_edge;
            cfg.audio_wave_enabled = d.audio_wave_enabled;
        }
        2 => {
            cfg.page_choices = d.page_choices;
            cfg.page_sizes.clear();
            cfg.sync_music_choice(false);
            cfg.open_page_mode = d.open_page_mode;
            cfg.default_page_idx = d.default_page_idx;
            cfg.lock_size = d.lock_size;
            cfg.wheel_action = d.wheel_action;
            cfg.expand_pos_mode = d.expand_pos_mode;
        }
        3 => {
            cfg.theme = d.theme;
            cfg.expanded_refraction = d.expanded_refraction;
            cfg.choose_builtin_theme(d.theme);
            cfg.basic.theme_follow_system = d.basic.theme_follow_system;
            cfg.basic.theme_day_start = d.basic.theme_day_start;
            cfg.basic.theme_night_start = d.basic.theme_night_start;
        }
        4 => cfg.basic.hotkeys.clear(),
        5 => {
            cfg.control_tiles = d.control_tiles;
            cfg.keep_awake_minutes = d.keep_awake_minutes;
        }
        6 => {
            cfg.monitor_palette = d.monitor_palette;
            cfg.monitor_show_processes = d.monitor_show_processes;
            cfg.monitor_default_sort_mem = d.monitor_default_sort_mem;
            cfg.monitor_options = d.monitor_options;
            cfg.compact_show_cpu=d.compact_show_cpu;cfg.compact_show_gpu=d.compact_show_gpu;
            cfg.compact_show_mem=d.compact_show_mem;cfg.compact_show_net=d.compact_show_net;
            cfg.save_active_collapsed();
        }
        7 => {
            cfg.clipboard_record = d.clipboard_record;
            cfg.clipboard_auto_paste = d.clipboard_auto_paste;
            cfg.clipboard_layout = d.clipboard_layout;
            cfg.clipboard_max_items = d.clipboard_max_items;
            cfg.localsend_auto_start = d.localsend_auto_start;
            cfg.localsend_name = d.localsend_name;
            cfg.localsend_folder = d.localsend_folder;
        }
        8 => {
            cfg.usage_settings = d.usage_settings;
            cfg.usage_show_deepseek = d.usage_show_deepseek;
            cfg.usage_show_antigravity = d.usage_show_antigravity;
            cfg.usage_show_claude = d.usage_show_claude;
            cfg.usage_show_codex = d.usage_show_codex;
            cfg.usage_show_cursor = d.usage_show_cursor;
        }
        9 => {
            cfg.agent_show_orbs = d.agent_show_orbs;
            cfg.agent_expanded_vertical_orbs = d.agent_expanded_vertical_orbs;
            cfg.agent_watch_claude = d.agent_watch_claude;
            cfg.agent_watch_codex = d.agent_watch_codex;
            cfg.agent_watch_antigravity = d.agent_watch_antigravity;
            cfg.agent_watch_dsh = d.agent_watch_dsh;
            cfg.agent_dock_auto_hide = d.agent_dock_auto_hide;
            cfg.agent_colors = d.agent_colors;
            cfg.assistant_orb_color = d.assistant_orb_color;
        }
        12 => {
            cfg.device_connect_notice=d.device_connect_notice;
            cfg.device_show_figures = d.device_show_figures;
            cfg.device_warn_pct = d.device_warn_pct;
            cfg.device_low_pct = d.device_low_pct;
            for pref in &mut cfg.device_prefs {
                *pref = glint_core::DevicePref::new_default(&pref.name);
            }
        }
        13 => {
            let (w,h)=d.page_size_pref(PageKind::Music);cfg.set_page_size(PageKind::Music,w,h);
            cfg.music.compact_cover=d.music.compact_cover;cfg.music.lyric_auto_width=d.music.lyric_auto_width;
            cfg.music.title_auto_width=d.music.title_auto_width;cfg.music.track_notice=d.music.track_notice;
            cfg.music.show_lyrics=d.music.show_lyrics;cfg.music.centered=d.music.centered;
            cfg.music.lyric_color=None;cfg.music.indicator_progress=d.music.indicator_progress;
            cfg.music.lyric_cover_color=d.music.lyric_cover_color;
            cfg.music_compact_text=d.music_compact_text;cfg.music_pure_show_title=d.music_pure_show_title;
            cfg.music_pause_hide=d.music_pause_hide;cfg.music_show_cover=d.music_show_cover;
            cfg.music_layout_split=d.music_layout_split;cfg.lyrics_offset_ms=d.lyrics_offset_ms;
            cfg.music.lyrics_directory.clear();cfg.audio_wave_enabled=false;
        }
        16 => {cfg.music.ignored_apps.clear();cfg.music.preferred_source.clear();}
        17 => {cfg.drag_left_act=d.drag_left_act;cfg.drag_right_act=d.drag_right_act;cfg.drag_up_act=d.drag_up_act;cfg.drag_down_act=d.drag_down_act;cfg.music.swipe_left=d.music.swipe_left;cfg.music.swipe_right=d.music.swipe_right;}
        11 => {
            let key = cfg.deepseek_api_key.clone();
            *cfg = d;
            cfg.deepseek_api_key = key;
        }
        _ => {}
    }
    cfg.normalize_limits();
}

fn commit_and_redraw(hwnd: HWND, st: &mut SettingsState, changed: bool) {
    if changed {
        st.config.normalize_limits();
        if let Err(error)=st.config.save(&GlintConfig::default_path()) {st.basic_ui.status=format!("设置未保存：{error}");unsafe{let _=InvalidateRect(hwnd,None,false);}return;}
        sync_caption_theme(hwnd, &st.config, &st.controls);
        let family=crate::fonts::ui_family(&st.fonts.factory,if st.config.font_apply_settings{&st.config.ui_font}else{""},"Microsoft YaHei UI");
        if family!=st.fonts.family || matches!(st.basic_ui.edit.as_ref().map(|e|e.target),Some(basics::EditTarget::Color(_))) {
            if let Ok(fonts)=SettingsFonts::new(&st.fonts.factory,&st.config){st.fonts=fonts;}
        } else { // The sample follows the font even with the settings-font switch off.
            if let Ok(fonts)=SettingsFonts::new(&st.fonts.factory,&st.config){st.fonts.sample=fonts.sample;}
        }
        unsafe {
            let _ = PostMessageW(
                st.owner_hwnd,
                WM_GLINT_SETTINGS_CHANGED,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
}

fn find_hit(st: &SettingsState, x: f32, y: f32) -> Option<HitZone> {
    st.hits
        .iter()
        .rev()
        .find(|hz| {
            hz.rect.contains(x, y)
                && if hz.in_sidebar {
                    x < SIDEBAR_W && y >= NAV_TOP
                } else {
                    x >= SIDEBAR_W
                }
        })
        .copied()
}

fn move_row(cfg: &mut GlintConfig, kind: ListKind, from: usize, to: usize) -> bool {
    fn shift<T>(list: &mut Vec<T>, from: usize, to: usize) -> bool {
        if from == to || from >= list.len() || to >= list.len() {
            return false;
        }
        let item = list.remove(from);
        list.insert(to, item);
        true
    }
    match kind {
        ListKind::MonitorReadings=>{let mut table=cfg.compact_monitor_readings();let changed=shift(&mut table,from,to);
            if changed{cfg.set_compact_monitor_readings(table);}changed},
        ListKind::UsageApps => shift(&mut cfg.usage_settings.apps, from, to),
        ListKind::ProfileRules=>shift(&mut cfg.basic.profile_rules,from,to),
        ListKind::CompactParts=>{cfg.save_active_collapsed();let style=cfg.compact_style;
            cfg.basic.collapsed.iter_mut().find(|p|p.style==style).is_some_and(|p|shift(&mut p.parts,from,to))},
        ListKind::Tiles => shift(&mut cfg.control_tiles, from, to),
        ListKind::Pages => shift(&mut cfg.page_choices, from, to),
        ListKind::Devices => shift(&mut cfg.device_prefs, from, to),
    }
}

fn update_list_drag(st: &mut SettingsState, y: f32) {
    let Some(drag) = st.dragging_list else {
        return;
    };
    let target = st
        .hits
        .iter()
        .filter_map(|h| match h.action {
            SettingAction::BeginListDrag(kind, index) if kind == drag.kind => Some((index, h.rect)),
            _ => None,
        })
        .min_by(|a, b| {
            ((a.1.y + a.1.h * 0.5) - y)
                .abs()
                .total_cmp(&((b.1.y + b.1.h * 0.5) - y).abs())
        })
        .map(|p| p.0);
    if let Some(index) = target
        && move_row(&mut st.config, drag.kind, drag.index, index)
    {
        st.dragging_list = Some(ListDrag {
            index,
            changed: true,
            ..drag
        });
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
        WM_TIMER if wparam.0 == usage::TASK_TIMER => {
            if !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                if usage::poll_tasks(&mut st.basic_ui.usage, &st.config) { unsafe { let _ = InvalidateRect(hwnd, None, false); } }
                if !usage::tasks_pending(&st.basic_ui.usage) { unsafe { let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(hwnd, usage::TASK_TIMER); } }
            }
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let mon = crate::dpi::primary_monitor_geometry(Some(hwnd));
            let mm = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
            mm.ptMinTrackSize.x = (840.0 * mon.scale)
                .round()
                .min((mon.work_width() - 24).max(400) as f32)
                as i32;
            mm.ptMinTrackSize.y = (640.0 * mon.scale)
                .round()
                .min((mon.work_bottom - mon.work_top - 24).max(400) as f32)
                as i32;
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                let dpi = (wparam.0 & 0xFFFF) as f32;
                st.scale = dpi / 96.0;
                unsafe {
                    st.rt.SetDpi(dpi, dpi);
                    let r = &*(lparam.0 as *const RECT);
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_SIZE => {
            if !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                let w = (lparam.0 & 0xFFFF) as u32;
                let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
                if w > 0 && h > 0 {
                    unsafe {
                        let _ = st.rt.Resize(&D2D_SIZE_U {
                            width: w,
                            height: h,
                        });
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
                } else if hsv_picker::update_drag(st, x, y) {
                    unsafe {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                } else {
                    if st.dragging_list.is_some() {
                        update_list_drag(st, y);
                    }
                    unsafe {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                let x = ((lparam.0 & 0xFFFF) as i16 as f32) / st.scale;
                let y = (((lparam.0 >> 16) & 0xFFFF) as i16 as f32) / st.scale;
                if st.basic_ui.edit.as_ref().is_some_and(|edit|!edit.rect.contains(x,y)) {
                    let changed=basics::finish_edit(st,true);commit_and_redraw(hwnd,st,changed);
                }
                if hsv_picker::begin_drag(st, x, y) {
                    st.pressed_action = None;
                    unsafe {
                        SetCapture(hwnd);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    return LRESULT(0);
                }
                st.pressed_action = find_hit(st, x, y).map(|h| h.action);
                if st.popup.is_none()
                    && let Some(&sl) = st.sliders.iter().find(|s| s.rect.contains(x, y))
                {
                    st.dragging_slider = Some(sl);
                    unsafe {
                        SetCapture(hwnd);
                    }
                    let changed = apply_slider(st, sl, x);
                    commit_and_redraw(hwnd, st, changed);
                } else if let Some(SettingAction::BeginListDrag(kind, index)) = st.pressed_action {
                    st.basic_ui.open_pages.clear();st.basic_ui.open_parts.clear();st.basic_ui.open_rules.clear();
                    st.drag_config_before = Some(st.config.clone());
                    st.dragging_list = Some(ListDrag {
                        kind,
                        index,
                        changed: false,
                    });
                    st.pressed_action = None;
                    unsafe {
                        SetCapture(hwnd);
                    }
                } else if st.pressed_action.is_some() {
                    unsafe {
                        SetCapture(hwnd);
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                if hsv_picker::end_drag(st) {
                    st.pressed_action = None;
                    unsafe {
                        let _ = ReleaseCapture();
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    return LRESULT(0);
                }
                if st.dragging_slider.take().is_some() {
                    st.pressed_action = None;
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    return LRESULT(0);
                }
                if let Some(drag) = st.dragging_list.take() {
                    st.drag_config_before = None;
                    commit_and_redraw(hwnd, st, drag.changed);
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    return LRESULT(0);
                }
                let x = ((lparam.0 & 0xFFFF) as i16 as f32) / st.scale;
                let y = (((lparam.0 >> 16) & 0xFFFF) as i16 as f32) / st.scale;
                let pressed = st.pressed_action.take();
                let hit = find_hit(st, x, y).filter(|h| Some(h.action) == pressed);
                unsafe {
                    let _ = ReleaseCapture();
                }
                if let Some(hz) = hit {
                    if matches!(hz.action,SettingAction::Basic(basics::Action::RemoveProfile(_)|basics::Action::RemoveTheme(_))) {
                        if !confirm_settings(hwnd,&st.config.language,"删除这一项？其他配置、原版主题和接口信息不受影响。","确认删除") {return LRESULT(0);}
                    }
                    if hz.action == SettingAction::ResetDefaults {
                        let prompt = if st.active_tab == 11 {
                            "恢复所有页面的默认设置？已配置的接口密钥会保留。"
                        } else {
                            "恢复本页的默认设置？其他页面和已配置的接口信息不会受影响。"
                        };
                        if !confirm_settings(hwnd,&st.config.language,prompt,"恢复默认") {
                            return LRESULT(0);
                        }
                    }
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
                if let Some(Popup{kind:PopupKind::Choice(id),..})=st.popup {
                    let count=match id {ChoiceId::Basic(id)=>basics::choice_options(id,&st.config,&st.basic_ui).len(),ChoiceId::Monitor(id)=>monitor::choices(id,&st.config,&st.basic_ui).len(),ChoiceId::Music(id)=>music::choices(id,&st.config,&st.basic_ui).len(),ChoiceId::Usage(id)=>usage::choice_options(id,&st.config,&st.basic_ui).len(),_=>choice_items(id,&st.config).len()};
                    let visible=choice_popup_visible(unsafe{st.rt.GetSize()}.height);
                    st.basic_ui.popup_scroll=(st.basic_ui.popup_scroll as i32-(delta/120.0) as i32*3)
                        .clamp(0,count.saturating_sub(visible) as i32) as usize;
                    unsafe{let _=InvalidateRect(hwnd,None,false);}return LRESULT(0);
                }
                let changed=basics::finish_edit(st,true);commit_and_redraw(hwnd,st,changed);
                st.popup = None;
                let step = -(delta / 120.0) * 44.0;
                let in_sidebar = st.hovered_pt.is_some_and(|(x, _)| x < SIDEBAR_W);
                if in_sidebar {
                    st.sidebar_scroll_y =
                        (st.sidebar_scroll_y + step).clamp(0.0, st.max_sidebar_scroll_y);
                } else {
                    st.scroll_y = (st.scroll_y + step).clamp(0.0, st.max_scroll_y);
                }
                unsafe {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        entry::WM_FINISH_ENTRY => {
            if !ptr.is_null() {let st=unsafe{&mut *ptr};
                if st.native_entry.as_ref().is_some_and(|e|e.id()==lparam.0) {
                    let changed=basics::finish_edit(st,wparam.0!=0);
                    if wparam.0!=2 {unsafe{let _=windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(hwnd);}}
                    commit_and_redraw(hwnd,st,changed);
                }
            }LRESULT(0)
        },
        windows::Win32::UI::WindowsAndMessaging::WM_CTLCOLOREDIT => {
            if !ptr.is_null() {let st=unsafe{&*ptr};if let Some(editor)=st.native_entry.as_ref() && editor.id()==lparam.0 {
                return editor.paint_colors(windows::Win32::Graphics::Gdi::HDC(wparam.0 as *mut _));
            }}unsafe{DefWindowProcW(hwnd,msg,wparam,lparam)}
        },
        WM_CHAR=>{
            if !ptr.is_null(){let st=unsafe{&mut *ptr};
                if let Some(edit)=&mut st.basic_ui.edit && !matches!(edit.target,basics::EditTarget::Hotkey(_)) {
                    if let Some(ch)=char::from_u32(wparam.0 as u32) && !ch.is_control() {
                        if edit.select_all {edit.text.clear();edit.select_all=false;}
                        let max=match edit.target {basics::EditTarget::ProfileName(_)=>40,basics::EditTarget::Color(_)=>9,basics::EditTarget::Number(_)=>32,_=>1024};
                        if edit.text.chars().count()<max {edit.text.push(ch);}
                    }
                    unsafe{let _=InvalidateRect(hwnd,None,false);}
                }
            }LRESULT(0)
        },
        WM_KEYDOWN | windows::Win32::UI::WindowsAndMessaging::WM_SYSKEYDOWN if wparam.0!=27=>{
            if !ptr.is_null(){let st=unsafe{&mut *ptr};let key=wparam.0 as u16;
                if st.basic_ui.edit.is_some(){
                    if matches!(st.basic_ui.edit.as_ref().map(|e|e.target),Some(basics::EditTarget::Hotkey(_))){
                        let changed=basics::record_hotkey(st,key,true);commit_and_redraw(hwnd,st,changed);return LRESULT(0);
                    }
                    if key==0x0D {let changed=basics::finish_edit(st,true);commit_and_redraw(hwnd,st,changed);return LRESULT(0);}
                    if let Some(edit)=&mut st.basic_ui.edit {if key==0x08 {if edit.select_all{edit.text.clear();edit.select_all=false;}else{edit.text.pop();}}
                        else if key==0x41 && crate::hotkey::current_modifiers()&2!=0 {edit.select_all=true;}
                    }unsafe{let _=InvalidateRect(hwnd,None,false);}
                }
            }LRESULT(0)
        },
        windows::Win32::UI::WindowsAndMessaging::WM_KEYUP | windows::Win32::UI::WindowsAndMessaging::WM_SYSKEYUP => {
            if !ptr.is_null(){let st=unsafe{&mut *ptr};let changed=basics::record_hotkey(st,wparam.0 as u16,false);commit_and_redraw(hwnd,st,changed);}
            LRESULT(0)
        },
        WM_KEYDOWN | windows::Win32::UI::WindowsAndMessaging::WM_SYSKEYDOWN if wparam.0 == 27 => {
            if !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                basics::finish_edit(st,false);
                st.popup = None;
                st.pressed_action = None;
                st.dragging_list = None;
                if let Some(before) = st.drag_config_before.take() {
                    st.config = before;
                }
                st.dragging_slider = None;
                unsafe {
                    let _ = ReleaseCapture();
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                let changed = st.dragging_list.take().is_some_and(|d| d.changed);
                st.drag_config_before = None;
                st.dragging_slider = None;
                hsv_picker::end_drag(st);
                st.pressed_action = None;
                commit_and_redraw(hwnd, st, changed);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            if !ptr.is_null(){let st=unsafe{&mut *ptr};basics::finish_edit(st,false);}
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(hwnd, usage::TASK_TIMER); }
            if !ptr.is_null() {
                let boxed = unsafe { Box::from_raw(ptr) };
                unsafe {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    let _ = PostMessageW(
                        boxed.owner_hwnd,
                        WM_GLINT_SETTINGS_CLOSED,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
            LRESULT(0)
        }
        WM_KILLFOCUS=>{
            if !ptr.is_null(){let st=unsafe{&mut *ptr};
                if st.native_entry.as_ref().is_none_or(|e|e.id()!=wparam.0 as isize) {
                    let changed=basics::finish_edit(st,!matches!(st.basic_ui.edit.as_ref().map(|e|e.target),Some(basics::EditTarget::Hotkey(_))));commit_and_redraw(hwnd,st,changed);
                }
            }
            LRESULT(0)
        },
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
#[path = "settings_win/native_tests.rs"]
mod native_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn music_page_resets_do_not_replace_other_pages_or_music_sections(){
        let mut c=GlintConfig::default();c.deepseek_api_key="fixture".into();c.music.preferred_source="Player.exe".into();c.music.ignored_apps=vec!["Ignored.exe".into()];c.drag_left_act=7;
        c.music.lyric_cover_color=true;c.music_compact_text=2;c.monitor_options.interval_seconds=2;
        reset_page_config(&mut c,13);assert!(!c.music.lyric_cover_color);assert_eq!(c.music.preferred_source,"Player.exe");assert_eq!(c.drag_left_act,7);assert_eq!(c.deepseek_api_key,"fixture");assert_eq!(c.monitor_options.interval_seconds,2);
        c.music_compact_text=2;reset_page_config(&mut c,16);assert_eq!(c.music_compact_text,2);assert!(c.music.preferred_source.is_empty()&&c.music.ignored_apps.is_empty());assert_eq!(c.drag_left_act,7);
        reset_page_config(&mut c,17);assert_eq!(c.drag_left_act,GlintConfig::default().drag_left_act);assert_eq!(c.music_compact_text,2);
    }
    #[test] fn monitor_reset_preserves_control_center_material_dimensions_and_credentials(){
        let mut c=GlintConfig::default();c.deepseek_api_key="fixture".into();c.theme=ThemeKind::Light;c.panel_scale_pct=120;
        c.set_page_size(PageKind::Monitor,700.0,240.0);c.control_tiles.reverse();let tiles=c.control_tiles.clone();
        c.compact_show_cpu=true;c.compact_show_net=true;c.monitor_options.interval_seconds=2;
        c.set_monitor_color(glint_core::MonitorRole::Cpu,Some(0x123456));reset_page_config(&mut c,6);
        assert_eq!(c.theme,ThemeKind::Light);assert_eq!(c.panel_scale_pct,120);assert_eq!(c.control_tiles,tiles);
        assert_eq!(c.deepseek_api_key,"fixture");assert_eq!(c.page_size_pref(PageKind::Monitor),(700.0,240.0));
        assert_eq!(c.monitor_options.interval_seconds,1);assert!(c.monitor_options.custom.colors.is_empty());
        assert_eq!(c.collapsed_pref().monitor_readings,Some([false;4]));
    }
    #[test]
    fn choice_popup_is_bounded_and_uses_the_same_capacity_when_scrolling() {
        assert_eq!(choice_popup_visible(780.0),10);
        assert_eq!(choice_popup_visible(360.0),9);
        assert_eq!(choice_popup_visible(200.0),4);
        assert_eq!(choice_popup_visible(32.0),1);
    }

    #[test]
    fn control_tile_reset_never_erases_other_pages_or_credentials() {
        let mut cfg = GlintConfig::default();
        cfg.deepseek_api_key = "test-fixture-not-a-key".into();
        cfg.theme = ThemeKind::Light;
        cfg.panel_scale_pct = 120;
        cfg.control_tiles.reverse();
        cfg.keep_awake_minutes = 240;
        reset_page_config(&mut cfg, 5);
        assert_eq!(cfg.control_tiles, GlintConfig::default().control_tiles);
        assert_eq!(
            cfg.keep_awake_minutes,
            GlintConfig::default().keep_awake_minutes
        );
        assert_eq!(cfg.theme, ThemeKind::Light);
        assert_eq!(cfg.panel_scale_pct, 120);
        assert_eq!(cfg.deepseek_api_key, "test-fixture-not-a-key");
    }

    #[test]
    fn expanded_reset_clears_custom_sizes_and_hides_music_again() {
        let mut cfg = GlintConfig::default();
        cfg.set_page_size(PageKind::Controls, 820.0, 340.0);
        cfg.music_page_enabled = true;
        cfg.lock_size = true;
        reset_page_config(&mut cfg, 2);
        assert!(cfg.page_sizes.is_empty());
        assert!(!cfg.music_page_enabled);
        assert_eq!(cfg.lock_size, GlintConfig::default().lock_size);
    }

    #[test]
    fn full_reset_preserves_only_configured_credential() {
        let mut cfg = GlintConfig::default();
        cfg.deepseek_api_key = "test-fixture-not-a-key".into();
        cfg.panel_scale_pct = 150;
        reset_page_config(&mut cfg, 11);
        assert_eq!(cfg.panel_scale_pct, 100);
        assert_eq!(cfg.deepseek_api_key, "test-fixture-not-a-key");
    }

    #[test]
    fn moving_rows_preserves_their_visibility_and_other_lists() {
        let mut cfg = GlintConfig::default();
        cfg.control_tiles[0].visible = false;
        let music = cfg.control_tiles[0];
        let pages = cfg.page_choices.clone();
        assert!(move_row(&mut cfg, ListKind::Tiles, 0, 13));
        assert_eq!(cfg.control_tiles[13], music);
        assert_eq!(cfg.page_choices, pages);
        assert!(!move_row(&mut cfg, ListKind::Tiles, 50, 2));
    }

    #[test]
    fn choice_menus_use_real_durations_and_only_reachable_pages() {
        let mut cfg = GlintConfig::default();
        cfg.set_page_visible(PageKind::Hub, false);
        let pages = choice_items(ChoiceId::OpenPage, &cfg);
        assert!(
            !pages
                .iter()
                .any(|(_, a)| *a == SettingAction::SetOpenPage(3))
        );
        assert!(
            choice_items(ChoiceId::KeepAwake, &cfg)
                .iter()
                .any(|(_, a)| *a == SettingAction::SetKeepAwakeMins(240))
        );
        cfg.device_low_pct = 25;
        assert!(
            choice_items(ChoiceId::Warning, &cfg)
                .iter()
                .all(|(_, a)| matches!(a, SettingAction::SetWarning(v) if *v > 25))
        );
    }

    #[test]
    fn navigation_ids_are_unique_even_when_group_order_differs() {
        let mut seen = std::collections::HashSet::new();
        for item in NAV {
            assert!(seen.insert(item.page));
            assert_eq!(page_title(item.page), item.title);
        }
        assert_eq!(seen.len(), NAV.len());
    }

    #[test]
    fn settings_theme_and_caption_share_the_same_system_following_rule() {
        let mut cfg = GlintConfig::default();
        let mut controls = ControlSnapshot::default();
        cfg.ui_theme_mode = 0;
        controls.dark_mode_on = false;
        assert!(settings_is_light(&cfg, &controls));
        controls.dark_mode_on = true;
        assert!(!settings_is_light(&cfg, &controls));
        cfg.ui_theme_mode = 1;
        assert!(settings_is_light(&cfg, &controls));
        cfg.ui_theme_mode = 2;
        assert!(!settings_is_light(&cfg, &controls));
    }
}

#[cfg(test)]mod agent_reset_tests {
 use super::*;
 #[test]fn agent_reset_preserves_usage_controls_music_and_monitor(){let mut cfg=GlintConfig::default();cfg.agent_watch_dsh=false;cfg.agent_colors=[Some(0x123456);4];cfg.assistant_orb_color=Some(0x654321);cfg.agent_dock_auto_hide=false;cfg.deepseek_api_key="fixture".into();cfg.music.preferred_source="Player.exe".into();cfg.monitor_options.interval_seconds=2;let usage=cfg.usage_settings.clone();reset_page_config(&mut cfg,9);assert!(cfg.agent_watch_dsh&&cfg.agent_dock_auto_hide);assert_eq!(cfg.agent_colors,[None;4]);assert_eq!(cfg.assistant_orb_color,None);assert_eq!(cfg.deepseek_api_key,"fixture");assert_eq!(cfg.music.preferred_source,"Player.exe");assert_eq!(cfg.monitor_options.interval_seconds,2);assert_eq!(serde_json::to_string(&cfg.usage_settings).unwrap(),serde_json::to_string(&usage).unwrap());}
}
