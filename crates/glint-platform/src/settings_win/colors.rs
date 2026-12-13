//! One swatch language for every settings page: 22 DIP dots, blue selection rings,
//! and the same layout for painting and hit testing. No desktop sampling is used.
use super::*;
use basics::{Action, ColorTarget, UiState};
use glint_core::{ClockColorMode, Color4};
use windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP;
use windows::Win32::Graphics::Direct2D::{
    D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
};

const CELL: f32 = 38.0;
const ROW: f32 = 40.0;
const HIT: f32 = 32.0;
const SEPARATOR: f32 = 14.0;
const RADIUS: f32 = 11.0;
const RING: f32 = 14.5;

#[derive(Clone, Copy)]
pub(super) enum ColorSource {
    Target(ColorTarget),
    ClockModes,
    ClockGradients,
    Editor(ColorTarget),
}

#[derive(Clone, Copy)]
enum DotPaint {
    Solid(Color4),
    Gradient([Color4; 3]),
    Custom(Color4),
    Cover,
}

pub(super) struct Dot {
    paint: DotPaint,
    selected: bool,
    editable: bool,
    group: u8,
    action: SettingAction,
}

pub(super) struct Slot {
    index: usize,
    rect: RectF,
}

pub(super) struct ColorLayout {
    pub width: f32,
    pub height: f32,
    slots: Vec<Slot>,
    separators: Vec<(f32, f32)>,
}

fn rgb(color: Color4) -> u32 {
    ((color.r * 255.0).round() as u32) << 16
        | ((color.g * 255.0).round() as u32) << 8
        | (color.b * 255.0).round() as u32
}

fn gradient(stops: &[u32]) -> [Color4; 3] {
    std::array::from_fn(|i| Color4::from_hex(stops.get(i).copied().unwrap_or(0xFFFFFF), 1.0))
}

pub(super) fn dots(source: ColorSource, cfg: &GlintConfig, ui: &UiState) -> Vec<Dot> {
    match source {
        ColorSource::ClockModes => {
            let mut preview = cfg.clone();
            [
                ClockColorMode::White,
                ClockColorMode::Amber,
                ClockColorMode::Cyan,
                ClockColorMode::Pink,
                ClockColorMode::Lime,
                ClockColorMode::Custom,
                ClockColorMode::Gradient,
                ClockColorMode::Cover,
            ]
            .into_iter()
            .enumerate()
            .map(|(index, mode)| {
                preview.basic.clock_color_mode = mode;
                let paint = match mode {
                    ClockColorMode::Custom => DotPaint::Custom(Color4::from_hex(0xA8D1FF, 1.0)),
                    ClockColorMode::Gradient => {
                        DotPaint::Gradient(gradient(&cfg.basic.clock_gradient))
                    }
                    ClockColorMode::Cover => DotPaint::Cover,
                    _ => DotPaint::Solid(preview.clock_colors(None)[0]),
                };
                Dot {
                    paint,
                    selected: cfg.basic.clock_color_mode == mode,
                    editable: false,
                    group: 0,
                    action: SettingAction::Basic(Action::Choose(basics::Choice::ClockColor, index)),
                }
            })
            .collect()
        }
        ColorSource::ClockGradients => {
            let presets = cfg.clock_gradient_presets();
            let selected = presets
                .iter()
                .position(|(_, stops)| *stops == cfg.basic.clock_gradient);
            let mut dots: Vec<_> = presets
                .iter()
                .enumerate()
                .map(|(index, (_, stops))| Dot {
                    paint: DotPaint::Gradient(gradient(stops)),
                    selected: selected == Some(index),
                    editable: false,
                    group: 0,
                    action: SettingAction::Basic(Action::GradientPreset(index)),
                })
                .collect();
            dots.extend(
                cfg.basic
                    .clock_gradient
                    .iter()
                    .take(3)
                    .enumerate()
                    .map(|(index, hex)| Dot {
                        paint: DotPaint::Solid(Color4::from_hex(*hex, 1.0)),
                        selected: false,
                        editable: true,
                        group: 1,
                        action: SettingAction::Basic(Action::EditColor(ColorTarget::Gradient(
                            index,
                        ))),
                    }),
            );
            dots
        }
        ColorSource::Target(target) | ColorSource::Editor(target) => {
            let current = glint_core::parse_theme_color(&basics::color_text_for(target, cfg, ui))
                .unwrap_or(Color4::from_hex(0xFFFFFF, 1.0));
            let palette: Vec<u32> = match target {
                ColorTarget::Agent(_)|ColorTarget::Assistant => vec![],
                ColorTarget::Device(..) => vec![
                    0x30D158, 0x6DE38B, 0xE2C275, 0xFF3B30, 0x38A3FF, 0x5CE1E6, 0x9B7BFF, 0xEAA4C8,
                    0xFFFFFF,
                ],
                ColorTarget::Wave => WAVE_SWATCHES.iter().map(|(hex, _)| *hex).collect(),
                _ => {
                    let colors: Vec<_> = ui
                        .theme(cfg)
                        .resolved()
                        .swatches
                        .iter()
                        .filter_map(|s| glint_core::parse_theme_color(s))
                        .map(rgb)
                        .take(12)
                        .collect();
                    if colors.is_empty() {
                        vec![
                            0xFFFFFF, 0xFF9F43, 0x5CE1E6, 0xFF8FB1, 0xE4FF6A, 0x0A84FF, 0xBF5AF2,
                            0x34C759, 0x8E8E93, 0x000000,
                        ]
                    } else {
                        colors
                    }
                }
            };
            // Duplicate swatches in a custom theme must not create duplicate selection rings.
            let selected = palette.iter().position(|hex| *hex == rgb(current));
            let mut dots: Vec<_> = palette
                .into_iter()
                .enumerate()
                .map(|(index, hex)| {
                    let action = match target {
                        ColorTarget::Device(index, field) => {
                            SettingAction::SetDeviceColor(index, field, hex)
                        }
                        ColorTarget::Wave => SettingAction::SetWaveColor(hex),
                        _ => SettingAction::Basic(Action::PickColor(target, hex)),
                    };
                    Dot {
                        paint: DotPaint::Solid(Color4::from_hex(hex, current.a)),
                        selected: selected == Some(index),
                        editable: false,
                        group: 0,
                        action,
                    }
                })
                .collect();
            let action = if matches!(source, ColorSource::Editor(_)) {
                Action::ColorHex(target)
            } else {
                Action::EditColor(target)
            };
            dots.push(Dot {
                paint: DotPaint::Custom(current),
                selected: selected.is_none(),
                editable: false,
                group: 0,
                action: SettingAction::Basic(action),
            });
            dots
        }
    }
}

