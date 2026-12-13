//! 1:1 Direct2D port of BrimDeck's `HsvColorPicker.cs` + `SettingsWindow.cs` color popup:
//! - 2D Saturation/Value gradient canvas (GPU Direct2D linear gradients) with draggable circular thumb
//! - Horizontal Rainbow Hue strip with draggable circular thumb (+ optional Alpha strip for theme tokens)
//! - 2×6 preset color swatches with active white ring
//! - Bottom bar: live preview dot, `# RRGGBB` editable hex field, `默认`/`撤销`, and `确定` commit button.

use super::basics::{self, Action, ColorTarget};
use super::*;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D1_COLOR_F, D2D1_GRADIENT_STOP,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_ROUNDED_RECT,
};

/// Exact BrimDeck 12-swatch palette (2 rows × 6 columns, matching dark/light panel themes).
const DEFAULT_SWATCHES: [u32; 12] = [
    0xE5A385, 0xF0B478, 0xDFC58C, 0x98DBB0, 0x88D6C8, 0x9CB9FF,
    0xBDA9FF, 0xE3A0D0, 0xE58383, 0xD4D5DF, 0x909299, 0xF5F5F7,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DragPart {
    Sv,
    Hue,
    Alpha,
}

#[derive(Debug, Clone)]
pub(super) struct HsvPickerState {
    pub target: ColorTarget,
    pub h: f32, // 0..360
    pub s: f32, // 0..1
    pub v: f32, // 0..1
    pub a: f32, // 0..1
    pub initial_hex: String,
    pub sv_rect: RectF,
    pub hue_rect: RectF,
    pub alpha_rect: Option<RectF>,
    pub dragging: Option<DragPart>,
}

impl HsvPickerState {
    pub(super) fn from_hex(target: ColorTarget, hex: &str) -> Self {
        let col = glint_core::parse_theme_color(hex)
            .unwrap_or(glint_core::Color4::from_hex(0xFFFFFF, 1.0));
        let (h, s, v) = rgb_to_hsv(col.r, col.g, col.b);
        Self {
            target,
            h,
            s,
            v,
            a: if target.supports_alpha() { col.a.clamp(0.0, 1.0) } else { 1.0 },
            initial_hex: hex.trim().to_ascii_uppercase(),
            sv_rect: RectF::new(0.0, 0.0, 0.0, 0.0),
            hue_rect: RectF::new(0.0, 0.0, 0.0, 0.0),
            alpha_rect: None,
            dragging: None,
        }
    }

    #[allow(dead_code)]
    pub(super) fn set_from_hex(&mut self, hex: &str) {
        let Some(col) = glint_core::parse_theme_color(hex) else {
            return;
        };
        let (h, s, v) = rgb_to_hsv(col.r, col.g, col.b);
        // Grays and black have no hue of their own; keep the strip's last hue (BrimDeck HsvColorPicker.cs:83).
        if s > 0.001 && v > 0.001 {
            self.h = h;
        }
        self.s = s;
        self.v = v;
        if self.target.supports_alpha() {
            self.a = col.a.clamp(0.0, 1.0);
        } else {
            self.a = 1.0;
        }
    }

    pub(super) fn rgb_u32(&self) -> u32 {
        let (r, g, b) = hsv_to_rgb(self.h, self.s, self.v);
        ((r.clamp(0.0, 1.0) * 255.0).round() as u32) << 16
            | ((g.clamp(0.0, 1.0) * 255.0).round() as u32) << 8
            | ((b.clamp(0.0, 1.0) * 255.0).round() as u32)
    }

    pub(super) fn pending_hex(&self) -> String {
        let rgb = self.rgb_u32();
        if self.target.supports_alpha() {
            let alpha_u8 = (self.a.clamp(0.0, 1.0) * 255.0).round() as u32;
            if alpha_u8 < 255 || self.initial_hex.trim_start_matches('#').len() == 8 {
                return format!("#{alpha_u8:02X}{rgb:06X}");
            }
        }
        format!("#{rgb:06X}")
    }

    pub(super) fn is_dirty(&self) -> bool {
        !self.pending_hex().eq_ignore_ascii_case(&self.initial_hex)
    }

    pub(super) fn update_from_point(&mut self, part: DragPart, x: f32, y: f32) {
        match part {
            DragPart::Sv => {
                if self.sv_rect.w > 0.0 && self.sv_rect.h > 0.0 {
                    self.s = ((x - self.sv_rect.x) / self.sv_rect.w).clamp(0.0, 1.0);
                    self.v = (1.0 - (y - self.sv_rect.y) / self.sv_rect.h).clamp(0.0, 1.0);
                }
            }
            DragPart::Hue => {
                if self.hue_rect.w > 0.0 {
                    let t = ((x - self.hue_rect.x) / self.hue_rect.w).clamp(0.0, 1.0);
                    self.h = (t * 360.0).min(359.9);
                }
            }
            DragPart::Alpha => {
                if let Some(ar) = self.alpha_rect {
                    if ar.w > 0.0 {
                        self.a = ((x - ar.x) / ar.w).clamp(0.0, 1.0);
                    }
                }
            }
        }
    }
}

pub(super) fn rgb_to_hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= 1e-6 {
        0.0
    } else if (max - r).abs() <= 1e-6 {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if (max - g).abs() <= 1e-6 {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max <= 1e-6 { 0.0 } else { d / max };
    (h.clamp(0.0, 359.9), s.clamp(0.0, 1.0), max.clamp(0.0, 1.0))
}

pub(super) fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let h = h.rem_euclid(360.0);
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    (r1 + m, g1 + m, b1 + m)
}

fn d2d_rgb(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

fn fill_linear_gradient_rr(
    cv: &Canvas,
    r: RectF,
    radius: f32,
    start: (f32, f32),
    end: (f32, f32),
    stops: &[D2D1_GRADIENT_STOP],
) {
    unsafe {
        let Ok(coll) = cv.rt.CreateGradientStopCollection(
            stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        ) else {
            return;
        };
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: D2D_POINT_2F { x: start.0, y: start.1 },
            endPoint: D2D_POINT_2F { x: end.0, y: end.1 },
        };
        let Ok(brush) = cv.rt.CreateLinearGradientBrush(&props, None, &coll) else {
            return;
        };
        let rr = D2D1_ROUNDED_RECT {
            rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                left: r.x,
                top: r.y,
                right: r.x + r.w,
                bottom: r.y + r.h,
            },
            radiusX: radius,
            radiusY: radius,
        };
        cv.rt.FillRoundedRectangle(&rr, &brush);
    }
}

