use glint_core::{
    AudioSnapshot, Color4, ControlGrid, ControlPlacement, ControlSnapshot, ControlSwitchState, ControlTileKind,
    DeviceKind, GlintConfig, PowerPlan, ThemePalette,
};
use glint_render::{IconKind, TextStyle, UiPainter};

use crate::state::{RectDip, SliderDrag, SliderKind, UiAction, UiViewState};

#[derive(Clone, Copy)]
enum DiscTint {
    Orange,
    Green,
    Red,
    Pearl { ink_hex: u32 },
}

fn placed_rect(area: RectDip, grid: &ControlGrid, p: &ControlPlacement) -> RectDip {
    let (bx, by, bw, bh) = grid.bounds(p);
    RectDip::new(area.x + bx, area.y + by, bw, bh)
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    snap: &ControlSnapshot,
    audio: &AudioSnapshot,
    config: &GlintConfig,
    palette: &ThemePalette,
    ui: &UiViewState,
    is_glass: bool,
    is_light: bool,
    alpha: f32,
) {
    let (grid, placements) = ControlGrid::for_room(area.w, area.h, &config.control_tiles);
    let hovered = |r: RectDip| ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));

    if placements.is_empty() {
        painter.draw_text(
            "未显示任何磁贴",
            area.x,
            area.y + area.h * 0.5 - 22.0,
            area.w,
            24.0,
            TextStyle::BodyCenter,
            palette.text_secondary.with_alpha(alpha),
        );
        painter.draw_text(
            "可在“设置 › 控制台 › 磁贴布局”中重新开启",
            area.x,
            area.y + area.h * 0.5 + 5.0,
            area.w,
            20.0,
            TextStyle::CaptionCenter,
            palette.text_muted.with_alpha(alpha),
        );
        return;
    }

    for p in &placements {
        let r = placed_rect(area, &grid, p);
        match p.kind {
            ControlTileKind::Music => {
                draw_music_tile(
                    painter, r, &grid, audio, palette, ui, is_glass, is_light, alpha,
                );
            }
            ControlTileKind::Wifi => {
                let sub = if snap.wifi_state != ControlSwitchState::On { snap.wifi_state.label() } else if snap.wifi_connected {
                    if snap.wifi_label.is_empty() {
                        "已连接"
                    } else {
                        &snap.wifi_label
                    }
                } else {
                    "未连接"
                };
                draw_pill_switch(
                    painter,
                    r,
                    IconKind::Wifi,
                    "WLAN",
                    sub,
                    snap.wifi_state.is_on(),
                    hovered(r),
                    palette,
                    is_glass,
                    is_light,
                    alpha,
                );
            }
            ControlTileKind::Bluetooth => {
                let bt_sub = if snap.bluetooth_state != ControlSwitchState::On {
                    snap.bluetooth_state.label().to_string()
                } else if snap.bt_connected_count > 0 {
                    "已连接".to_string()
                } else {
                    "已开启".to_string()
                };
                draw_pill_switch(
                    painter,
                    r,
                    IconKind::Bluetooth,
                    "蓝牙",
                    &bt_sub,
                    snap.bluetooth_on,
                    hovered(r),
                    palette,
                    is_glass,
                    is_light,
                    alpha,
                );
            }
            ControlTileKind::Brightness => {
                let label = if snap.brightness_reading { "读取中".into() } else if !snap.brightness_supported { "不可用".into() }
                    else { format!("{}%{}",snap.brightness_percent,if snap.brightness_updating{"…"}else{""}) };
                draw_vertical_slider(
                    painter,
                    r,
                    if snap.brightness_supported { snap.brightness_percent as f32 / 100.0 } else { 0.0 },
                    &label,
                    IconKind::Brightness,
                    true,
                    false,
                    hovered(r),
                    is_glass,
                    is_light,
                    alpha,
                );
            }
            ControlTileKind::Volume => {
                let vol_icon = if snap.volume_muted {
                    IconKind::VolumeMuted
                } else if snap.volume_percent == 0 {
                    IconKind::VolumeOff
                } else if snap.volume_percent < 50 {
                    IconKind::VolumeLow
                } else {
                    IconKind::Volume
                };
                let pct_txt = if snap.volume_muted {
                    "静音".to_string()
                } else {
                    format!("{}%", snap.volume_percent)
                };
                draw_vertical_slider(
                    painter,
                    r,
                    snap.volume_percent as f32 / 100.0,
                    &pct_txt,
                    vol_icon,
                    false,
                    snap.volume_muted,
                    hovered(r),
                    is_glass,
                    is_light,
                    alpha,
                );
            }
            ControlTileKind::Devices => {
                draw_devices_plate(
                    painter,
                    r,
                    grid.radius,
                    snap,
                    config,
                    palette,
                    ui,
                    is_glass,
                    is_light,
                    alpha,
                );
            }
            ControlTileKind::Airplane => {
                draw_state_switch(
                    painter,
                    r,
                    IconKind::Airplane,
                    "飞行模式",
                    snap.airplane_state,
                    DiscTint::Orange,
                    hovered(r),
                    is_glass,
                    is_light,
                    alpha,
                );
            }
            ControlTileKind::Hotspot => {
                draw_state_switch(
                    painter,
                    r,
                    IconKind::Hotspot,
                    "移动热点",
                    snap.hotspot_state,
                    DiscTint::Green,
                    hovered(r),
                    is_glass,
                    is_light,
                    alpha,
                );
            }
            ControlTileKind::Projection => {
                draw_round_switch(
                    painter,
                    r,
                    IconKind::Projection,
                    "投影",
                    snap.projection_label != "仅电脑",
                    DiscTint::Pearl { ink_hex: 0x007AFF },
                    hovered(r),
                    is_glass,
                    is_light,
                    alpha,
                );
            }
            ControlTileKind::DarkMode => {
                draw_round_switch(
                    painter,
                    r,
                    IconKind::Moon,
                    "深色模式",
                    snap.dark_mode_on,
                    DiscTint::Pearl { ink_hex: 0x5E5CE6 },
                    hovered(r),
                    is_glass,
                    is_light,
                    alpha,
                );
            }
            ControlTileKind::KeepAwake => {
                draw_round_switch(
                    painter,
                    r,
                    IconKind::Coffee,
                    "保持唤醒",
                    snap.keep_awake,
                    DiscTint::Pearl { ink_hex: 0xFF9500 },
                    hovered(r),
                    is_glass,
                    is_light,
                    alpha,
                );
            }
            ControlTileKind::Microphone => {
                draw_round_switch(
                    painter,
                    r,
                    if snap.mic_muted {
                        IconKind::MicOff
                    } else {
                        IconKind::Mic
                    },
                    "麦克风",
                    snap.mic_muted,
                    DiscTint::Red,
                    hovered(r),
                    is_glass,
                    is_light,
                    alpha,
                );
            }
            ControlTileKind::PowerMode => {
                draw_power_mode_tile(painter, r, snap, palette, ui, is_glass, is_light, alpha);
            }
            ControlTileKind::ScreenTimeout => {
                draw_round_switch(
                    painter,
                    r,
                    IconKind::ScreenTimeout,
                    "自动息屏",
                    snap.screen_timeout_label != "从不",
                    DiscTint::Pearl { ink_hex: 0xFF5A4E },
                    hovered(r),
                    is_glass,
                    is_light,
                    alpha,
                );
            }
        }
    }
}

fn music_rects(grid: &ControlGrid, r: RectDip) -> (f32, f32, RectDip, [RectDip; 5]) {
    // Drawing and hit testing share the exact grid geometry, including reordered tiles.
    let ml = grid.place_music((r.x, r.y, r.w, r.h));
    let rect = |b: (f32, f32, f32, f32)| RectDip::new(b.0, b.1, b.2, b.3);
    (ml.pad, ml.cover_size, rect(ml.output), ml.buttons.map(rect))
}

