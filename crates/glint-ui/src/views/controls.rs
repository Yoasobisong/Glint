use glint_core::{ControlSnapshot, ThemePalette};
use glint_render::{IconKind, TextStyle, UiPainter};

use crate::state::{RectDip, SliderKind, UiAction, UiViewState};

struct ControlsLayout {
    wifi: RectDip,
    bt: RectDip,
    dark: RectDip,
    awake: RectDip,
    mic: RectDip,
    power: RectDip,
    vol_icon: RectDip,
    vol_rail: RectDip,
    bri_rail: RectDip,
    dev_card: RectDip,
}

fn layout_for(area: RectDip) -> ControlsLayout {
    let gap = 8.0;
    let left_w = (area.w * 0.64).floor();
    let right_w = area.w - left_w - gap;

    let switch_h = 50.0;
    let switch_w = (left_w - gap * 4.0) / 5.0;
    let wifi = RectDip::new(area.x, area.y, switch_w, switch_h);
    let bt = RectDip::new(area.x + switch_w + gap, area.y, switch_w, switch_h);
    let dark = RectDip::new(area.x + (switch_w + gap) * 2.0, area.y, switch_w, switch_h);
    let awake = RectDip::new(area.x + (switch_w + gap) * 3.0, area.y, switch_w, switch_h);
    let mic = RectDip::new(area.x + (switch_w + gap) * 4.0, area.y, switch_w, switch_h);

    let y_power = area.y + switch_h + gap;
    let power = RectDip::new(area.x, y_power, left_w, 34.0);

    let y_vol = y_power + 34.0 + gap;
    let slider_h = ((area.y + area.h - y_vol - gap) * 0.5).clamp(36.0, 50.0);
    let vol_card = RectDip::new(area.x, y_vol, left_w, slider_h);
    let vol_icon = RectDip::new(vol_card.x + 8.0, vol_card.y + 6.0, 28.0, slider_h - 12.0);
    let vol_rail = RectDip::new(
        vol_card.x + 42.0,
        vol_card.y,
        (vol_card.w - 92.0).max(60.0),
        slider_h,
    );

    let y_bri = y_vol + slider_h + gap;
    let bri_card = RectDip::new(area.x, y_bri, left_w, slider_h);
    let bri_rail = RectDip::new(
        bri_card.x + 42.0,
        bri_card.y,
        (bri_card.w - 92.0).max(60.0),
        slider_h,
    );

    let dev_card = RectDip::new(area.x + left_w + gap, area.y, right_w, area.h);
    ControlsLayout {
        wifi,
        bt,
        dark,
        awake,
        mic,
        power,
        vol_icon,
        vol_rail,
        bri_rail,
        dev_card,
    }
}

