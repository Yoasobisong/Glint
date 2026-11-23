use glint_core::{ThemePalette, UsageSnapshot, format_tokens};
use glint_render::{TextStyle, UiPainter};

use crate::state::RectDip;

/// BrimDeck AI Usage Dashboard (用量): multi-column provider quota & token/cost summary.
pub fn draw(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    snap: &UsageSnapshot,
    palette: &ThemePalette,
    alpha: f32,
) {
    if snap.providers.is_empty() {
        painter.fill_round_rect(
            area.x,
            area.y,
            area.w,
            area.h,
            12.0,
            palette.card_fill.with_alpha(palette.card_fill.a * alpha),
        );
        painter.draw_text(
            "正在扫描 Claude / Codex / Antigravity 本地会话日志…",
            area.x + 16.0,
            area.y + 20.0,
            area.w - 32.0,
            24.0,
            TextStyle::Body,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );
        return;
    }

    let gap = 10.0;
    let count = snap.providers.len().min(4);
    let col_w = (area.w - gap * (count - 1) as f32) / count as f32;

    for (i, prov) in snap.providers.iter().take(count).enumerate() {
        let r = RectDip::new(area.x + i as f32 * (col_w + gap), area.y, col_w, area.h);
        painter.fill_round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            14.0,
            palette.card_fill.with_alpha(palette.card_fill.a * alpha),
        );
        painter.stroke_round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            14.0,
            0.85,
            palette.card_border.with_alpha(palette.card_border.a * alpha),
        );

        // Header: colored brand dot + name
        painter.fill_circle(r.x + 16.0, r.y + 20.0, 4.5, prov.color.with_alpha(alpha));
        painter.draw_text(
            &prov.name,
            r.x + 26.0,
            r.y + 10.0,
            r.w - 36.0,
            20.0,
            TextStyle::PageHeading,
            palette.text_primary.with_alpha(palette.text_primary.a * alpha),
        );
        painter.draw_text(
            &prov.status_label,
            r.x + 14.0,
            r.y + 34.0,
            r.w - 28.0,
            16.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );

        // Big 7-day token readout
        painter.draw_text(
            &format_tokens(prov.week_tokens),
            r.x + 14.0,
            r.y + 62.0,
            r.w - 28.0,
            28.0,
            TextStyle::MetricBig,
            palette.text_primary.with_alpha(palette.text_primary.a * alpha),
        );
        painter.draw_text(
            "近 7 日 Token 估算",
            r.x + 14.0,
            r.y + 92.0,
            r.w - 28.0,
            16.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );

        // Quota bar
        let bar_y = r.y + 114.0;
        let bar_w = r.w - 28.0;
        painter.fill_round_rect(
            r.x + 14.0,
            bar_y,
            bar_w,
            5.0,
            2.5,
            palette.track.with_alpha(palette.track.a * alpha),
        );
        let frac = prov.quota_fraction.unwrap_or(0.0);
        if frac > 0.005 {
            painter.fill_round_rect(
                r.x + 14.0,
                bar_y,
                (bar_w * frac).max(5.0),
                5.0,
                2.5,
                prov.color.with_alpha(0.92 * alpha),
            );
        }

        // Footer hairline + aligned 今日 / 七日 rows
        let foot_y = r.y + r.h - 56.0;
        painter.draw_line(
            r.x + 14.0,
            foot_y,
            r.x + r.w - 14.0,
            foot_y,
            0.7,
            palette.card_border.with_alpha(palette.card_border.a * alpha),
        );
        painter.draw_text(
            "今日",
            r.x + 14.0,
            foot_y + 8.0,
            40.0,
            18.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );
        painter.draw_text(
            &format!("{} · ${:.2}", format_tokens(prov.today_tokens), prov.today_cost_usd),
            r.x + 56.0,
            foot_y + 8.0,
            r.w - 70.0,
            18.0,
            TextStyle::CaptionRight,
            palette.text_secondary.with_alpha(palette.text_secondary.a * alpha),
        );
        painter.draw_text(
            "七日",
            r.x + 14.0,
            foot_y + 30.0,
            40.0,
            18.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );
        painter.draw_text(
            &format!("{} · ${:.2}", format_tokens(prov.week_tokens), prov.week_cost_usd),
            r.x + 56.0,
            foot_y + 30.0,
            r.w - 70.0,
            18.0,
            TextStyle::CaptionRight,
            palette.text_primary.with_alpha(palette.text_primary.a * alpha),
        );
    }
}