#[allow(clippy::too_many_arguments)]
fn draw_music_tile(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    grid: &ControlGrid,
    audio: &AudioSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
    is_glass: bool,
    is_light: bool,
    alpha: f32,
) {
    let hovered = |b: RectDip| ui.hovered_pt.is_some_and(|(x, y)| b.contains(x, y));
    painter.draw_glass_tile(
        r.x,
        r.y,
        r.w,
        r.h,
        grid.radius,
        is_glass,
        is_light,
        false,
        alpha,
    );

    let (pad, cover, ob, btns) = music_rects(grid, r);
    let cover_r = (cover * 0.24).clamp(8.0, 11.5);

    // Album art rounded square (real SMTC cover when playing, frosted pearlescent square + beamed ♫ fallback)
    if let Some(bgra) = audio.cover_bgra.as_deref()
        && audio.cover_w > 0
        && audio.cover_h > 0
    {
        painter.draw_bgra_bitmap(
            r.x + pad,
            r.y + pad,
            cover,
            cover,
            cover_r,
            audio.cover_w,
            audio.cover_h,
            bgra,
            alpha,
        );
        painter.stroke_round_rect(
            r.x + pad + 0.5,
            r.y + pad + 0.5,
            cover - 1.0,
            cover - 1.0,
            cover_r - 0.5,
            0.9,
            Color4::new(1.0, 1.0, 1.0, 0.22 * alpha),
        );
    } else {
        painter.fill_round_rect_gradient(
            r.x + pad,
            r.y + pad,
            cover,
            cover,
            cover_r,
            if is_light {
                Color4::new(0.0, 0.0, 0.0, 0.10 * alpha)
            } else {
                Color4::new(1.0, 1.0, 1.0, 0.20 * alpha)
            },
            if is_light {
                Color4::new(0.0, 0.0, 0.0, 0.05 * alpha)
            } else {
                Color4::from_hex(0xD8E4F8, 0.08 * alpha)
            },
            true,
        );
        painter.stroke_round_rect(
            r.x + pad + 0.5,
            r.y + pad + 0.5,
            cover - 1.0,
            cover - 1.0,
            cover_r - 0.5,
            0.9,
            Color4::new(1.0, 1.0, 1.0, (if is_light { 0.35 } else { 0.22 }) * alpha),
        );
        let note_sz = (cover * 0.46).round();
        painter.draw_icon(
            IconKind::MusicNote,
            r.x + pad + (cover - note_sz) * 0.5,
            r.y + pad + (cover - note_sz) * 0.5,
            note_sz,
            if is_light {
                Color4::new(0.15, 0.17, 0.22, 0.48 * alpha)
            } else {
                Color4::new(1.0, 1.0, 1.0, 0.46 * alpha)
            },
        );
    }

    // Top-right Audio Output circular frosted glass button (`GlyphButton` + `ControlGlyph.Output`)
    let ocx = ob.x + ob.w * 0.5;
    let ocy = ob.y + ob.h * 0.5;
    painter.draw_glass_disc(ocx, ocy, ob.w * 0.5, is_glass, is_light, hovered(ob), alpha);
    let out_ic = (ob.w * 0.62).round();
    painter.draw_icon(
        IconKind::AudioOutput,
        ocx - out_ic * 0.5,
        ocy - out_ic * 0.5,
        out_ic,
        palette.text_primary.with_alpha(0.92 * alpha),
    );

    // Track title & artist (artist MUST stay empty when no active media session!)
    let title = if audio.has_session && !audio.title.is_empty() {
        &audio.title
    } else {
        "未在播放"
    };
    let text_y = r.y + pad + cover + 8.0;
    painter.draw_text(
        title,
        r.x + pad,
        text_y,
        r.w - pad * 2.0,
        18.0,
        TextStyle::BodyBold,
        palette.text_primary.with_alpha(alpha),
    );
    if audio.has_session && !audio.artist.is_empty() && text_y + 33.0 <= btns[0].y {
        painter.draw_text(
            &audio.artist,
            r.x + pad,
            text_y + 17.5,
            r.w - pad * 2.0,
            15.0,
            TextStyle::Caption,
            palette.text_secondary.with_alpha(0.85 * alpha),
        );
    }

    // 5 Music transport buttons along foot: Repeat, Prev, Play/Pause, Next, Like
    let icons = [
        IconKind::Repeat,
        IconKind::Prev,
        if audio.playing {
            IconKind::Pause
        } else {
            IconKind::Play
        },
        IconKind::Next,
        IconKind::Heart,
    ];
    for (i, (&btn, &ic)) in btns.iter().zip(icons.iter()).enumerate() {
        let enabled=audio.has_session&&match i{0=>audio.media.can_repeat||audio.media.can_shuffle,1=>audio.media.can_prev,2=>audio.media.can_play_pause,3=>audio.media.can_next,_=>false};
        let hov = enabled&&hovered(btn);
        if hov {
            painter.fill_circle(
                btn.x + btn.w * 0.5,
                btn.y + btn.h * 0.5,
                btn.w * 0.48,
                palette.card_hover.with_alpha(palette.card_hover.a * alpha),
            );
        }
        let col = if enabled&&i==0&&(audio.media.repeat>0||audio.media.shuffle) {
            palette.accent.with_alpha(alpha)
        } else if enabled {
            palette
                .text_primary
                .with_alpha((if hov { 1.0 } else { 0.88 }) * alpha)
        } else if hov {
            palette.text_primary.with_alpha(0.65 * alpha)
        } else {
            palette.text_primary.with_alpha(0.28 * alpha)
        };
        let sz = if i == 2 {
            15.5
        } else if i == 1 || i == 3 {
            14.5
        } else {
            13.5
        };
        painter.draw_icon(
            ic,
            btn.x + (btn.w - sz) * 0.5,
            btn.y + (btn.h - sz) * 0.5,
            sz,
            col,
        );
    }
}

/// BrimDeck `SwitchTile.Pill` (`2×1` WLAN & Bluetooth):
/// Sheer dark glass stadium pill + left luminous iOS Blue circle disc + right stacked title/status + dual chevron `⌃⌄`.
#[allow(clippy::too_many_arguments)]
fn draw_pill_switch(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    icon: IconKind,
    title: &str,
    sub: &str,
    active: bool,
    hovered: bool,
    palette: &ThemePalette,
    is_glass: bool,
    is_light: bool,
    alpha: f32,
) {
    let rad = r.h * 0.5;
    painter.draw_glass_tile(r.x, r.y, r.w, r.h, rad, is_glass, is_light, hovered, alpha);

    let disc_d = (r.h * 0.68).round().clamp(36.0, 47.0);
    let disc_r = disc_d * 0.5;
    let disc_margin = (r.h - disc_d) * 0.5;
    let cx = r.x + disc_margin + disc_r;
    let cy = r.y + r.h * 0.5;

    if active {
        painter.fill_circle_gradient(
            cx,
            cy,
            disc_r,
            Color4::from_hex(0x24A5FF, alpha),
            Color4::from_hex(0x007AFF, alpha),
            false,
        );
        painter.stroke_circle(
            cx,
            cy,
            disc_r - 0.5,
            0.9,
            Color4::new(1.0, 1.0, 1.0, 0.24 * alpha),
        );
    } else {
        painter.draw_glass_disc(cx, cy, disc_r, is_glass, is_light, false, alpha);
    }

    let ic_sz = (disc_d * 0.56).round();
    let ic_ink = if active {
        Color4::new(1.0, 1.0, 1.0, alpha)
    } else {
        palette.text_primary.with_alpha(0.90 * alpha)
    };
    painter.draw_icon(icon, cx - ic_sz * 0.5, cy - ic_sz * 0.5, ic_sz, ic_ink);

    let tx = r.x + disc_margin + disc_d + 10.0;
    let avail_w = (r.x + r.w - 12.0 - tx).max(24.0);
    painter.draw_text(
        title,
        tx,
        cy - 17.0,
        avail_w,
        18.0,
        TextStyle::BodyBold,
        palette.text_primary.with_alpha(alpha),
    );

    // Truncate status cleanly so dual chevron `⌃⌄` always fits right beside it
    let max_sub_w = (avail_w - 11.0).max(16.0);
    let mut display_sub = sub.to_string();
    if painter.measure_text_width(&display_sub, TextStyle::Caption) > max_sub_w {
        let mut chars: Vec<char> = display_sub.chars().collect();
        while chars.len() > 2 {
            chars.pop();
            let candidate = format!("{}...", chars.iter().collect::<String>());
            if painter.measure_text_width(&candidate, TextStyle::Caption) <= max_sub_w {
                display_sub = candidate;
                break;
            }
        }
    }
    let sub_col = palette.text_secondary.with_alpha(0.82 * alpha);
    let sub_w = painter
        .measure_text_width(&display_sub, TextStyle::Caption)
        .min(max_sub_w);
    painter.draw_text(
        &display_sub,
        tx,
        cy + 1.0,
        max_sub_w + 4.0,
        16.0,
        TextStyle::Caption,
        sub_col,
    );
    painter.draw_dual_chevron(
        tx + sub_w + 4.0,
        cy + 9.0,
        palette.text_secondary.with_alpha(0.75 * alpha),
    );
}