fn picker_swatches(target: ColorTarget, cfg: &GlintConfig, ui: &basics::UiState) -> Vec<u32> {
    match target {
        ColorTarget::Device(..) => vec![
            0x30D158, 0x6DE38B, 0xE2C275, 0xFF3B30, 0x38A3FF, 0x5CE1E6,
            0x9B7BFF, 0xEAA4C8, 0xF0B478, 0xD4D5DF, 0x909299, 0xFFFFFF,
        ],
        ColorTarget::Wave => {
            let mut out: Vec<u32> = WAVE_SWATCHES.iter().map(|(hex, _)| *hex).collect();
            for &hex in &DEFAULT_SWATCHES {
                if out.len() >= 12 {
                    break;
                }
                if !out.contains(&hex) {
                    out.push(hex);
                }
            }
            out.truncate(12);
            out
        }
        _ => {
            let mut out: Vec<u32> = ui
                .theme(cfg)
                .resolved()
                .swatches
                .iter()
                .filter_map(|s| glint_core::parse_theme_color(s))
                .map(|c| {
                    ((c.r * 255.0).round() as u32) << 16
                        | ((c.g * 255.0).round() as u32) << 8
                        | ((c.b * 255.0).round() as u32)
                })
                .take(12)
                .collect();
            if out.is_empty() {
                out = DEFAULT_SWATCHES.to_vec();
            }
            out
        }
    }
}

pub(super) struct PickerGeometry {
    pub card: RectF,
    pub sv_rect: RectF,
    pub hue_rect: RectF,
    pub alpha_rect: Option<RectF>,
    pub swatches_top: f32,
    pub bottom_top: f32,
}