pub fn draw(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    snap: &ControlSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
    alpha: f32,
) {
    let l = layout_for(area);
    let hovered = |r: RectDip| ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));

    let draw_switch = |painter: &mut UiPainter<'_>,
                       r: RectDip,
                       icon: IconKind,
                       title: &str,
                       sub: &str,
                       active: bool,
                       warn: bool| {
        let tint = if warn { palette.critical } else { palette.accent };
        let fill = if active || warn {
            tint.with_alpha(0.24 * alpha)
        } else if hovered(r) {
            palette.card_hover.with_alpha(palette.card_hover.a * alpha)
        } else {
            palette.card_fill.with_alpha(palette.card_fill.a * alpha)
        };
        let border = if active || warn {
            tint.with_alpha(0.45 * alpha)
        } else {
            palette.card_border.with_alpha(palette.card_border.a * alpha)
        };
        painter.fill_round_rect(r.x, r.y, r.w, r.h, 12.0, fill);
        painter.stroke_round_rect(r.x, r.y, r.w, r.h, 12.0, 0.85, border);
        let ic = if active || warn {
            tint.with_alpha(alpha)
        } else {
            palette.text_secondary.with_alpha(palette.text_secondary.a * alpha)
        };
        painter.draw_icon(icon, r.x + 8.0, r.y + 7.0, 14.0, ic);
        painter.draw_text(
            title,
            r.x + 8.0,
            r.y + 22.0,
            r.w - 12.0,
            14.0,
            TextStyle::Caption,
            palette.text_primary.with_alpha(palette.text_primary.a * alpha),
        );
        painter.draw_text(
            sub,
            r.x + 8.0,
            r.y + 35.0,
            r.w - 12.0,
            12.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );
    };

    draw_switch(
        painter,
        l.wifi,
        IconKind::Wifi,
        "网络",
        &snap.wifi_label,
        snap.wifi_connected,
        false,
    );
    draw_switch(
        painter,
        l.bt,
        IconKind::Bluetooth,
        "蓝牙",
        if snap.bluetooth_on { "已开启" } else { "关闭" },
        snap.bluetooth_on,
        false,
    );
    draw_switch(
        painter,
        l.dark,
        IconKind::Theme,
        "深色",
        if snap.dark_mode_on { "深色" } else { "浅色" },
        snap.dark_mode_on,
        false,
    );
    draw_switch(
        painter,
        l.awake,
        IconKind::Brightness,
        "常亮",
        if snap.keep_awake { "唤醒中" } else { "默认" },
        snap.keep_awake,
        false,
    );
    draw_switch(
        painter,
        l.mic,
        IconKind::Wave,
        "麦克风",
        if !snap.mic_available {
            "无设备"
        } else if snap.mic_muted {
            "已静音"
        } else {
            "开启"
        },
        !snap.mic_muted && snap.mic_available,
        snap.mic_muted,
    );

    // Power plan segmented pill
    painter.fill_round_rect(
        l.power.x,
        l.power.y,
        l.power.w,
        l.power.h,
        10.0,
        palette.card_fill.with_alpha(palette.card_fill.a * alpha),
    );
    painter.stroke_round_rect(
        l.power.x,
        l.power.y,
        l.power.w,
        l.power.h,
        10.0,
        0.85,
        palette.card_border.with_alpha(palette.card_border.a * alpha),
    );
    painter.draw_text(
        "电源模式",
        l.power.x + 12.0,
        l.power.y,
        80.0,
        l.power.h,
        TextStyle::Caption,
        palette.text_secondary.with_alpha(palette.text_secondary.a * alpha),
    );
    let plans = ["节能", "平衡", "高性能"];
    let active_idx = match snap.power_plan {
        glint_core::PowerPlan::Saver => 0,
        glint_core::PowerPlan::Balanced => 1,
        glint_core::PowerPlan::Performance => 2,
    };
    let seg_w = 62.0;
    let seg_start_x = l.power.x + l.power.w - seg_w * 3.0 - 6.0;
    for (i, label) in plans.iter().enumerate() {
        let sx = seg_start_x + i as f32 * seg_w;
        if i == active_idx {
            painter.fill_round_rect(
                sx,
                l.power.y + 4.0,
                seg_w - 2.0,
                l.power.h - 8.0,
                7.0,
                palette.pill_fill.with_alpha(palette.pill_fill.a * alpha),
            );
        }
        let col = if i == active_idx {
            palette.text_primary
        } else {
            palette.text_muted
        };
        painter.draw_text(
            label,
            sx,
            l.power.y,
            seg_w - 2.0,
            l.power.h,
            TextStyle::CaptionCenter,
            col.with_alpha(col.a * alpha),
        );
    }

    draw_slider_row(
        painter,
        RectDip::new(area.x, l.vol_rail.y, l.power.w, l.vol_rail.h),
        l.vol_rail,
        IconKind::Volume,
        if snap.volume_muted {
            0.0
        } else {
            snap.volume_percent as f32 / 100.0
        },
        if snap.volume_muted {
            "静音".to_string()
        } else {
            format!("{}%", snap.volume_percent)
        },
        palette,
        alpha,
    );
    draw_slider_row(
        painter,
        RectDip::new(area.x, l.bri_rail.y, l.power.w, l.bri_rail.h),
        l.bri_rail,
        IconKind::Brightness,
        snap.brightness_percent as f32 / 100.0,
        format!("{}%", snap.brightness_percent),
        palette,
        alpha,
    );

    // Right column: Device & Bluetooth Battery Rings
    painter.fill_round_rect(
        l.dev_card.x,
        l.dev_card.y,
        l.dev_card.w,
        l.dev_card.h,
        14.0,
        palette.card_fill.with_alpha(palette.card_fill.a * alpha),
    );
    painter.stroke_round_rect(
        l.dev_card.x,
        l.dev_card.y,
        l.dev_card.w,
        l.dev_card.h,
        14.0,
        0.85,
        palette.card_border.with_alpha(palette.card_border.a * alpha),
    );
    painter.draw_text(
        "设备与电量",
        l.dev_card.x + 12.0,
        l.dev_card.y + 10.0,
        l.dev_card.w - 24.0,
        18.0,
        TextStyle::Body,
        palette.text_primary.with_alpha(palette.text_primary.a * alpha),
    );
    painter.draw_text(
        &snap.audio_output,
        l.dev_card.x + 12.0,
        l.dev_card.y + 28.0,
        l.dev_card.w - 24.0,
        16.0,
        TextStyle::Caption,
        palette.text_muted.with_alpha(palette.text_muted.a * alpha),
    );

    if snap.batteries.is_empty() {
        let cx = l.dev_card.x + l.dev_card.w * 0.5;
        let cy = l.dev_card.y + l.dev_card.h * 0.60;
        painter.draw_ring(
            cx,
            cy,
            28.0,
            4.5,
            1.0,
            palette.track.with_alpha(palette.track.a * alpha),
            palette.good.with_alpha(alpha),
        );
        painter.draw_text(
            "AC",
            cx - 24.0,
            cy - 10.0,
            48.0,
            20.0,
            TextStyle::TabLabel,
            palette.text_primary.with_alpha(palette.text_primary.a * alpha),
        );
        painter.draw_text(
            "市电供电 · 无蓝牙电量设备",
            l.dev_card.x + 8.0,
            cy + 36.0,
            l.dev_card.w - 16.0,
            16.0,
            TextStyle::CaptionCenter,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );
    } else {
        let count = snap.batteries.len().min(4);
        let cols = if count <= 2 { count } else { 2 };
        let rows = count.div_ceil(cols);
        let cell_w = l.dev_card.w / cols as f32;
        let cell_h = (l.dev_card.h - 50.0) / rows as f32;
        let rad = if rows > 1 { 20.0 } else { 26.0 };
        for (i, dev) in snap.batteries.iter().take(count).enumerate() {
            let col = i % cols;
            let row = i / cols;
            let cx = l.dev_card.x + cell_w * (col as f32 + 0.5);
            let cy = l.dev_card.y + 48.0 + cell_h * (row as f32 + 0.42);
            let frac = dev.percent as f32 / 100.0;
            let ring_col = if dev.percent <= 20 {
                palette.critical
            } else if dev.charging {
                palette.good
            } else {
                palette.accent
            };
            painter.draw_ring(
                cx,
                cy,
                rad,
                4.0,
                frac,
                palette.track.with_alpha(palette.track.a * alpha),
                ring_col.with_alpha(alpha),
            );
            painter.draw_text(
                &format!("{}%", dev.percent),
                cx - 22.0,
                cy - 9.0,
                44.0,
                18.0,
                TextStyle::CaptionCenter,
                palette.text_primary.with_alpha(palette.text_primary.a * alpha),
            );
            painter.draw_text(
                &dev.name,
                cx - cell_w * 0.46,
                cy + rad + 4.0,
                cell_w * 0.92,
                15.0,
                TextStyle::CaptionCenter,
                palette.text_secondary.with_alpha(palette.text_secondary.a * alpha),
            );
        }
    }
}