/// BrimDeck `SliderTile` (`1×2` Brightness & Volume):
/// Stadium capsule + pearlescent white liquid fill + meniscus line + dual-clip split glyph/figure!
#[allow(clippy::too_many_arguments)]
fn draw_vertical_slider(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    frac: f32,
    pct_label: &str,
    icon: IconKind,
    is_brightness: bool,
    muted: bool,
    hovered: bool,
    is_glass: bool,
    is_light: bool,
    alpha: f32,
) {
    let rad = r.w * 0.5;
    let f = frac.clamp(0.0, 1.0);
    painter.draw_glass_tile(r.x, r.y, r.w, r.h, rad, is_glass, is_light, hovered, alpha);

    let fill_top_y = (r.y + r.h * (1.0 - f)).round();
    let fill_h = (r.y + r.h - fill_top_y).max(0.0);

    if fill_h > 0.5 {
        let clipped = painter.push_round_clip(r.x, r.y, r.w, r.h, rad);
        if muted {
            painter.fill_round_rect(
                r.x,
                fill_top_y,
                r.w,
                fill_h + 1.0,
                0.0,
                Color4::new(1.0, 1.0, 1.0, 0.11 * alpha),
            );
        } else {
            painter.fill_round_rect_gradient(
                r.x,
                fill_top_y,
                r.w,
                fill_h + 1.0,
                0.0,
                Color4::new(1.0, 1.0, 1.0, 0.94 * alpha),
                Color4::from_hex(0xE6EEF6, 0.90 * alpha),
                false,
            );
            if f > 0.02 && f < 0.98 {
                painter.draw_line(
                    r.x + 1.0,
                    fill_top_y + 0.5,
                    r.x + r.w - 1.0,
                    fill_top_y + 0.5,
                    1.2,
                    Color4::new(1.0, 1.0, 1.0, 0.78 * alpha),
                );
            }
        }
        if clipped {
            painter.pop_round_clip();
        }
        painter.stroke_round_rect(
            r.x + 0.5,
            r.y + 0.5,
            r.w - 1.0,
            r.h - 1.0,
            rad - 0.5,
            0.9,
            Color4::new(1.0, 1.0, 1.0, (if is_glass { 0.34 } else { 0.22 }) * alpha),
        );
    }

    let fig_y = r.y + (r.w * 0.22).round().clamp(12.0, 18.0);
    let icon_sz = (r.w * 0.45).round().clamp(26.0, 30.0);
    let foot = (r.w * 0.24).round().clamp(14.0, 20.0);
    let icon_x = r.x + (r.w - icon_sz) * 0.5;
    let icon_y = r.y + r.h - foot - icon_sz;

    let out_fig = if is_light {
        Color4::from_hex(0x1C212B, 0.75 * alpha)
    } else {
        Color4::new(1.0, 1.0, 1.0, 0.78 * alpha)
    };
    let out_ic = if is_light {
        Color4::from_hex(0x1C212B, 0.92 * alpha)
    } else {
        Color4::from_hex(0xF5F8FF, 0.96 * alpha)
    };
    let in_fig = if muted {
        out_fig
    } else {
        Color4::from_hex(0x1C212B, 0.72 * alpha)
    };
    let in_ic = if muted {
        out_ic
    } else if is_brightness {
        // Signature iOS 26 Golden Amber Sun inside white fill!
        Color4::from_hex(0xFF9F0A, alpha)
    } else {
        Color4::from_hex(0x1D222B, alpha)
    };

    // Pass 1: Above liquid meniscus
    let top_clip_h = (fill_top_y - r.y).max(0.0);
    if top_clip_h > 0.5 {
        painter.push_clip(r.x, r.y, r.w, top_clip_h);
        painter.draw_text(
            pct_label,
            r.x,
            fig_y,
            r.w,
            16.0,
            TextStyle::CaptionCenter,
            out_fig,
        );
        painter.draw_icon(icon, icon_x, icon_y, icon_sz, out_ic);
        painter.pop_clip();
    }

    // Pass 2: Inside white liquid fill
    if fill_h > 0.5 {
        painter.push_clip(r.x, fill_top_y, r.w, fill_h);
        painter.draw_text(
            pct_label,
            r.x,
            fig_y,
            r.w,
            16.0,
            TextStyle::CaptionCenter,
            in_fig,
        );
        painter.draw_icon(icon, icon_x, icon_y, icon_sz, in_ic);
        painter.pop_clip();
    }
}

#[derive(Debug, Clone, Copy)]
struct DeviceTileStep {
    ring: f32,
    stroke: f32,
    icon: f32,
    gap: f32,
    figure_line: f32,
    name_line: f32,
    detail_line: f32,
    min_width: f32,
    max_width: f32,
    spacing: f32,
}

impl DeviceTileStep {
    fn height(self) -> f32 {
        self.ring + self.gap + self.figure_line + 2.0 + self.name_line + self.detail_line
    }
}

const DEVICE_TILE_STEPS: [DeviceTileStep; 4] = [
    DeviceTileStep {
        ring: 88.0,
        stroke: 6.0,
        icon: 36.0,
        gap: 12.0,
        figure_line: 30.0,
        name_line: 18.0,
        detail_line: 16.0,
        min_width: 132.0,
        max_width: 176.0,
        spacing: 20.0,
    },
    DeviceTileStep {
        ring: 72.0,
        stroke: 5.0,
        icon: 30.0,
        gap: 10.0,
        figure_line: 26.0,
        name_line: 17.0,
        detail_line: 15.0,
        min_width: 112.0,
        max_width: 150.0,
        spacing: 16.0,
    },
    DeviceTileStep {
        ring: 60.0,
        stroke: 4.5,
        icon: 26.0,
        gap: 9.0,
        figure_line: 24.0,
        name_line: 16.0,
        detail_line: 14.0,
        min_width: 96.0,
        max_width: 128.0,
        spacing: 12.0,
    },
    DeviceTileStep {
        ring: 40.0,
        stroke: 3.5,
        icon: 18.0,
        gap: 5.0,
        figure_line: 18.0,
        name_line: 14.0,
        detail_line: 0.0,
        min_width: 80.0,
        max_width: 124.0,
        spacing: 8.0,
    },
];