/// Rows are right aligned. The three editable gradient nodes stay together when
/// possible; a separator is drawn only when both groups share the same row.
pub(super) fn layout(dots: &[Dot], available: f32) -> ColorLayout {
    if dots.is_empty() {
        return ColorLayout {
            width: 0.0,
            height: 0.0,
            slots: Vec::new(),
            separators: Vec::new(),
        };
    }
    let available = if available.is_finite() {
        available.max(CELL)
    } else {
        CELL
    };
    let mut rows: Vec<(Vec<(usize, f32)>, Vec<f32>, f32)> = Vec::new();
    let mut slots = Vec::new();
    let mut separators = Vec::new();
    let mut used = 0.0;
    for (index, dot) in dots.iter().enumerate() {
        let new_group = index > 0 && dots[index - 1].group != dot.group;
        let group_len = dots[index..]
            .iter()
            .take_while(|d| d.group == dot.group)
            .count();
        let keep_group = new_group && group_len as f32 * CELL <= available;
        let need = if keep_group {
            group_len as f32 * CELL + SEPARATOR
        } else {
            CELL + if new_group { SEPARATOR } else { 0.0 }
        };
        if !slots.is_empty() && used + need > available + 0.01 {
            rows.push((
                std::mem::take(&mut slots),
                std::mem::take(&mut separators),
                used,
            ));
            used = 0.0;
        }
        if new_group && !slots.is_empty() {
            separators.push(used + SEPARATOR * 0.5);
            used += SEPARATOR;
        }
        slots.push((index, used));
        used += CELL;
    }
    rows.push((slots, separators, used));
    let width = rows.iter().map(|row| row.2).fold(0.0, f32::max);
    let height = rows.len() as f32 * ROW;
    let mut slots = Vec::with_capacity(dots.len());
    let mut separators = Vec::new();
    for (row_index, (row, lines, used)) in rows.into_iter().enumerate() {
        let left = width - used;
        let top = row_index as f32 * ROW;
        slots.extend(row.into_iter().map(|(index, x)| Slot {
            index,
            rect: RectF::new(
                left + x + (CELL - HIT) * 0.5,
                top + (ROW - HIT) * 0.5,
                HIT,
                HIT,
            ),
        }));
        separators.extend(lines.into_iter().map(|x| (left + x, top + ROW * 0.5)));
    }
    ColorLayout {
        width,
        height,
        slots,
        separators,
    }
}