pub(super) fn compute_geometry(
    anchor: RectF,
    target: ColorTarget,
    swatch_count: usize,
    w: f32,
    h: f32,
) -> PickerGeometry {
    let pad = 12.0;
    let inner_w = 246.0_f32.min((w - SIDEBAR_W - 48.0).max(200.0));
    let pw = inner_w + pad * 2.0;
    let sv_h = 132.0;
    let hue_h = 16.0;
    let alpha_extra = if target.supports_alpha() { 26.0 } else { 0.0 };
    let swatch_rows = swatch_count.div_ceil(6).max(1) as f32;
    let swatch_h = swatch_rows * 31.0;
    let bottom_h = 28.0;
    let ph = pad + sv_h + 10.0 + hue_h + alpha_extra + 12.0 + swatch_h + 10.0 + bottom_h + pad;

    let x = (anchor.x + anchor.w * 0.5 - pw * 0.5)
        .clamp(SIDEBAR_W + 12.0, (w - pw - 12.0).max(SIDEBAR_W + 12.0));
    let y = if anchor.y + anchor.h + 6.0 + ph <= h - 8.0 {
        anchor.y + anchor.h + 6.0
    } else {
        (anchor.y - ph - 6.0).max(12.0).min((h - ph - 12.0).max(12.0))
    };

    let ix = x + pad;
    let mut cy = y + pad;
    let sv_rect = RectF::new(ix, cy, inner_w, sv_h);
    cy += sv_h + 10.0;
    let hue_rect = RectF::new(ix, cy, inner_w, hue_h);
    cy += hue_h;
    let alpha_rect = if target.supports_alpha() {
        cy += 10.0;
        let ar = RectF::new(ix, cy, inner_w, hue_h);
        cy += hue_h;
        Some(ar)
    } else {
        None
    };
    let swatches_top = cy + 12.0;
    let bottom_top = swatches_top + swatch_h + 10.0;

    PickerGeometry {
        card: RectF::new(x, y, pw, ph),
        sv_rect,
        hue_rect,
        alpha_rect,
        swatches_top,
        bottom_top,
    }
}

pub(super) fn ensure_picker<'a>(
    ui: &'a mut basics::UiState,
    cfg: &GlintConfig,
    target: ColorTarget,
) -> &'a mut HsvPickerState {
    let needs_init = ui.color_picker.as_ref().is_none_or(|p| p.target != target);
    if needs_init {
        let cur = basics::color_text_for(target, cfg, ui);
        ui.color_picker = Some(HsvPickerState::from_hex(target, &cur));
    }
    ui.color_picker.as_mut().unwrap()
}

pub(super) fn open_picker(st: &mut SettingsState, target: ColorTarget, anchor: RectF) {
    let cur = basics::color_text_for(target, &st.config, &st.basic_ui);
    st.basic_ui.color_picker = Some(HsvPickerState::from_hex(target, &cur));
    st.popup = Some(Popup {
        anchor,
        kind: PopupKind::ThemeColor(target),
    });
}

pub(super) fn begin_drag(st: &mut SettingsState, x: f32, y: f32) -> bool {
    let Some(Popup {
        anchor,
        kind: PopupKind::ThemeColor(target),
    }) = st.popup
    else {
        return false;
    };
    let sz = unsafe { st.rt.GetSize() };
    let swatch_count = picker_swatches(target, &st.config, &st.basic_ui).len();
    let geom = compute_geometry(anchor, target, swatch_count, sz.width, sz.height);
    let picker = ensure_picker(&mut st.basic_ui, &st.config, target);
    picker.sv_rect = geom.sv_rect;
    picker.hue_rect = geom.hue_rect;
    picker.alpha_rect = geom.alpha_rect;

    let part = if picker.sv_rect.contains(x, y) {
        Some(DragPart::Sv)
    } else if picker.hue_rect.contains(x, y) {
        Some(DragPart::Hue)
    } else if picker.alpha_rect.is_some_and(|r| r.contains(x, y)) {
        Some(DragPart::Alpha)
    } else {
        None
    };
    let Some(part) = part else {
        return false;
    };
    picker.dragging = Some(part);
    picker.update_from_point(part, x, y);
    true
}

