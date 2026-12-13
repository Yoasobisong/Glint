//! Native frameless rounded Direct2D popups for Control Center:
//! 1. Sound Panel (`声音 — 输出设备与应用音量`, BrimDeck `AudioDetailsView` 1:1 port)
//! 2. Screen Timeout Menu (`在此时间后关闭屏幕`, BrimDeck `ScreenTimeout` menu 1:1 port)
//!
//! Uses `WS_EX_LAYERED` + Direct2D WIC 32bppPBGRA render target + `UpdateLayeredWindow` (`ULW_ALPHA`)
//! for razor-sharp anti-aliased rounded corners with zero square DWM frame or swapchain overhead.

use std::sync::OnceLock;

use glint_core::{
    AudioDetailsSnapshot, AudioOutputShape, AudioSessionTarget, SCREEN_TIMEOUT_PRESETS,
    screen_timeout_label,
};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2,
    D2D1_LINE_JOIN_ROUND, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1CreateFactory, ID2D1Factory, ID2D1RenderTarget,
    ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_REGULAR,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, SelectObject,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapCacheOnLoad,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW,
    GetWindowRect, HCURSOR, IDC_ARROW, LoadCursorW, RegisterClassExW, SW_SHOWNOACTIVATE,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WM_CAPTURECHANGED,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, HWND_TOPMOST,
    SWP_NOACTIVATE, SWP_SHOWWINDOW,
};
use windows::core::{PCWSTR, w};

const WM_MOUSELEAVE: u32 = 0x02A3;

const POPUP_CLASS: PCWSTR = w!("GlintControlPopupWindow");
static POPUP_CLASS_REG: OnceLock<()> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupKindTag {
    Sound,
    ScreenTimeout,
}

#[derive(Debug, Clone)]
pub enum ControlPopupKind {
    SoundPanel(AudioDetailsSnapshot),
    ScreenTimeoutMenu { current_seconds: Option<u32> },
}

#[derive(Debug, Clone)]
pub enum ControlPopupAction {
    Close,
    SelectAudioOutput(String),
    SetAppVolume {
        targets: Vec<AudioSessionTarget>,
        volume: f32,
    },
    SetAppMute {
        targets: Vec<AudioSessionTarget>,
        muted: bool,
    },
    SelectScreenTimeout(u32),
}

#[derive(Clone, Copy, Default)]
struct RectF {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl RectF {
    const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

struct SoundLayout {
    width: f32,
    height: f32,
    close_btn: RectF,
    outputs_box: RectF,
    outputs_max_scroll: f32,
    apps_box: RectF,
    apps_max_scroll: f32,
    footer_y: f32,
}

struct TimeoutLayout {
    width: f32,
    height: f32,
    list_box: RectF,
    max_scroll: f32,
}

const SOUND_W: f32 = 392.0;
const SOUND_PAD_X: f32 = 24.0;
const SOUND_OUT_ROW_H: f32 = 54.0;
const SOUND_APP_ROW_H: f32 = 76.0;
const SOUND_OUT_MAX_H: f32 = 166.0;
const SOUND_APP_MAX_H: f32 = 224.0;

const TIMEOUT_W: f32 = 242.0;
const TIMEOUT_ROW_H: f32 = 26.5;
const TIMEOUT_LIST_H: f32 = 351.0; // Shows 13 full rows (1 分钟 .. 5 小时) cleanly without half-clipped bottom row

fn compute_sound_layout(snap: &AudioDetailsSnapshot) -> SoundLayout {
    let inner_w = SOUND_W - SOUND_PAD_X * 2.0;
    let close_btn = RectF::new(SOUND_W - SOUND_PAD_X - 32.0, 20.0, 32.0, 32.0);

    let out_content_h = if snap.outputs.is_empty() {
        44.0
    } else {
        snap.outputs.len() as f32 * SOUND_OUT_ROW_H + 8.0
    };
    let out_h = out_content_h.min(SOUND_OUT_MAX_H);
    let outputs_box = RectF::new(SOUND_PAD_X, 108.0, inner_w, out_h);
    let outputs_max_scroll = (out_content_h - out_h).max(0.0);

    let app_section_y = outputs_box.y + outputs_box.h + 18.0;
    let app_content_h = if snap.apps.is_empty() {
        56.0
    } else {
        snap.apps.len() as f32 * SOUND_APP_ROW_H + 8.0
    };
    let app_h = app_content_h.min(SOUND_APP_MAX_H);
    let apps_box = RectF::new(SOUND_PAD_X, app_section_y + 24.0, inner_w, app_h);
    let apps_max_scroll = (app_content_h - app_h).max(0.0);

    let footer_y = apps_box.y + apps_box.h + 12.0;
    let height = (footer_y + 34.0).round();

    SoundLayout {
        width: SOUND_W,
        height,
        close_btn,
        outputs_box,
        outputs_max_scroll,
        apps_box,
        apps_max_scroll,
        footer_y,
    }
}

fn compute_timeout_layout() -> TimeoutLayout {
    let list_box = RectF::new(0.0, 44.0, TIMEOUT_W, TIMEOUT_LIST_H);
    let content_h = SCREEN_TIMEOUT_PRESETS.len() as f32 * TIMEOUT_ROW_H + 8.0;
    let max_scroll = (content_h - TIMEOUT_LIST_H).max(0.0);
    TimeoutLayout {
        width: TIMEOUT_W,
        height: 44.0 + TIMEOUT_LIST_H + 10.0,
        list_box,
        max_scroll,
    }
}

fn popup_dip_size(kind: &ControlPopupKind) -> (f32, f32) {
    match kind {
        ControlPopupKind::SoundPanel(snap) => {
            let l = compute_sound_layout(snap);
            (l.width, l.height)
        }
        ControlPopupKind::ScreenTimeoutMenu { .. } => {
            let l = compute_timeout_layout();
            (l.width, l.height)
        }
    }
}

struct PopupInner {
    hwnd: HWND,
    kind: ControlPopupKind,
    is_light: bool,
    is_glass: bool,
    font_family: String,
    dpi: f32,
    x_px: i32,
    y_px: i32,
    w_dip: f32,
    h_dip: f32,
    reveal_elapsed: f32,
    reveal_duration: f32,
    hovered_pt: Option<(f32, f32)>,
    outputs_scroll: f32,
    apps_scroll: f32,
    timeout_scroll: f32,
    dragging_app_idx: Option<usize>,
    tracking_leave: bool,
    actions: Vec<ControlPopupAction>,
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    wic: IWICImagingFactory,
    stroke: ID2D1StrokeStyle,
    cached_bgra: Vec<u8>,
    cached_w_px: i32,
    cached_h_px: i32,
}

impl PopupInner {
    fn scale(&self) -> f32 {
        (self.dpi / 96.0).max(1.0)
    }

    fn present_cached(&self) {
        if self.cached_w_px <= 0 || self.cached_h_px <= 0 || self.cached_bgra.is_empty() {
            return;
        }
        let raw = if self.reveal_duration <= 0.001 {
            1.0
        } else {
            (self.reveal_elapsed / self.reveal_duration).clamp(0.0, 1.0)
        };
        let eased = glint_core::soft_out(raw);
        let alpha = (eased * 255.0).round().clamp(1.0, 255.0) as u8;
        let lift = ((1.0 - eased) * 10.0 * self.scale()).round() as i32;
        present_layered_bgra_alpha(
            self.hwnd,
            self.x_px,
            self.y_px - lift,
            self.cached_w_px,
            self.cached_h_px,
            &self.cached_bgra,
            alpha,
        );
    }

