use glint_core::{Color4, MonitorDetailKind, MonitorSnapshot, ProcessSort, ThemePalette};
use glint_render::{IconKind, TextStyle, UiPainter};

use crate::state::{RectDip, UiAction, UiViewState};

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

/// Renders BrimDeck's `monitor-redesign-v1.html` Hardware Monitor page:
/// - Overview: responsive metric tiles (CPU / GPU / Memory / Network / Disk) + Dual-Column Process List + 28px inline footer
/// - Detail: 104px live left nav rail + 60s interactive chart + CoreColumnsChart + Esc/Close back
pub fn draw(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    snap: &MonitorSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
    alpha: f32,
) {
    if let Some(detail) = ui.monitor_detail {
        draw_detail(painter, area, detail, snap, palette, ui, alpha);
    } else {
        draw_overview(painter, area, snap, palette, ui, alpha);
    }
}

fn draw_overview(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    snap: &MonitorSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
    alpha: f32,
) {
    let gap = 8.0;
    let left_w = (area.w * 0.59).floor();
    let right_w = area.w - left_w - gap;

    let row_h = (area.h - gap * 2.0) / 3.0;
    let half_w = (left_w - gap) * 0.5;

    let tiles = [
        (
            MonitorDetailKind::Cpu,
            RectDip::new(area.x, area.y, half_w, row_h),
        ),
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
        let fill = if hovered {
            palette.card_hover
        } else {
            palette.card_fill
        };
        painter.fill_round_rect(r.x, r.y, r.w, r.h, 12.0, fill.with_alpha(fill.a * alpha));
        painter.stroke_round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            12.0,
            0.85,
            palette.card_border.with_alpha(palette.card_border.a * alpha),
        );

        match kind {
            MonitorDetailKind::Cpu => {
                painter.draw_text(
                    "CPU",
                    r.x + 10.0,
                    r.y + 6.0,
                    50.0,
                    16.0,
                    TextStyle::Caption,
                    palette.text_muted.with_alpha(palette.text_muted.a * alpha),
                );
                let vc = metric_color(snap.cpu_percent, palette);
                painter.draw_text(
                    &format!("{:.0}%", snap.cpu_percent),
                    r.x + 10.0,
                    r.y + 20.0,
                    80.0,
                    24.0,
                    TextStyle::MetricMid,
                    vc.with_alpha(vc.a * alpha),
                );
                painter.draw_text(
                    &format!("{} 核", snap.cpu_cores.len()),
                    r.x + r.w - 58.0,
                    r.y + 6.0,
                    48.0,
                    16.0,
                    TextStyle::CaptionRight,
                    palette.text_muted.with_alpha(palette.text_muted.a * alpha),
                );
                painter.draw_sparkline(
                    r.x + 10.0,
                    r.y + r.h - 32.0,
                    r.w - 20.0,
                    24.0,
                    &snap.cpu_history,
                    palette.accent.with_alpha(alpha),
                    0.18 * alpha,
                    1.4,
                );
            }
            MonitorDetailKind::Gpu => {
                painter.draw_text(
                    "GPU 显存",
                    r.x + 10.0,
                    r.y + 6.0,
                    80.0,
                    16.0,
                    TextStyle::Caption,
                    palette.text_muted.with_alpha(palette.text_muted.a * alpha),
                );
                let vc = metric_color(snap.gpu_percent, palette);
                painter.draw_text(
                    &format!("{:.1} GB", snap.gpu_vram_used_gb),
                    r.x + 10.0,
                    r.y + 20.0,
                    100.0,
                    24.0,
                    TextStyle::MetricMid,
                    vc.with_alpha(vc.a * alpha),
                );
                painter.draw_text(
                    &format!("/{:.0}G", snap.gpu_vram_total_gb),
                    r.x + r.w - 58.0,
                    r.y + 6.0,
                    48.0,
                    16.0,
                    TextStyle::CaptionRight,
                    palette.text_muted.with_alpha(palette.text_muted.a * alpha),
                );
                painter.draw_sparkline(
                    r.x + 10.0,
                    r.y + r.h - 32.0,
                    r.w - 20.0,
                    24.0,
                    &snap.gpu_history,
                    palette.codex.with_alpha(alpha),
                    0.18 * alpha,
                    1.4,
                );
            }
            MonitorDetailKind::Memory => {
                painter.draw_text(
                    "内存",
                    r.x + 10.0,
                    r.y + 6.0,
                    50.0,
                    16.0,
                    TextStyle::Caption,
                    palette.text_muted.with_alpha(palette.text_muted.a * alpha),
                );
                let vc = metric_color(snap.mem_percent, palette);
                painter.draw_text(
                    &format!("{:.0}%", snap.mem_percent),
                    r.x + 10.0,
                    r.y + 20.0,
                    70.0,
                    24.0,
                    TextStyle::MetricMid,
                    vc.with_alpha(vc.a * alpha),
                );
                painter.draw_text(
                    &format!("{:.1}/{:.0}G", snap.mem_used_gb, snap.mem_total_gb),
                    r.x + r.w - 92.0,
                    r.y + 6.0,
                    82.0,
                    16.0,
                    TextStyle::CaptionRight,
                    palette.text_muted.with_alpha(palette.text_muted.a * alpha),
                );
                let bar_y = r.y + r.h - 18.0;
                let bar_w = r.w - 20.0;
                painter.fill_round_rect(
                    r.x + 10.0,
                    bar_y,
                    bar_w,
                    7.0,
                    3.5,
                    palette.track.with_alpha(palette.track.a * alpha),
                );
                painter.fill_round_rect(
                    r.x + 10.0,
                    bar_y,
                    bar_w * (snap.mem_percent / 100.0).clamp(0.02, 1.0),
                    7.0,
                    3.5,
                    palette.antigravity.with_alpha(0.92 * alpha),
                );
            }
            MonitorDetailKind::Network => {
                painter.draw_text(
                    "网络",
                    r.x + 10.0,
                    r.y + 6.0,
                    44.0,
                    16.0,
                    TextStyle::Caption,
                    palette.text_muted.with_alpha(palette.text_muted.a * alpha),
                );
                painter.draw_text(
                    &format!("↓ {}", format_rate(snap.net_down_kbps)),
                    r.x + 56.0,
                    r.y + 6.0,
                    r.w - 66.0,
                    16.0,
                    TextStyle::CaptionRight,
                    palette.accent.with_alpha(alpha),
                );
                painter.draw_text(
                    &format!("↑ {}", format_rate(snap.net_up_kbps)),
                    r.x + 56.0,
                    r.y + 22.0,
                    r.w - 66.0,
                    15.0,
                    TextStyle::CaptionRight,
                    palette.claude.with_alpha(alpha),
                );
                painter.draw_bipolar_chart(
                    r.x + 10.0,
                    r.y + r.h - 42.0,
                    r.w - 20.0,
                    34.0,
                    &snap.net_down_history,
                    &snap.net_up_history,
                    palette.accent.with_alpha(alpha),
                    palette.claude.with_alpha(alpha),
                    palette.track.with_alpha(0.5 * alpha),
                );
            }
            MonitorDetailKind::Disk => {
                painter.draw_text(
                    "存储卷",
                    r.x + 10.0,
                    r.y + 6.0,
                    70.0,
                    16.0,
                    TextStyle::Caption,
                    palette.text_muted.with_alpha(palette.text_muted.a * alpha),
                );
                let vols = snap.disks.len().min(3);
                if vols > 0 {
                    let vw = (r.w - 20.0 - 10.0 * (vols - 1) as f32) / vols as f32;
                    for (i, d) in snap.disks.iter().take(vols).enumerate() {
                        let vx = r.x + 10.0 + i as f32 * (vw + 10.0);
                        painter.draw_text(
                            &format!("{}  {:.0}/{:.0}G", d.mount, d.used_gb, d.total_gb),
                            vx,
                            r.y + 26.0,
                            vw,
                            16.0,
                            TextStyle::Caption,
                            palette.text_primary.with_alpha(palette.text_primary.a * alpha),
                        );
                        painter.fill_round_rect(
                            vx,
                            r.y + 48.0,
                            vw,
                            6.0,
                            3.0,
                            palette.track.with_alpha(palette.track.a * alpha),
                        );
                        let frac = d.used_fraction();
                        let col = if frac > 0.9 {
                            palette.critical
                        } else if frac > 0.8 {
                            palette.warning
                        } else {
                            palette.accent
                        };
                        painter.fill_round_rect(
                            vx,
                            r.y + 48.0,
                            (vw * frac).max(4.0),
                            6.0,
                            3.0,
                            col.with_alpha(0.9 * alpha),
                        );
                    }
                }
            }
        }
    }

    // Right: Dual-column Process List (always shows BOTH CPU + Memory columns + 28px inline footer)
    let list_r = RectDip::new(area.x + left_w + gap, area.y, right_w, area.h);
    draw_dual_process_list(painter, list_r, snap, palette, ui, alpha);
}

