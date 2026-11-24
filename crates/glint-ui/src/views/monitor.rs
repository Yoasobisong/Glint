use glint_core::{
    Color4, MonitorDetailKind, MonitorPaletteKind, MonitorSnapshot, ProcessSort, ThemePalette,
};
use glint_render::{IconKind, TextStyle, UiPainter};

use crate::state::{RectDip, UiAction, UiViewState};

#[derive(Clone, Copy)]
struct MonitorColors {
    cpu: Color4,
    eff: Color4,
    mem: Color4,
    gpu: Color4,
    down: Color4,
    up: Color4,
    disk: Color4,
}

impl MonitorColors {
    fn from_kind(kind: MonitorPaletteKind, palette: &ThemePalette) -> Self {
        match kind {
            MonitorPaletteKind::Ocean => Self {
                cpu: Color4::from_hex(0x5B9BFF, 1.0),
                eff: Color4::from_hex(0x45D1BD, 1.0),
                mem: Color4::from_hex(0x45D1BD, 1.0),
                gpu: Color4::from_hex(0xB294FF, 1.0),
                down: Color4::from_hex(0x5B9BFF, 1.0),
                up: Color4::from_hex(0x45D1BD, 1.0),
                disk: Color4::from_hex(0x45D1BD, 1.0),
            },
            MonitorPaletteKind::Forest => Self {
                cpu: Color4::from_hex(0x34D399, 1.0),
                eff: Color4::from_hex(0x6EE7B7, 1.0),
                mem: Color4::from_hex(0x2DD4BF, 1.0),
                gpu: Color4::from_hex(0xA3E635, 1.0),
                down: Color4::from_hex(0x34D399, 1.0),
                up: Color4::from_hex(0x60A5FA, 1.0),
                disk: Color4::from_hex(0x2DD4BF, 1.0),
            },
            MonitorPaletteKind::Amber => Self {
                cpu: Color4::from_hex(0xF59E0B, 1.0),
                eff: Color4::from_hex(0xFB923C, 1.0),
                mem: Color4::from_hex(0xFBBF24, 1.0),
                gpu: Color4::from_hex(0xF472B6, 1.0),
                down: Color4::from_hex(0xF59E0B, 1.0),
                up: Color4::from_hex(0xFB7185, 1.0),
                disk: Color4::from_hex(0xFBBF24, 1.0),
            },
            MonitorPaletteKind::Theme => {
                let a = palette.accent;
                let soft = Color4::new(
                    (a.r * 0.7 + 0.15).min(1.0),
                    (a.g * 0.9 + 0.15).min(1.0),
                    (a.b * 0.85 + 0.1).min(1.0),
                    1.0,
                );
                Self {
                    cpu: a,
                    eff: soft,
                    mem: soft,
                    gpu: Color4::from_hex(0xB294FF, 1.0),
                    down: a,
                    up: soft,
                    disk: a,
                }
            }
        }
    }

    fn for_kind(self, kind: MonitorDetailKind) -> Color4 {
        match kind {
            MonitorDetailKind::Cpu => self.cpu,
            MonitorDetailKind::Gpu => self.gpu,
            MonitorDetailKind::Memory => self.mem,
            MonitorDetailKind::Network => self.down,
            MonitorDetailKind::Disk => self.disk,
        }
    }
}

fn metric_color(value: f32, palette: &ThemePalette) -> Color4 {
    if value >= 90.0 {
        palette.critical
    } else if value >= 75.0 {
        palette.warning
    } else {
        palette.text_primary
    }
}

fn format_rate(kbps: f32) -> String {
    if kbps >= 1024.0 {
        format!("{:.1} MB/s", kbps / 1024.0)
    } else {
        format!("{:.0} KB/s", kbps)
    }
}

fn badge_color_for_name(name: &str) -> Color4 {
    let palette = [
        0x3B82F6, 0x8B5CF6, 0x10B981, 0xF59E0B, 0xEC4899, 0x06B6D4, 0x6366F1, 0xEF4444,
    ];
    let hash = name
        .bytes()
        .fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize));
    Color4::from_hex(palette[hash % palette.len()], 1.0)
}