    fn sync_size_and_paint(&mut self) {
        let (w_dip, h_dip) = popup_dip_size(&self.kind);
        self.w_dip = w_dip;
        self.h_dip = h_dip;
        let s = self.scale();
        let w_px = (w_dip * s).round().max(1.0) as i32;
        let h_px = (h_dip * s).round().max(1.0) as i32;
        if let Ok(bgra) = render_popup_bgra(
            &self.d2d,
            &self.dwrite,
            &self.wic,
            &self.stroke,
            &self.kind,
            self.is_light,
            self.is_glass,
            &self.font_family,
            self.dpi,
            self.hovered_pt,
            self.outputs_scroll,
            self.apps_scroll,
            self.timeout_scroll,
        ) {
            self.cached_bgra = bgra;
            self.cached_w_px = w_px;
            self.cached_h_px = h_px;
            self.present_cached();
        }
    }

    fn app_slider_rect(apps_box: RectF, row_y: f32) -> RectF {
        RectF::new(apps_box.x + 16.0, row_y + 44.0, apps_box.w - 76.0, 22.0)
    }

    fn app_mute_rect(apps_box: RectF, row_y: f32) -> RectF {
        RectF::new(apps_box.x + apps_box.w - 46.0, row_y + 10.0, 32.0, 32.0)
    }

    fn update_dragged_app_volume(&mut self, x_dip: f32) {
        let Some(idx) = self.dragging_app_idx else {
            return;
        };
        let ControlPopupKind::SoundPanel(ref mut snap) = self.kind else {
            return;
        };
        let layout = compute_sound_layout(snap);
        let Some(app) = snap.apps.get_mut(idx) else {
            return;
        };
        let row_y = layout.apps_box.y + 4.0 + idx as f32 * SOUND_APP_ROW_H - self.apps_scroll;
        let sr = Self::app_slider_rect(layout.apps_box, row_y);
        let pad = 9.0;
        let usable = (sr.w - pad * 2.0).max(1.0);
        let frac = ((x_dip - (sr.x + pad)) / usable).clamp(0.0, 1.0);
        if (app.volume - frac).abs() >= 0.004 || app.mixed {
            app.volume = frac;
            app.mixed = false;
            self.actions.push(ControlPopupAction::SetAppVolume {
                targets: app.targets.clone(),
                volume: frac,
            });
            self.sync_size_and_paint();
        }
    }

    fn handle_mouse_down(&mut self, x_dip: f32, y_dip: f32) {
        match &mut self.kind {
            ControlPopupKind::SoundPanel(snap) => {
                let layout = compute_sound_layout(snap);
                if layout.close_btn.contains(x_dip, y_dip) {
                    self.actions.push(ControlPopupAction::Close);
                    return;
                }
                if layout.outputs_box.contains(x_dip, y_dip) {
                    let rel_y = y_dip - (layout.outputs_box.y + 4.0) + self.outputs_scroll;
                    if rel_y >= 0.0 {
                        let idx = (rel_y / SOUND_OUT_ROW_H) as usize;
                        if let Some(ep) = snap.outputs.get(idx) {
                            if !ep.is_default {
                                let chosen_id = ep.id.clone();
                                for o in &mut snap.outputs {
                                    o.is_default = o.id == chosen_id;
                                }
                                self.actions
                                    .push(ControlPopupAction::SelectAudioOutput(chosen_id));
                                self.sync_size_and_paint();
                            }
                        }
                    }
                    return;
                }
                if layout.apps_box.contains(x_dip, y_dip) {
                    let rel_y = y_dip - (layout.apps_box.y + 4.0) + self.apps_scroll;
                    if rel_y >= 0.0 {
                        let idx = (rel_y / SOUND_APP_ROW_H) as usize;
                        if idx < snap.apps.len() {
                            let row_y = layout.apps_box.y + 4.0 + idx as f32 * SOUND_APP_ROW_H
                                - self.apps_scroll;
                            let mute_r = Self::app_mute_rect(layout.apps_box, row_y);
                            if mute_r.contains(x_dip, y_dip) {
                                let app = &mut snap.apps[idx];
                                app.muted = !app.muted;
                                self.actions.push(ControlPopupAction::SetAppMute {
                                    targets: app.targets.clone(),
                                    muted: app.muted,
                                });
                                self.sync_size_and_paint();
                                return;
                            }
                            let slider_r = Self::app_slider_rect(layout.apps_box, row_y);
                            if slider_r.contains(x_dip, y_dip)
                                || (y_dip >= row_y + 36.0 && y_dip <= row_y + SOUND_APP_ROW_H)
                            {
                                self.dragging_app_idx = Some(idx);
                                unsafe {
                                    SetCapture(self.hwnd);
                                }
                                self.update_dragged_app_volume(x_dip);
                            }
                        }
                    }
                }
            }
            ControlPopupKind::ScreenTimeoutMenu { current_seconds } => {
                let layout = compute_timeout_layout();
                if layout.list_box.contains(x_dip, y_dip) {
                    let rel_y = y_dip - (layout.list_box.y + 4.0) + self.timeout_scroll;
                    if rel_y >= 0.0 {
                        let idx = (rel_y / TIMEOUT_ROW_H) as usize;
                        if let Some(&secs) = SCREEN_TIMEOUT_PRESETS.get(idx) {
                            *current_seconds = Some(secs);
                            self.actions
                                .push(ControlPopupAction::SelectScreenTimeout(secs));
                            self.actions.push(ControlPopupAction::Close);
                        }
                    }
                }
            }
        }
    }