fn draw_dual_process_list(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    snap: &MonitorSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
    alpha: f32,
) {
    painter.fill_round_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        12.0,
        palette.card_fill.with_alpha(palette.card_fill.a * alpha),
    );
    painter.stroke_round_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        12.0,
        0.85,
        palette.card_border.with_alpha(palette.card_border.a * alpha),
    );

    // Header row with clickable CPU / Memory sort headers
    let hdr_y = r.y + 6.0;
    painter.draw_text(
        "进程",
        r.x + 10.0,
        hdr_y,
        90.0,
        18.0,
        TextStyle::Caption,
        palette.text_muted.with_alpha(palette.text_muted.a * alpha),
    );
    let cpu_lbl = if ui.process_sort == ProcessSort::Cpu {
        "CPU ▾"
    } else {
        "CPU"
    };
    let mem_lbl = if ui.process_sort == ProcessSort::Memory {
        "内存 ▾"
    } else {
        "内存"
    };
    painter.draw_text(
        cpu_lbl,
        r.x + r.w - 118.0,
        hdr_y,
        52.0,
        18.0,
        TextStyle::CaptionRight,
        if ui.process_sort == ProcessSort::Cpu {
            palette.accent.with_alpha(alpha)
        } else {
            palette.text_muted.with_alpha(palette.text_muted.a * alpha)
        },
    );
    painter.draw_text(
        mem_lbl,
        r.x + r.w - 64.0,
        hdr_y,
        54.0,
        18.0,
        TextStyle::CaptionRight,
        if ui.process_sort == ProcessSort::Memory {
            palette.accent.with_alpha(alpha)
        } else {
            palette.text_muted.with_alpha(palette.text_muted.a * alpha)
        },
    );
    painter.draw_line(
        r.x + 8.0,
        hdr_y + 20.0,
        r.x + r.w - 8.0,
        hdr_y + 20.0,
        0.7,
        palette.card_border.with_alpha(palette.card_border.a * alpha),
    );

    let procs = match ui.process_sort {
        ProcessSort::Cpu => &snap.top_cpu_procs,
        ProcessSort::Memory => &snap.top_mem_procs,
    };
    let footer_h = if ui.selected_proc_pid.is_some() { 30.0 } else { 8.0 };
    let rows_top = hdr_y + 24.0;
    let row_h = 26.0;
    let max_rows = (((r.y + r.h - footer_h) - rows_top) / row_h).floor().max(0.0) as usize;

    for (i, proc_item) in procs.iter().take(max_rows).enumerate() {
        let ry = rows_top + i as f32 * row_h;
        let row_r = RectDip::new(r.x + 5.0, ry, r.w - 10.0, row_h - 2.0);
        let selected = ui.selected_proc_pid == Some(proc_item.pid);
        let hovered = ui.hovered_pt.is_some_and(|(x, y)| row_r.contains(x, y));
        if selected {
            painter.fill_round_rect(
                row_r.x,
                row_r.y,
                row_r.w,
                row_r.h,
                6.0,
                palette.pill_fill.with_alpha(palette.pill_fill.a * alpha),
            );
        } else if hovered {
            painter.fill_round_rect(
                row_r.x,
                row_r.y,
                row_r.w,
                row_r.h,
                6.0,
                palette.card_hover.with_alpha(palette.card_hover.a * alpha),
            );
        }
        painter.draw_text(
            &proc_item.name,
            r.x + 10.0,
            ry,
            (r.w - 130.0).max(40.0),
            row_h - 2.0,
            TextStyle::Caption,
            palette.text_primary.with_alpha(palette.text_primary.a * alpha),
        );
        painter.draw_text(
            &format!("{:.1}%", proc_item.cpu_percent),
            r.x + r.w - 118.0,
            ry,
            52.0,
            row_h - 2.0,
            TextStyle::CaptionRight,
            palette.text_secondary.with_alpha(palette.text_secondary.a * alpha),
        );
        let mem_str = if proc_item.mem_mb >= 1024.0 {
            format!("{:.1}G", proc_item.mem_mb / 1024.0)
        } else {
            format!("{:.0}M", proc_item.mem_mb)
        };
        painter.draw_text(
            &mem_str,
            r.x + r.w - 64.0,
            ry,
            54.0,
            row_h - 2.0,
            TextStyle::CaptionRight,
            palette.text_secondary.with_alpha(palette.text_secondary.a * alpha),
        );
    }

    // Inline 28px bottom action footer when a process is selected
    if let Some(pid) = ui.selected_proc_pid {
        let fy = r.y + r.h - 28.0;
        painter.draw_line(
            r.x + 8.0,
            fy,
            r.x + r.w - 8.0,
            fy,
            0.7,
            palette.card_border.with_alpha(palette.card_border.a * alpha),
        );
        painter.draw_text(
            &format!("PID {pid}"),
            r.x + 10.0,
            fy + 2.0,
            90.0,
            24.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );
        let confirming = ui.confirm_kill_pid == Some(pid);
        let btn = RectDip::new(r.x + r.w - 78.0, fy + 4.0, 70.0, 20.0);
        painter.fill_round_rect(
            btn.x,
            btn.y,
            btn.w,
            btn.h,
            6.0,
            palette
                .critical
                .with_alpha(if confirming { 0.45 } else { 0.22 } * alpha),
        );
        painter.draw_text(
            if confirming { "确认结束" } else { "结束进程" },
            btn.x,
            btn.y,
            btn.w,
            btn.h,
            TextStyle::CaptionCenter,
            palette.text_primary.with_alpha(alpha),
        );
    }
}

