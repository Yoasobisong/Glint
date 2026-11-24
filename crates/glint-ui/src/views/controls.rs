use glint_core::{AudioSnapshot, Color4, ControlSnapshot, PowerPlan, ThemePalette};
use glint_render::{IconKind, TextStyle, UiPainter};

use crate::state::{RectDip, SliderKind, UiAction, UiViewState};

const COLS: f32 = 10.0;
const ROWS: f32 = 3.0;
const CELL_W: f32 = 64.0;
const CELL_H: f32 = 70.0;
const GAP: f32 = 10.0;
const GRID_W: f32 = COLS * CELL_W + (COLS - 1.0) * GAP; // 730
const GRID_H: f32 = ROWS * CELL_H + (ROWS - 1.0) * GAP; // 230

struct ControlGridLayout {
    radius: f32,
    music: RectDip,
    music_output: RectDip,
    music_btns: [RectDip; 5],
    wifi: RectDip,
    bt: RectDip,
    brightness: RectDip,
    volume: RectDip,
    volume_detail: RectDip,
    devices: RectDip,
    airplane: RectDip,
    hotspot: RectDip,
    projection: RectDip,
    dark_mode: RectDip,
    keep_awake: RectDip,
    microphone: RectDip,
    power_mode: RectDip,
    power_segs: [RectDip; 4],
    screen_timeout: RectDip,
}