    fn handle_wheel(&mut self, delta: i32, x_dip: f32, y_dip: f32) {
        let step = if delta > 0 { -34.0 } else { 34.0 };
        match &self.kind {
            ControlPopupKind::SoundPanel(snap) => {
                let layout = compute_sound_layout(snap);
                if layout.outputs_box.contains(x_dip, y_dip) && layout.outputs_max_scroll > 0.0 {
                    let next = (self.outputs_scroll + step).clamp(0.0, layout.outputs_max_scroll);
                    if (next - self.outputs_scroll).abs() > 0.1 {
                        self.outputs_scroll = next;
                        self.sync_size_and_paint();
                    }
                } else if layout.apps_max_scroll > 0.0 {
                    let next = (self.apps_scroll + step).clamp(0.0, layout.apps_max_scroll);
                    if (next - self.apps_scroll).abs() > 0.1 {
                        self.apps_scroll = next;
                        self.sync_size_and_paint();
                    }
                }
            }
            ControlPopupKind::ScreenTimeoutMenu { .. } => {
                let layout = compute_timeout_layout();
                if layout.max_scroll > 0.0 {
                    let next = (self.timeout_scroll + step).clamp(0.0, layout.max_scroll);
                    if (next - self.timeout_scroll).abs() > 0.1 {
                        self.timeout_scroll = next;
                        self.sync_size_and_paint();
                    }
                }
            }
        }
    }
}

pub struct ControlPopupWindow {
    hwnd: HWND,
    inner: *mut PopupInner,
}

impl ControlPopupWindow {
    /// Computes iOS / BrimDeck `AudioDockPlacement.Expand` 2nd-layer position so the popup
    /// opens directly over its source control & the expanded island (never hanging off below).
    #[allow(clippy::too_many_arguments)]
    pub fn open_second_layer(
        kind: ControlPopupKind,
        console_rect: RECT,
        source_rect: RECT,
        work_rect: RECT,
        dpi: f32,
        is_light: bool,
        is_glass: bool,
        animations_enabled: bool,
        font_family: &str,
    ) -> windows::core::Result<Self> {
        let (w_dip, h_dip) = popup_dip_size(&kind);
        let scale = (dpi / 96.0).max(1.0);
        let w_px = (w_dip * scale).round() as i32;
        let h_px = (h_dip * scale).round() as i32;
        let inset = (12.0 * scale).round() as i32;

        // Center horizontally over the source tile, preferring to stay tucked cleanly inside the
        // expanded Control Center bounds (2nd-layer iOS sheet overlapping the island), then clamped
        // to the work area.
        let src_cx = (source_rect.left + source_rect.right) / 2;
        let desired_x = src_cx - w_px / 2;
        let console_w = console_rect.right - console_rect.left;
        let anchor_x = if console_w >= w_px + inset * 2 {
            desired_x.clamp(console_rect.left + inset, console_rect.right - inset - w_px)
        } else {
            desired_x
        }
        .clamp(
            work_rect.left + inset,
            (work_rect.right - inset - w_px).max(work_rect.left + inset),
        );

        // Anchor vertically as a 2nd-layer floating sheet overlapping the expanded Control Center
        // (top-aligned when docked near screen top, bottom-aligned when docked near screen bottom).
        let work_mid_y = (work_rect.top + work_rect.bottom) / 2;
        let console_mid_y = (console_rect.top + console_rect.bottom) / 2;
        let desired_y = if console_mid_y > work_mid_y {
            console_rect.bottom - inset - h_px
        } else {
            console_rect.top + inset
        };
        let anchor_y = desired_y.clamp(
            work_rect.top + inset,
            (work_rect.bottom - inset - h_px).max(work_rect.top + inset),
        );

        Self::open_impl(
            kind,
            anchor_x,
            anchor_y,
            work_rect,
            dpi,
            is_light,
            is_glass,
            animations_enabled,
            font_family,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn open(
        kind: ControlPopupKind,
        anchor_x_px: i32,
        anchor_y_px: i32,
        work_rect: RECT,
        dpi: f32,
        is_light: bool,
        font_family: &str,
    ) -> windows::core::Result<Self> {
        Self::open_impl(
            kind,
            anchor_x_px,
            anchor_y_px,
            work_rect,
            dpi,
            is_light,
            false,
            true,
            font_family,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn open_impl(
        kind: ControlPopupKind,
        anchor_x_px: i32,
        anchor_y_px: i32,
        work_rect: RECT,
        dpi: f32,
        is_light: bool,
        is_glass: bool,
        animations_enabled: bool,
        font_family: &str,
    ) -> windows::core::Result<Self> {
        ensure_class_registered()?;
        let (d2d, dwrite, wic, stroke) = create_render_factories()?;
        let (w_dip, h_dip) = popup_dip_size(&kind);
        let scale = (dpi / 96.0).max(1.0);
        let w_px = (w_dip * scale).round() as i32;
        let h_px = (h_dip * scale).round() as i32;
        let pad = (10.0 * scale).round() as i32;

        // Clamp cleanly inside monitor work area.
        let mut x_px = anchor_x_px.clamp(work_rect.left + pad, (work_rect.right - w_px - pad).max(work_rect.left + pad));
        let mut y_px = anchor_y_px;
        if y_px + h_px + pad > work_rect.bottom {
            y_px = (work_rect.bottom - h_px - pad).max(work_rect.top + pad);
        }
        if y_px < work_rect.top + pad {
            y_px = work_rect.top + pad;
        }
        if x_px < work_rect.left + pad {
            x_px = work_rect.left + pad;
        }

        let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None)?.into() };
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                POPUP_CLASS,
                w!("GlintPopup"),
                WS_POPUP,
                x_px,
                y_px,
                w_px,
                h_px,
                None,
                None,
                hinstance,
                None,
            )?
        };

        let reveal_duration = if animations_enabled { 0.21 } else { 0.0 };
        let inner = Box::into_raw(Box::new(PopupInner {
            hwnd,
            kind,
            is_light,
            is_glass,
            font_family: font_family.to_string(),
            dpi,
            x_px,
            y_px,
            w_dip,
            h_dip,
            reveal_elapsed: if animations_enabled { 0.016 } else { 1.0 },
            reveal_duration,
            hovered_pt: None,
            outputs_scroll: 0.0,
            apps_scroll: 0.0,
            timeout_scroll: 0.0,
            dragging_app_idx: None,
            tracking_leave: false,
            actions: Vec::new(),
            d2d,
            dwrite,
            wic,
            stroke,
            cached_bgra: Vec::new(),
            cached_w_px: 0,
            cached_h_px: 0,
        }));

        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, inner as isize);
            (*inner).sync_size_and_paint();
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x_px,
                y_px,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }

        Ok(Self { hwnd, inner })
    }

    /// Advances smooth entrance animation; returns `true` while animating.
    pub fn tick(&mut self, dt_sec: f32) -> bool {
        unsafe {
            let inner = &mut *self.inner;
            if inner.reveal_duration <= 0.001 || inner.reveal_elapsed >= inner.reveal_duration {
                return false;
            }
            inner.reveal_elapsed =
                (inner.reveal_elapsed + dt_sec.clamp(0.0, 0.032)).min(inner.reveal_duration);
            inner.present_cached();
            inner.reveal_elapsed < inner.reveal_duration
        }
    }

    pub fn kind_tag(&self) -> PopupKindTag {
        unsafe {
            match (*self.inner).kind {
                ControlPopupKind::SoundPanel(_) => PopupKindTag::Sound,
                ControlPopupKind::ScreenTimeoutMenu { .. } => PopupKindTag::ScreenTimeout,
            }
        }
    }

    pub fn is_dragging(&self) -> bool {
        unsafe { (*self.inner).dragging_app_idx.is_some() }
    }

    pub fn contains_screen_point(&self, px: i32, py: i32) -> bool {
        let mut r = RECT::default();
        if unsafe { GetWindowRect(self.hwnd, &mut r) }.is_err() {
            return false;
        }
        px >= r.left && px < r.right && py >= r.top && py < r.bottom
    }

    pub fn update_sound_details(&mut self, snap: AudioDetailsSnapshot, is_light: bool, is_glass: bool) {
        unsafe {
            let inner = &mut *self.inner;
            if inner.dragging_app_idx.is_some() {
                return;
            }
            inner.is_light = is_light;
            inner.is_glass = is_glass;
            if let ControlPopupKind::SoundPanel(ref mut cur) = inner.kind {
                *cur = snap;
                let layout = compute_sound_layout(cur);
                inner.outputs_scroll = inner.outputs_scroll.clamp(0.0, layout.outputs_max_scroll);
                inner.apps_scroll = inner.apps_scroll.clamp(0.0, layout.apps_max_scroll);
                inner.sync_size_and_paint();
            }
        }
    }

    pub fn update_screen_timeout(&mut self, current_seconds: Option<u32>, is_light: bool, is_glass: bool) {
        unsafe {
            let inner = &mut *self.inner;
            inner.is_light = is_light;
            inner.is_glass = is_glass;
            if let ControlPopupKind::ScreenTimeoutMenu {
                current_seconds: ref mut cur,
            } = inner.kind
            {
                *cur = current_seconds;
                inner.sync_size_and_paint();
            }
        }
    }

    pub fn poll_actions(&mut self) -> Vec<ControlPopupAction> {
        unsafe { std::mem::take(&mut (*self.inner).actions) }
    }

    pub fn close(self) {
        drop(self);
    }
}

impl Drop for ControlPopupWindow {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.0.is_null() {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(self.hwnd);
            }
            if !self.inner.is_null() {
                let _ = Box::from_raw(self.inner);
                self.inner = std::ptr::null_mut();
            }
        }
    }
}