fn draw_detail(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    detail: MonitorDetailKind,
    snap: &MonitorSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
    alpha: f32,
) {
    let gap = 8.0;
    let rail_w = 104.0;
    let card_r = RectDip::new(area.x + rail_w + gap, area.y, area.w - rail_w - gap, area.h);

    // Left 104px live nav rail
    let item_h = (area.h - gap * 4.0) / 5.0;
    for (i, kind) in MonitorDetailKind::ALL.iter().enumerate() {
        let ir = RectDip::new(area.x, area.y + i as f32 * (item_h + gap), rail_w, item_h);
        let active = *kind == detail;
        let hovered = ui.hovered_pt.is_some_and(|(x, y)| ir.contains(x, y));
        let fill = if active {
            palette.pill_fill
        } else if hovered {
            palette.card_hover
        } else {
            palette.card_fill
        };
        painter.fill_round_rect(ir.x, ir.y, ir.w, ir.h, 10.0, fill.with_alpha(fill.a * alpha));
        if active {
            painter.stroke_round_rect(
                ir.x,
                ir.y,
                ir.w,
                ir.h,
                10.0,
                0.9,
                palette.accent.with_alpha(0.55 * alpha),
            );
        }
        painter.draw_text(
            kind.label(),
            ir.x + 10.0,
            ir.y + 6.0,
            50.0,
            15.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );
        let reading = match kind {
            MonitorDetailKind::Cpu => format!("{:.0}%", snap.cpu_percent),
            MonitorDetailKind::Gpu => format!("{:.1}G", snap.gpu_vram_used_gb),
            MonitorDetailKind::Memory => format!("{:.0}%", snap.mem_percent),
            MonitorDetailKind::Network => format_rate(snap.net_down_kbps),
            MonitorDetailKind::Disk => snap
                .disks
                .first()
                .map(|d| format!("{:.0}%", d.used_fraction() * 100.0))
                .unwrap_or_else(|| "--".to_string()),
        };
        painter.draw_text(
            &reading,
            ir.x + 10.0,
            ir.y + 22.0,
            ir.w - 16.0,
            18.0,
            TextStyle::Body,
            palette.text_primary.with_alpha(palette.text_primary.a * alpha),
        );
    }

    // Right detail card
    painter.fill_round_rect(
        card_r.x,
        card_r.y,
        card_r.w,
        card_r.h,
        14.0,
        palette.card_fill.with_alpha(palette.card_fill.a * alpha),
    );
    painter.stroke_round_rect(
        card_r.x,
        card_r.y,
        card_r.w,
        card_r.h,
        14.0,
        0.85,
        palette.card_border.with_alpha(palette.card_border.a * alpha),
    );

    let (title, big_val, meta) = match detail {
        MonitorDetailKind::Cpu => (
            "CPU 处理器",
            format!("{:.1}%", snap.cpu_percent),
            format!("{} 逻辑核心 · 60 秒趋势与单核柱图", snap.cpu_cores.len()),
        ),
        MonitorDetailKind::Gpu => (
            "GPU 图形适配器",
            format!("{:.2} / {:.1} GB", snap.gpu_vram_used_gb, snap.gpu_vram_total_gb),
            snap.gpu_name.clone(),
        ),
        MonitorDetailKind::Memory => (
            "物理内存",
            format!("{:.1} / {:.1} GB", snap.mem_used_gb, snap.mem_total_gb),
            format!("占用 {:.0}% · 可用 {:.1} GB", snap.mem_percent, (snap.mem_total_gb - snap.mem_used_gb).max(0.0)),
        ),
        MonitorDetailKind::Network => (
            "网络吞吐",
            format!("↓ {}  ↑ {}", format_rate(snap.net_down_kbps), format_rate(snap.net_up_kbps)),
            "60 秒双极吞吐波形（上方下载 / 下方上传）".to_string(),
        ),
        MonitorDetailKind::Disk => (
            "本地磁盘卷",
            format!("{} 个固定卷", snap.disks.len()),
            "各盘符实时已用容量".to_string(),
        ),
    };

    painter.draw_text(
        title,
        card_r.x + 14.0,
        card_r.y + 10.0,
        180.0,
        18.0,
        TextStyle::Caption,
        palette.text_muted.with_alpha(palette.text_muted.a * alpha),
    );
    painter.draw_text(
        &big_val,
        card_r.x + 14.0,
        card_r.y + 28.0,
        card_r.w - 80.0,
        28.0,
        TextStyle::MetricBig,
        palette.text_primary.with_alpha(palette.text_primary.a * alpha),
    );
    painter.draw_text(
        &meta,
        card_r.x + 14.0,
        card_r.y + 56.0,
        card_r.w - 30.0,
        16.0,
        TextStyle::Caption,
        palette.text_secondary.with_alpha(palette.text_secondary.a * alpha),
    );

    // Back / Close button at top-right of detail card
    let close_r = RectDip::new(card_r.x + card_r.w - 34.0, card_r.y + 10.0, 24.0, 24.0);
    painter.fill_round_rect(
        close_r.x,
        close_r.y,
        close_r.w,
        close_r.h,
        7.0,
        palette.pill_fill.with_alpha(palette.pill_fill.a * alpha),
    );
    painter.draw_icon(
        IconKind::Close,
        close_r.x + 5.0,
        close_r.y + 5.0,
        14.0,
        palette.text_secondary.with_alpha(palette.text_secondary.a * alpha),
    );

    let plot_x = card_r.x + 14.0;
    let plot_y = card_r.y + 82.0;
    let plot_w = card_r.w - 28.0;
    let plot_h = (card_r.y + card_r.h - plot_y - 14.0).max(40.0);

    match detail {
        MonitorDetailKind::Cpu => {
            let trend_h = plot_h * 0.50;
            painter.draw_sparkline(
                plot_x,
                plot_y,
                plot_w,
                trend_h,
                &snap.cpu_history,
                palette.accent.with_alpha(alpha),
                0.20 * alpha,
                1.8,
            );
            painter.draw_core_columns(
                plot_x,
                plot_y + trend_h + 12.0,
                plot_w,
                (plot_h - trend_h - 12.0).max(24.0),
                &snap.cpu_cores,
                palette.accent.with_alpha(0.88 * alpha),
                palette.warning.with_alpha(alpha),
                palette.critical.with_alpha(alpha),
                palette.track.with_alpha(0.55 * alpha),
            );
        }
        MonitorDetailKind::Gpu => {
            painter.draw_sparkline(
                plot_x,
                plot_y,
                plot_w,
                plot_h - 24.0,
                &snap.gpu_history,
                palette.codex.with_alpha(alpha),
                0.22 * alpha,
                1.8,
            );
            let by = plot_y + plot_h - 12.0;
            painter.fill_round_rect(
                plot_x,
                by,
                plot_w,
                8.0,
                4.0,
                palette.track.with_alpha(palette.track.a * alpha),
            );
            painter.fill_round_rect(
                plot_x,
                by,
                plot_w * (snap.gpu_percent / 100.0).clamp(0.02, 1.0),
                8.0,
                4.0,
                palette.codex.with_alpha(0.92 * alpha),
            );
        }
        MonitorDetailKind::Memory => {
            painter.draw_sparkline(
                plot_x,
                plot_y,
                plot_w,
                plot_h - 28.0,
                &snap.mem_history,
                palette.antigravity.with_alpha(alpha),
                0.22 * alpha,
                1.8,
            );
            let by = plot_y + plot_h - 14.0;
            painter.fill_round_rect(
                plot_x,
                by,
                plot_w,
                10.0,
                5.0,
                palette.track.with_alpha(palette.track.a * alpha),
            );
            painter.fill_round_rect(
                plot_x,
                by,
                plot_w * (snap.mem_percent / 100.0).clamp(0.02, 1.0),
                10.0,
                5.0,
                palette.antigravity.with_alpha(0.92 * alpha),
            );
        }
        MonitorDetailKind::Network => {
            painter.draw_bipolar_chart(
                plot_x,
                plot_y,
                plot_w,
                plot_h,
                &snap.net_down_history,
                &snap.net_up_history,
                palette.accent.with_alpha(alpha),
                palette.claude.with_alpha(alpha),
                palette.track.with_alpha(0.65 * alpha),
            );
        }
        MonitorDetailKind::Disk => {
            for (i, d) in snap.disks.iter().take(5).enumerate() {
                let dy = plot_y + i as f32 * 36.0;
                painter.draw_text(
                    &format!("{}  {:.1} GB / {:.1} GB ({:.0}%)", d.mount, d.used_gb, d.total_gb, d.used_fraction() * 100.0),
                    plot_x,
                    dy,
                    plot_w,
                    16.0,
                    TextStyle::Body,
                    palette.text_primary.with_alpha(palette.text_primary.a * alpha),
                );
                painter.fill_round_rect(
                    plot_x,
                    dy + 20.0,
                    plot_w,
                    8.0,
                    4.0,
                    palette.track.with_alpha(palette.track.a * alpha),
                );
                painter.fill_round_rect(
                    plot_x,
                    dy + 20.0,
                    (plot_w * d.used_fraction()).max(4.0),
                    8.0,
                    4.0,
                    palette.accent.with_alpha(0.92 * alpha),
                );
            }
        }
    }
}