// The three single-device steps from BrimDeck `DevicesLayout.Singles`.
const DEVICE_SINGLE_STEPS: [(f32, f32, f32, f32); 3] = [
    (132.0, 10.0, 52.0, 28.0),
    (104.0, 8.0, 40.0, 24.0),
    (72.0, 6.0, 28.0, 20.0),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DevicePlateLayout {
    Single(usize),
    Tiles { step: usize, rows: usize },
    List,
}

impl DevicePlateLayout {
    fn for_room(room: RectDip, count: usize) -> Self {
        if count == 1 {
            for (i, &(ring, _, _, gap)) in DEVICE_SINGLE_STEPS.iter().enumerate() {
                let required_height = if i == 2 { ring + 12.0 } else { ring * 1.36 };
                if required_height <= room.h && ring + gap + 110.0 <= room.w {
                    return Self::Single(i);
                }
            }
        }
        let count = count.max(1);
        for (i, t) in DEVICE_TILE_STEPS.iter().enumerate() {
            for rows in 1..=count.min(2) {
                let columns = count.div_ceil(rows);
                let width = t
                    .max_width
                    .min((room.w - (columns - 1) as f32 * t.spacing) / columns as f32);
                if width >= t.min_width
                    && rows as f32 * t.height() + (rows - 1) as f32 * t.spacing + 12.0 <= room.h
                {
                    return Self::Tiles { step: i, rows };
                }
            }
        }
        Self::List
    }

    fn place(self, room: RectDip, index: usize, count: usize) -> RectDip {
        match self {
            Self::Single(step) => {
                let (ring, _, _, gap) = DEVICE_SINGLE_STEPS[step];
                let whole = ring + gap + 180.0_f32.min((room.w - ring - gap).max(0.0));
                RectDip::new(
                    room.x + ((room.w - whole) * 0.5).round_ties_even(),
                    room.y + ((room.h - ring) * 0.5).round_ties_even(),
                    whole,
                    ring,
                )
            }
            Self::Tiles { step, rows } => {
                let t = DEVICE_TILE_STEPS[step];
                let columns = count.max(1).div_ceil(rows);
                let row = index / columns;
                let width = t
                    .max_width
                    .min((room.w - (columns - 1) as f32 * t.spacing) / columns as f32)
                    .floor();
                let actual_rows = count.div_ceil(columns);
                let in_row = if row == actual_rows - 1 {
                    count - row * columns
                } else {
                    columns
                };
                let left =
                    (room.w - in_row as f32 * width - in_row.saturating_sub(1) as f32 * t.spacing)
                        * 0.5;
                let top = (room.h
                    - actual_rows as f32 * t.height()
                    - actual_rows.saturating_sub(1) as f32 * t.spacing)
                    * 0.5;
                RectDip::new(
                    room.x
                        + (left + (index % columns) as f32 * (width + t.spacing)).round_ties_even(),
                    room.y + (top + row as f32 * (t.height() + t.spacing)).round_ties_even(),
                    width,
                    t.height(),
                )
            }
            Self::List => {
                let columns = ((room.w + 24.0) / 204.0).floor().clamp(1.0, 4.0) as usize;
                let width =
                    ((room.w - columns.saturating_sub(1) as f32 * 24.0) / columns as f32).floor();
                RectDip::new(
                    room.x + (index % columns) as f32 * (width + 24.0),
                    room.y + (index / columns) as f32 * 38.0,
                    width,
                    38.0,
                )
            }
        }
    }

    fn max_scroll(self, room: RectDip, count: usize) -> f32 {
        if self != Self::List {
            return 0.0;
        }
        let columns = ((room.w + 24.0) / 204.0).floor().clamp(1.0, 4.0) as usize;
        (count.div_ceil(columns) as f32 * 38.0 - room.h).max(0.0)
    }
}

fn device_room(rect: RectDip) -> RectDip {
    RectDip::new(
        rect.x + 10.0,
        rect.y + 10.0,
        (rect.w - 20.0).max(1.0),
        (rect.h - 20.0).max(1.0),
    )
}

pub fn scroll_devices(
    area: RectDip,
    snap: &ControlSnapshot,
    config: &GlintConfig,
    ui: &mut UiViewState,
    x: f32,
    y: f32,
    delta: i32,
) -> bool {
    let (grid, placements) = ControlGrid::for_room(area.w, area.h, &config.control_tiles);
    let Some(p) = placements
        .iter()
        .find(|p| p.kind == ControlTileKind::Devices)
    else {
        return false;
    };
    let tile = placed_rect(area, &grid, p);
    if !tile.contains(x, y) {
        return false;
    }
    let room = device_room(tile);
    let count = config.visible_batteries(&snap.batteries, false).len();
    let max = DevicePlateLayout::for_room(room, count).max_scroll(room, count);
    if max <= 0.0 {
        return false;
    }
    ui.device_scroll_dip = (ui.device_scroll_dip - delta as f32 * 38.0).clamp(0.0, max);
    true
}

fn device_icon(kind: DeviceKind) -> IconKind {
    match kind {
        DeviceKind::Mouse => IconKind::Mouse,
        DeviceKind::Keyboard => IconKind::Keyboard,
        DeviceKind::Headphones => IconKind::Headphones,
        DeviceKind::Speaker => IconKind::Volume,
        DeviceKind::Laptop => IconKind::BatteryDevice,
        DeviceKind::Other => IconKind::Bluetooth,
    }
}

fn draw_device_figure(
    painter: &mut UiPainter<'_>,
    percent: u8,
    x: f32,
    y: f32,
    centered: bool,
    large: bool,
    palette: &ThemePalette,
    ink: Color4,
    alpha: f32,
) {
    if percent>100 {
        let style=if large{TextStyle::DisplayHero}else{TextStyle::MetricMid};
        let width=painter.measure_text_width("—",style);
        painter.draw_text("—",if centered{x-width*0.5}else{x},y-2.0,width+4.0,if large{36.0}else{24.0},style,palette.text_muted.with_alpha(alpha));
        return;
    }
    let number = percent.to_string();
    let style = if large {
        TextStyle::DisplayHero
    } else {
        TextStyle::MetricMid
    };
    let number_w = painter.measure_text_width(&number, style);
    let unit_w = painter.measure_text_width("%", TextStyle::Caption);
    let left = if centered {
        x - (number_w + unit_w + 1.0) * 0.5
    } else {
        x
    };
    let height = if large { 36.0 } else { 24.0 };
    painter.draw_text(&number, left, y - 2.0, number_w + 4.0, height, style, ink);
    painter.draw_text(
        "%",
        left + number_w + 1.0,
        y + if large { 13.0 } else { 5.0 },
        unit_w + 4.0,
        16.0,
        TextStyle::Caption,
        palette.text_secondary.with_alpha(0.88 * alpha),
    );
}

/// Device plate layout follows BrimDeck: a single device is horizontal, two/three
/// use centered tiles, and a crowded plate becomes a scrollable list rather than hiding devices.
#[allow(clippy::too_many_arguments)]
fn draw_devices_plate(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    radius: f32,
    snap: &ControlSnapshot,
    config: &GlintConfig,
    palette: &ThemePalette,
    ui: &UiViewState,
    is_glass: bool,
    is_light: bool,
    alpha: f32,
) {
    painter.draw_glass_tile(r.x, r.y, r.w, r.h, radius, is_glass, is_light, false, alpha);

    let visible = config.visible_batteries(&snap.batteries, false);

    if visible.is_empty() {
        let cx = r.x + r.w * 0.5;
        let cy = r.y + r.h * 0.40;
        painter.draw_ring(
            cx,
            cy,
            24.0,
            4.8,
            1.0,
            palette.track.with_alpha(0.65 * alpha),
            palette.text_muted.with_alpha(0.35 * alpha),
        );
        painter.draw_icon(
            IconKind::BatteryDevice,
            cx - 11.0,
            cy - 11.0,
            22.0,
            palette.text_primary.with_alpha(0.92 * alpha),
        );
        painter.draw_text(
            if snap.batteries.is_empty() {
                "暂无设备电量"
            } else {
                "未显示设备电量"
            },
            r.x + 16.0,
            cy + 32.0,
            r.w - 32.0,
            18.0,
            TextStyle::BodyCenter,
            palette.text_primary.with_alpha(0.92 * alpha),
        );
        painter.draw_text(
            &snap.audio_output,
            r.x + 16.0,
            cy + 52.0,
            r.w - 32.0,
            15.0,
            TextStyle::CaptionCenter,
            palette.text_muted.with_alpha(0.85 * alpha),
        );
        return;
    }

    let count = visible.len();
    let room = device_room(r);
    let layout = DevicePlateLayout::for_room(room, count);
    let scroll = ui
        .device_scroll_dip
        .clamp(0.0, layout.max_scroll(room, count));
    let track_col = if is_light {
        Color4::new(0.0, 0.0, 0.0, 0.12 * alpha)
    } else {
        Color4::from_hex(0x2C2E36, 0.95 * alpha)
    };

    painter.push_clip(room.x, room.y, room.w, room.h);
    for (i, bat) in visible.iter().enumerate() {
        let mut place = layout.place(room, i, count);
        place.y -= scroll;
        if place.y + place.h <= room.y || place.y >= room.y + room.h {
            continue;
        }
        let ring_hex = config.battery_color(&bat.name, bat.percent, bat.charging);
        let ring_col = Color4::from_hex(ring_hex, alpha);
        let num_col = if bat.percent <= config.device_low_pct {
            ring_col
        } else {
            palette.text_primary.with_alpha(alpha)
        };
        let icon = device_icon(bat.inferred_kind());
        let ink = palette.text_primary.with_alpha(0.96 * alpha);
        match layout {
            DevicePlateLayout::Tiles { step, .. } => {
                let t = DEVICE_TILE_STEPS[step];
                let cx = place.x + place.w * 0.5;
                let cy = place.y + t.ring * 0.5;
                painter.draw_ring(
                    cx,
                    cy,
                    (t.ring - t.stroke) * 0.5,
                    t.stroke,
                    if bat.percent<=100{bat.percent as f32/100.0}else{0.0},
                    track_col,
                    ring_col,
                );
                painter.draw_icon(icon, cx - t.icon * 0.5, cy - t.icon * 0.5, t.icon, ink);
                let top = place.y + t.ring + t.gap;
                draw_device_figure(
                    painter,
                    bat.percent,
                    cx,
                    top,
                    true,
                    step < 2,
                    palette,
                    num_col,
                    alpha,
                );
                painter.draw_text(
                    &bat.name,
                    place.x + 4.0,
                    top + t.figure_line + 2.0,
                    place.w - 8.0,
                    t.name_line,
                    TextStyle::CaptionCenter,
                    ink,
                );
                if t.detail_line > 0.0 {
                    painter.draw_text(
                        &bat.kind_label,
                        place.x + 4.0,
                        top + t.figure_line + 2.0 + t.name_line,
                        place.w - 8.0,
                        t.detail_line,
                        TextStyle::CaptionCenter,
                        palette.text_muted.with_alpha(alpha),
                    );
                }
            }
            DevicePlateLayout::Single(step) => {
                let (ring, stroke, icon_size, gap) = DEVICE_SINGLE_STEPS[step];
                let cx = place.x + ring * 0.5;
                let cy = place.y + ring * 0.5;
                painter.draw_ring(
                    cx,
                    cy,
                    (ring - stroke) * 0.5,
                    stroke,
                    if bat.percent<=100{bat.percent as f32/100.0}else{0.0},
                    track_col,
                    ring_col,
                );
                painter.draw_icon(
                    icon,
                    cx - icon_size * 0.5,
                    cy - icon_size * 0.5,
                    icon_size,
                    ink,
                );
                let tx = place.x + ring + gap;
                let text_w = (place.x + place.w - tx).max(1.0);
                let top = cy - 34.0;
                draw_device_figure(
                    painter,
                    bat.percent,
                    tx,
                    top,
                    false,
                    true,
                    palette,
                    num_col,
                    alpha,
                );
                painter.draw_text(
                    &bat.name,
                    tx,
                    top + 36.0,
                    text_w,
                    17.0,
                    TextStyle::Body,
                    ink,
                );
                painter.draw_text(
                    if bat.charging {
                        "充电中"
                    } else {
                        &bat.kind_label
                    },
                    tx,
                    top + 53.0,
                    text_w,
                    15.0,
                    TextStyle::Caption,
                    palette.text_muted.with_alpha(alpha),
                );
            }
            DevicePlateLayout::List => {
                if i > 0 {
                    painter.draw_line(
                        place.x,
                        place.y,
                        place.x + place.w,
                        place.y,
                        0.8,
                        palette
                            .card_border
                            .with_alpha(palette.card_border.a * alpha),
                    );
                }
                let cy = place.y + 19.0;
                let right = place.x + place.w;
                let ring_x = right - 38.0 - 6.0 - 18.0;
                painter.draw_icon(icon, place.x, cy - 9.0, 18.0, ink);
                painter.draw_ring(
                    ring_x + 9.0,
                    cy,
                    7.75,
                    2.5,
                    if bat.percent<=100{bat.percent as f32/100.0}else{0.0},
                    track_col,
                    ring_col,
                );
                painter.draw_text(
                    &if bat.percent<=100{format!("{}%",bat.percent)}else{"—".into()},
                    right - 38.0,
                    place.y,
                    38.0,
                    38.0,
                    TextStyle::BodyRight,
                    num_col,
                );
                let name_w = (ring_x - place.x - 38.0).max(1.0);
                painter.draw_text(
                    &bat.name,
                    place.x + 28.0,
                    cy - 14.0,
                    name_w,
                    15.0,
                    TextStyle::Body,
                    ink,
                );
                painter.draw_text(
                    if bat.charging {
                        "充电中"
                    } else {
                        &bat.kind_label
                    },
                    place.x + 28.0,
                    cy + 1.0,
                    name_w,
                    13.0,
                    TextStyle::Caption,
                    palette.text_muted.with_alpha(alpha),
                );
            }
        }
    }
    painter.pop_clip();
    let max = layout.max_scroll(room, count);
    if max > 0.0 {
        let thumb_h = (room.h * room.h / (room.h + max)).max(16.0);
        painter.fill_round_rect(
            room.x + room.w - 3.0,
            room.y + (room.h - thumb_h) * scroll / max,
            2.0,
            thumb_h,
            1.0,
            palette.text_muted.with_alpha(0.45 * alpha),
        );
    }
}

/// BrimDeck `SwitchTile.Round` (`1×1` pure circular switch + single-line label outside below!):
/// `54px` diameter glass/active disc + iOS-proportioned silhouette (~54% of disc) + centered caption underneath.
#[allow(clippy::too_many_arguments)]
fn draw_round_switch(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    icon: IconKind,
    title: &str,
    active: bool,
    tint: DiscTint,
    hovered: bool,
    is_glass: bool,
    is_light: bool,
    alpha: f32,
) {
    let disc_d = (r.w - 2.0).min((r.h - 16.0).max(34.0)).floor();
    let disc_r = disc_d * 0.5;
    let cx = r.x + r.w * 0.5;
    let cy = r.y + 1.0 + disc_r;

    let ic_col = if active {
        let (top_c, bot_c, glyph_c) = match tint {
            DiscTint::Orange => (
                Color4::from_hex(0xFFA91E, alpha),
                Color4::from_hex(0xFF7E00, alpha),
                Color4::new(1.0, 1.0, 1.0, alpha),
            ),
            DiscTint::Green => (
                Color4::from_hex(0x36DC62, alpha),
                Color4::from_hex(0x22B84A, alpha),
                Color4::new(1.0, 1.0, 1.0, alpha),
            ),
            DiscTint::Red => (
                Color4::from_hex(0xFF564A, alpha),
                Color4::from_hex(0xE22F26, alpha),
                Color4::new(1.0, 1.0, 1.0, alpha),
            ),
            DiscTint::Pearl { ink_hex } => (
                Color4::new(1.0, 1.0, 1.0, 0.96 * alpha),
                Color4::from_hex(0xDCECF8, 0.92 * alpha),
                Color4::from_hex(ink_hex, alpha),
            ),
        };
        painter.fill_circle_gradient(cx, cy, disc_r, top_c, bot_c, false);
        if hovered {
            painter.fill_circle(cx, cy, disc_r, Color4::new(1.0, 1.0, 1.0, 0.08 * alpha));
        }
        painter.stroke_circle(
            cx,
            cy,
            disc_r - 0.5,
            0.9,
            Color4::new(1.0, 1.0, 1.0, 0.30 * alpha),
        );
        glyph_c
    } else {
        painter.draw_glass_disc(cx, cy, disc_r, is_glass, is_light, hovered, alpha);
        if is_light {
            Color4::from_hex(0x1C212B, 0.92 * alpha)
        } else {
            Color4::from_hex(0xF5F8FF, 0.96 * alpha)
        }
    };

    let ic_sz = (disc_d * 0.54).round();
    painter.draw_icon(icon, cx - ic_sz * 0.5, cy - ic_sz * 0.5, ic_sz, ic_col);

    let lbl_col = if active {
        if is_light {
            Color4::from_hex(0x141820, alpha)
        } else {
            Color4::from_hex(0xF5F8FF, alpha)
        }
    } else if is_light {
        Color4::from_hex(0x3C4250, 0.88 * alpha)
    } else {
        Color4::from_hex(0xC8D0DE, 0.88 * alpha)
    };
    painter.draw_text(
        title,
        r.x - 4.0,
        r.y + 1.0 + disc_d + 2.5,
        r.w + 8.0,
        15.0,
        TextStyle::MicroCenter,
        lbl_col,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_state_switch(painter:&mut UiPainter<'_>,r:RectDip,icon:IconKind,title:&str,state:ControlSwitchState,tint:DiscTint,hovered:bool,is_glass:bool,is_light:bool,alpha:f32) {
    let missing=matches!(state,ControlSwitchState::Unknown|ControlSwitchState::Unsupported);
    let room=if missing{RectDip::new(r.x,r.y,r.w,(r.h-13.0).max(34.0))}else{r};
    draw_round_switch(painter,room,icon,title,state.is_on(),tint,hovered,is_glass,is_light,alpha);
    if missing { painter.draw_text(state.label(),r.x-4.0,r.y+r.h-12.0,r.w+8.0,12.0,TextStyle::MicroCenter,
        Color4::from_hex(if is_light{0x3C4250}else{0xC8D0DE},0.75*alpha)); }
}
fn power_seg_rects(r: RectDip) -> (RectDip, [RectDip; 4]) {
    let tr = RectDip::new(r.x + 9.0, r.y + r.h - 38.0, r.w - 18.0, 30.0);
    let inset = 2.5_f32;
    let seg_w = (tr.w - inset * 2.0) / 4.0;
    let seg_h = tr.h - inset * 2.0;
    let sy = tr.y + inset;
    let sx = tr.x + inset;
    (
        tr,
        [
            RectDip::new(sx, sy, seg_w, seg_h),
            RectDip::new(sx + seg_w, sy, seg_w, seg_h),
            RectDip::new(sx + seg_w * 2.0, sy, seg_w, seg_h),
            RectDip::new(sx + seg_w * 3.0, sy, seg_w, seg_h),
        ],
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_power_mode_tile(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    snap: &ControlSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
    is_glass: bool,
    is_light: bool,
    alpha: f32,
) {
    let tile_r = (r.h * 0.38).clamp(20.0, 27.0);
    painter.draw_glass_tile(r.x, r.y, r.w, r.h, tile_r, is_glass, is_light, false, alpha);

    painter.draw_icon(
        IconKind::PowerGauge,
        r.x + 13.0,
        r.y + 9.5,
        14.0,
        palette.text_secondary.with_alpha(0.85 * alpha),
    );
    painter.draw_text(
        "运行模式",
        r.x + 31.0,
        r.y + 8.0,
        80.0,
        16.0,
        TextStyle::Caption,
        palette.text_secondary.with_alpha(0.92 * alpha),
    );
    painter.draw_text(
        snap.power_plan.label(),
        r.x + 110.0,
        r.y + 8.0,
        r.w - 124.0,
        16.0,
        TextStyle::CaptionRight,
        palette.text_muted.with_alpha(0.90 * alpha),
    );

    let (tr, segs) = power_seg_rects(r);
    painter.fill_round_rect(
        tr.x,
        tr.y,
        tr.w,
        tr.h,
        tr.h * 0.5,
        if is_light {
            Color4::new(0.0, 0.0, 0.0, 0.08 * alpha)
        } else {
            Color4::new(1.0, 1.0, 1.0, 0.095 * alpha)
        },
    );

    let plans = [
        PowerPlan::Saver,
        PowerPlan::Balanced,
        PowerPlan::Performance,
        PowerPlan::Ultimate,
    ];
    let pill_slot = ui.power_pill_slot(snap.power_plan);

    // 1. Subtle hover fill behind inactive hovered segment (matching BrimDeck SegmentTile)
    for (plan, seg) in plans.into_iter().zip(segs.iter()) {
        if snap.power_plan != plan && ui.hovered_pt.is_some_and(|(x, y)| seg.contains(x, y)) {
            painter.fill_round_rect(
                seg.x,
                seg.y,
                seg.w,
                seg.h,
                seg.h * 0.5,
                palette.card_hover.with_alpha(palette.card_hover.a * alpha),
            );
        }
    }

    // 2. Smoothly gliding active pearlescent capsule (`Soft.Choose` 315ms Hermite glide)
    let seg_w = segs[0].w;
    let seg_h = segs[0].h;
    let pill_x = segs[0].x + pill_slot * seg_w;
    let pill_y = segs[0].y;
    let pill_r = seg_h * 0.5;
    painter.fill_round_rect_gradient(
        pill_x,
        pill_y,
        seg_w,
        seg_h,
        pill_r,
        if is_light {
            Color4::from_hex(0x1E222B, 0.94 * alpha)
        } else {
            Color4::new(1.0, 1.0, 1.0, 0.96 * alpha)
        },
        if is_light {
            Color4::from_hex(0x141820, 0.94 * alpha)
        } else {
            Color4::from_hex(0xE2EDF6, 0.92 * alpha)
        },
        false,
    );
    painter.stroke_round_rect(
        pill_x + 0.45,
        pill_y + 0.45,
        (seg_w - 0.9).max(1.0),
        (seg_h - 0.9).max(1.0),
        (pill_r - 0.45).max(1.0),
        0.9,
        if is_light {
            Color4::new(1.0, 1.0, 1.0, 0.14 * alpha)
        } else {
            Color4::new(1.0, 1.0, 1.0, 0.52 * alpha)
        },
    );

    // 3. Segment labels flip cleanly to dark/active ink as the sliding capsule glides underneath
    for (idx, (plan, seg)) in plans.into_iter().zip(segs.iter()).enumerate() {
        let under = (pill_slot - idx as f32).abs() < 0.5;
        let hov = ui.hovered_pt.is_some_and(|(x, y)| seg.contains(x, y));
        let col = if under {
            if is_light {
                Color4::new(1.0, 1.0, 1.0, alpha)
            } else {
                Color4::from_hex(0x161B24, alpha)
            }
        } else if hov {
            palette.text_primary.with_alpha(0.96 * alpha)
        } else {
            palette.text_secondary.with_alpha(0.86 * alpha)
        };
        painter.draw_text(
            plan.label(),
            seg.x,
            seg.y,
            seg.w,
            seg.h,
            if under {
                TextStyle::TabLabel
            } else {
                TextStyle::CaptionCenter
            },
            col,
        );
    }
}

/// Begins a relative vertical slider drag when pressing inside Brightness or Volume.
/// Pressing NEVER jumps the level immediately (prevents accidental loud volume spikes).
pub fn begin_slider_drag(
    area: RectDip,
    config: &GlintConfig,
    snap: &ControlSnapshot,
    x: f32,
    y: f32,
) -> Option<SliderDrag> {
    let (grid, placements) = ControlGrid::for_room(area.w, area.h, &config.control_tiles);
    for p in &placements {
        let r = placed_rect(area, &grid, p);
        if !r.contains(x, y) {
            continue;
        }
        match p.kind {
            ControlTileKind::Brightness => {
                if !snap.brightness_supported { return None; }
                return Some(SliderDrag {
                    kind: SliderKind::Brightness,
                    start_y: y,
                    start_value: snap.brightness_percent as f32,
                    track_h: r.h.max(1.0),
                    moved: false,
                    started_in_icon: false,
                });
            }
            ControlTileKind::Volume => {
                let icon_zone = (r.h * 0.24).clamp(32.0, 48.0);
                let started_in_icon = y >= r.y + r.h - icon_zone;
                return Some(SliderDrag {
                    kind: SliderKind::Volume,
                    start_y: y,
                    start_value: snap.volume_percent as f32,
                    track_h: r.h.max(1.0),
                    moved: false,
                    started_in_icon,
                });
            }
            _ => {}
        }
    }
    None
}

/// Updates an active relative vertical slider drag: only vertical movement (>= 3 DIP deadzone)
/// shifts the value smoothly up/down from `start_value`.
pub fn update_slider_drag(drag: &mut SliderDrag, y: f32) -> Option<UiAction> {
    let dy = drag.start_y - y;
    if !drag.moved && dy.abs() < 3.0 {
        return None;
    }
    drag.moved = true;
    let next = (drag.start_value + (dy / drag.track_h.max(1.0)) * 100.0)
        .clamp(0.0, 100.0)
        .round() as u8;
    Some(match drag.kind {
        SliderKind::Brightness => UiAction::SetBrightness(next),
        SliderKind::Volume => UiAction::SetVolume(next),
    })
}

pub fn hit_test(
    area: RectDip,
    config: &GlintConfig,
    x: f32,
    y: f32,
    dragging: Option<SliderKind>,
) -> (UiAction, Option<SliderKind>) {
    let (grid, placements) = ControlGrid::for_room(area.w, area.h, &config.control_tiles);

    if let Some(kind) = dragging {
        let target_tile = match kind {
            SliderKind::Brightness => ControlTileKind::Brightness,
            SliderKind::Volume => ControlTileKind::Volume,
        };
        if let Some(p) = placements.iter().find(|p| p.kind == target_tile) {
            let r = placed_rect(area, &grid, p);
            let pct = (1.0 - (y - r.y) / r.h.max(1.0)).clamp(0.0, 1.0);
            let v = (pct * 100.0).round() as u8;
            return match kind {
                SliderKind::Brightness => {
                    (UiAction::SetBrightness(v), Some(SliderKind::Brightness))
                }
                SliderKind::Volume => (UiAction::SetVolume(v), Some(SliderKind::Volume)),
            };
        }
    }

    for p in &placements {
        let r = placed_rect(area, &grid, p);
        if !r.contains(x, y) {
            continue;
        }
        match p.kind {
            // Sliders are strictly vertical-drag only (never jump on tap/click!)
            ControlTileKind::Brightness => {
                return (UiAction::None, Some(SliderKind::Brightness));
            }
            ControlTileKind::Volume => {
                // Bottom 24% speaker icon zone toggles mute on pure tap (without drag)
                if y >= r.y + r.h - (r.h * 0.24).clamp(32.0, 48.0) {
                    return (UiAction::ToggleMute, Some(SliderKind::Volume));
                }
                return (UiAction::None, Some(SliderKind::Volume));
            }
            ControlTileKind::Music => {
                let (_, _, output, btns) = music_rects(&grid, r);
                if output.contains(x, y) {
                    return (UiAction::OpenAudioOutputSettings, None);
                }
                if btns[0].contains(x, y) {
                    return (UiAction::MediaRepeat, None);
                }
                if btns[1].contains(x, y) {
                    return (UiAction::MediaPrev, None);
                }
                if btns[2].contains(x, y) {
                    return (UiAction::MediaPlayPause, None);
                }
                if btns[3].contains(x, y) {
                    return (UiAction::MediaNext, None);
                }
                if btns[4].contains(x, y) {
                    return (UiAction::MediaLike, None);
                }
                return (UiAction::OpenMusicPlayer, None);
            }
            ControlTileKind::Wifi => return (UiAction::OpenWifiSettings, None),
            ControlTileKind::Bluetooth => return (UiAction::OpenBluetoothSettings, None),
            ControlTileKind::Airplane => return (UiAction::ToggleAirplane, None),
            ControlTileKind::Hotspot => return (UiAction::ToggleHotspot, None),
            ControlTileKind::Projection => return (UiAction::CycleProjection, None),
            ControlTileKind::DarkMode => return (UiAction::ToggleDarkMode, None),
            ControlTileKind::KeepAwake => return (UiAction::ToggleKeepAwake, None),
            ControlTileKind::Microphone => return (UiAction::ToggleMicMute, None),
            ControlTileKind::ScreenTimeout => return (UiAction::CycleScreenTimeout, None),
            ControlTileKind::PowerMode => {
                let (_, segs) = power_seg_rects(r);
                let plans = [
                    PowerPlan::Saver,
                    PowerPlan::Balanced,
                    PowerPlan::Performance,
                    PowerPlan::Ultimate,
                ];
                for (plan, seg) in plans.into_iter().zip(segs.iter()) {
                    if seg.contains(x, y) {
                        return (UiAction::SetPowerPlan(plan), None);
                    }
                }
                return (UiAction::CyclePowerPlan, None);
            }
            ControlTileKind::Devices => {}
        }
    }

    (UiAction::None, None)
}

/// Keep the card's established geometry, but route only capabilities the selected player exposes.
pub fn hit_test_with_audio(area:RectDip,config:&GlintConfig,audio:&AudioSnapshot,x:f32,y:f32)->(UiAction,Option<SliderKind>) {
    let (action,slider)=hit_test(area,config,x,y,None);
    let enabled=match action{UiAction::MediaPrev=>audio.has_session&&audio.media.can_prev,
        UiAction::MediaNext=>audio.has_session&&audio.media.can_next,
        UiAction::MediaPlayPause=>audio.has_session&&audio.media.can_play_pause,
        UiAction::MediaRepeat=>audio.has_session&&(audio.media.can_repeat||audio.media.can_shuffle),UiAction::MediaLike=>false,_=>true};
    (if enabled{action}else{UiAction::None},slider)
}

#[cfg(test)]
mod tests {
    #[test] fn unsupported_brightness_cannot_start_a_drag(){
        use super::*;
        let cfg=GlintConfig::default();let area=RectDip::new(10.0,20.0,772.0,244.0);let (_,r)=tile(&cfg,ControlTileKind::Brightness);
        assert!(begin_slider_drag(area,&cfg,&ControlSnapshot::default(),r.x+r.w*0.5,r.y+20.0).is_none());
    }
    use super::*;

    fn tile(config: &GlintConfig, kind: ControlTileKind) -> (ControlGrid, RectDip) {
        let area = RectDip::new(10.0, 20.0, 772.0, 244.0);
        let (grid, places) = ControlGrid::for_room(area.w, area.h, &config.control_tiles);
        let place = places.iter().find(|p| p.kind == kind).unwrap();
        (grid, placed_rect(area, &grid, place))
    }

    #[test]
    fn every_control_switch_matches_its_drawn_tile() {
        let cfg = GlintConfig::default();
        let area = RectDip::new(10.0, 20.0, 772.0, 244.0);
        for (kind, expected) in [
            (ControlTileKind::Wifi, UiAction::OpenWifiSettings),
            (ControlTileKind::Bluetooth, UiAction::OpenBluetoothSettings),
            (ControlTileKind::Airplane, UiAction::ToggleAirplane),
            (ControlTileKind::Hotspot, UiAction::ToggleHotspot),
            (ControlTileKind::Projection, UiAction::CycleProjection),
            (ControlTileKind::DarkMode, UiAction::ToggleDarkMode),
            (ControlTileKind::KeepAwake, UiAction::ToggleKeepAwake),
            (ControlTileKind::Microphone, UiAction::ToggleMicMute),
            (ControlTileKind::ScreenTimeout, UiAction::CycleScreenTimeout),
        ] {
            let (_, r) = tile(&cfg, kind);
            assert_eq!(
                hit_test(area, &cfg, r.x + r.w * 0.5, r.y + r.h * 0.5, None).0,
                expected
            );
        }
    }

    #[test]
    fn music_output_and_all_five_transport_buttons_use_shared_geometry() {
        let cfg = GlintConfig::default();
        let area = RectDip::new(10.0, 20.0, 772.0, 244.0);
        let (grid, r) = tile(&cfg, ControlTileKind::Music);
        let (_, _, output, buttons) = music_rects(&grid, r);
        for (r, expected) in std::iter::once((output, UiAction::OpenAudioOutputSettings)).chain(
            buttons.into_iter().zip([
                UiAction::MediaRepeat,
                UiAction::MediaPrev,
                UiAction::MediaPlayPause,
                UiAction::MediaNext,
                UiAction::MediaLike,
            ]),
        ) {
            assert_eq!(
                hit_test(area, &cfg, r.x + r.w * 0.5, r.y + r.h * 0.5, None).0,
                expected
            );
        }
    }

    #[test]
    fn slider_never_jumps_on_click_and_drags_relatively() {
        let cfg = GlintConfig::default();
        let area = RectDip::new(10.0, 20.0, 772.0, 244.0);
        let (_, vol_r) = tile(&cfg, ControlTileKind::Volume);
        let (_, bri_r) = tile(&cfg, ControlTileKind::Brightness);

        // Pure tap on Brightness or upper Volume MUST NOT jump the value (prevents loud spikes!)
        assert_eq!(
            hit_test(area, &cfg, bri_r.x + bri_r.w * 0.5, bri_r.y + 12.0, None),
            (UiAction::None, Some(SliderKind::Brightness))
        );
        assert_eq!(
            hit_test(area, &cfg, vol_r.x + vol_r.w * 0.5, vol_r.y + 12.0, None),
            (UiAction::None, Some(SliderKind::Volume))
        );
        // Pure tap on Volume's bottom speaker icon zone toggles mute
        assert_eq!(
            hit_test(area, &cfg, vol_r.x + vol_r.w * 0.5, vol_r.y + vol_r.h - 20.0, None),
            (UiAction::ToggleMute, Some(SliderKind::Volume))
        );

        // Relative drag starts from current level (25%) — pressing near top does not jump
        let mut snap = ControlSnapshot::default();
        snap.volume_percent = 25;
        snap.brightness_percent = 40;
        snap.brightness_supported = true;
        let mut drag = begin_slider_drag(
            area,
            &cfg,
            &snap,
            vol_r.x + vol_r.w * 0.5,
            vol_r.y + 15.0,
        )
        .expect("volume drag should begin");
        assert!(!drag.moved);
        // Sub-deadzone micro jitter (1.5 DIP) produces no volume change
        assert_eq!(update_slider_drag(&mut drag, vol_r.y + 13.5), None);
        assert!(!drag.moved);
        // Dragging UP by half track height increases volume by ~+50% from 25 -> 75
        let half_up = drag.start_y - drag.track_h * 0.5;
        assert_eq!(
            update_slider_drag(&mut drag, half_up),
            Some(UiAction::SetVolume(75))
        );
        assert!(drag.moved);
        // Dragging far up clamps at 100; far down clamps at 0
        let origin_y = drag.start_y;
        assert_eq!(
            update_slider_drag(&mut drag, origin_y - 1000.0),
            Some(UiAction::SetVolume(100))
        );
        assert_eq!(
            update_slider_drag(&mut drag, origin_y + 1000.0),
            Some(UiAction::SetVolume(0))
        );

        // Brightness relative drag down from 40%
        let mut bdrag = begin_slider_drag(
            area,
            &cfg,
            &snap,
            bri_r.x + bri_r.w * 0.5,
            bri_r.y + 20.0,
        )
        .expect("brightness drag should begin");
        let quarter_down = bdrag.start_y + bdrag.track_h * 0.25;
        assert_eq!(
            update_slider_drag(&mut bdrag, quarter_down),
            Some(UiAction::SetBrightness(15))
        );
    }

    #[test]
    fn power_pill_glides_smoothly_between_segments() {
        let mut ui = UiViewState::default();
        ui.sync_power_plan(PowerPlan::Saver, false);
        assert!((ui.power_pill_slot(PowerPlan::Saver) - 0.0).abs() < 1e-4);

        // Switching to Ultimate animates across intermediate slots rather than snapping
        assert!(ui.sync_power_plan(PowerPlan::Ultimate, true));
        ui.tick(0.08);
        let mid = ui.power_pill_slot(PowerPlan::Ultimate);
        assert!(mid > 0.1 && mid < 2.9, "expected mid-flight slot, got {mid}");
        for _ in 0..40 {
            ui.tick(0.016);
        }
        assert!((ui.power_pill_slot(PowerPlan::Ultimate) - 3.0).abs() < 1e-3);
    }

    #[test]
    fn power_segments_and_reordered_music_are_clickable() {
        let mut cfg = GlintConfig::default();
        cfg.control_tiles.swap(0, 7);
        let area = RectDip::new(10.0, 20.0, 772.0, 244.0);
        let (grid, r) = tile(&cfg, ControlTileKind::Music);
        let (_, _, _, buttons) = music_rects(&grid, r);
        let b = buttons[2];
        assert_eq!(
            hit_test(area, &cfg, b.x + b.w * 0.5, b.y + b.h * 0.5, None).0,
            UiAction::MediaPlayPause
        );
        let (_, r) = tile(&cfg, ControlTileKind::PowerMode);
        let (_, segments) = power_seg_rects(r);
        for (p, b) in [
            PowerPlan::Saver,
            PowerPlan::Balanced,
            PowerPlan::Performance,
            PowerPlan::Ultimate,
        ]
        .into_iter()
        .zip(segments)
        {
            assert_eq!(
                hit_test(area, &cfg, b.x + b.w * 0.5, b.y + b.h * 0.5, None).0,
                UiAction::SetPowerPlan(p)
            );
        }
    }

    #[test]
    fn empty_tile_layout_has_no_stale_hit_targets() {
        let mut cfg = GlintConfig::default();
        for c in &mut cfg.control_tiles {
            c.visible = false;
        }
        let area = RectDip::new(10.0, 20.0, 772.0, 244.0);
        assert_eq!(
            hit_test(area, &cfg, 100.0, 100.0, None),
            (UiAction::None, None)
        );
    }

    #[test]
    fn device_plate_matches_brimdeck_single_tile_and_list_breakpoints() {
        let room = RectDip::new(0.0, 0.0, 266.0, 130.0);
        assert_eq!(
            DevicePlateLayout::for_room(room, 1),
            DevicePlateLayout::Single(2)
        );
        for count in [2, 3] {
            let layout = DevicePlateLayout::for_room(room, count);
            assert_eq!(layout, DevicePlateLayout::Tiles { step: 3, rows: 1 });
            for i in 0..count {
                let r = layout.place(room, i, count);
                assert!(r.x >= 0.0 && r.x + r.w <= room.w && r.y >= 0.0 && r.y + r.h <= room.h);
            }
        }
        let layout = DevicePlateLayout::for_room(room, 4);
        assert_eq!(layout, DevicePlateLayout::List);
        assert_eq!(layout.max_scroll(room, 4), 22.0);
    }

    #[test]
    fn scrolling_four_devices_stays_inside_plate_instead_of_switching_pages() {
        let cfg = GlintConfig::default();
        let mut snap = ControlSnapshot::default();
        snap.batteries = (0..4)
            .map(|i| glint_core::DeviceBattery {
                name: format!("Demo {i}"),
                percent: 50,
                charging: false,
                kind_label: "演示".into(),
            })
            .collect();
        let area = RectDip::new(10.0, 20.0, 772.0, 244.0);
        let (_, r) = tile(&cfg, ControlTileKind::Devices);
        let mut ui = UiViewState::default();
        assert!(scroll_devices(
            area,
            &snap,
            &cfg,
            &mut ui,
            r.x + 20.0,
            r.y + 20.0,
            -1
        ));
        assert_eq!(ui.device_scroll_dip, 22.0);
        assert!(!scroll_devices(area, &snap, &cfg, &mut ui, 1.0, 1.0, 1));
        assert_eq!(ui.device_scroll_dip, 22.0);
    }
}