/// Offscreen BGRA render entry point for `visual_audit` screenshot comparison.
pub fn render_popup_preview_bgra(
    kind: &ControlPopupKind,
    is_light: bool,
    is_glass: bool,
    font_family: &str,
    dpi_scale: f32,
) -> windows::core::Result<(u32, u32, Vec<u8>)> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let (d2d, dwrite, wic, stroke) = create_render_factories()?;
    let dpi = (96.0 * dpi_scale).max(96.0);
    let (w_dip, h_dip) = popup_dip_size(kind);
    let s = (dpi / 96.0).max(1.0);
    let w_px = (w_dip * s).round().max(1.0) as u32;
    let h_px = (h_dip * s).round().max(1.0) as u32;
    let bgra = render_popup_bgra(
        &d2d,
        &dwrite,
        &wic,
        &stroke,
        kind,
        is_light,
        is_glass,
        font_family,
        dpi,
        None,
        0.0,
        0.0,
        0.0,
    )?;
    Ok((w_px, h_px, bgra))
}

fn ensure_class_registered() -> windows::core::Result<()> {
    if POPUP_CLASS_REG.get().is_some() {
        return Ok(());
    }
    unsafe {
        let hinstance: HINSTANCE = GetModuleHandleW(None)?.into();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(popup_wnd_proc),
            hInstance: hinstance,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or(HCURSOR::default()),
            lpszClassName: POPUP_CLASS,
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc);
    }
    let _ = POPUP_CLASS_REG.set(());
    Ok(())
}

unsafe extern "system" fn popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PopupInner };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let inner = unsafe { &mut *ptr };
    match msg {
        WM_MOUSEMOVE => {
            if !inner.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    let _ = TrackMouseEvent(&mut tme);
                }
                inner.tracking_leave = true;
            }
            let x_px = (lparam.0 & 0xFFFF) as i16 as f32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let s = inner.scale();
            let (x_dip, y_dip) = (x_px / s, y_px / s);
            inner.hovered_pt = Some((x_dip, y_dip));
            if inner.dragging_app_idx.is_some() {
                inner.update_dragged_app_volume(x_dip);
            } else {
                inner.sync_size_and_paint();
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            inner.tracking_leave = false;
            inner.hovered_pt = None;
            inner.sync_size_and_paint();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as f32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let s = inner.scale();
            inner.handle_mouse_down(x_px / s, y_px / s);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if inner.dragging_app_idx.take().is_some() {
                unsafe {
                    let _ = ReleaseCapture();
                }
                inner.sync_size_and_paint();
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            inner.dragging_app_idx = None;
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let mut wr = RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut wr) }.is_ok() {
                pt.x -= wr.left;
                pt.y -= wr.top;
            }
            let s = inner.scale();
            inner.handle_wheel(delta, pt.x as f32 / s, pt.y as f32 / s);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn create_render_factories() -> windows::core::Result<(
    ID2D1Factory,
    IDWriteFactory,
    IWICImagingFactory,
    ID2D1StrokeStyle,
)> {
    unsafe {
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let props = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            ..Default::default()
        };
        let stroke = d2d.CreateStrokeStyle(&props, None)?;
        Ok((d2d, dwrite, wic, stroke))
    }
}

fn present_layered_bgra_alpha(
    hwnd: HWND,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    bgra: &[u8],
    const_alpha: u8,
) {
    if w <= 0 || h <= 0 || bgra.len() < (w as usize * h as usize * 4) {
        return;
    }
    unsafe {
        let mem_dc = CreateCompatibleDC(None);
        if mem_dc.0.is_null() {
            return;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(hbmp) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            let _ = DeleteDC(mem_dc);
            return;
        };
        if !bits.is_null() {
            std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, (w * h * 4) as usize);
        }
        let old = SelectObject(mem_dc, hbmp);
        let pt_dst = POINT { x, y };
        let sz = SIZE { cx: w, cy: h };
        let pt_src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: const_alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(
            hwnd,
            None,
            Some(&pt_dst),
            Some(&sz),
            mem_dc,
            Some(&pt_src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        let _ = SelectObject(mem_dc, old);
        let _ = DeleteObject(hbmp);
        let _ = DeleteDC(mem_dc);
    }
}

fn c_hex(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xFF) as f32 / 255.0,
        g: ((hex >> 8) & 0xFF) as f32 / 255.0,
        b: (hex & 0xFF) as f32 / 255.0,
        a,
    }
}

fn make_fmt(
    dwrite: &IDWriteFactory,
    font_family: &str,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    right: bool,
    vcenter: bool,
) -> windows::core::Result<IDWriteTextFormat> {
    let fam: Vec<u16> = if font_family.trim().is_empty() {
        "Segoe UI Variable\0".encode_utf16().collect()
    } else {
        format!("{font_family}\0").encode_utf16().collect()
    };
    unsafe {
        let fmt = dwrite.CreateTextFormat(
            PCWSTR(fam.as_ptr()),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("zh-CN"),
        )?;
        fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        fmt.SetTextAlignment(if right {
            DWRITE_TEXT_ALIGNMENT_TRAILING
        } else {
            DWRITE_TEXT_ALIGNMENT_LEADING
        })?;
        fmt.SetParagraphAlignment(if vcenter {
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER
        } else {
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR
        })?;
        let trimming = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            delimiter: 0,
            delimiterCount: 0,
        };
        if let Ok(ellipsis) = dwrite.CreateEllipsisTrimmingSign(&fmt) {
            let _ = fmt.SetTrimming(&trimming, Some(&ellipsis));
        }
        Ok(fmt)
    }
}

#[allow(clippy::too_many_arguments)]
fn render_popup_bgra(
    d2d: &ID2D1Factory,
    dwrite: &IDWriteFactory,
    wic: &IWICImagingFactory,
    stroke: &ID2D1StrokeStyle,
    kind: &ControlPopupKind,
    is_light: bool,
    is_glass: bool,
    font_family: &str,
    dpi: f32,
    hovered: Option<(f32, f32)>,
    outputs_scroll: f32,
    apps_scroll: f32,
    timeout_scroll: f32,
) -> windows::core::Result<Vec<u8>> {
    let (w_dip, h_dip) = popup_dip_size(kind);
    let s = (dpi / 96.0).max(1.0);
    let w_px = (w_dip * s).round().max(1.0) as u32;
    let h_px = (h_dip * s).round().max(1.0) as u32;

    unsafe {
        let bmp = wic.CreateBitmap(w_px, h_px, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
            ..Default::default()
        };
        let rt = d2d.CreateWicBitmapRenderTarget(&bmp, &rt_props)?;
        rt.BeginDraw();
        rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));

        match kind {
            ControlPopupKind::SoundPanel(snap) => {
                paint_sound_panel(
                    d2d,
                    &rt,
                    dwrite,
                    stroke,
                    snap,
                    is_light,
                    is_glass,
                    font_family,
                    hovered,
                    outputs_scroll,
                    apps_scroll,
                );
            }
            ControlPopupKind::ScreenTimeoutMenu { current_seconds } => {
                paint_timeout_menu(
                    d2d,
                    &rt,
                    dwrite,
                    stroke,
                    *current_seconds,
                    is_light,
                    is_glass,
                    font_family,
                    hovered,
                    timeout_scroll,
                );
            }
        }

        rt.EndDraw(None, None)?;
        let stride = w_px * 4;
        let mut pixels = vec![0u8; (stride * h_px) as usize];
        bmp.CopyPixels(std::ptr::null(), stride, &mut pixels)?;
        Ok(pixels)
    }
}