fn draw_slider_row(
    painter: &mut UiPainter<'_>,
    card: RectDip,
    rail: RectDip,
    icon: IconKind,
    fraction: f32,
    val_label: String,
    palette: &ThemePalette,
    alpha: f32,
) {
    painter.fill_round_rect(
        card.x,
        card.y,
        card.w,
        card.h,
        12.0,
        palette.card_fill.with_alpha(palette.card_fill.a * alpha),
    );
    painter.stroke_round_rect(
        card.x,
        card.y,
        card.w,
        card.h,
        12.0,
        0.85,
        palette.card_border.with_alpha(palette.card_border.a * alpha),
    );
    painter.draw_icon(
        icon,
        card.x + 12.0,
        card.y + (card.h - 16.0) * 0.5,
        16.0,
        palette.text_secondary.with_alpha(palette.text_secondary.a * alpha),
    );

    let bar_h = 6.0;
    let bar_y = card.y + (card.h - bar_h) * 0.5;
    painter.fill_round_rect(
        rail.x,
        bar_y,
        rail.w,
        bar_h,
        3.0,
        palette.track.with_alpha(palette.track.a * alpha),
    );
    let fill_w = (rail.w * fraction.clamp(0.0, 1.0)).max(6.0);
    painter.fill_round_rect(
        rail.x,
        bar_y,
        fill_w,
        bar_h,
        3.0,
        palette.accent.with_alpha(0.92 * alpha),
    );
    painter.fill_circle(
        rail.x + fill_w,
        bar_y + bar_h * 0.5,
        5.5,
        palette.text_primary.with_alpha(alpha),
    );

    painter.draw_text(
        &val_label,
        rail.x + rail.w + 6.0,
        card.y,
        38.0,
        card.h,
        TextStyle::CaptionRight,
        palette.text_secondary.with_alpha(palette.text_secondary.a * alpha),
    );
}

pub fn hit_test(area: RectDip, x: f32, y: f32, is_drag: bool) -> (UiAction, Option<SliderKind>) {
    let l = layout_for(area);
    if l.vol_rail.contains(x, y) {
        let pct = (((x - l.vol_rail.x) / l.vol_rail.w).clamp(0.0, 1.0) * 100.0).round() as u8;
        return (UiAction::SetVolume(pct), Some(SliderKind::Volume));
    }
    if l.bri_rail.contains(x, y) {
        let pct = (((x - l.bri_rail.x) / l.bri_rail.w).clamp(0.0, 1.0) * 100.0).round() as u8;
        return (UiAction::SetBrightness(pct), Some(SliderKind::Brightness));
    }
    if is_drag {
        return (UiAction::None, None);
    }
    if l.vol_icon.contains(x, y) {
        return (UiAction::ToggleMute, None);
    }
    if l.wifi.contains(x, y) {
        return (UiAction::OpenWifiSettings, None);
    }
    if l.bt.contains(x, y) {
        return (UiAction::OpenBluetoothSettings, None);
    }
    if l.dark.contains(x, y) {
        return (UiAction::ToggleDarkMode, None);
    }
    if l.awake.contains(x, y) {
        return (UiAction::ToggleKeepAwake, None);
    }
    if l.mic.contains(x, y) {
        return (UiAction::ToggleMicMute, None);
    }
    if l.power.contains(x, y) {
        return (UiAction::CyclePowerPlan, None);
    }
    (UiAction::None, None)
}