fn layout_for(area: RectDip) -> ControlGridLayout {
    let scale = (area.w / GRID_W).min(area.h / GRID_H).min(1.0);
    let gw = GRID_W * scale;
    let gh = GRID_H * scale;
    let ox = area.x + ((area.w - gw) * 0.5).max(0.0);
    let oy = area.y + ((area.h - gh) * 0.5).max(0.0);
    let cw = CELL_W * scale;
    let ch = CELL_H * scale;
    let g = GAP * scale;

    let place = |col: usize, row: usize, cs: usize, rs: usize| {
        RectDip::new(
            ox + col as f32 * (cw + g),
            oy + row as f32 * (ch + g),
            cs as f32 * cw + (cs - 1) as f32 * g,
            rs as f32 * ch + (rs - 1) as f32 * g,
        )
    };

    let music = place(0, 0, 2, 2);
    let pad = (music.h * 0.085).clamp(9.0, 14.0);
    let btn_sz = ((music.w - 2.0 * pad) / 5.0).clamp(20.0, 26.0);
    let row_y = music.y + music.h - pad - btn_sz;
    let step = (music.w - 2.0 * pad - btn_sz) / 4.0;
    let music_btns = [
        RectDip::new(music.x + pad, row_y, btn_sz, btn_sz),
        RectDip::new(music.x + pad + step, row_y, btn_sz, btn_sz),
        RectDip::new(music.x + pad + step * 2.0, row_y, btn_sz, btn_sz),
        RectDip::new(music.x + pad + step * 3.0, row_y, btn_sz, btn_sz),
        RectDip::new(music.x + pad + step * 4.0, row_y, btn_sz, btn_sz),
    ];
    let out_sz = 24.0 * scale;
    let music_output = RectDip::new(
        music.x + music.w - pad - out_sz,
        music.y + pad,
        out_sz,
        out_sz,
    );

    let wifi = place(2, 0, 2, 1);
    let bt = place(2, 1, 2, 1);
    let brightness = place(4, 0, 1, 2);
    let volume = place(5, 0, 1, 2);
    let volume_detail = RectDip::new(
        volume.x + (volume.w - 22.0) * 0.5,
        volume.y + volume.h - 24.0,
        22.0,
        20.0,
    );
    let devices = place(6, 0, 4, 2);

    let airplane = place(0, 2, 1, 1);
    let hotspot = place(1, 2, 1, 1);
    let projection = place(2, 2, 1, 1);
    let dark_mode = place(3, 2, 1, 1);
    let keep_awake = place(4, 2, 1, 1);
    let microphone = place(5, 2, 1, 1);
    let power_mode = place(6, 2, 3, 1);
    let screen_timeout = place(9, 2, 1, 1);

    let seg_track = RectDip::new(
        power_mode.x + 8.0 * scale,
        power_mode.y + power_mode.h - 32.0 * scale,
        power_mode.w - 16.0 * scale,
        26.0 * scale,
    );
    let seg_w = (seg_track.w - 4.0) / 4.0;
    let power_segs = [
        RectDip::new(seg_track.x + 2.0, seg_track.y + 2.0, seg_w, seg_track.h - 4.0),
        RectDip::new(seg_track.x + 2.0 + seg_w, seg_track.y + 2.0, seg_w, seg_track.h - 4.0),
        RectDip::new(seg_track.x + 2.0 + seg_w * 2.0, seg_track.y + 2.0, seg_w, seg_track.h - 4.0),
        RectDip::new(seg_track.x + 2.0 + seg_w * 3.0, seg_track.y + 2.0, seg_w, seg_track.h - 4.0),
    ];

    ControlGridLayout {
        radius: 21.0 * scale,
        music,
        music_output,
        music_btns,
        wifi,
        bt,
        brightness,
        volume,
        volume_detail,
        devices,
        airplane,
        hotspot,
        projection,
        dark_mode,
        keep_awake,
        microphone,
        power_mode,
        power_segs,
        screen_timeout,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    snap: &ControlSnapshot,
    audio: &AudioSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
    is_glass: bool,
    is_light: bool,
    alpha: f32,
) {
    let l = layout_for(area);
    let hovered = |r: RectDip| ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));

    // 1. Embedded 2x2 Music Card (exact BrimDeck ControlsView!)
    draw_music_tile(painter, &l, audio, palette, ui, is_glass, is_light, alpha);

    // 2. WLAN & Bluetooth full-capsule blue pills (2x1 stacked)
    let bt_sub = if !snap.bluetooth_on {
        "已关闭".to_string()
    } else if snap.bt_connected_count > 0 {
        format!("已连接 {} 台", snap.bt_connected_count)
    } else {
        "已开启".to_string()
    };
    draw_pill_switch(
        painter,
        l.wifi,
        IconKind::Wifi,
        "WLAN",
        &snap.wifi_label,
        snap.wifi_connected,
        hovered(l.wifi),
        palette,
        is_glass,
        is_light,
        alpha,
    );
    draw_pill_switch(
        painter,
        l.bt,
        IconKind::Bluetooth,
        "蓝牙",
        &bt_sub,
        snap.bluetooth_on,
        hovered(l.bt),
        palette,
        is_glass,
        is_light,
        alpha,
    );

    // 3. Vertical iOS 26 bottom-filled capsule sliders (1x2 each)
    draw_vertical_slider(
        painter,
        l.brightness,
        snap.brightness_percent as f32 / 100.0,
        &format!("{}%", snap.brightness_percent),
        IconKind::Brightness,
        false,
        hovered(l.brightness),
        palette,
        is_glass,
        is_light,
        alpha,
    );
    draw_vertical_slider(
        painter,
        l.volume,
        if snap.volume_muted {
            0.0
        } else {
            snap.volume_percent as f32 / 100.0
        },
        if snap.volume_muted {
            "静音".to_string()
        } else {
            format!("{}%", snap.volume_percent)
        }
        .as_str(),
        if snap.volume_muted {
            IconKind::VolumeMuted
        } else {
            IconKind::Volume
        },
        true,
        hovered(l.volume),
        palette,
        is_glass,
        is_light,
        alpha,
    );

    // 4. Right 4x2 Devices Battery Plate (exact large circular device rings)
    draw_devices_plate(painter, l.devices, l.radius, snap, palette, is_glass, is_light, alpha);

    // 5. Bottom row: 6 round/squircle 1x1 switches
    draw_round_switch(
        painter,
        l.airplane,
        l.radius,
        IconKind::Airplane,
        "飞行模式",
        if snap.airplane_on { "已开启" } else { "已关闭" },
        snap.airplane_on,
        false,
        false,
        hovered(l.airplane),
        palette,
        is_glass,
        is_light,
        alpha,
    );
    draw_round_switch(
        painter,
        l.hotspot,
        l.radius,
        IconKind::Hotspot,
        "移动热点",
        if snap.hotspot_on { "已开启" } else { "已关闭" },
        snap.hotspot_on,
        false,
        false,
        hovered(l.hotspot),
        palette,
        is_glass,
        is_light,
        alpha,
    );
    draw_round_switch(
        painter,
        l.projection,
        l.radius,
        IconKind::Projection,
        "投影",
        &snap.projection_label,
        snap.projection_label != "仅电脑",
        false,
        false,
        hovered(l.projection),
        palette,
        is_glass,
        is_light,
        alpha,
    );
    draw_round_switch(
        painter,
        l.dark_mode,
        l.radius,
        IconKind::Moon,
        "深色模式",
        if snap.dark_mode_on { "已开启" } else { "已关闭" },
        snap.dark_mode_on,
        false,
        false,
        hovered(l.dark_mode),
        palette,
        is_glass,
        is_light,
        alpha,
    );
    let awake_sub = if !snap.keep_awake {
        "已关闭".to_string()
    } else if let Some(mins) = snap.keep_awake_remaining_min {
        format!("剩余 {mins}m")
    } else {
        "唤醒中".to_string()
    };
    draw_round_switch(
        painter,
        l.keep_awake,
        l.radius,
        IconKind::Coffee,
        "保持唤醒",
        &awake_sub,
        snap.keep_awake,
        false,
        false,
        hovered(l.keep_awake),
        palette,
        is_glass,
        is_light,
        alpha,
    );
    draw_round_switch(
        painter,
        l.microphone,
        l.radius,
        if snap.mic_muted {
            IconKind::MicOff
        } else {
            IconKind::Mic
        },
        "麦克风",
        if !snap.mic_available {
            "无设备"
        } else if snap.mic_muted {
            "已静音"
        } else {
            "未静音"
        },
        snap.mic_muted,
        snap.mic_muted,
        true,
        hovered(l.microphone),
        palette,
        is_glass,
        is_light,
        alpha,
    );

    // 6. Power Mode 3x1 4-segment selector (节能 | 平衡 | 性能 | 卓越)
    draw_power_mode_tile(painter, &l, snap, palette, ui, is_glass, is_light, alpha);

    // 7. Screen Timeout 1x1 switch
    draw_round_switch(
        painter,
        l.screen_timeout,
        l.radius,
        IconKind::ScreenTimeout,
        "自动息屏",
        &snap.screen_timeout_label,
        snap.screen_timeout_label != "从不",
        false,
        false,
        hovered(l.screen_timeout),
        palette,
        is_glass,
        is_light,
        alpha,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_music_tile(
    painter: &mut UiPainter<'_>,
    l: &ControlGridLayout,
    audio: &AudioSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
    is_glass: bool,
    is_light: bool,
    alpha: f32,
) {
    let r = l.music;
    let hovered = |b: RectDip| ui.hovered_pt.is_some_and(|(x, y)| b.contains(x, y));
    painter.draw_glass_tile(r.x, r.y, r.w, r.h, l.radius, is_glass, is_light, false, alpha);

    let pad = (r.h * 0.085).clamp(9.0, 14.0);
    let cover = (r.h * 0.31).clamp(36.0, 48.0);
    // Album art rounded square (real SMTC thumbnail when available, crisp music icon fallback)
    if let Some(bgra) = audio.cover_bgra.as_deref()
        && audio.cover_w > 0
        && audio.cover_h > 0
    {
        painter.draw_bgra_bitmap(
            r.x + pad,
            r.y + pad,
            cover,
            cover,
            10.0,
            audio.cover_w,
            audio.cover_h,
            bgra,
            alpha,
        );
        painter.stroke_round_rect(
            r.x + pad,
            r.y + pad,
            cover,
            cover,
            10.0,
            0.8,
            Color4::new(1.0, 1.0, 1.0, 0.16 * alpha),
        );
    } else {
        painter.fill_round_rect(
            r.x + pad,
            r.y + pad,
            cover,
            cover,
            10.0,
            if is_light {
                Color4::new(0.0, 0.0, 0.0, 0.08 * alpha)
            } else {
                Color4::new(1.0, 1.0, 1.0, 0.08 * alpha)
            },
        );
        painter.draw_icon(
            IconKind::Music,
            r.x + pad + (cover - 20.0) * 0.5,
            r.y + pad + (cover - 20.0) * 0.5,
            20.0,
            if audio.playing {
                palette.accent.with_alpha(alpha)
            } else {
                palette.text_muted.with_alpha(0.75 * alpha)
            },
        );
    }

    // Top-right Audio Output button
    let ob = l.music_output;
    if hovered(ob) {
        painter.fill_circle(
            ob.x + ob.w * 0.5,
            ob.y + ob.h * 0.5,
            ob.w * 0.52,
            palette.card_hover.with_alpha(palette.card_hover.a * alpha),
        );
    }
    painter.draw_icon(
        IconKind::AudioOutput,
        ob.x + (ob.w - 15.0) * 0.5,
        ob.y + (ob.h - 15.0) * 0.5,
        15.0,
        palette.text_primary.with_alpha(0.9 * alpha),
    );

    // Track title & artist
    let title = if audio.title.is_empty() {
        "未在播放"
    } else {
        &audio.title
    };
    let text_y = r.y + pad + cover + 7.0;
    painter.draw_text(
        title,
        r.x + pad,
        text_y,
        r.w - pad * 2.0,
        18.0,
        TextStyle::BodyBold,
        palette.text_primary.with_alpha(alpha),
    );
    if !audio.artist.is_empty() {
        painter.draw_text(
            &audio.artist,
            r.x + pad,
            text_y + 17.0,
            r.w - pad * 2.0,
            14.0,
            TextStyle::Micro,
            palette.text_muted.with_alpha(alpha),
        );
    }

    // 5 Music buttons along foot: Repeat, Prev, Play/Pause, Next, Like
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
    for (i, (&btn, &ic)) in l.music_btns.iter().zip(icons.iter()).enumerate() {
        let hov = hovered(btn);
        if hov {
            painter.fill_circle(
                btn.x + btn.w * 0.5,
                btn.y + btn.h * 0.5,
                btn.w * 0.48,
                palette.card_hover.with_alpha(palette.card_hover.a * alpha),
            );
        }
        let col = if (i == 0 && ui.music_repeat) || (i == 4 && ui.music_liked) {
            palette.accent
        } else if audio.has_session || hov {
            palette.text_primary
        } else {
            palette.text_muted.with_alpha(0.6)
        };
        let sz = if i == 2 { 15.0 } else { 13.0 };
        painter.draw_icon(
            ic,
            btn.x + (btn.w - sz) * 0.5,
            btn.y + (btn.h - sz) * 0.5,
            sz,
            col.with_alpha(col.a * alpha),
        );
    }
}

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
    if active {
        painter.fill_round_rect_gradient(
            r.x,
            r.y,
            r.w,
            r.h,
            rad,
            Color4::from_hex(0x2180FF, (if hovered { 1.0 } else { 0.94 }) * alpha),
            Color4::from_hex(0x0B5EE0, (if hovered { 1.0 } else { 0.94 }) * alpha),
            true,
        );
        // Subtle catchlight rim on active blue pill
        painter.stroke_round_rect(
            r.x + 0.5,
            r.y + 0.5,
            r.w - 1.0,
            r.h - 1.0,
            rad - 0.5,
            1.0,
            Color4::new(1.0, 1.0, 1.0, 0.28 * alpha),
        );
    } else {
        painter.draw_glass_tile(r.x, r.y, r.w, r.h, rad, is_glass, is_light, hovered, alpha);
    }

    let ink = if active {
        Color4::new(1.0, 1.0, 1.0, alpha)
    } else {
        palette.text_primary.with_alpha(alpha)
    };
    let sub_ink = if active {
        Color4::new(1.0, 1.0, 1.0, 0.84 * alpha)
    } else {
        palette.text_muted.with_alpha(alpha)
    };

    painter.draw_icon(icon, r.x + 17.0, r.y + (r.h - 21.0) * 0.5, 21.0, ink);
    painter.draw_text(
        title,
        r.x + 48.0,
        r.y + r.h * 0.5 - 17.0,
        r.w - 58.0,
        18.0,
        TextStyle::BodyBold,
        ink,
    );
    painter.draw_text(
        sub,
        r.x + 48.0,
        r.y + r.h * 0.5 + 1.0,
        r.w - 58.0,
        15.0,
        TextStyle::Caption,
        sub_ink,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_vertical_slider(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    frac: f32,
    pct_label: &str,
    icon: IconKind,
    show_expand_hint: bool,
    hovered: bool,
    palette: &ThemePalette,
    is_glass: bool,
    is_light: bool,
    alpha: f32,
) {
    let rad = r.w * 0.5;
    let f = frac.clamp(0.0, 1.0);
    painter.draw_glass_tile(r.x, r.y, r.w, r.h, rad, is_glass, is_light, hovered, alpha);

    // Bottom-up bright fill clipped cleanly inside the capsule
    let fill_h = r.h * f;
    if fill_h > 1.0 {
        let clipped = painter.push_round_clip(r.x, r.y, r.w, r.h, rad);
        let fill_top = Color4::new(0.95, 0.96, 0.98, 0.94 * alpha);
        let fill_bot = Color4::new(0.86, 0.88, 0.92, 0.96 * alpha);
        painter.fill_round_rect_gradient(
            r.x,
            r.y + r.h - fill_h,
            r.w,
            fill_h + 1.0,
            0.0,
            fill_top,
            fill_bot,
            false,
        );
        if clipped {
            painter.pop_round_clip();
        }
        // Keep crisp rim above fill
        painter.stroke_round_rect(
            r.x + 0.5,
            r.y + 0.5,
            r.w - 1.0,
            r.h - 1.0,
            rad - 0.5,
            0.9,
            Color4::new(1.0, 1.0, 1.0, (if is_glass { 0.34 } else { 0.16 }) * alpha),
        );
    }

    // Percentage label near top (auto-contrast against fill height)
    let top_covered = f > 0.80;
    let top_ink = if top_covered {
        Color4::new(0.08, 0.08, 0.10, alpha)
    } else {
        palette.text_primary.with_alpha(alpha)
    };
    painter.draw_text(
        pct_label,
        r.x,
        r.y + 13.0,
        r.w,
        16.0,
        TextStyle::CaptionCenter,
        top_ink,
    );

    // Icon in lower quarter (auto-contrast against fill height)
    let icon_y = if show_expand_hint {
        r.y + r.h - 48.0
    } else {
        r.y + r.h - 38.0
    };
    let icon_covered = (r.y + r.h - (icon_y + 10.0)) < fill_h;
    let icon_ink = if icon_covered {
        Color4::new(0.08, 0.08, 0.10, alpha)
    } else {
        palette.text_primary.with_alpha(0.9 * alpha)
    };
    painter.draw_icon(icon, r.x + (r.w - 20.0) * 0.5, icon_y, 20.0, icon_ink);

    if show_expand_hint {
        let arr_ink = if fill_h > 18.0 {
            Color4::new(0.18, 0.18, 0.22, 0.72 * alpha)
        } else {
            palette.text_muted.with_alpha(0.75 * alpha)
        };
        painter.draw_icon(
            IconKind::ExpandArrows,
            r.x + (r.w - 11.0) * 0.5,
            r.y + r.h - 21.0,
            11.0,
            arr_ink,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_devices_plate(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    radius: f32,
    snap: &ControlSnapshot,
    palette: &ThemePalette,
    is_glass: bool,
    is_light: bool,
    alpha: f32,
) {
    painter.draw_glass_tile(r.x, r.y, r.w, r.h, radius, is_glass, is_light, false, alpha);

    if snap.batteries.is_empty() {
        let cx = r.x + r.w * 0.5;
        let cy = r.y + r.h * 0.42;
        painter.draw_ring(
            cx,
            cy,
            21.0,
            4.0,
            1.0,
            palette.track.with_alpha(palette.track.a * alpha),
            Color4::from_hex(0x22C55E, alpha),
        );
        painter.draw_icon(
            IconKind::Headphones,
            cx - 9.0,
            cy - 9.0,
            18.0,
            palette.text_primary.with_alpha(alpha),
        );
        painter.draw_text(
            "电源正常",
            r.x + 12.0,
            cy + 28.0,
            r.w - 24.0,
            18.0,
            TextStyle::BodyCenter,
            palette.text_primary.with_alpha(alpha),
        );
        painter.draw_text(
            &snap.audio_output,
            r.x + 12.0,
            cy + 47.0,
            r.w - 24.0,
            15.0,
            TextStyle::CaptionCenter,
            palette.text_muted.with_alpha(alpha),
        );
        return;
    }

    let count = snap.batteries.len().min(3);
    let slot_w = (r.w - 24.0) / count as f32;
    let ring_r = if count <= 2 { 21.0 } else { 18.0 };
    let cy = r.y + r.h * 0.36;

    for (i, bat) in snap.batteries.iter().take(count).enumerate() {
        let sx = r.x + 12.0 + i as f32 * slot_w;
        let cx = sx + slot_w * 0.5;
        let ring_col = if bat.percent <= 15 {
            palette.critical
        } else if bat.percent <= 25 {
            Color4::from_hex(0xE8C872, 1.0)
        } else {
            Color4::from_hex(0x22E04B, 1.0)
        };
        painter.draw_ring(
            cx,
            cy,
            ring_r,
            4.2,
            bat.percent as f32 / 100.0,
            palette.track.with_alpha(0.75 * alpha),
            ring_col.with_alpha(alpha),
        );
        let lower = bat.name.to_ascii_lowercase();
        let ic = if lower.contains("mouse") || lower.contains("pro") || lower.contains("g502") || bat.name.contains("鼠标") {
            IconKind::Mouse
        } else if lower.contains("wh-") || lower.contains("airpods") || lower.contains("head") || lower.contains("buds") || bat.name.contains("耳机") {
            IconKind::Headphones
        } else {
            IconKind::Controls
        };
        painter.draw_icon(
            ic,
            cx - 8.5,
            cy - 8.5,
            17.0,
            palette.text_primary.with_alpha(0.95 * alpha),
        );
        let pct_col = if bat.percent <= 25 {
            ring_col
        } else {
            palette.text_primary
        };
        painter.draw_text(
            &format!("{}%", bat.percent),
            sx,
            cy + ring_r + 8.0,
            slot_w,
            18.0,
            TextStyle::BodyCenter,
            pct_col.with_alpha(alpha),
        );
        painter.draw_text(
            &bat.name,
            sx + 2.0,
            cy + ring_r + 27.0,
            slot_w - 4.0,
            15.0,
            TextStyle::CaptionCenter,
            palette.text_secondary.with_alpha(alpha),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_round_switch(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    radius: f32,
    icon: IconKind,
    title: &str,
    sub: &str,
    active: bool,
    warn: bool,
    show_corner_hint: bool,
    hovered: bool,
    palette: &ThemePalette,
    is_glass: bool,
    is_light: bool,
    alpha: f32,
) {
    // Exact BrimDeck ControlTiles.cs round switch aesthetic:
    // Dark glass body + luminous circular accent disc behind the glyph when ON (never glaring white block!)
    painter.draw_glass_tile(r.x, r.y, r.w, r.h, radius, is_glass, is_light, hovered, alpha);
    if active {
        let tint = if warn {
            Color4::from_hex(0xEF4444, 1.0)
        } else {
            Color4::from_hex(0x2584FF, 1.0)
        };
        painter.fill_round_rect(r.x, r.y, r.w, r.h, radius, tint.with_alpha(0.16 * alpha));
        painter.stroke_round_rect(
            r.x + 0.5,
            r.y + 0.5,
            r.w - 1.0,
            r.h - 1.0,
            radius - 0.5,
            1.0,
            tint.with_alpha(0.55 * alpha),
        );
        painter.fill_circle(r.x + r.w * 0.5, r.y + 20.5, 13.5, tint.with_alpha(0.92 * alpha));
    }

    let (ic_col, title_col, sub_col) = if active {
        (
            Color4::new(1.0, 1.0, 1.0, alpha),
            palette.text_primary.with_alpha(alpha),
            palette.text_secondary.with_alpha(0.92 * alpha),
        )
    } else {
        (
            palette.text_primary.with_alpha(0.95 * alpha),
            palette.text_primary.with_alpha(0.92 * alpha),
            palette.text_muted.with_alpha(0.85 * alpha),
        )
    };

    let ic_sz = if active { 16.0 } else { 19.0 };
    painter.draw_icon(
        icon,
        r.x + (r.w - ic_sz) * 0.5,
        r.y + (20.5 - ic_sz * 0.5),
        ic_sz,
        ic_col,
    );
    painter.draw_text(
        title,
        r.x + 2.0,
        r.y + 34.0,
        r.w - 4.0,
        15.0,
        TextStyle::CaptionCenter,
        title_col,
    );
    painter.draw_text(
        sub,
        r.x + 2.0,
        r.y + 49.0,
        r.w - 4.0,
        14.0,
        TextStyle::MicroCenter,
        sub_col,
    );
    if show_corner_hint {
        painter.draw_icon(
            IconKind::ExpandArrows,
            r.x + r.w - 16.0,
            r.y + 8.0,
            9.0,
            sub_col,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_power_mode_tile(
    painter: &mut UiPainter<'_>,
    l: &ControlGridLayout,
    snap: &ControlSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
    is_glass: bool,
    is_light: bool,
    alpha: f32,
) {
    let r = l.power_mode;
    painter.draw_glass_tile(r.x, r.y, r.w, r.h, l.radius, is_glass, is_light, false, alpha);

    painter.draw_icon(
        IconKind::PowerGauge,
        r.x + 12.0,
        r.y + 9.0,
        13.0,
        palette.text_secondary.with_alpha(alpha),
    );
    painter.draw_text(
        "运行模式",
        r.x + 29.0,
        r.y + 7.0,
        74.0,
        16.0,
        TextStyle::Caption,
        palette.text_primary.with_alpha(alpha),
    );
    painter.draw_text(
        snap.power_plan.full_label(),
        r.x + 96.0,
        r.y + 7.0,
        r.w - 108.0,
        16.0,
        TextStyle::CaptionRight,
        palette.text_muted.with_alpha(alpha),
    );

    // Inset pill track holding 4 segments (节能 | 平衡 | 性能 | 卓越)
    let first = l.power_segs[0];
    let last = l.power_segs[3];
    let tr_x = first.x - 2.0;
    let tr_y = first.y - 2.0;
    let tr_w = (last.x + last.w + 2.0) - tr_x;
    let tr_h = first.h + 4.0;
    painter.fill_round_rect(
        tr_x,
        tr_y,
        tr_w,
        tr_h,
        tr_h * 0.5,
        if is_light {
            Color4::new(0.0, 0.0, 0.0, 0.08 * alpha)
        } else {
            Color4::new(1.0, 1.0, 1.0, 0.07 * alpha)
        },
    );

    let plans = [
        PowerPlan::Saver,
        PowerPlan::Balanced,
        PowerPlan::Performance,
        PowerPlan::Ultimate,
    ];
    for (plan, seg) in plans.into_iter().zip(l.power_segs.iter()) {
        let active = snap.power_plan == plan;
        let hov = ui.hovered_pt.is_some_and(|(x, y)| seg.contains(x, y));
        if active {
            painter.fill_round_rect(
                seg.x,
                seg.y,
                seg.w,
                seg.h,
                seg.h * 0.5,
                if is_light {
                    Color4::new(0.12, 0.12, 0.14, 0.92 * alpha)
                } else {
                    Color4::new(0.95, 0.96, 0.98, 0.96 * alpha)
                },
            );
        } else if hov {
            painter.fill_round_rect(
                seg.x,
                seg.y,
                seg.w,
                seg.h,
                seg.h * 0.5,
                palette.card_hover.with_alpha(palette.card_hover.a * alpha),
            );
        }
        let col = if active {
            if is_light {
                Color4::new(1.0, 1.0, 1.0, alpha)
            } else {
                Color4::new(0.08, 0.08, 0.10, alpha)
            }
        } else {
            palette.text_secondary.with_alpha(alpha)
        };
        painter.draw_text(
            plan.label(),
            seg.x,
            seg.y,
            seg.w,
            seg.h,
            TextStyle::CaptionCenter,
            col,
        );
    }
}

pub fn hit_test(
    area: RectDip,
    x: f32,
    y: f32,
    dragging: Option<SliderKind>,
) -> (UiAction, Option<SliderKind>) {
    let l = layout_for(area);

    // Dragging an active vertical slider maps Y from bottom (0%) to top (100%)
    if let Some(kind) = dragging {
        let r = match kind {
            SliderKind::Brightness => l.brightness,
            SliderKind::Volume => l.volume,
        };
        let pct = (1.0 - (y - r.y) / r.h.max(1.0)).clamp(0.0, 1.0);
        let v = (pct * 100.0).round() as u8;
        return match kind {
            SliderKind::Brightness => (UiAction::SetBrightness(v), Some(SliderKind::Brightness)),
            SliderKind::Volume => (UiAction::SetVolume(v), Some(SliderKind::Volume)),
        };
    }

    // Vertical sliders
    if l.brightness.contains(x, y) {
        let pct = (1.0 - (y - l.brightness.y) / l.brightness.h.max(1.0)).clamp(0.0, 1.0);
        return (
            UiAction::SetBrightness((pct * 100.0).round() as u8),
            Some(SliderKind::Brightness),
        );
    }
    if l.volume_detail.contains(x, y) {
        return (UiAction::OpenAudioOutputSettings, None);
    }
    if l.volume.contains(x, y) {
        let pct = (1.0 - (y - l.volume.y) / l.volume.h.max(1.0)).clamp(0.0, 1.0);
        return (
            UiAction::SetVolume((pct * 100.0).round() as u8),
            Some(SliderKind::Volume),
        );
    }

    // Music card buttons + output
    if l.music_output.contains(x, y) {
        return (UiAction::OpenAudioOutputSettings, None);
    }
    if l.music_btns[0].contains(x, y) {
        return (UiAction::MediaRepeat, None);
    }
    if l.music_btns[1].contains(x, y) {
        return (UiAction::MediaPrev, None);
    }
    if l.music_btns[2].contains(x, y) {
        return (UiAction::MediaPlayPause, None);
    }
    if l.music_btns[3].contains(x, y) {
        return (UiAction::MediaNext, None);
    }
    if l.music_btns[4].contains(x, y) {
        return (UiAction::MediaLike, None);
    }

    // WLAN / Bluetooth pills
    if l.wifi.contains(x, y) {
        return (UiAction::OpenWifiSettings, None);
    }
    if l.bt.contains(x, y) {
        return (UiAction::OpenBluetoothSettings, None);
    }

    // Bottom row 6 switches
    if l.airplane.contains(x, y) {
        return (UiAction::ToggleAirplane, None);
    }
    if l.hotspot.contains(x, y) {
        return (UiAction::ToggleHotspot, None);
    }
    if l.projection.contains(x, y) {
        return (UiAction::CycleProjection, None);
    }
    if l.dark_mode.contains(x, y) {
        return (UiAction::ToggleDarkMode, None);
    }
    if l.keep_awake.contains(x, y) {
        return (UiAction::ToggleKeepAwake, None);
    }
    if l.microphone.contains(x, y) {
        return (UiAction::ToggleMicMute, None);
    }
    if l.screen_timeout.contains(x, y) {
        return (UiAction::CycleScreenTimeout, None);
    }

    // Power Mode 4-segment selector
    let plans = [
        PowerPlan::Saver,
        PowerPlan::Balanced,
        PowerPlan::Performance,
        PowerPlan::Ultimate,
    ];
    for (plan, seg) in plans.into_iter().zip(l.power_segs.iter()) {
        if seg.contains(x, y) {
            return (UiAction::SetPowerPlan(plan), None);
        }
    }
    if l.power_mode.contains(x, y) {
        return (UiAction::CyclePowerPlan, None);
    }

    (UiAction::None, None)
}