fn draw_text(
    rt: &ID2D1RenderTarget,
    fmt: &IDWriteTextFormat,
    text: &str,
    r: RectF,
    color: D2D1_COLOR_F,
) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        if let Ok(brush) = rt.CreateSolidColorBrush(&color, None) {
            let rect = D2D_RECT_F {
                left: r.x,
                top: r.y,
                right: r.x + r.w,
                bottom: r.y + r.h,
            };
            rt.DrawText(&wide, fmt, &rect, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, Default::default());
        }
    }
}

fn fill_round_rect(rt: &ID2D1RenderTarget, r: RectF, rad: f32, color: D2D1_COLOR_F) {
    unsafe {
        if let Ok(brush) = rt.CreateSolidColorBrush(&color, None) {
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: r.x,
                    top: r.y,
                    right: r.x + r.w,
                    bottom: r.y + r.h,
                },
                radiusX: rad,
                radiusY: rad,
            };
            rt.FillRoundedRectangle(&rr, &brush);
        }
    }
}

fn stroke_round_rect(rt: &ID2D1RenderTarget, r: RectF, rad: f32, width: f32, color: D2D1_COLOR_F) {
    unsafe {
        if let Ok(brush) = rt.CreateSolidColorBrush(&color, None) {
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: r.x,
                    top: r.y,
                    right: r.x + r.w,
                    bottom: r.y + r.h,
                },
                radiusX: rad,
                radiusY: rad,
            };
            rt.DrawRoundedRectangle(&rr, &brush, width, None);
        }
    }
}

fn fill_gradient_round_rect(
    rt: &ID2D1RenderTarget,
    r: RectF,
    rad: f32,
    c0: D2D1_COLOR_F,
    c1: D2D1_COLOR_F,
    diagonal: bool,
) {
    unsafe {
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: c0 },
            D2D1_GRADIENT_STOP { position: 1.0, color: c1 },
        ];
        if let Ok(coll) = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: r.x, y: r.y },
                endPoint: D2D_POINT_2F {
                    x: if diagonal { r.x + r.w } else { r.x },
                    y: r.y + r.h,
                },
            };
            if let Ok(brush) = rt.CreateLinearGradientBrush(&props, None, &coll) {
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: r.x,
                        top: r.y,
                        right: r.x + r.w,
                        bottom: r.y + r.h,
                    },
                    radiusX: rad,
                    radiusY: rad,
                };
                rt.FillRoundedRectangle(&rr, &brush);
            }
        }
    }
}

fn stroke_diagonal_glass_rim(rt: &ID2D1RenderTarget, r: RectF, rad: f32, width: f32, stops: &[(f32, D2D1_COLOR_F)]) {
    unsafe {
        let d2d_stops: Vec<D2D1_GRADIENT_STOP> = stops
            .iter()
            .map(|&(position, color)| D2D1_GRADIENT_STOP { position, color })
            .collect();
        if let Ok(coll) = rt.CreateGradientStopCollection(&d2d_stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: r.x, y: r.y },
                endPoint: D2D_POINT_2F { x: r.x + r.w, y: r.y + r.h },
            };
            if let Ok(brush) = rt.CreateLinearGradientBrush(&props, None, &coll) {
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: r.x,
                        top: r.y,
                        right: r.x + r.w,
                        bottom: r.y + r.h,
                    },
                    radiusX: rad,
                    radiusY: rad,
                };
                rt.DrawRoundedRectangle(&rr, &brush, width, None);
            }
        }
    }
}