fn checker_color(cv: &Canvas<'_>, color: Color4) -> D2D1_COLOR_F {
    // A tiny two-tone backdrop makes translucent tokens visible even at 22 DIP.
    let background = if cv.light { 0.76 } else { 0.34 };
    D2D1_COLOR_F {
        r: color.r * color.a + background * (1.0 - color.a),
        g: color.g * color.a + background * (1.0 - color.a),
        b: color.b * color.a + background * (1.0 - color.a),
        a: 1.0,
    }
}

fn fill_gradient(cv: &Canvas<'_>, cx: f32, cy: f32, stops: [Color4; 3], opacity: f32) {
    let stops: Vec<_> = stops
        .iter()
        .enumerate()
        .map(|(index, color)| D2D1_GRADIENT_STOP {
            position: index as f32 * 0.5,
            color: D2D1_COLOR_F {
                r: color.r,
                g: color.g,
                b: color.b,
                a: color.a * opacity,
            },
        })
        .collect();
    unsafe {
        // Canvas uses ID2D1RenderTarget, not the DeviceContext six-argument overload.
        let Ok(collection) =
            cv.rt
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
        else {
            cv.fill_circle(cx, cy, RADIUS, stops[1].color);
            return;
        };
        let properties = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: D2D_POINT_2F {
                x: cx - 8.0,
                y: cy - 8.0,
            },
            endPoint: D2D_POINT_2F {
                x: cx + 8.0,
                y: cy + 8.0,
            },
        };
        let Ok(brush) = cv
            .rt
            .CreateLinearGradientBrush(&properties, None, &collection)
        else {
            cv.fill_circle(cx, cy, RADIUS, stops[1].color);
            return;
        };
        let ellipse = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: RADIUS,
            radiusY: RADIUS,
        };
        cv.rt.FillEllipse(&ellipse, &brush);
    }
}

fn eyedropper(cv: &Canvas<'_>, cx: f32, cy: f32, col: D2D1_COLOR_F) {
    let line = |a: (f32, f32), b: (f32, f32), width| {
        cv.line(cx + a.0, cy + a.1, cx + b.0, cy + b.1, width, col)
    };
    line((-4.5, 3.5), (1.5, -2.5), 1.15);
    line((-2.5, 5.5), (3.5, -0.5), 1.15);
    line((-4.5, 3.5), (-5.0, 6.0), 1.15);
    line((-5.0, 6.0), (-2.5, 5.5), 1.15);
    line((0.4, -3.6), (4.6, 0.6), 1.4);
    line((2.5, -3.2), (4.8, -5.5), 2.1);
    line((4.0, -1.7), (6.3, -4.0), 2.1);
    line((4.8, -5.5), (6.3, -4.0), 2.1);
}

fn music_note(cv: &Canvas<'_>, cx: f32, cy: f32, opacity: f32) {
    let col = c(0x7A4939, opacity);
    cv.line(cx - 1.0, cy + 2.5, cx - 1.0, cy - 4.5, 1.2, col);
    cv.line(cx + 5.0, cy + 1.0, cx + 5.0, cy - 6.0, 1.2, col);
    cv.line(cx - 1.0, cy - 4.5, cx + 5.0, cy - 6.0, 1.8, col);
    cv.fill_circle(cx - 2.4, cy + 3.4, 1.9, col);
    cv.fill_circle(cx + 3.6, cy + 1.9, 1.9, col);
}