pub(super) fn update_drag(st: &mut SettingsState, x: f32, y: f32) -> bool {
    let Some(picker) = st.basic_ui.color_picker.as_mut() else {
        return false;
    };
    let Some(part) = picker.dragging else {
        return false;
    };
    picker.update_from_point(part, x, y);
    true
}

pub(super) fn end_drag(st: &mut SettingsState) -> bool {
    let Some(picker) = st.basic_ui.color_picker.as_mut() else {
        return false;
    };
    picker.dragging.take().is_some()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_color_popup(
    cv: &Canvas,
    fonts: &SettingsFonts,
    anchor: RectF,
    target: ColorTarget,
    cfg: &GlintConfig,
    basic_ui: &basics::UiState,
    w: f32,
    h: f32,
    hovered: Option<(f32, f32)>,
    hits: &mut Vec<HitZone>,
) {
    let swatches = picker_swatches(target, cfg, basic_ui);
    let geom = compute_geometry(anchor, target, swatches.len(), w, h);

    // Read active picker state or compute fresh from current color (for offscreen previews)
    let fallback;
    let picker = match basic_ui.color_picker.as_ref().filter(|p| p.target == target) {
        Some(p) => p,
        None => {
            let cur = basics::color_text_for(target, cfg, basic_ui);
            fallback = HsvPickerState::from_hex(target, &cur);
            &fallback
        }
    };

    let hue = picker.h;
    let sat = picker.s;
    let val = picker.v;
    let alpha = picker.a;
    let pending_rgb = picker.rgb_u32();
    let pending_hex = picker.pending_hex();
    let dirty = picker.is_dirty();

    // 1. Popup card container (absorbs clicks on empty card padding so popup doesn't close)
    let card = geom.card;
    cv.fill_rr(card.x, card.y, card.w, card.h, 9.0, cv.color(0x202026, 1.0));
    cv.stroke_rr(
        card.x + 0.5,
        card.y + 0.5,
        card.w - 1.0,
        card.h - 1.0,
        8.5,
        1.0,
        cv.color(COL_SWITCH_OFF, 0.85),
    );
    hits.push(HitZone {
        rect: card,
        action: SettingAction::Noop,
        in_sidebar: false,
    });

    // 2. Saturation / Value 2D square
    let sv = geom.sv_rect;
    let (hr, hg, hb) = hsv_to_rgb(hue, 1.0, 1.0);
    cv.fill_rr(sv.x, sv.y, sv.w, sv.h, 6.0, d2d_rgb(hr, hg, hb, 1.0));
    fill_linear_gradient_rr(
        cv,
        sv,
        6.0,
        (sv.x, sv.y),
        (sv.x + sv.w, sv.y),
        &[
            D2D1_GRADIENT_STOP { position: 0.0, color: d2d_rgb(1.0, 1.0, 1.0, 1.0) },
            D2D1_GRADIENT_STOP { position: 1.0, color: d2d_rgb(1.0, 1.0, 1.0, 0.0) },
        ],
    );
    fill_linear_gradient_rr(
        cv,
        sv,
        6.0,
        (sv.x, sv.y),
        (sv.x, sv.y + sv.h),
        &[
            D2D1_GRADIENT_STOP { position: 0.0, color: d2d_rgb(0.0, 0.0, 0.0, 0.0) },
            D2D1_GRADIENT_STOP { position: 1.0, color: d2d_rgb(0.0, 0.0, 0.0, 1.0) },
        ],
    );
    cv.stroke_rr(
        sv.x + 0.5,
        sv.y + 0.5,
        sv.w - 1.0,
        sv.h - 1.0,
        5.5,
        1.0,
        cv.color(COL_SWITCH_OFF, 0.55),
    );
    // SV circular thumb
    let (cr, cg, cb) = hsv_to_rgb(hue, sat, val);
    let sv_tx = (sv.x + sat * sv.w).clamp(sv.x + 1.0, sv.x + sv.w - 1.0);
    let sv_ty = (sv.y + (1.0 - val) * sv.h).clamp(sv.y + 1.0, sv.y + sv.h - 1.0);
    cv.fill_circle(sv_tx, sv_ty + 0.8, 8.2, d2d_rgb(0.0, 0.0, 0.0, 0.42));
    cv.fill_circle(sv_tx, sv_ty, 6.8, d2d_rgb(cr, cg, cb, 1.0));
    cv.stroke_circle(sv_tx, sv_ty, 6.8, 2.0, d2d_rgb(1.0, 1.0, 1.0, 0.98));

    // 3. Rainbow Hue strip (12 DIP pill centered inside 16 DIP hit rect)
    let hue_r = geom.hue_rect;
    let strip_r = RectF::new(hue_r.x, hue_r.y + 2.0, hue_r.w, 12.0);
    fill_linear_gradient_rr(
        cv,
        strip_r,
        6.0,
        (strip_r.x, strip_r.y),
        (strip_r.x + strip_r.w, strip_r.y),
        &[
            D2D1_GRADIENT_STOP { position: 0.0 / 6.0, color: d2d_rgb(1.0, 0.0, 0.0, 1.0) },
            D2D1_GRADIENT_STOP { position: 1.0 / 6.0, color: d2d_rgb(1.0, 1.0, 0.0, 1.0) },
            D2D1_GRADIENT_STOP { position: 2.0 / 6.0, color: d2d_rgb(0.0, 1.0, 0.0, 1.0) },
            D2D1_GRADIENT_STOP { position: 3.0 / 6.0, color: d2d_rgb(0.0, 1.0, 1.0, 1.0) },
            D2D1_GRADIENT_STOP { position: 4.0 / 6.0, color: d2d_rgb(0.0, 0.0, 1.0, 1.0) },
            D2D1_GRADIENT_STOP { position: 5.0 / 6.0, color: d2d_rgb(1.0, 0.0, 1.0, 1.0) },
            D2D1_GRADIENT_STOP { position: 6.0 / 6.0, color: d2d_rgb(1.0, 0.0, 0.0, 1.0) },
        ],
    );
    let hue_tx = (hue_r.x + (hue / 360.0) * hue_r.w).clamp(hue_r.x + 6.0, hue_r.x + hue_r.w - 6.0);
    let hue_ty = hue_r.y + hue_r.h * 0.5;
    cv.fill_circle(hue_tx, hue_ty + 0.8, 9.0, d2d_rgb(0.0, 0.0, 0.0, 0.42));
    cv.fill_circle(hue_tx, hue_ty, 7.6, d2d_rgb(hr, hg, hb, 1.0));
    cv.stroke_circle(hue_tx, hue_ty, 7.6, 2.0, d2d_rgb(1.0, 1.0, 1.0, 0.98));

    // 4. Optional Alpha strip (only for panel theme tokens supporting ARGB)
    if let Some(ar) = geom.alpha_rect {
        let a_strip = RectF::new(ar.x, ar.y + 2.0, ar.w, 12.0);
        cv.fill_rr(a_strip.x, a_strip.y, a_strip.w, a_strip.h, 6.0, cv.color(COL_TRACK, 1.0));
        fill_linear_gradient_rr(
            cv,
            a_strip,
            6.0,
            (a_strip.x, a_strip.y),
            (a_strip.x + a_strip.w, a_strip.y),
            &[
                D2D1_GRADIENT_STOP { position: 0.0, color: d2d_rgb(cr, cg, cb, 0.0) },
                D2D1_GRADIENT_STOP { position: 1.0, color: d2d_rgb(cr, cg, cb, 1.0) },
            ],
        );
        cv.stroke_rr(a_strip.x, a_strip.y, a_strip.w, a_strip.h, 6.0, 0.8, cv.color(COL_SWITCH_OFF, 0.5));
        let ax = (ar.x + alpha * ar.w).clamp(ar.x + 6.0, ar.x + ar.w - 6.0);
        let ay = ar.y + ar.h * 0.5;
        cv.fill_circle(ax, ay + 0.8, 9.0, d2d_rgb(0.0, 0.0, 0.0, 0.4));
        cv.fill_circle(ax, ay, 7.6, d2d_rgb(cr, cg, cb, alpha.max(0.15)));
        cv.stroke_circle(ax, ay, 7.6, 2.0, d2d_rgb(1.0, 1.0, 1.0, 0.98));
    }

    // 5. 2×6 Preset Swatches
    let cell_w = sv.w / 6.0;
    let cell_h = 31.0;
    for (idx, &hex) in swatches.iter().enumerate() {
        let col = (idx % 6) as f32;
        let row = (idx / 6) as f32;
        let cell = RectF::new(sv.x + col * cell_w, geom.swatches_top + row * cell_h, cell_w, cell_h);
        let cx = cell.x + cell.w * 0.5;
        let cy = cell.y + cell.h * 0.5;
        let selected = hex == pending_rgb;
        let hov = hovered.is_some_and(|(px, py)| cell.contains(px, py));
        if hov && !selected {
            cv.fill_circle(cx, cy, 13.0, cv.color(COL_HOVER, 0.9));
        }
        cv.fill_circle(cx, cy, 10.0, c(hex, 1.0));
        if selected {
            cv.stroke_circle(cx, cy, 10.5, 2.0, cv.color(COL_INK1, 1.0));
        } else {
            cv.stroke_circle(cx, cy, 10.0, 0.8, cv.color(COL_SWITCH_OFF, 0.5));
        }
        let action = match target {
            ColorTarget::Device(i, field) => SettingAction::SetDeviceColor(i, field, hex),
            ColorTarget::Wave => SettingAction::SetWaveColor(hex),
            _ => SettingAction::Basic(Action::PickColor(target, hex)),
        };
        hits.push(HitZone {
            rect: cell,
            action,
            in_sidebar: false,
        });
    }

    // 6. Bottom Bar: [Preview dot] [# RRGGBB] [默认] [确定]
    let by = geom.bottom_top;
    let bh = 28.0;
    // Preview dot (20px)
    let dot_cx = sv.x + 10.0;
    let dot_cy = by + bh * 0.5;
    cv.fill_circle(dot_cx, dot_cy, 10.0, d2d_rgb(cr, cg, cb, alpha));
    cv.stroke_circle(dot_cx, dot_cy, 10.0, 1.0, cv.color(COL_SWITCH_OFF, 0.7));

    // Right buttons: `确定` + `默认`
    let ok_w = 50.0;
    let reset_w = 42.0;
    let ok_r = RectF::new(sv.x + sv.w - ok_w, by, ok_w, bh);
    let reset_r = RectF::new(ok_r.x - 6.0 - reset_w, by, reset_w, bh);

    // `# RRGGBB` editable hex field
    let hex_x = sv.x + 28.0;
    let hex_w = (reset_r.x - 8.0 - hex_x).max(68.0);
    let hex_r = RectF::new(hex_x, by, hex_w, bh);
    let hex_hov = hovered.is_some_and(|(px, py)| hex_r.contains(px, py));
    let inset_fill = if cv.light { 0xF2F2F5 } else { 0x17171C };
    cv.fill_rr(hex_r.x, hex_r.y, hex_r.w, hex_r.h, 6.0, c(inset_fill, 1.0));
    cv.stroke_rr(
        hex_r.x + 0.5,
        hex_r.y + 0.5,
        hex_r.w - 1.0,
        hex_r.h - 1.0,
        5.5,
        0.9,
        if hex_hov { cv.color(COL_ACCENT, 0.85) } else { cv.color(COL_SWITCH_OFF, 0.45) },
    );
    let raw_digits = pending_hex.trim_start_matches('#');
    cv.text_raw(&fonts.small, "#", hex_r.x + 8.0, hex_r.y, 12.0, hex_r.h, cv.color(COL_INK2, 1.0));
    cv.text_raw(
        &fonts.small,
        raw_digits,
        hex_r.x + 20.0,
        hex_r.y,
        (hex_r.w - 24.0).max(24.0),
        hex_r.h,
        cv.color(COL_INK1, 1.0),
    );
    hits.push(HitZone {
        rect: hex_r,
        action: SettingAction::Basic(Action::ColorHex(target)),
        in_sidebar: false,
    });

    // `默认` / `撤销` button
    let reset_hov = hovered.is_some_and(|(px, py)| reset_r.contains(px, py));
    if reset_hov {
        cv.fill_rr(reset_r.x, reset_r.y, reset_r.w, reset_r.h, 6.0, cv.color(COL_HOVER, 1.0));
    }
    cv.text(
        &fonts.small_center,
        if target.is_theme() { "撤销" } else { "默认" },
        reset_r.x,
        reset_r.y,
        reset_r.w,
        reset_r.h,
        if reset_hov { cv.color(COL_INK1, 1.0) } else { cv.color(COL_INK2, 1.0) },
    );
    hits.push(HitZone {
        rect: reset_r,
        action: SettingAction::Basic(Action::UndoColor(target)),
        in_sidebar: false,
    });

    // `确定` button
    let ok_hov = hovered.is_some_and(|(px, py)| ok_r.contains(px, py));
    let ok_bg = if dirty {
        if ok_hov { cv.color(COL_ACCENT_LT, 1.0) } else { cv.color(COL_ACCENT, 1.0) }
    } else if ok_hov {
        cv.color(COL_ACCENT, 0.55)
    } else {
        cv.color(COL_ACCENT, 0.35)
    };
    cv.fill_rr(ok_r.x, ok_r.y, ok_r.w, ok_r.h, 6.0, ok_bg);
    cv.text(
        &fonts.small_center,
        "确定",
        ok_r.x,
        ok_r.y,
        ok_r.w,
        ok_r.h,
        if dirty { c(0xFFFFFF, 1.0) } else { cv.color(COL_INK2, 0.9) },
    );
    hits.push(HitZone {
        rect: ok_r,
        action: SettingAction::Basic(Action::CommitPicker(target)),
        in_sidebar: false,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_rgb_round_trip_matches_brimdeck_swatches() {
        for &hex in &DEFAULT_SWATCHES {
            let r = ((hex >> 16) & 0xFF) as f32 / 255.0;
            let g = ((hex >> 8) & 0xFF) as f32 / 255.0;
            let b = (hex & 0xFF) as f32 / 255.0;
            let (h, s, v) = rgb_to_hsv(r, g, b);
            let (rr, gg, bb) = hsv_to_rgb(h, s, v);
            let back = ((rr * 255.0).round() as u32) << 16
                | ((gg * 255.0).round() as u32) << 8
                | ((bb * 255.0).round() as u32);
            assert_eq!(back, hex, "round-trip mismatch for #{hex:06X}");
        }
    }

    #[test]
    fn dragging_sv_and_hue_updates_pending_hex_and_dirty_state() {
        let mut p = HsvPickerState::from_hex(ColorTarget::UsageAppTheme(1), "#98DBB0");
        assert!(!p.is_dirty());
        assert_eq!(p.pending_hex(), "#98DBB0");
        p.sv_rect = RectF::new(10.0, 10.0, 200.0, 100.0);
        p.hue_rect = RectF::new(10.0, 120.0, 200.0, 16.0);
        // Drag hue to pure blue (240 deg = 2/3 across strip) and SV to top-right (s=1, v=1)
        p.update_from_point(DragPart::Hue, 10.0 + 200.0 * (2.0 / 3.0), 128.0);
        p.update_from_point(DragPart::Sv, 210.0, 10.0);
        assert_eq!(p.pending_hex(), "#0000FF");
        assert!(p.is_dirty());
    }

    #[test]
    fn alpha_target_preserves_and_drags_alpha() {
        let mut p = HsvPickerState::from_hex(ColorTarget::Theme(0), "#80FF0000");
        assert_eq!(p.pending_hex(), "#80FF0000");
        p.alpha_rect = Some(RectF::new(0.0, 0.0, 100.0, 16.0));
        p.update_from_point(DragPart::Alpha, 100.0, 8.0);
        assert_eq!(p.pending_hex(), "#FFFF0000");
    }
}