pub fn process_list_rect(area: RectDip) -> RectDip {
    let gap = 12.0;
    let left_w = (area.w * 0.59).floor();
    RectDip::new(area.x + left_w + gap, area.y, area.w - left_w - gap, area.h)
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    snap: &MonitorSnapshot,
    palette: &ThemePalette,
    mon_palette: MonitorPaletteKind,
    show_processes: bool,
    ui: &UiViewState,
    is_glass: bool,
    is_light: bool,
    alpha: f32,
) {
    let mc = MonitorColors::from_kind(mon_palette, palette);
    if let Some(detail) = ui.monitor_detail {
        draw_detail(painter, area, detail, snap, palette, mc, show_processes, ui, is_glass, is_light, alpha);
    } else {
        draw_overview(painter, area, snap, palette, mc, show_processes, ui, is_glass, is_light, alpha);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_overview(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    snap: &MonitorSnapshot,
    palette: &ThemePalette,
    mc: MonitorColors,
    show_processes: bool,
    ui: &UiViewState,
    is_glass: bool,
    is_light: bool,
    alpha: f32,
) {
    let gap = 8.0;
    let list_r = process_list_rect(area);
    let left_w = if show_processes {
        list_r.x - area.x - 12.0
    } else {
        area.w
    };
    let row_h = (area.h - gap * 2.0) / 3.0;
    let half_w = (left_w - gap) * 0.5;

    let tiles = [
        (MonitorDetailKind::Cpu, RectDip::new(area.x, area.y, half_w, row_h)),
        (
            MonitorDetailKind::Gpu,
            RectDip::new(area.x + half_w + gap, area.y, half_w, row_h),
        ),
        (
            MonitorDetailKind::Memory,
            RectDip::new(area.x, area.y + row_h + gap, half_w, row_h),
        ),
        (
            MonitorDetailKind::Network,
            RectDip::new(area.x + half_w + gap, area.y + row_h + gap, half_w, row_h),
        ),
        (
            MonitorDetailKind::Disk,
            RectDip::new(area.x, area.y + (row_h + gap) * 2.0, left_w, row_h),
        ),
    ];

    for (kind, r) in tiles {
        let hovered = ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));
        painter.draw_glass_tile(r.x, r.y, r.w, r.h, 12.0, is_glass, is_light, hovered, alpha);
        let dot_col = mc.for_kind(kind);

        match kind {
            MonitorDetailKind::Cpu => {
                painter.fill_circle(r.x + 13.0, r.y + 13.0, 3.0, dot_col.with_alpha(alpha));
                painter.draw_text(
                    "CPU ›",
                    r.x + 20.0,
                    r.y + 5.0,
                    60.0,
                    16.0,
                    TextStyle::Caption,
                    palette.text_secondary.with_alpha(alpha),
                );
                painter.draw_text(
                    &format!("{} 核", snap.cpu_cores.len()),
                    r.x + r.w - 64.0,
                    r.y + 5.0,
                    54.0,
                    16.0,
                    TextStyle::CaptionRight,
                    palette.text_muted.with_alpha(alpha),
                );
                let vc = metric_color(snap.cpu_percent, palette);
                painter.draw_text(
                    &format!("{:.0}%", snap.cpu_percent),
                    r.x + 10.0,
                    r.y + 20.0,
                    90.0,
                    24.0,
                    TextStyle::MetricBig,
                    vc.with_alpha(vc.a * alpha),
                );
                // 60s sparkline + BrimDeck .strip core heatmap strip at foot
                let strip_h = 5.0;
                let strip_y = r.y + r.h - 13.0;
                painter.draw_sparkline(
                    r.x + 10.0,
                    r.y + 46.0,
                    r.w - 20.0,
                    (strip_y - (r.y + 46.0) - 4.0).max(12.0),
                    &snap.cpu_history,
                    dot_col.with_alpha(alpha),
                    0.14 * alpha,
                    1.5,
                );
                if !snap.cpu_cores.is_empty() {
                    let n = snap.cpu_cores.len().min(24);
                    let sg = 1.5_f32;
                    let sw = ((r.w - 20.0 - sg * (n - 1) as f32) / n as f32).max(2.0);
                    let half_n = n / 2;
                    for (i, &c) in snap.cpu_cores.iter().take(n).enumerate() {
                        let cx = r.x + 10.0 + i as f32 * (sw + sg);
                        let base = if n >= 8 && i >= half_n {
                            mc.eff
                        } else {
                            dot_col
                        };
                        let op = (0.18 + (c / 100.0).clamp(0.0, 1.0) * 0.82) * alpha;
                        painter.fill_round_rect(cx, strip_y, sw, strip_h, 1.2, base.with_alpha(op));
                    }
                }
            }
            MonitorDetailKind::Gpu => {
                let active_gpu = snap
                    .gpus
                    .get(ui.selected_gpu_idx)
                    .or_else(|| snap.gpus.first());
                let (util, vram_u, vram_t, hist, lbl) = if let Some(g) = active_gpu {
                    (
                        g.util_percent,
                        g.vram_used_gb,
                        g.vram_total_gb,
                        g.history.as_slice(),
                        g.short_name.as_str(),
                    )
                } else {
                    (
                        snap.gpu_percent,
                        snap.gpu_vram_used_gb,
                        snap.gpu_vram_total_gb,
                        snap.gpu_history.as_slice(),
                        "GPU",
                    )
                };
                painter.fill_circle(r.x + 13.0, r.y + 13.0, 3.0, dot_col.with_alpha(alpha));
                painter.draw_text(
                    &format!("{lbl} ›"),
                    r.x + 20.0,
                    r.y + 5.0,
                    118.0,
                    16.0,
                    TextStyle::Caption,
                    palette.text_secondary.with_alpha(alpha),
                );
                painter.draw_text(
                    &format!("{:.1}/{:.0}G", vram_u, vram_t),
                    r.x + r.w - 76.0,
                    r.y + 5.0,
                    66.0,
                    16.0,
                    TextStyle::CaptionRight,
                    palette.text_muted.with_alpha(alpha),
                );
                let vc = metric_color(util, palette);
                painter.draw_text(
                    &format!("{:.0}%", util),
                    r.x + 10.0,
                    r.y + 20.0,
                    90.0,
                    24.0,
                    TextStyle::MetricBig,
                    vc.with_alpha(vc.a * alpha),
                );
                painter.draw_sparkline(
                    r.x + 10.0,
                    r.y + 48.0,
                    r.w - 20.0,
                    (r.h - 58.0).max(16.0),
                    hist,
                    dot_col.with_alpha(alpha),
                    0.15 * alpha,
                    1.5,
                );
            }
            MonitorDetailKind::Memory => {
                painter.fill_circle(r.x + 13.0, r.y + 13.0, 3.0, dot_col.with_alpha(alpha));
                painter.draw_text(
                    "内存 ›",
                    r.x + 20.0,
                    r.y + 5.0,
                    60.0,
                    16.0,
                    TextStyle::Caption,
                    palette.text_secondary.with_alpha(alpha),
                );
                painter.draw_text(
                    &format!("{:.1}/{:.0} GB", snap.mem_used_gb, snap.mem_total_gb),
                    r.x + r.w - 96.0,
                    r.y + 5.0,
                    86.0,
                    16.0,
                    TextStyle::CaptionRight,
                    palette.text_muted.with_alpha(alpha),
                );
                let vc = metric_color(snap.mem_percent, palette);
                painter.draw_text(
                    &format!("{:.0}%", snap.mem_percent),
                    r.x + 10.0,
                    r.y + 20.0,
                    86.0,
                    24.0,
                    TextStyle::MetricBig,
                    vc.with_alpha(vc.a * alpha),
                );
                let avail = (snap.mem_total_gb - snap.mem_used_gb).max(0.0);
                painter.draw_text(
                    &format!("可用 {:.1} GB", avail),
                    r.x + 10.0,
                    r.y + r.h - 33.0,
                    r.w - 20.0,
                    14.0,
                    TextStyle::Micro,
                    palette.text_muted.with_alpha(alpha),
                );
                // Dual-layer meter bar (active + soft standby/compressed)
                let bar_y = r.y + r.h - 15.0;
                let bar_w = r.w - 20.0;
                painter.fill_round_rect(
                    r.x + 10.0,
                    bar_y,
                    bar_w,
                    6.0,
                    3.0,
                    palette.track.with_alpha(palette.track.a * alpha),
                );
                let used_frac = (snap.mem_percent / 100.0).clamp(0.02, 1.0);
                let standby_frac = (used_frac + 0.12).min(0.98);
                painter.fill_round_rect(
                    r.x + 10.0,
                    bar_y,
                    bar_w * standby_frac,
                    6.0,
                    3.0,
                    dot_col.with_alpha(0.32 * alpha),
                );
                painter.fill_round_rect(
                    r.x + 10.0,
                    bar_y,
                    bar_w * used_frac,
                    6.0,
                    3.0,
                    dot_col.with_alpha(0.92 * alpha),
                );
            }
            MonitorDetailKind::Network => {
                painter.fill_circle(r.x + 13.0, r.y + 13.0, 3.0, dot_col.with_alpha(alpha));
                painter.draw_text(
                    "网络 ›",
                    r.x + 20.0,
                    r.y + 5.0,
                    56.0,
                    16.0,
                    TextStyle::Caption,
                    palette.text_secondary.with_alpha(alpha),
                );
                painter.draw_text(
                    &format!("↓ {}", format_rate(snap.net_down_kbps)),
                    r.x + 70.0,
                    r.y + 5.0,
                    r.w - 80.0,
                    16.0,
                    TextStyle::CaptionRight,
                    mc.down.with_alpha(alpha),
                );
                painter.draw_text(
                    &format!("↑ {}", format_rate(snap.net_up_kbps)),
                    r.x + 70.0,
                    r.y + 21.0,
                    r.w - 80.0,
                    15.0,
                    TextStyle::CaptionRight,
                    mc.up.with_alpha(alpha),
                );
                painter.draw_bipolar_chart(
                    r.x + 10.0,
                    r.y + 42.0,
                    r.w - 20.0,
                    (r.h - 50.0).max(20.0),
                    &snap.net_down_history,
                    &snap.net_up_history,
                    mc.down.with_alpha(alpha),
                    mc.up.with_alpha(alpha),
                    palette.track.with_alpha(0.55 * alpha),
                );
            }
            MonitorDetailKind::Disk => {
                painter.fill_circle(r.x + 13.0, r.y + 13.0, 3.0, dot_col.with_alpha(alpha));
                painter.draw_text(
                    "磁盘存储 ›",
                    r.x + 20.0,
                    r.y + 5.0,
                    90.0,
                    16.0,
                    TextStyle::Caption,
                    palette.text_secondary.with_alpha(alpha),
                );
                let vols = snap.disks.len().min(3);
                if vols > 0 {
                    let vw = (r.w - 20.0 - 12.0 * (vols - 1) as f32) / vols as f32;
                    for (i, d) in snap.disks.iter().take(vols).enumerate() {
                        let vx = r.x + 10.0 + i as f32 * (vw + 12.0);
                        let frac = d.used_fraction();
                        painter.draw_text(
                            &format!("{}  {:.0}/{:.0}G", d.mount, d.used_gb, d.total_gb),
                            vx,
                            r.y + 27.0,
                            vw - 32.0,
                            16.0,
                            TextStyle::Caption,
                            palette.text_primary.with_alpha(alpha),
                        );
                        painter.draw_text(
                            &format!("{:.0}%", frac * 100.0),
                            vx + vw - 32.0,
                            r.y + 27.0,
                            32.0,
                            16.0,
                            TextStyle::CaptionRight,
                            palette.text_muted.with_alpha(alpha),
                        );
                        painter.fill_round_rect(
                            vx,
                            r.y + 49.0,
                            vw,
                            6.0,
                            3.0,
                            palette.track.with_alpha(palette.track.a * alpha),
                        );
                        let col = if frac > 0.9 {
                            palette.critical
                        } else if frac > 0.78 {
                            palette.warning
                        } else {
                            dot_col
                        };
                        painter.fill_round_rect(
                            vx,
                            r.y + 49.0,
                            (vw * frac).max(5.0),
                            6.0,
                            3.0,
                            col.with_alpha(0.92 * alpha),
                        );
                    }
                }
            }
        }
    }

    if show_processes {
        draw_process_list(painter, list_r, snap, palette, ui, is_glass, is_light, alpha);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_detail(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    detail: MonitorDetailKind,
    snap: &MonitorSnapshot,
    palette: &ThemePalette,
    mc: MonitorColors,
    show_processes: bool,
    ui: &UiViewState,
    is_glass: bool,
    is_light: bool,
    alpha: f32,
) {
    let list_r = process_list_rect(area);
    let left_w = if show_processes {
        list_r.x - area.x - 12.0
    } else {
        area.w
    };

    // 104px live navigation rail (exact monitor-redesign-v1.html)
    let rail_w = 104.0;
    let rail_gap = 8.0;
    let item_h = (area.h - 4.0 * 4.0) / 5.0;

    for (idx, &k) in MonitorDetailKind::ALL.iter().enumerate() {
        let rr = RectDip::new(area.x, area.y + idx as f32 * (item_h + 4.0), rail_w, item_h);
        let active = k == detail;
        let hov = ui.hovered_pt.is_some_and(|(x, y)| rr.contains(x, y));
        if active {
            painter.fill_round_rect(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                8.0,
                palette.pill_fill.with_alpha(palette.pill_fill.a * alpha),
            );
            // Signature 2.5px left colored accent bar (.rail button.sel::before)
            painter.fill_round_rect(
                rr.x + 3.5,
                rr.y + rr.h * 0.24,
                2.5,
                rr.h * 0.52,
                1.25,
                mc.for_kind(k).with_alpha(alpha),
            );
        } else if hov {
            painter.fill_round_rect(
                rr.x,
                rr.y,
                rr.w,
                rr.h,
                8.0,
                palette.card_hover.with_alpha(palette.card_hover.a * alpha),
            );
        }

        let val_str = match k {
            MonitorDetailKind::Cpu => format!("{:.0}%", snap.cpu_percent),
            MonitorDetailKind::Gpu => {
                let u = snap
                    .gpus
                    .get(ui.selected_gpu_idx)
                    .map(|g| g.util_percent)
                    .unwrap_or(snap.gpu_percent);
                format!("{:.0}%", u)
            }
            MonitorDetailKind::Memory => format!("{:.0}%", snap.mem_percent),
            MonitorDetailKind::Network => {
                if snap.net_down_kbps >= 1024.0 {
                    format!("{:.1}M", snap.net_down_kbps / 1024.0)
                } else {
                    format!("{:.0}K", snap.net_down_kbps)
                }
            }
            MonitorDetailKind::Disk => snap
                .disks
                .first()
                .map(|d| format!("{:.0}%", d.used_fraction() * 100.0))
                .unwrap_or_else(|| "—".to_string()),
        };

        painter.draw_text(
            k.label(),
            rr.x + 11.0,
            rr.y,
            46.0,
            rr.h,
            TextStyle::Caption,
            if active {
                palette.text_primary.with_alpha(alpha)
            } else {
                palette.text_secondary.with_alpha(alpha)
            },
        );
        painter.draw_text(
            &val_str,
            rr.x + 54.0,
            rr.y,
            rr.w - 62.0,
            rr.h,
            TextStyle::CaptionRight,
            palette.text_primary.with_alpha(alpha),
        );
    }

    // Center interactive detail card
    let card = RectDip::new(
        area.x + rail_w + rail_gap,
        area.y,
        (left_w - rail_w - rail_gap).max(160.0),
        area.h,
    );
    painter.draw_glass_tile(card.x, card.y, card.w, card.h, 12.0, is_glass, is_light, false, alpha);

    // Close button (×)
    let close_r = RectDip::new(card.x + card.w - 28.0, card.y + 8.0, 20.0, 20.0);
    if ui.hovered_pt.is_some_and(|(x, y)| close_r.contains(x, y)) {
        painter.fill_round_rect(
            close_r.x,
            close_r.y,
            close_r.w,
            close_r.h,
            6.0,
            palette.card_hover.with_alpha(palette.card_hover.a * alpha),
        );
    }
    painter.draw_icon(
        IconKind::Close,
        close_r.x + 4.0,
        close_r.y + 4.0,
        12.0,
        palette.text_secondary.with_alpha(alpha),
    );

    match detail {
        MonitorDetailKind::Cpu => {
            painter.draw_text(
                "CPU",
                card.x + 12.0,
                card.y + 8.0,
                36.0,
                20.0,
                TextStyle::BodyBold,
                palette.text_secondary.with_alpha(alpha),
            );
            painter.draw_text(
                &format!("{:.0}%", snap.cpu_percent),
                card.x + 48.0,
                card.y + 4.0,
                70.0,
                26.0,
                TextStyle::MetricBig,
                metric_color(snap.cpu_percent, palette).with_alpha(alpha),
            );
            painter.draw_text(
                &format!("{} 逻辑核心 · 60 秒趋势", snap.cpu_cores.len()),
                card.x + 114.0,
                card.y + 10.0,
                card.w - 150.0,
                16.0,
                TextStyle::Caption,
                palette.text_muted.with_alpha(alpha),
            );
            let chart_r = RectDip::new(card.x + 12.0, card.y + 36.0, card.w - 24.0, (card.h - 118.0).max(50.0));
            draw_grid_lines(painter, chart_r, &["100%", "50%", "0%"], palette, alpha);
            painter.draw_sparkline(
                chart_r.x,
                chart_r.y,
                chart_r.w - 28.0,
                chart_r.h,
                &snap.cpu_history,
                mc.cpu.with_alpha(alpha),
                0.18 * alpha,
                1.8,
            );
            draw_crosshair_tooltip(
                painter,
                RectDip::new(chart_r.x, chart_r.y, chart_r.w - 28.0, chart_r.h),
                &snap.cpu_history,
                ui.hovered_pt,
                mc.cpu,
                |v| format!("{:.0}%", v * 100.0),
                palette,
                alpha,
            );
            let cols_y = card.y + card.h - 50.0;
            painter.draw_text(
                "各逻辑核心实时负载",
                card.x + 12.0,
                cols_y - 18.0,
                140.0,
                14.0,
                TextStyle::Micro,
                palette.text_muted.with_alpha(alpha),
            );
            painter.draw_core_columns(
                card.x + 12.0,
                cols_y,
                card.w - 24.0,
                38.0,
                &snap.cpu_cores,
                mc.cpu.with_alpha(alpha),
                palette.warning.with_alpha(alpha),
                palette.critical.with_alpha(alpha),
                palette.track.with_alpha(palette.track.a * alpha),
            );
        }
        MonitorDetailKind::Gpu => {
            let active_gpu = snap
                .gpus
                .get(ui.selected_gpu_idx)
                .or_else(|| snap.gpus.first());
            let (util, vu, vt, hist, name) = if let Some(g) = active_gpu {
                (g.util_percent, g.vram_used_gb, g.vram_total_gb, g.history.as_slice(), g.name.as_str())
            } else {
                (snap.gpu_percent, snap.gpu_vram_used_gb, snap.gpu_vram_total_gb, snap.gpu_history.as_slice(), snap.gpu_name.as_str())
            };
            painter.draw_text(
                "GPU",
                card.x + 12.0,
                card.y + 8.0,
                36.0,
                20.0,
                TextStyle::BodyBold,
                palette.text_secondary.with_alpha(alpha),
            );
            painter.draw_text(
                &format!("{:.0}%", util),
                card.x + 48.0,
                card.y + 4.0,
                70.0,
                26.0,
                TextStyle::MetricBig,
                metric_color(util, palette).with_alpha(alpha),
            );
            // Multi-GPU segmented picker
            if snap.gpus.len() > 1 {
                let seg_w = 56.0;
                let total_w = snap.gpus.len().min(3) as f32 * seg_w + 4.0;
                let gx = close_r.x - 8.0 - total_w;
                painter.fill_round_rect(
                    gx,
                    card.y + 7.0,
                    total_w,
                    22.0,
                    6.0,
                    palette.track.with_alpha(0.75 * alpha),
                );
                for (gi, g) in snap.gpus.iter().take(3).enumerate() {
                    let sx = gx + 2.0 + gi as f32 * seg_w;
                    let on = gi == ui.selected_gpu_idx;
                    if on {
                        painter.fill_round_rect(
                            sx,
                            card.y + 9.0,
                            seg_w,
                            18.0,
                            5.0,
                            palette.pill_fill.with_alpha(palette.pill_fill.a * alpha),
                        );
                    }
                    painter.draw_text(
                        &g.short_name,
                        sx,
                        card.y + 7.0,
                        seg_w,
                        22.0,
                        TextStyle::MicroCenter,
                        if on {
                            palette.text_primary.with_alpha(alpha)
                        } else {
                            palette.text_muted.with_alpha(alpha)
                        },
                    );
                }
            }
            painter.draw_text(
                name,
                card.x + 12.0,
                card.y + 32.0,
                card.w - 24.0,
                16.0,
                TextStyle::Caption,
                palette.text_muted.with_alpha(alpha),
            );
            let chart_r = RectDip::new(card.x + 12.0, card.y + 52.0, card.w - 24.0, (card.h - 102.0).max(50.0));
            draw_grid_lines(painter, chart_r, &["100%", "50%", "0%"], palette, alpha);
            painter.draw_sparkline(
                chart_r.x,
                chart_r.y,
                chart_r.w - 28.0,
                chart_r.h,
                hist,
                mc.gpu.with_alpha(alpha),
                0.18 * alpha,
                1.8,
            );
            draw_crosshair_tooltip(
                painter,
                RectDip::new(chart_r.x, chart_r.y, chart_r.w - 28.0, chart_r.h),
                hist,
                ui.hovered_pt,
                mc.gpu,
                |v| format!("{:.0}%", v * 100.0),
                palette,
                alpha,
            );
            // VRAM meter at bottom
            let vy = card.y + card.h - 36.0;
            painter.draw_text(
                &format!("专用显存  {:.1} / {:.1} GB", vu, vt),
                card.x + 12.0,
                vy,
                card.w - 24.0,
                15.0,
                TextStyle::Caption,
                palette.text_secondary.with_alpha(alpha),
            );
            let vw = card.w - 24.0;
            painter.fill_round_rect(card.x + 12.0, vy + 18.0, vw, 7.0, 3.5, palette.track.with_alpha(palette.track.a * alpha));
            let vf = if vt > 0.1 { (vu / vt).clamp(0.02, 1.0) } else { 0.0 };
            painter.fill_round_rect(card.x + 12.0, vy + 18.0, vw * vf, 7.0, 3.5, mc.gpu.with_alpha(0.92 * alpha));
        }
        MonitorDetailKind::Memory => {
            painter.draw_text(
                "内存",
                card.x + 12.0,
                card.y + 8.0,
                36.0,
                20.0,
                TextStyle::BodyBold,
                palette.text_secondary.with_alpha(alpha),
            );
            painter.draw_text(
                &format!("{:.0}%", snap.mem_percent),
                card.x + 48.0,
                card.y + 4.0,
                70.0,
                26.0,
                TextStyle::MetricBig,
                metric_color(snap.mem_percent, palette).with_alpha(alpha),
            );
            let avail = (snap.mem_total_gb - snap.mem_used_gb).max(0.0);
            painter.draw_text(
                &format!("{:.1} / {:.1} GB · 可用 {:.1} GB", snap.mem_used_gb, snap.mem_total_gb, avail),
                card.x + 114.0,
                card.y + 10.0,
                card.w - 150.0,
                16.0,
                TextStyle::Caption,
                palette.text_muted.with_alpha(alpha),
            );
            let chart_r = RectDip::new(card.x + 12.0, card.y + 38.0, card.w - 24.0, (card.h - 102.0).max(50.0));
            draw_grid_lines(painter, chart_r, &["100%", "50%", "0%"], palette, alpha);
            painter.draw_sparkline(
                chart_r.x,
                chart_r.y,
                chart_r.w - 28.0,
                chart_r.h,
                &snap.mem_history,
                mc.mem.with_alpha(alpha),
                0.18 * alpha,
                1.8,
            );
            draw_crosshair_tooltip(
                painter,
                RectDip::new(chart_r.x, chart_r.y, chart_r.w - 28.0, chart_r.h),
                &snap.mem_history,
                ui.hovered_pt,
                mc.mem,
                |v| format!("{:.0}%", v * 100.0),
                palette,
                alpha,
            );

            // BrimDeck 3-segment Memory Bar (.segbar: 使用中 / 缓存 / 可用)
            let sy = card.y + card.h - 42.0;
            let sw = card.w - 24.0;
            let total = snap.mem_total_gb.max(1.0);
            let used_f = (snap.mem_used_gb / total).clamp(0.08, 0.88);
            let cache_f = ((1.0 - used_f) * 0.35).clamp(0.05, 0.25);
            let free_f = (1.0 - used_f - cache_f).max(0.05);
            let w1 = (sw - 4.0) * used_f;
            let w2 = (sw - 4.0) * cache_f;
            let w3 = (sw - 4.0) * free_f;
            painter.fill_round_rect(card.x + 12.0, sy, w1, 26.0, 5.0, mc.mem.with_alpha(0.82 * alpha));
            painter.fill_round_rect(card.x + 14.0 + w1, sy, w2, 26.0, 5.0, mc.mem.with_alpha(0.32 * alpha));
            painter.fill_round_rect(card.x + 16.0 + w1 + w2, sy, w3, 26.0, 5.0, palette.track.with_alpha(0.75 * alpha));
            if w1 > 54.0 {
                painter.draw_text(
                    &format!("使用中 {:.1}G", snap.mem_used_gb),
                    card.x + 18.0,
                    sy,
                    w1 - 8.0,
                    26.0,
                    TextStyle::Micro,
                    Color4::new(0.05, 0.08, 0.08, alpha),
                );
            }
            if w3 > 46.0 {
                painter.draw_text(
                    &format!("可用 {:.1}G", avail),
                    card.x + 20.0 + w1 + w2,
                    sy,
                    w3 - 8.0,
                    26.0,
                    TextStyle::Micro,
                    palette.text_secondary.with_alpha(alpha),
                );
            }
        }
        MonitorDetailKind::Network => {
            painter.draw_text(
                "网络",
                card.x + 12.0,
                card.y + 8.0,
                40.0,
                20.0,
                TextStyle::BodyBold,
                palette.text_secondary.with_alpha(alpha),
            );
            painter.draw_text(
                &format!("↓ {}", format_rate(snap.net_down_kbps)),
                card.x + 54.0,
                card.y + 8.0,
                110.0,
                20.0,
                TextStyle::BodyBold,
                mc.down.with_alpha(alpha),
            );
            painter.draw_text(
                &format!("↑ {}", format_rate(snap.net_up_kbps)),
                card.x + 168.0,
                card.y + 8.0,
                110.0,
                20.0,
                TextStyle::BodyBold,
                mc.up.with_alpha(alpha),
            );
            let chart_r = RectDip::new(card.x + 12.0, card.y + 38.0, card.w - 24.0, (card.h - 62.0).max(70.0));
            painter.draw_bipolar_chart(
                chart_r.x,
                chart_r.y,
                chart_r.w,
                chart_r.h,
                &snap.net_down_history,
                &snap.net_up_history,
                mc.down.with_alpha(alpha),
                mc.up.with_alpha(alpha),
                palette.track.with_alpha(0.65 * alpha),
            );
            draw_crosshair_tooltip(
                painter,
                chart_r,
                &snap.net_down_history,
                ui.hovered_pt,
                mc.down,
                |_| format!("↓ {} · ↑ {}", format_rate(snap.net_down_kbps), format_rate(snap.net_up_kbps)),
                palette,
                alpha,
            );
        }
        MonitorDetailKind::Disk => {
            painter.draw_text(
                "存储卷明细",
                card.x + 12.0,
                card.y + 8.0,
                140.0,
                20.0,
                TextStyle::BodyBold,
                palette.text_primary.with_alpha(alpha),
            );
            for (i, d) in snap.disks.iter().take(6).enumerate() {
                let ry = card.y + 40.0 + i as f32 * 36.0;
                let frac = d.used_fraction();
                painter.draw_text(
                    &d.mount,
                    card.x + 12.0,
                    ry,
                    36.0,
                    22.0,
                    TextStyle::BodyBold,
                    palette.text_primary.with_alpha(alpha),
                );
                let bar_x = card.x + 50.0;
                let bar_w = (card.w - 178.0).max(50.0);
                painter.fill_round_rect(bar_x, ry + 7.0, bar_w, 7.0, 3.5, palette.track.with_alpha(palette.track.a * alpha));
                let col = if frac > 0.9 {
                    palette.critical
                } else if frac > 0.78 {
                    palette.warning
                } else {
                    mc.disk
                };
                painter.fill_round_rect(bar_x, ry + 7.0, (bar_w * frac).max(5.0), 7.0, 3.5, col.with_alpha(0.92 * alpha));
                painter.draw_text(
                    &format!("{:.0}/{:.0}G  {:.0}%", d.used_gb, d.total_gb, frac * 100.0),
                    bar_x + bar_w + 8.0,
                    ry,
                    108.0,
                    22.0,
                    TextStyle::CaptionRight,
                    palette.text_secondary.with_alpha(alpha),
                );
            }
        }
    }

    if show_processes {
        draw_process_list(painter, list_r, snap, palette, ui, is_glass, is_light, alpha);
    }
}

fn draw_grid_lines(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    labels: &[&str; 3],
    palette: &ThemePalette,
    alpha: f32,
) {
    let ys = [r.y, r.y + r.h * 0.5, r.y + r.h];
    for (&y, &lbl) in ys.iter().zip(labels.iter()) {
        painter.draw_line(
            r.x,
            y,
            r.x + r.w - 28.0,
            y,
            0.65,
            palette.card_border.with_alpha(0.65 * alpha),
        );
        painter.draw_text(
            lbl,
            r.x + r.w - 28.0,
            y - 7.0,
            28.0,
            14.0,
            TextStyle::MicroRight,
            palette.text_muted.with_alpha(0.85 * alpha),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_crosshair_tooltip<F>(
    painter: &mut UiPainter<'_>,
    plot: RectDip,
    samples: &[f32],
    hovered_pt: Option<(f32, f32)>,
    color: Color4,
    format_val: F,
    palette: &ThemePalette,
    alpha: f32,
) where
    F: Fn(f32) -> String,
{
    let Some((hx, hy)) = hovered_pt else {
        return;
    };
    if samples.len() < 2 || !plot.contains(hx, hy) {
        return;
    }
    let n = samples.len();
    let t = ((hx - plot.x) / plot.w.max(1.0)).clamp(0.0, 1.0);
    let idx = ((t * (n - 1) as f32).round() as usize).min(n - 1);
    let px = plot.x + (idx as f32 / (n - 1) as f32) * plot.w;
    let val = samples[idx].clamp(0.0, 1.0);
    let py = plot.y + plot.h - val * (plot.h - 2.0) - 1.0;

    painter.draw_line(
        px,
        plot.y,
        px,
        plot.y + plot.h,
        1.0,
        palette.text_muted.with_alpha(0.7 * alpha),
    );
    painter.fill_circle(px, py, 3.2, color.with_alpha(alpha));

    let secs_ago = (n - 1).saturating_sub(idx);
    let tip = if secs_ago == 0 {
        format!("现在 · {}", format_val(val))
    } else {
        format!("-{}s · {}", secs_ago, format_val(val))
    };
    let tw = (tip.chars().count() as f32 * 6.5 + 16.0).clamp(64.0, 160.0);
    let tx = if px + 8.0 + tw <= plot.x + plot.w {
        px + 8.0
    } else {
        (px - 8.0 - tw).max(plot.x)
    };
    let ty = (py - 24.0).clamp(plot.y, plot.y + plot.h - 22.0);
    painter.fill_round_rect(tx, ty, tw, 20.0, 6.0, Color4::new(0.14, 0.15, 0.18, 0.94 * alpha));
    painter.stroke_round_rect(tx, ty, tw, 20.0, 6.0, 0.75, color.with_alpha(0.55 * alpha));
    painter.draw_text(
        &tip,
        tx,
        ty,
        tw,
        20.0,
        TextStyle::MicroCenter,
        Color4::new(1.0, 1.0, 1.0, alpha),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_process_list(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    snap: &MonitorSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
    _is_glass: bool,
    _is_light: bool,
    alpha: f32,
) {
    // Borderless direct placement on panel surface (exact monitor-redesign-v1.html!)
    // Header row with clickable CPU / 内存 sort pill
    let head_h = 26.0;
    painter.draw_text(
        "进程",
        r.x + 10.0,
        r.y + 4.0,
        80.0,
        head_h - 4.0,
        TextStyle::Caption,
        palette.text_muted.with_alpha(alpha),
    );
    let cpu_h = RectDip::new(r.x + r.w - 114.0, r.y + 3.0, 48.0, 20.0);
    let mem_h = RectDip::new(r.x + r.w - 62.0, r.y + 3.0, 54.0, 20.0);
    if ui.process_sort == ProcessSort::Cpu {
        painter.fill_round_rect(cpu_h.x, cpu_h.y, cpu_h.w, cpu_h.h, 6.0, palette.pill_fill.with_alpha(palette.pill_fill.a * alpha));
    } else {
        painter.fill_round_rect(mem_h.x, mem_h.y, mem_h.w, mem_h.h, 6.0, palette.pill_fill.with_alpha(palette.pill_fill.a * alpha));
    }
    painter.draw_text(
        if ui.process_sort == ProcessSort::Cpu { "CPU ▾" } else { "CPU" },
        cpu_h.x,
        cpu_h.y,
        cpu_h.w,
        cpu_h.h,
        TextStyle::CaptionCenter,
        if ui.process_sort == ProcessSort::Cpu {
            palette.text_primary.with_alpha(alpha)
        } else {
            palette.text_muted.with_alpha(alpha)
        },
    );
    painter.draw_text(
        if ui.process_sort == ProcessSort::Memory { "内存 ▾" } else { "内存" },
        mem_h.x,
        mem_h.y,
        mem_h.w,
        mem_h.h,
        TextStyle::CaptionCenter,
        if ui.process_sort == ProcessSort::Memory {
            palette.text_primary.with_alpha(alpha)
        } else {
            palette.text_muted.with_alpha(alpha)
        },
    );
    painter.draw_line(
        r.x + 8.0,
        r.y + head_h,
        r.x + r.w - 8.0,
        r.y + head_h,
        0.7,
        palette.card_border.with_alpha(palette.card_border.a * alpha),
    );

    let procs = match ui.process_sort {
        ProcessSort::Cpu => &snap.top_cpu_procs,
        ProcessSort::Memory => &snap.top_mem_procs,
    };

    let footer_h = if ui.selected_proc_pid.is_some() { 32.0 } else { 0.0 };
    let list_top = r.y + head_h + 3.0;
    let list_h = (r.h - head_h - footer_h - 6.0).max(24.0);
    let row_h = 23.0;
    let max_rows = (list_h / row_h).floor().max(0.0) as usize;
    let offset = ui.proc_scroll.min(procs.len().saturating_sub(max_rows));

    for (i, p) in procs.iter().skip(offset).take(max_rows).enumerate() {
        let ry = list_top + i as f32 * row_h;
        let rr = RectDip::new(r.x + 4.0, ry, r.w - 8.0, row_h - 1.0);
        let selected = ui.selected_proc_pid == Some(p.pid);
        let hovered = ui.hovered_pt.is_some_and(|(x, y)| rr.contains(x, y));
        if selected {
            painter.fill_round_rect(rr.x, rr.y, rr.w, rr.h, 6.0, palette.pill_fill.with_alpha(palette.pill_fill.a * alpha));
        } else if hovered {
            painter.fill_round_rect(rr.x, rr.y, rr.w, rr.h, 6.0, palette.card_hover.with_alpha(palette.card_hover.a * alpha));
        }

        // Real Windows 16x16 EXE icon (SHGetFileInfoW), falling back to colored initial badge
        if let Some(bgra) = p.icon_bgra.as_deref()
            && bgra.len() == 16 * 16 * 4
        {
            painter.draw_bgra_bitmap(
                rr.x + 4.0,
                rr.y + 3.0,
                16.0,
                16.0,
                3.0,
                16,
                16,
                bgra,
                alpha,
            );
        } else {
            let ic_col = badge_color_for_name(&p.name);
            painter.fill_round_rect(rr.x + 5.0, rr.y + 4.0, 14.0, 14.0, 4.0, ic_col.with_alpha(0.88 * alpha));
            let initial = p
                .name
                .chars()
                .next()
                .unwrap_or('?')
                .to_ascii_uppercase()
                .to_string();
            painter.draw_text(
                &initial,
                rr.x + 5.0,
                rr.y + 3.5,
                14.0,
                15.0,
                TextStyle::MicroCenter,
                Color4::new(1.0, 1.0, 1.0, alpha),
            );
        }

        let name_w = (rr.w - 126.0).max(40.0);
        painter.draw_text(
            &p.name,
            rr.x + 24.0,
            rr.y,
            name_w,
            rr.h,
            TextStyle::Caption,
            palette.text_primary.with_alpha(alpha),
        );
        let cpu_col = if ui.process_sort == ProcessSort::Cpu {
            palette.text_primary
        } else {
            palette.text_muted
        };
        let mem_col = if ui.process_sort == ProcessSort::Memory {
            palette.text_primary
        } else {
            palette.text_muted
        };
        painter.draw_text(
            &format!("{:.1}%", p.cpu_percent),
            rr.x + rr.w - 102.0,
            rr.y,
            44.0,
            rr.h,
            TextStyle::CaptionRight,
            cpu_col.with_alpha(cpu_col.a * alpha),
        );
        let mem_s = if p.mem_mb >= 1024.0 {
            format!("{:.1}G", p.mem_mb / 1024.0)
        } else {
            format!("{:.0}M", p.mem_mb)
        };
        painter.draw_text(
            &mem_s,
            rr.x + rr.w - 54.0,
            rr.y,
            48.0,
            rr.h,
            TextStyle::CaptionRight,
            mem_col.with_alpha(mem_col.a * alpha),
        );
    }

    // Inline 28px bottom action footer ("打开" / "结束进程" -> "确认结束")
    if let Some(pid) = ui.selected_proc_pid {
        let foot = RectDip::new(r.x + 6.0, r.y + r.h - 30.0, r.w - 12.0, 26.0);
        painter.fill_round_rect(foot.x, foot.y, foot.w, foot.h, 7.0, palette.card_hover.with_alpha(0.9 * alpha));
        let pname = procs
            .iter()
            .find(|p| p.pid == pid)
            .map(|p| p.name.as_str())
            .unwrap_or("进程");
        painter.draw_text(
            pname,
            foot.x + 8.0,
            foot.y,
            (foot.w - 126.0).max(30.0),
            foot.h,
            TextStyle::Micro,
            palette.text_secondary.with_alpha(alpha),
        );
        let open_btn = RectDip::new(foot.x + foot.w - 114.0, foot.y + 3.0, 44.0, 20.0);
        let kill_btn = RectDip::new(foot.x + foot.w - 66.0, foot.y + 3.0, 62.0, 20.0);
        painter.fill_round_rect(open_btn.x, open_btn.y, open_btn.w, open_btn.h, 5.0, palette.pill_fill.with_alpha(palette.pill_fill.a * alpha));
        painter.draw_text("打开", open_btn.x, open_btn.y, open_btn.w, open_btn.h, TextStyle::MicroCenter, palette.text_primary.with_alpha(alpha));
        let confirming = ui.confirm_kill_pid == Some(pid);
        painter.fill_round_rect(
            kill_btn.x,
            kill_btn.y,
            kill_btn.w,
            kill_btn.h,
            5.0,
            if confirming {
                palette.critical.with_alpha(0.85 * alpha)
            } else {
                palette.pill_fill.with_alpha(palette.pill_fill.a * alpha)
            },
        );
        painter.draw_text(
            if confirming { "确认结束" } else { "结束进程" },
            kill_btn.x,
            kill_btn.y,
            kill_btn.w,
            kill_btn.h,
            TextStyle::MicroCenter,
            if confirming {
                Color4::new(1.0, 1.0, 1.0, alpha)
            } else {
                palette.critical.with_alpha(alpha)
            },
        );
    }
}

pub fn hit_test(
    area: RectDip,
    x: f32,
    y: f32,
    snap: &MonitorSnapshot,
    show_processes: bool,
    ui: &UiViewState,
) -> UiAction {
    let list_r = process_list_rect(area);
    let left_w = if show_processes {
        list_r.x - area.x - 12.0
    } else {
        area.w
    };

    // 1. Process list interactions
    if show_processes && list_r.contains(x, y) {
        let cpu_h = RectDip::new(list_r.x + list_r.w - 114.0, list_r.y + 3.0, 48.0, 20.0);
        let mem_h = RectDip::new(list_r.x + list_r.w - 62.0, list_r.y + 3.0, 54.0, 20.0);
        if cpu_h.contains(x, y) {
            return UiAction::SetProcessSort(ProcessSort::Cpu);
        }
        if mem_h.contains(x, y) {
            return UiAction::SetProcessSort(ProcessSort::Memory);
        }
        if let Some(pid) = ui.selected_proc_pid {
            let foot = RectDip::new(list_r.x + 6.0, list_r.y + list_r.h - 30.0, list_r.w - 12.0, 26.0);
            let open_btn = RectDip::new(foot.x + foot.w - 114.0, foot.y + 3.0, 44.0, 20.0);
            let kill_btn = RectDip::new(foot.x + foot.w - 66.0, foot.y + 3.0, 62.0, 20.0);
            if open_btn.contains(x, y) {
                return UiAction::OpenProcessFolder(pid);
            }
            if kill_btn.contains(x, y) {
                return UiAction::KillProcess(pid);
            }
        }
        let procs = match ui.process_sort {
            ProcessSort::Cpu => &snap.top_cpu_procs,
            ProcessSort::Memory => &snap.top_mem_procs,
        };
        let footer_h = if ui.selected_proc_pid.is_some() { 32.0 } else { 0.0 };
        let list_top = list_r.y + 29.0;
        let list_h = (list_r.h - 32.0 - footer_h).max(24.0);
        let row_h = 23.0;
        let max_rows = (list_h / row_h).floor().max(0.0) as usize;
        let offset = ui.proc_scroll.min(procs.len().saturating_sub(max_rows));
        if y >= list_top && y <= list_top + list_h {
            let idx = ((y - list_top) / row_h).floor() as usize;
            if let Some(p) = procs.get(offset + idx) {
                return UiAction::SelectProcess(p.pid);
            }
        }
        return UiAction::None;
    }

    // 2. Detail mode interactions
    if let Some(detail) = ui.monitor_detail {
        let rail_w = 104.0;
        let rail_gap = 8.0;
        let item_h = (area.h - 16.0) / 5.0;
        for (idx, &k) in MonitorDetailKind::ALL.iter().enumerate() {
            let rr = RectDip::new(area.x, area.y + idx as f32 * (item_h + 4.0), rail_w, item_h);
            if rr.contains(x, y) {
                return if k == detail {
                    UiAction::SelectMonitorDetail(None)
                } else {
                    UiAction::SelectMonitorDetail(Some(k))
                };
            }
        }
        let card = RectDip::new(
            area.x + rail_w + rail_gap,
            area.y,
            (left_w - rail_w - rail_gap).max(160.0),
            area.h,
        );
        let close_r = RectDip::new(card.x + card.w - 28.0, card.y + 8.0, 20.0, 20.0);
        if close_r.contains(x, y) {
            return UiAction::SelectMonitorDetail(None);
        }
        if detail == MonitorDetailKind::Gpu && snap.gpus.len() > 1 {
            let seg_w = 56.0;
            let total_w = snap.gpus.len().min(3) as f32 * seg_w + 4.0;
            let gx = close_r.x - 8.0 - total_w;
            for gi in 0..snap.gpus.len().min(3) {
                let sr = RectDip::new(gx + 2.0 + gi as f32 * seg_w, card.y + 7.0, seg_w, 22.0);
                if sr.contains(x, y) {
                    return UiAction::SelectGpu(gi);
                }
            }
        }
        return UiAction::None;
    }

    // 3. Overview tile clicks
    let gap = 8.0;
    let row_h = (area.h - gap * 2.0) / 3.0;
    let half_w = (left_w - gap) * 0.5;
    let tiles = [
        (MonitorDetailKind::Cpu, RectDip::new(area.x, area.y, half_w, row_h)),
        (
            MonitorDetailKind::Gpu,
            RectDip::new(area.x + half_w + gap, area.y, half_w, row_h),
        ),
        (
            MonitorDetailKind::Memory,
            RectDip::new(area.x, area.y + row_h + gap, half_w, row_h),
        ),
        (
            MonitorDetailKind::Network,
            RectDip::new(area.x + half_w + gap, area.y + row_h + gap, half_w, row_h),
        ),
        (
            MonitorDetailKind::Disk,
            RectDip::new(area.x, area.y + (row_h + gap) * 2.0, left_w, row_h),
        ),
    ];
    for (k, r) in tiles {
        if r.contains(x, y) {
            return UiAction::SelectMonitorDetail(Some(k));
        }
    }
    UiAction::None
}