fn draw_dot(cv: &Canvas<'_>, dot: &Dot, cx: f32, cy: f32, hovered: bool, opacity: f32) {
    match dot.paint {
        DotPaint::Solid(color) | DotPaint::Custom(color) => {
            let mut fill = checker_color(cv, color);
            fill.a = opacity;
            cv.fill_circle(cx, cy, RADIUS, fill);
            if color.a < 0.99 {
                cv.fill_circle(
                    cx - 2.0,
                    cy - 2.0,
                    2.5,
                    c(
                        if cv.light { 0xFFFFFF } else { 0xD4D4DA },
                        0.22 * (1.0 - color.a) * opacity,
                    ),
                );
            }
            if matches!(dot.paint, DotPaint::Custom(_)) {
                let brightness = fill.r * 0.299 + fill.g * 0.587 + fill.b * 0.114;
                eyedropper(
                    cv,
                    cx,
                    cy,
                    c(
                        if brightness > 0.58 {
                            0x34506C
                        } else {
                            0xFFFFFF
                        },
                        opacity,
                    ),
                );
            }
        }
        DotPaint::Gradient(stops) => fill_gradient(cv, cx, cy, stops, opacity),
        DotPaint::Cover => {
            cv.fill_circle(cx, cy, RADIUS, c(0xECB296, opacity));
            music_note(cv, cx, cy, opacity);
        }
    }
    cv.stroke_circle(
        cx,
        cy,
        RADIUS,
        0.65,
        cv.color(COL_SWITCH_OFF, 0.35 * opacity),
    );
    if dot.selected {
        cv.stroke_circle(cx, cy, RING, 2.0, c(COL_ACCENT, opacity));
    } else if hovered || dot.editable {
        cv.stroke_circle(
            cx,
            cy,
            RING,
            if hovered { 1.3 } else { 0.85 },
            cv.color(
                if hovered {
                    COL_ACCENT_LT
                } else {
                    COL_SWITCH_OFF
                },
                if hovered { opacity } else { 0.75 * opacity },
            ),
        );
    }
}

pub(super) fn paint(
    cv: &Canvas<'_>,
    dots: &[Dot],
    layout: &ColorLayout,
    x: f32,
    y: f32,
    hovered: Option<(f32, f32)>,
    opacity: f32,
    hits: &mut Vec<HitZone>,
) {
    for &(sx, sy) in &layout.separators {
        cv.line(
            x + sx,
            y + sy - 10.0,
            x + sx,
            y + sy + 10.0,
            1.0,
            cv.color(COL_DIVIDER, opacity),
        );
    }
    for slot in &layout.slots {
        let rect = RectF::new(x + slot.rect.x, y + slot.rect.y, slot.rect.w, slot.rect.h);
        let dot = &dots[slot.index];
        draw_dot(
            cv,
            dot,
            rect.x + HIT * 0.5,
            rect.y + HIT * 0.5,
            hovered.is_some_and(|(px, py)| rect.contains(px, py)),
            opacity,
        );
        hits.push(HitZone {
            rect,
            action: dot.action,
            in_sidebar: false,
        });
    }
}

/// Device tables keep their original four compact columns; their editors share
/// the very same horizontal swatches as all other color controls.
pub(super) fn device_dot(
    cv: &Canvas<'_>,
    hex: u32,
    rect: RectF,
    active: bool,
    hovered: bool,
    opacity: f32,
) {
    let dot = Dot {
        paint: DotPaint::Solid(Color4::from_hex(hex, 1.0)),
        selected: active,
        editable: true,
        group: 0,
        action: SettingAction::ClosePopup,
    };
    draw_dot(
        cv,
        &dot,
        rect.x + rect.w * 0.5,
        rect.y + rect.h * 0.5,
        hovered,
        opacity,
    );
}