/// Paints the 2nd-layer iOS Control Center popup card in Dark, Light, or Liquid Glass style.
fn draw_popup_shell(rt: &ID2D1RenderTarget, outer: RectF, rad: f32, is_light: bool, is_glass: bool) {
    if is_glass {
        if is_light {
            fill_gradient_round_rect(rt, outer, rad, c_hex(0xFBFCFF, 0.80), c_hex(0xE8EFFA, 0.68), true);
            let sheen = RectF::new(outer.x + 1.0, outer.y + 1.0, outer.w - 2.0, (outer.h * 0.36).min(110.0));
            fill_gradient_round_rect(rt, sheen, (rad - 1.0).max(4.0), c_hex(0xFFFFFF, 0.36), c_hex(0xFFFFFF, 0.0), false);
            stroke_diagonal_glass_rim(
                rt,
                outer,
                rad,
                1.2,
                &[
                    (0.0, c_hex(0xFFFFFF, 0.90)),
                    (0.36, c_hex(0xFFFFFF, 0.28)),
                    (0.68, c_hex(0xFFFFFF, 0.32)),
                    (1.0, c_hex(0xFFFFFF, 0.72)),
                ],
            );
        } else {
            // Luminous frosted dark liquid glass (translucent smoked slate + specular top sheen + 45° catchlight rim)
            fill_gradient_round_rect(rt, outer, rad, c_hex(0x161E2E, 0.78), c_hex(0x0B101C, 0.64), true);
            let sheen = RectF::new(outer.x + 1.0, outer.y + 1.0, outer.w - 2.0, (outer.h * 0.34).min(108.0));
            fill_gradient_round_rect(rt, sheen, (rad - 1.0).max(4.0), c_hex(0xE8F2FF, 0.14), c_hex(0xE8F2FF, 0.0), false);
            stroke_diagonal_glass_rim(
                rt,
                outer,
                rad,
                1.25,
                &[
                    (0.0, c_hex(0xFFFFFF, 0.56)),
                    (0.36, c_hex(0xC8DCFF, 0.12)),
                    (0.68, c_hex(0xD6E8FF, 0.16)),
                    (1.0, c_hex(0xFFFFFF, 0.40)),
                ],
            );
        }
    } else if is_light {
        fill_gradient_round_rect(rt, outer, rad, c_hex(0xFAFBFD, 0.97), c_hex(0xEEF1F7, 0.97), false);
        stroke_round_rect(rt, outer, rad, 1.0, c_hex(0x000000, 0.12));
    } else {
        fill_gradient_round_rect(rt, outer, rad, c_hex(0x141720, 0.97), c_hex(0x0B0D13, 0.97), false);
        stroke_round_rect(rt, outer, rad, 1.0, c_hex(0xFFFFFF, 0.20));
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_sound_panel(
    d2d: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    dwrite: &IDWriteFactory,
    stroke: &ID2D1StrokeStyle,
    snap: &AudioDetailsSnapshot,
    is_light: bool,
    is_glass: bool,
    font_family: &str,
    hovered: Option<(f32, f32)>,
    outputs_scroll: f32,
    apps_scroll: f32,
) {
    let layout = compute_sound_layout(snap);
    let outer = RectF::new(0.5, 0.5, layout.width - 1.0, layout.height - 1.0);
    draw_popup_shell(rt, outer, 26.0, is_light, is_glass);

    let ink1 = if is_light { c_hex(0x141820, 1.0) } else { c_hex(0xF5F7FC, 1.0) };
    let ink2 = if is_light { c_hex(0x5A6272, 0.92) } else { c_hex(0x9FA7B8, 0.92) };
    let ink3 = if is_light { c_hex(0x6D7586, 0.85) } else { c_hex(0x7D8596, 0.90) };
    let accent = c_hex(0x0A84FF, 1.0);
    let hover_bg = if is_light { c_hex(0x000000, 0.055) } else { c_hex(0xFFFFFF, 0.085) };
    let divider = if is_light { c_hex(0x000000, 0.08) } else { c_hex(0xFFFFFF, 0.08) };

    let Ok(f_title) = make_fmt(dwrite, font_family, 22.0, DWRITE_FONT_WEIGHT_BOLD, false, false) else { return };
    let Ok(f_sub) = make_fmt(dwrite, font_family, 12.0, DWRITE_FONT_WEIGHT_REGULAR, false, false) else { return };
    let Ok(f_sec) = make_fmt(dwrite, font_family, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, false, false) else { return };
    let Ok(f_row_b) = make_fmt(dwrite, font_family, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, false, false) else { return };
    let Ok(f_row) = make_fmt(dwrite, font_family, 12.5, DWRITE_FONT_WEIGHT_MEDIUM, false, false) else { return };
    let Ok(f_small) = make_fmt(dwrite, font_family, 11.2, DWRITE_FONT_WEIGHT_REGULAR, false, false) else { return };
    let Ok(f_pct) = make_fmt(dwrite, font_family, 12.0, DWRITE_FONT_WEIGHT_REGULAR, true, true) else { return };

    // Header: speaker/output icon + "声音" + "输出设备与应用音量" + close ×
    let active_shape = snap
        .outputs
        .iter()
        .find(|o| o.is_default)
        .map(|o| o.shape)
        .unwrap_or(AudioOutputShape::Speaker);
    draw_output_shape_icon(d2d, rt, stroke, active_shape, SOUND_PAD_X, 24.0, 30.0, ink1);
    draw_text(rt, &f_title, "声音", RectF::new(SOUND_PAD_X + 42.0, 17.0, 220.0, 30.0), ink1);
    draw_text(
        rt,
        &f_sub,
        "输出设备与应用音量",
        RectF::new(SOUND_PAD_X + 42.0, 46.0, 230.0, 18.0),
        ink2,
    );

    if hovered.is_some_and(|(hx, hy)| layout.close_btn.contains(hx, hy)) {
        fill_round_rect(rt, layout.close_btn, 16.0, hover_bg);
    }
    draw_close_icon(
        rt,
        stroke,
        layout.close_btn.x + 9.5,
        layout.close_btn.y + 9.5,
        13.0,
        ink2,
    );

    // Section 1: "输出到"
    draw_text(rt, &f_sec, "输出到", RectF::new(SOUND_PAD_X, 84.0, 200.0, 18.0), ink2);
    draw_inset_card(rt, layout.outputs_box, 22.0, is_light, is_glass);

    unsafe {
        rt.PushAxisAlignedClip(
            &D2D_RECT_F {
                left: layout.outputs_box.x + 2.0,
                top: layout.outputs_box.y + 2.0,
                right: layout.outputs_box.x + layout.outputs_box.w - 2.0,
                bottom: layout.outputs_box.y + layout.outputs_box.h - 2.0,
            },
            Default::default(),
        );
    }
    if snap.outputs.is_empty() {
        draw_text(
            rt,
            &f_sub,
            "没有可用的音频输出设备",
            RectF::new(layout.outputs_box.x + 16.0, layout.outputs_box.y + 13.0, layout.outputs_box.w - 32.0, 20.0),
            ink3,
        );
    } else {
        for (i, ep) in snap.outputs.iter().enumerate() {
            let ry = layout.outputs_box.y + 4.0 + i as f32 * SOUND_OUT_ROW_H - outputs_scroll;
            let row = RectF::new(layout.outputs_box.x + 4.0, ry, layout.outputs_box.w - 8.0, SOUND_OUT_ROW_H);
            if hovered.is_some_and(|(hx, hy)| layout.outputs_box.contains(hx, hy) && row.contains(hx, hy)) {
                fill_round_rect(rt, RectF::new(row.x + 2.0, row.y + 2.0, row.w - 4.0, row.h - 4.0), 14.0, hover_bg);
            }
            draw_output_shape_icon(d2d, rt, stroke, ep.shape, row.x + 12.0, row.y + 16.0, 21.0, ink1);
            let tx = row.x + 44.0;
            let tw = row.w - 44.0 - if ep.is_default { 36.0 } else { 14.0 };
            draw_text(
                rt,
                if ep.is_default { &f_row_b } else { &f_row },
                &ep.name,
                RectF::new(tx, row.y + 9.0, tw, 18.0),
                ink1,
            );
            let sub = if ep.is_default { "正在使用" } else { ep.shape.subtitle() };
            draw_text(rt, &f_small, sub, RectF::new(tx, row.y + 29.0, tw, 16.0), ink2);
            if ep.is_default {
                draw_check_icon(rt, stroke, row.x + row.w - 28.0, row.y + 18.5, 16.0, accent);
            }
            if i + 1 < snap.outputs.len() {
                unsafe {
                    if let Ok(br) = rt.CreateSolidColorBrush(&divider, None) {
                        rt.DrawLine(
                            D2D_POINT_2F { x: row.x + 44.0, y: row.y + row.h },
                            D2D_POINT_2F { x: row.x + row.w - 12.0, y: row.y + row.h },
                            &br,
                            1.0,
                            None,
                        );
                    }
                }
            }
        }
    }
    unsafe { rt.PopAxisAlignedClip(); }
    draw_scrollbar(rt, layout.outputs_box, outputs_scroll, layout.outputs_max_scroll, is_light);

    // Section 2: "应用音量"
    draw_text(
        rt,
        &f_sec,
        "应用音量",
        RectF::new(SOUND_PAD_X, layout.apps_box.y - 24.0, 200.0, 18.0),
        ink2,
    );
    draw_inset_card(rt, layout.apps_box, 22.0, is_light, is_glass);

    unsafe {
        rt.PushAxisAlignedClip(
            &D2D_RECT_F {
                left: layout.apps_box.x + 2.0,
                top: layout.apps_box.y + 2.0,
                right: layout.apps_box.x + layout.apps_box.w - 2.0,
                bottom: layout.apps_box.y + layout.apps_box.h - 2.0,
            },
            Default::default(),
        );
    }
    if snap.apps.is_empty() {
        draw_text(
            rt,
            &f_sub,
            "暂无应用音频；播放后会出现在这里",
            RectF::new(layout.apps_box.x + 16.0, layout.apps_box.y + 18.0, layout.apps_box.w - 32.0, 20.0),
            ink3,
        );
    } else {
        let track_bg = if is_light { c_hex(0x000000, 0.14) } else { c_hex(0xFFFFFF, 0.22) };
        let fill_col = if is_light { c_hex(0x1C212B, 0.94) } else { c_hex(0xFFFFFF, 0.96) };
        let muted_fill = if is_light { c_hex(0x1C212B, 0.30) } else { c_hex(0xFFFFFF, 0.34) };
        let thumb_col = if is_light { c_hex(0xFFFFFF, 1.0) } else { c_hex(0xFFFFFF, 1.0) };

        for (i, app) in snap.apps.iter().enumerate() {
            let ry = layout.apps_box.y + 4.0 + i as f32 * SOUND_APP_ROW_H - apps_scroll;
            if ry + SOUND_APP_ROW_H < layout.apps_box.y || ry > layout.apps_box.y + layout.apps_box.h {
                continue;
            }
            let row = RectF::new(layout.apps_box.x, ry, layout.apps_box.w, SOUND_APP_ROW_H);
            let mute_r = PopupInner::app_mute_rect(layout.apps_box, ry);
            let text_w = (mute_r.x - (row.x + 16.0) - 6.0).max(40.0);

            draw_text(rt, &f_row_b, &app.name, RectF::new(row.x + 16.0, ry + 10.0, text_w, 18.0), ink1);
            draw_text(rt, &f_small, &app.output_name, RectF::new(row.x + 16.0, ry + 29.0, text_w, 15.0), ink2);

            if hovered.is_some_and(|(hx, hy)| layout.apps_box.contains(hx, hy) && mute_r.contains(hx, hy)) {
                fill_round_rect(rt, mute_r, 16.0, hover_bg);
            }
            draw_speaker_icon(
                d2d,
                rt,
                stroke,
                mute_r.x + 7.5,
                mute_r.y + 7.5,
                17.0,
                app.muted,
                if app.muted { ink3 } else { ink2 },
            );

            // Sleek BrimDeck horizontal slider + white round thumb + percentage readout
            let sr = PopupInner::app_slider_rect(layout.apps_box, ry);
            let track_h = 6.5;
            let track_y = sr.y + (sr.h - track_h) * 0.5;
            let pad = 8.0;
            let track_r = RectF::new(sr.x, track_y, sr.w, track_h);
            fill_round_rect(rt, track_r, track_h * 0.5, track_bg);

            let v = app.volume.clamp(0.0, 1.0);
            let thumb_cx = sr.x + pad + (sr.w - pad * 2.0).max(1.0) * v;
            let active_w = (thumb_cx - sr.x).clamp(track_h, sr.w);
            fill_round_rect(
                rt,
                RectF::new(sr.x, track_y, active_w, track_h),
                track_h * 0.5,
                if app.muted { muted_fill } else { fill_col },
            );
            unsafe {
                let cy = sr.y + sr.h * 0.5;
                let ell = D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: thumb_cx, y: cy },
                    radiusX: 8.5,
                    radiusY: 8.5,
                };
                if let Ok(br) = rt.CreateSolidColorBrush(&thumb_col, None) {
                    rt.FillEllipse(&ell, &br);
                }
                if is_light && let Ok(br) = rt.CreateSolidColorBrush(&c_hex(0x000000, 0.18), None) {
                    rt.DrawEllipse(&ell, &br, 1.0, None);
                }
            }

            let pct_txt = if app.muted {
                "静音".to_string()
            } else if app.mixed {
                "混合".to_string()
            } else {
                format!("{}%", (v * 100.0).round() as u8)
            };
            draw_text(
                rt,
                &f_pct,
                &pct_txt,
                RectF::new(row.x + row.w - 58.0, sr.y, 44.0, sr.h),
                ink2,
            );

            if i + 1 < snap.apps.len() {
                unsafe {
                    if let Ok(br) = rt.CreateSolidColorBrush(&divider, None) {
                        rt.DrawLine(
                            D2D_POINT_2F { x: row.x + 14.0, y: row.y + row.h },
                            D2D_POINT_2F { x: row.x + row.w - 14.0, y: row.y + row.h },
                            &br,
                            1.0,
                            None,
                        );
                    }
                }
            }
        }
    }
    unsafe { rt.PopAxisAlignedClip(); }
    draw_scrollbar(rt, layout.apps_box, apps_scroll, layout.apps_max_scroll, is_light);

    // Footer note
    draw_text(
        rt,
        &f_small,
        "分别调节应用，不改变总音量",
        RectF::new(SOUND_PAD_X, layout.footer_y, layout.width - SOUND_PAD_X * 2.0, 18.0),
        ink3,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_timeout_menu(
    _d2d: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    dwrite: &IDWriteFactory,
    stroke: &ID2D1StrokeStyle,
    current_seconds: Option<u32>,
    is_light: bool,
    is_glass: bool,
    font_family: &str,
    hovered: Option<(f32, f32)>,
    scroll: f32,
) {
    let layout = compute_timeout_layout();
    let outer = RectF::new(0.5, 0.5, layout.width - 1.0, layout.height - 1.0);
    draw_popup_shell(rt, outer, 20.0, is_light, is_glass);

    let ink1 = if is_light { c_hex(0x141820, 1.0) } else { c_hex(0xF3F6FC, 1.0) };
    let ink2 = if is_light { c_hex(0x5E6676, 0.92) } else { c_hex(0x8E96A8, 0.95) };
    let hover_bg = if is_light { c_hex(0x000000, 0.06) } else { c_hex(0xFFFFFF, 0.09) };
    let accent = c_hex(0x0A84FF, 1.0);

    let Ok(f_hdr) = make_fmt(dwrite, font_family, 12.8, DWRITE_FONT_WEIGHT_REGULAR, false, true) else { return };
    let Ok(f_item) = make_fmt(dwrite, font_family, 13.4, DWRITE_FONT_WEIGHT_REGULAR, false, true) else { return };
    let Ok(f_item_b) = make_fmt(dwrite, font_family, 13.4, DWRITE_FONT_WEIGHT_MEDIUM, false, true) else { return };

    draw_text(
        rt,
        &f_hdr,
        "在此时间后关闭屏幕",
        RectF::new(18.0, 12.0, layout.width - 36.0, 24.0),
        ink2,
    );

    unsafe {
        rt.PushAxisAlignedClip(
            &D2D_RECT_F {
                left: 0.0,
                top: layout.list_box.y,
                right: layout.width,
                bottom: layout.list_box.y + layout.list_box.h,
            },
            Default::default(),
        );
    }

    for (i, &secs) in SCREEN_TIMEOUT_PRESETS.iter().enumerate() {
        let ry = layout.list_box.y + 4.0 + i as f32 * TIMEOUT_ROW_H - scroll;
        if ry + TIMEOUT_ROW_H < layout.list_box.y || ry > layout.list_box.y + layout.list_box.h {
            continue;
        }
        let row = RectF::new(10.0, ry, layout.width - 24.0, TIMEOUT_ROW_H);
        let active = current_seconds == Some(secs);
        if hovered.is_some_and(|(hx, hy)| layout.list_box.contains(hx, hy) && row.contains(hx, hy)) {
            fill_round_rect(rt, row, 8.0, hover_bg);
        }
        if active {
            draw_check_icon(rt, stroke, 15.0, ry + 7.5, 14.0, accent);
        }
        let label = screen_timeout_label(secs);
        draw_text(
            rt,
            if active { &f_item_b } else { &f_item },
            &label,
            RectF::new(34.0, ry, layout.width - 52.0, TIMEOUT_ROW_H),
            ink1,
        );
    }

    unsafe { rt.PopAxisAlignedClip(); }
    draw_scrollbar(
        rt,
        RectF::new(0.0, 12.0, layout.width - 3.0, layout.height - 24.0),
        scroll,
        layout.max_scroll,
        is_light,
    );
}

fn draw_inset_card(rt: &ID2D1RenderTarget, r: RectF, rad: f32, is_light: bool, is_glass: bool) {
    if is_glass {
        if is_light {
            fill_gradient_round_rect(rt, r, rad, c_hex(0xFFFFFF, 0.52), c_hex(0xEEF4FF, 0.34), true);
            stroke_diagonal_glass_rim(
                rt,
                r,
                rad,
                1.0,
                &[
                    (0.0, c_hex(0xFFFFFF, 0.78)),
                    (0.40, c_hex(0xFFFFFF, 0.16)),
                    (0.70, c_hex(0xFFFFFF, 0.18)),
                    (1.0, c_hex(0xFFFFFF, 0.54)),
                ],
            );
        } else {
            fill_gradient_round_rect(rt, r, rad, c_hex(0xFFFFFF, 0.14), c_hex(0xD8E6FF, 0.06), true);
            stroke_diagonal_glass_rim(
                rt,
                r,
                rad,
                1.0,
                &[
                    (0.0, c_hex(0xFFFFFF, 0.46)),
                    (0.36, c_hex(0xFFFFFF, 0.09)),
                    (0.68, c_hex(0xFFFFFF, 0.12)),
                    (1.0, c_hex(0xFFFFFF, 0.32)),
                ],
            );
        }
    } else if is_light {
        fill_gradient_round_rect(rt, r, rad, c_hex(0xFFFFFF, 0.84), c_hex(0xF3F6FB, 0.72), true);
        stroke_round_rect(rt, r, rad, 1.0, c_hex(0x000000, 0.08));
    } else {
        fill_gradient_round_rect(rt, r, rad, c_hex(0xFFFFFF, 0.085), c_hex(0xD8E6FF, 0.04), true);
        stroke_round_rect(rt, r, rad, 1.0, c_hex(0xFFFFFF, 0.16));
    }
}

fn draw_scrollbar(
    rt: &ID2D1RenderTarget,
    box_r: RectF,
    scroll: f32,
    max_scroll: f32,
    is_light: bool,
) {
    if max_scroll <= 0.5 {
        return;
    }
    let track_h = (box_r.h - 18.0).max(20.0);
    let thumb_h = (track_h * (box_r.h / (box_r.h + max_scroll))).clamp(22.0, track_h);
    let frac = (scroll / max_scroll).clamp(0.0, 1.0);
    let ty = box_r.y + 9.0 + (track_h - thumb_h) * frac;
    let col = if is_light {
        c_hex(0x000000, 0.24)
    } else {
        c_hex(0xFFFFFF, 0.34)
    };
    fill_round_rect(rt, RectF::new(box_r.x + box_r.w - 6.5, ty, 3.0, thumb_h), 1.5, col);
}

fn draw_close_icon(
    rt: &ID2D1RenderTarget,
    stroke: &ID2D1StrokeStyle,
    x: f32,
    y: f32,
    sz: f32,
    color: D2D1_COLOR_F,
) {
    unsafe {
        if let Ok(br) = rt.CreateSolidColorBrush(&color, None) {
            rt.DrawLine(
                D2D_POINT_2F { x, y },
                D2D_POINT_2F { x: x + sz, y: y + sz },
                &br,
                1.6,
                stroke,
            );
            rt.DrawLine(
                D2D_POINT_2F { x: x + sz, y },
                D2D_POINT_2F { x, y: y + sz },
                &br,
                1.6,
                stroke,
            );
        }
    }
}

fn draw_check_icon(
    rt: &ID2D1RenderTarget,
    stroke: &ID2D1StrokeStyle,
    x: f32,
    y: f32,
    sz: f32,
    color: D2D1_COLOR_F,
) {
    let s = sz / 24.0;
    let p = |ux: f32, uy: f32| D2D_POINT_2F { x: x + ux * s, y: y + uy * s };
    unsafe {
        if let Ok(br) = rt.CreateSolidColorBrush(&color, None) {
            rt.DrawLine(p(4.5, 12.8), p(9.6, 18.0), &br, (2.3 * s).max(1.5), stroke);
            rt.DrawLine(p(9.6, 18.0), p(19.6, 6.8), &br, (2.3 * s).max(1.5), stroke);
        }
    }
}

fn draw_output_shape_icon(
    d2d: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    stroke: &ID2D1StrokeStyle,
    shape: AudioOutputShape,
    x: f32,
    y: f32,
    sz: f32,
    color: D2D1_COLOR_F,
) {
    match shape {
        AudioOutputShape::Display => {
            let s = sz / 24.0;
            let sw = (1.85 * s).max(1.3);
            unsafe {
                if let Ok(br) = rt.CreateSolidColorBrush(&color, None) {
                    let back = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: x + 2.5 * s,
                            top: y + 4.5 * s,
                            right: x + 15.5 * s,
                            bottom: y + 14.8 * s,
                        },
                        radiusX: 2.3 * s,
                        radiusY: 2.3 * s,
                    };
                    let front = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: x + 8.5 * s,
                            top: y + 9.2 * s,
                            right: x + 21.5 * s,
                            bottom: y + 19.5 * s,
                        },
                        radiusX: 2.3 * s,
                        radiusY: 2.3 * s,
                    };
                    rt.DrawRoundedRectangle(&back, &br, sw, stroke);
                    rt.DrawRoundedRectangle(&front, &br, sw, stroke);
                }
            }
        }
        AudioOutputShape::Headphones
        | AudioOutputShape::BluetoothHeadphones
        | AudioOutputShape::Earbuds => {
            let s = sz / 24.0;
            let sw = (2.1 * s).max(1.4);
            unsafe {
                if let Ok(br) = rt.CreateSolidColorBrush(&color, None) {
                    if let Ok(geo) = d2d.CreatePathGeometry()
                        && let Ok(sink) = geo.Open()
                    {
                        sink.BeginFigure(
                            D2D_POINT_2F { x: x + 4.6 * s, y: y + 13.5 * s },
                            D2D1_FIGURE_BEGIN_HOLLOW,
                        );
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: D2D_POINT_2F { x: x + 19.4 * s, y: y + 13.5 * s },
                            size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F {
                                width: 7.4 * s,
                                height: 7.8 * s,
                            },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        let _ = sink.Close();
                        rt.DrawGeometry(&geo, &br, sw, stroke);
                    }
                    let lcup = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: x + 2.8 * s,
                            top: y + 12.4 * s,
                            right: x + 7.2 * s,
                            bottom: y + 19.6 * s,
                        },
                        radiusX: 2.1 * s,
                        radiusY: 2.1 * s,
                    };
                    let rcup = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: x + 16.8 * s,
                            top: y + 12.4 * s,
                            right: x + 21.2 * s,
                            bottom: y + 19.6 * s,
                        },
                        radiusX: 2.1 * s,
                        radiusY: 2.1 * s,
                    };
                    rt.FillRoundedRectangle(&lcup, &br);
                    rt.FillRoundedRectangle(&rcup, &br);
                }
            }
        }
        AudioOutputShape::Speaker => {
            draw_speaker_icon(d2d, rt, stroke, x, y, sz, false, color);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_speaker_icon(
    d2d: &ID2D1Factory,
    rt: &ID2D1RenderTarget,
    stroke: &ID2D1StrokeStyle,
    x: f32,
    y: f32,
    sz: f32,
    muted: bool,
    color: D2D1_COLOR_F,
) {
    let s = sz / 24.0;
    let p = |ux: f32, uy: f32| D2D_POINT_2F { x: x + ux * s, y: y + uy * s };
    unsafe {
        let Ok(br) = rt.CreateSolidColorBrush(&color, None) else {
            return;
        };
        if let Ok(geo) = d2d.CreatePathGeometry()
            && let Ok(sink) = geo.Open()
        {
            sink.BeginFigure(p(3.2, 9.5), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(p(7.2, 9.5));
            sink.AddLine(p(12.2, 5.2));
            sink.AddLine(p(12.8, 5.6));
            sink.AddLine(p(12.8, 18.4));
            sink.AddLine(p(12.2, 18.8));
            sink.AddLine(p(7.2, 14.5));
            sink.AddLine(p(3.2, 14.5));
            sink.AddLine(p(2.4, 13.7));
            sink.AddLine(p(2.4, 10.3));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            rt.FillGeometry(&geo, &br, None);
        }
        let sw = (1.85 * s).max(1.25);
        if muted {
            rt.DrawLine(p(15.5, 9.0), p(21.2, 14.7), &br, sw, stroke);
            rt.DrawLine(p(21.2, 9.0), p(15.5, 14.7), &br, sw, stroke);
        } else {
            for (r, dy) in [(3.5_f32, 3.0_f32), (6.4_f32, 5.6_f32)] {
                if let Ok(geo) = d2d.CreatePathGeometry()
                    && let Ok(sink) = geo.Open()
                {
                    let sx = 12.6 + (r * r - dy * dy).max(0.0).sqrt();
                    sink.BeginFigure(p(sx, 12.0 - dy), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: p(sx, 12.0 + dy),
                        size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F {
                            width: r * s,
                            height: r * s,
                        },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: D2D1_ARC_SIZE_SMALL,
                    });
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    rt.DrawGeometry(&geo, &br, sw, stroke);
                }
            }
        }
    }
}