pub fn hit_test(
    area: RectDip,
    x: f32,
    y: f32,
    snap: &MonitorSnapshot,
    ui: &UiViewState,
) -> UiAction {
    let gap = 8.0;
    if ui.monitor_detail.is_some() {
        let rail_w = 104.0;
        let card_r = RectDip::new(area.x + rail_w + gap, area.y, area.w - rail_w - gap, area.h);
        let close_r = RectDip::new(card_r.x + card_r.w - 34.0, card_r.y + 10.0, 24.0, 24.0);
        if close_r.contains(x, y) {
            return UiAction::SelectMonitorDetail(None);
        }
        let item_h = (area.h - gap * 4.0) / 5.0;
        for (i, kind) in MonitorDetailKind::ALL.iter().enumerate() {
            let ir = RectDip::new(area.x, area.y + i as f32 * (item_h + gap), rail_w, item_h);
            if ir.contains(x, y) {
                return UiAction::SelectMonitorDetail(Some(*kind));
            }
        }
        return UiAction::None;
    }

    let left_w = (area.w * 0.59).floor();
    let right_w = area.w - left_w - gap;
    let row_h = (area.h - gap * 2.0) / 3.0;
    let half_w = (left_w - gap) * 0.5;
    let tiles = [
        (MonitorDetailKind::Cpu, RectDip::new(area.x, area.y, half_w, row_h)),
        (MonitorDetailKind::Gpu, RectDip::new(area.x + half_w + gap, area.y, half_w, row_h)),
        (MonitorDetailKind::Memory, RectDip::new(area.x, area.y + row_h + gap, half_w, row_h)),
        (MonitorDetailKind::Network, RectDip::new(area.x + half_w + gap, area.y + row_h + gap, half_w, row_h)),
        (MonitorDetailKind::Disk, RectDip::new(area.x, area.y + (row_h + gap) * 2.0, left_w, row_h)),
    ];
    for (kind, r) in tiles {
        if r.contains(x, y) {
            return UiAction::SelectMonitorDetail(Some(kind));
        }
    }

    // Dual-column process list hit-testing
    let list_r = RectDip::new(area.x + left_w + gap, area.y, right_w, area.h);
    if !list_r.contains(x, y) {
        return UiAction::None;
    }
    let hdr_y = list_r.y + 6.0;
    if RectDip::new(list_r.x + list_r.w - 118.0, hdr_y, 52.0, 20.0).contains(x, y) {
        return UiAction::SetProcessSort(ProcessSort::Cpu);
    }
    if RectDip::new(list_r.x + list_r.w - 64.0, hdr_y, 54.0, 20.0).contains(x, y) {
        return UiAction::SetProcessSort(ProcessSort::Memory);
    }
    if let Some(pid) = ui.selected_proc_pid {
        let fy = list_r.y + list_r.h - 28.0;
        let btn = RectDip::new(list_r.x + list_r.w - 78.0, fy + 4.0, 70.0, 20.0);
        if btn.contains(x, y) {
            return UiAction::KillProcess(pid);
        }
    }
    let procs = match ui.process_sort {
        ProcessSort::Cpu => &snap.top_cpu_procs,
        ProcessSort::Memory => &snap.top_mem_procs,
    };
    let rows_top = hdr_y + 24.0;
    let row_h = 26.0;
    let footer_h = if ui.selected_proc_pid.is_some() { 30.0 } else { 8.0 };
    let max_rows = (((list_r.y + list_r.h - footer_h) - rows_top) / row_h).floor().max(0.0) as usize;
    for (i, p) in procs.iter().take(max_rows).enumerate() {
        let ry = rows_top + i as f32 * row_h;
        if RectDip::new(list_r.x + 5.0, ry, list_r.w - 10.0, row_h - 2.0).contains(x, y) {
            return UiAction::SelectProcess(p.pid);
        }
    }
    UiAction::None
}