pub(super) fn hover_hint(
    cv: &Canvas<'_>,
    fonts: &SettingsFonts,
    cfg: &GlintConfig,
    ui: &UiState,
    hovered: Option<(f32, f32)>,
    w: f32,
    h: f32,
    hits: &[HitZone],
) {
    let Some((px, py)) = hovered else {
        return;
    };
    let Some(hit) = hits.iter().rev().find(|hit| hit.rect.contains(px, py)) else {
        return;
    };
    let label = |text: &str| glint_core::locale::label(text, &cfg.language).into_owned();
    let text = match hit.action {
        SettingAction::Basic(Action::Choose(basics::Choice::ClockColor, index)) => [
            "纯白",
            "琥珀",
            "青蓝",
            "粉红",
            "青柠",
            "自定义",
            "渐变",
            "跟随封面",
        ]
        .get(index)
        .map(|s| label(s)),
        SettingAction::Basic(Action::GradientPreset(index)) => {
            cfg.clock_gradient_presets().get(index).map(|v| v.0.clone())
        }
        SettingAction::Basic(Action::EditColor(target)) => Some(format!(
            "{} · {}",
            label("自定义"),
            basics::color_text_for(target, cfg, ui)
        )),
        SettingAction::Basic(Action::PickColor(_, hex))
        | SettingAction::SetDeviceColor(_, _, hex)
        | SettingAction::SetWaveColor(hex) => Some(format!("#{hex:06X}")),
        _ => None,
    };
    let Some(text) = text else {
        return;
    };
    let width = (cv
        .measure_raw(fonts, &fonts.small, &text, w - SIDEBAR_W - 32.0)
        .0
        + 18.0)
        .min(w - SIDEBAR_W - 24.0);
    let x = (hit.rect.x + hit.rect.w * 0.5 - width * 0.5)
        .clamp(SIDEBAR_W + 12.0, (w - width - 12.0).max(SIDEBAR_W + 12.0));
    let y = if hit.rect.y - 30.0 >= 8.0 {
        hit.rect.y - 30.0
    } else {
        (hit.rect.y + hit.rect.h + 5.0).min(h - 30.0)
    };
    cv.fill_rr(x, y, width, 24.0, 6.0, cv.color(0x202026, 1.0));
    cv.stroke_rr(
        x + 0.5,
        y + 0.5,
        width - 1.0,
        23.0,
        5.5,
        0.8,
        cv.color(COL_DIVIDER, 1.0),
    );
    cv.text_raw(
        &fonts.small_center,
        &text,
        x + 5.0,
        y,
        width - 10.0,
        24.0,
        cv.color(COL_INK1, 1.0),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_modes_keep_reference_order_and_exactly_one_selection() {
        let mut cfg = GlintConfig::default();
        let ui = UiState::default();
        for (selected, mode) in [
            ClockColorMode::White,
            ClockColorMode::Amber,
            ClockColorMode::Cyan,
            ClockColorMode::Pink,
            ClockColorMode::Lime,
            ClockColorMode::Custom,
            ClockColorMode::Gradient,
            ClockColorMode::Cover,
        ]
        .into_iter()
        .enumerate()
        {
            cfg.basic.clock_color_mode = mode;
            let dots = dots(ColorSource::ClockModes, &cfg, &ui);
            assert_eq!(dots.len(), 8);
            assert_eq!(dots.iter().filter(|dot| dot.selected).count(), 1);
            assert!(dots[selected].selected);
            for (index, dot) in dots.iter().enumerate() {
                assert!(
                    dot.action
                        == SettingAction::Basic(Action::Choose(basics::Choice::ClockColor, index))
                );
            }
            assert!(matches!(dots[5].paint, DotPaint::Custom(_)));
            assert!(matches!(dots[6].paint, DotPaint::Gradient(_)));
            assert!(matches!(dots[7].paint, DotPaint::Cover));
        }
    }

    #[test]
    fn gradient_previews_and_editable_nodes_use_the_actual_values() {
        let mut cfg = GlintConfig::default();
        let ui = UiState::default();
        cfg.basic.clock_gradient = cfg.clock_gradient_presets()[2].1.clone();
        let dots = dots(ColorSource::ClockGradients, &cfg, &ui);
        assert!(dots[2].selected);
        assert_eq!(dots.iter().filter(|dot| dot.selected).count(), 1);
        for (index, dot) in dots[dots.len() - 3..].iter().enumerate() {
            assert!(dot.editable);
            assert!(
                dot.action == SettingAction::Basic(Action::EditColor(ColorTarget::Gradient(index)))
            );
            let DotPaint::Solid(color) = dot.paint else {
                panic!("node must be a color");
            };
            assert_eq!(rgb(color), cfg.basic.clock_gradient[index]);
        }
    }

    #[test]
    fn rows_fit_and_hit_boxes_never_overlap_at_any_supported_width() {
        let cfg = GlintConfig::default();
        let ui = UiState::default();
        for source in [
            ColorSource::ClockModes,
            ColorSource::ClockGradients,
            ColorSource::Target(ColorTarget::Theme(0)),
            ColorSource::Editor(ColorTarget::Device(0, DeviceColor::Normal)),
        ] {
            let dots = dots(source, &cfg, &ui);
            for width in [120.0, 178.0, 270.0, 308.0, 400.0, 548.0] {
                let layout = layout(&dots, width);
                assert!(layout.width <= width + 0.01);
                assert_eq!(layout.slots.len(), dots.len());
                for (index, slot) in layout.slots.iter().enumerate() {
                    let r = slot.rect;
                    assert!(
                        r.x >= 0.0
                            && r.y >= 0.0
                            && r.x + r.w <= layout.width
                            && r.y + r.h <= layout.height
                    );
                    let center = (r.x + r.w * 0.5, r.y + r.h * 0.5);
                    assert_eq!(
                        layout
                            .slots
                            .iter()
                            .filter(|s| s.rect.contains(center.0, center.1))
                            .count(),
                        1
                    );
                    for other in &layout.slots[index + 1..] {
                        let o = other.rect;
                        assert!(
                            r.x + r.w < o.x
                                || o.x + o.w < r.x
                                || r.y + r.h < o.y
                                || o.y + o.h < r.y
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn gradient_nodes_stay_together_and_have_a_separator_when_inline() {
        let cfg = GlintConfig::default();
        let ui = UiState::default();
        let dots = dots(ColorSource::ClockGradients, &cfg, &ui);
        let full = layout(&dots, 400.0);
        assert_eq!(full.height, ROW);
        assert_eq!(full.separators.len(), 1);
        let narrow = layout(&dots, 270.0);
        let nodes = &narrow.slots[narrow.slots.len() - 3..];
        assert!(nodes.iter().all(|slot| slot.rect.y == nodes[0].rect.y));
        assert_eq!(narrow.separators.len(), 0);
        assert_eq!(nodes[2].rect.x + HIT + (CELL - HIT) * 0.5, narrow.width);
    }

    #[test]
    fn eight_custom_gradients_wrap_without_splitting_the_three_nodes() {
        let mut cfg = GlintConfig::default();
        let ui = UiState::default();
        let mut theme = cfg.current_theme_document();
        theme.id = "fixture-eight-gradients".into();
        theme.clock["gradients"] = serde_json::json!((0..8).map(|i|
            serde_json::json!({"name": format!("Preset {i}"), "stops": ["#FFB38A", "#FF7EB3", "#B69CFF"]})).collect::<Vec<_>>());
        cfg.basic.panel_theme_id = theme.id.clone();
        cfg.basic.own_themes.push(theme);
        cfg.basic.clock_gradient = vec![0xFFB38A, 0xFF7EB3, 0xB69CFF];
        let dots = dots(ColorSource::ClockGradients, &cfg, &ui);
        assert_eq!(dots.len(), 11);
        assert_eq!(dots.iter().filter(|d| d.selected).count(), 1);
        for width in [150.0, 280.0, 400.0, 548.0] {
            let layout = layout(&dots, width);
            assert!(layout.width <= width);
            let nodes = &layout.slots[8..];
            assert_eq!(nodes.len(), 3);
            assert!(nodes.iter().all(|slot| slot.rect.y == nodes[0].rect.y));
        }
    }

    #[test]
    fn custom_theme_swatches_are_retained_without_duplicate_selection() {
        let cfg = GlintConfig::default();
        let mut ui = UiState::default();
        let mut theme = cfg.current_theme_document();
        theme.swatches = vec!["#ABCDEF".into(), "#ABCDEF".into(), "#123456".into()];
        theme.colors.insert("accent".into(), "#66ABCDEF".into());
        ui.theme_draft = Some(theme);
        let dots = dots(ColorSource::Target(ColorTarget::Seed(2)), &cfg, &ui);
        assert_eq!(dots.len(), 4);
        assert_eq!(dots.iter().filter(|d| d.selected).count(), 1);
        assert!(dots[0].selected);
        let DotPaint::Solid(color) = dots[0].paint else {
            panic!("swatch must be solid");
        };
        assert_eq!((color.a * 255.0).round() as u32, 0x66);
    }

    #[test]
    fn all_color_families_include_a_custom_editor() {
        let cfg = GlintConfig::default();
        let ui = UiState::default();
        for target in [
            ColorTarget::Theme(0),
            ColorTarget::App(0),
            ColorTarget::Seed(1),
            ColorTarget::Wave,
            ColorTarget::Clock,
            ColorTarget::Gradient(0),
            ColorTarget::Device(0, DeviceColor::Warning),
        ] {
            let inline = dots(ColorSource::Target(target), &cfg, &ui);
            assert!(
                inline.last().unwrap().action == SettingAction::Basic(Action::EditColor(target))
            );
            let editor = dots(ColorSource::Editor(target), &cfg, &ui);
            assert!(
                editor.last().unwrap().action == SettingAction::Basic(Action::ColorHex(target))
            );
        }
    }
}
