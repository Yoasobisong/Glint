use glint_core::{Color4, ThemePalette, UsageSnapshot, format_tokens};
use glint_render::{IconKind, TextStyle, UiPainter};

use crate::state::{RectDip, UiAction, UiViewState};

/// 1:1 BrimDeck AI Usage Dashboard (UsagePanel.cs / media_1795409189311_457837c6.png):
/// Clean vertical-divider columns, hero metrics, colored quota tracks, aligned 今日 / 七日 footer,
/// and click-through 30-day per-model breakdown view.
pub fn draw(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    snap: &UsageSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
    alpha: f32,
) {
    if snap.providers.is_empty() {
        painter.draw_text(
            "正在扫描 Claude / Codex / Antigravity / Cursor 本地会话日志…",
            area.x + 12.0,
            area.y + area.h * 0.42,
            area.w - 24.0,
            24.0,
            TextStyle::BodyCenter,
            palette.text_muted.with_alpha(alpha),
        );
        return;
    }

    if let Some(idx) = ui.usage_detail_idx {
        if let Some(prov) = snap.providers.get(idx) {
            draw_model_detail(painter, area, prov, palette, alpha);
            return;
        }
    }

    let count = snap.providers.len().min(4);
    let col_w = area.w / count as f32;
    let pad_x = if count <= 2 { 16.0 } else { 12.0 };

    for (i, prov) in snap.providers.iter().take(count).enumerate() {
        let r = RectDip::new(area.x + i as f32 * col_w, area.y, col_w, area.h);
        let hovered = ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));

        // Vertical hairline divider between columns (exact BrimDeck UsagePanel!)
        if i > 0 {
            painter.draw_line(
                r.x,
                r.y + 4.0,
                r.x,
                r.y + r.h - 4.0,
                0.75,
                palette.card_border.with_alpha(0.75 * alpha),
            );
        }
        if hovered {
            painter.fill_round_rect(
                r.x + 4.0,
                r.y,
                r.w - 8.0,
                r.h,
                10.0,
                palette.card_hover.with_alpha(0.32 * alpha),
            );
        }

        let ix = r.x + pad_x;
        let iw = (r.w - pad_x * 2.0).max(60.0);

        // 1. Provider heading + plan badge pill (exact DirectWrite text measurement, zero overlap in 4-col!)
        let raw_badge = if !prov.plan_badge.is_empty() {
            prov.plan_badge.as_str()
        } else if prov.sessions_7d > 0 {
            "Local"
        } else {
            "Idle"
        };
        let badge_txt = if iw < 175.0 && raw_badge == "Google AI Pro" {
            "AI Pro"
        } else {
            raw_badge
        };
        let badge_w = (painter.measure_text_width(badge_txt, TextStyle::MicroCenter) + 12.0).clamp(34.0, 82.0);
        let name_w = painter.measure_text_width(&prov.name, TextStyle::PageHeading);
        let max_name_w = (iw - badge_w - 8.0).max(48.0);
        painter.draw_text(
            &prov.name,
            ix,
            r.y + 4.0,
            max_name_w,
            22.0,
            TextStyle::PageHeading,
            palette.text_primary.with_alpha(alpha),
        );
        let bx = (ix + name_w.min(max_name_w) + 6.0).min(ix + iw - badge_w);
        painter.stroke_round_rect(
            bx,
            r.y + 6.0,
            badge_w,
            17.0,
            5.0,
            0.75,
            palette.card_border.with_alpha(0.9 * alpha),
        );
        painter.draw_text(
            badge_txt,
            bx,
            r.y + 6.0,
            badge_w,
            17.0,
            TextStyle::MicroCenter,
            palette.text_muted.with_alpha(alpha),
        );

        // 2. Primary metric block (BrimDeck live 5h quota / API balance OR local Today tokens)
        let y1 = r.y + 34.0;
        let p1_label = if !prov.primary_label.is_empty() {
            prov.primary_label.as_str()
        } else {
            "今日用量"
        };
        let p1_val = if !prov.primary_value.is_empty() {
            prov.primary_value.clone()
        } else {
            format_tokens(prov.today_tokens)
        };
        let p1_sub = if !prov.primary_sub.is_empty() {
            prov.primary_sub.clone()
        } else {
            format!("${:.2}", prov.today_cost_usd)
        };
        let today_frac = prov.primary_frac.unwrap_or_else(|| {
            if prov.week_tokens > 0 {
                (prov.today_tokens as f32 / prov.week_tokens as f32).clamp(0.03, 1.0)
            } else {
                prov.quota_fraction.unwrap_or(0.0)
            }
        });
        painter.draw_text(
            p1_label,
            ix,
            y1,
            iw * 0.62,
            16.0,
            TextStyle::Caption,
            palette.text_secondary.with_alpha(alpha),
        );
        painter.draw_text(
            &prov.status_label,
            ix + iw * 0.48,
            y1,
            iw * 0.52,
            16.0,
            TextStyle::MicroRight,
            palette.text_muted.with_alpha(alpha),
        );
        painter.draw_text(
            &p1_val,
            ix,
            y1 + 17.0,
            iw - 52.0,
            32.0,
            TextStyle::DisplayHero,
            palette.text_primary.with_alpha(alpha),
        );
        painter.draw_text(
            &p1_sub,
            ix + iw - 62.0,
            y1 + 29.0,
            62.0,
            18.0,
            TextStyle::CaptionRight,
            palette.text_muted.with_alpha(alpha),
        );
        let bar1_y = y1 + 54.0;
        painter.fill_round_rect(ix, bar1_y, iw, 5.0, 2.5, palette.track.with_alpha(palette.track.a * alpha));
        if today_frac > 0.005 {
            painter.fill_round_rect(
                ix,
                bar1_y,
                (iw * today_frac).max(6.0),
                5.0,
                2.5,
                prov.color.with_alpha(0.95 * alpha),
            );
        }

        // 3. Secondary metric block (BrimDeck live weekly quota / cumulative spend OR local 7d rolling)
        let y2 = bar1_y + 18.0;
        let p2_label = if !prov.secondary_label.is_empty() {
            prov.secondary_label.as_str()
        } else {
            "近 7 日累计"
        };
        let p2_val = if !prov.secondary_value.is_empty() {
            prov.secondary_value.clone()
        } else {
            format_tokens(prov.week_tokens)
        };
        let p2_sub = if !prov.secondary_sub.is_empty() {
            prov.secondary_sub.clone()
        } else {
            format!("{} 会话", prov.sessions_7d)
        };
        let week_frac = prov
            .secondary_frac
            .or(prov.quota_fraction)
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        painter.draw_text(
            p2_label,
            ix,
            y2,
            iw * 0.65,
            16.0,
            TextStyle::Caption,
            palette.text_secondary.with_alpha(alpha),
        );
        painter.draw_text(
            &format!("{:.0}%", week_frac * 100.0),
            ix + iw * 0.6,
            y2,
            iw * 0.4,
            16.0,
            TextStyle::MicroRight,
            palette.text_muted.with_alpha(alpha),
        );
        painter.draw_text(
            &p2_val,
            ix,
            y2 + 17.0,
            iw - 52.0,
            26.0,
            TextStyle::MetricBig,
            palette.text_primary.with_alpha(alpha),
        );
        painter.draw_text(
            &p2_sub,
            ix + iw - 70.0,
            y2 + 23.0,
            70.0,
            16.0,
            TextStyle::MicroRight,
            palette.text_muted.with_alpha(alpha),
        );
        let bar2_y = y2 + 48.0;
        painter.fill_round_rect(ix, bar2_y, iw, 5.0, 2.5, palette.track.with_alpha(palette.track.a * alpha));
        if week_frac > 0.005 {
            painter.fill_round_rect(
                ix,
                bar2_y,
                (iw * week_frac).max(6.0),
                5.0,
                2.5,
                prov.color.with_alpha(0.88 * alpha),
            );
        }

        // 4. Aligned footer rows (今日 / 七日 with bold cost + › chevron)
        let foot_y = r.y + r.h - 46.0;
        painter.draw_line(
            ix,
            foot_y,
            ix + iw,
            foot_y,
            0.7,
            palette.card_border.with_alpha(0.75 * alpha),
        );
        let cap_w = 34.0;
        // Row 1: 今日
        painter.draw_text(
            "今日",
            ix,
            foot_y + 6.0,
            cap_w,
            18.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(alpha),
        );
        painter.draw_text(
            &format_tokens(prov.today_tokens),
            ix + cap_w,
            foot_y + 6.0,
            iw - cap_w - 64.0,
            18.0,
            TextStyle::Caption,
            palette.text_secondary.with_alpha(alpha),
        );
        painter.draw_text(
            &format!("${:.2} ›", prov.today_cost_usd),
            ix + iw - 64.0,
            foot_y + 6.0,
            64.0,
            18.0,
            TextStyle::BodyRight,
            palette.text_primary.with_alpha(alpha),
        );
        // Row 2: 七日
        painter.draw_text(
            "七日",
            ix,
            foot_y + 25.0,
            cap_w,
            18.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(alpha),
        );
        painter.draw_text(
            &format_tokens(prov.week_tokens),
            ix + cap_w,
            foot_y + 25.0,
            iw - cap_w - 64.0,
            18.0,
            TextStyle::Caption,
            palette.text_secondary.with_alpha(alpha),
        );
        painter.draw_text(
            &format!("${:.2} ›", prov.week_cost_usd),
            ix + iw - 64.0,
            foot_y + 25.0,
            64.0,
            18.0,
            TextStyle::BodyRight,
            palette.text_primary.with_alpha(alpha),
        );
    }
}

fn draw_model_detail(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    prov: &glint_core::ProviderUsage,
    palette: &ThemePalette,
    alpha: f32,
) {
    let back = RectDip::new(area.x + 2.0, area.y + 4.0, 62.0, 24.0);
    painter.fill_round_rect(
        back.x,
        back.y,
        back.w,
        back.h,
        7.0,
        palette.pill_fill.with_alpha(palette.pill_fill.a * alpha),
    );
    painter.draw_icon(
        IconKind::Back,
        back.x + 6.0,
        back.y + 5.0,
        14.0,
        palette.text_primary.with_alpha(alpha),
    );
    painter.draw_text(
        "返回",
        back.x + 20.0,
        back.y,
        36.0,
        back.h,
        TextStyle::Caption,
        palette.text_primary.with_alpha(alpha),
    );
    painter.draw_text(
        &format!("{} · 30 日模型明细", prov.name),
        area.x + 76.0,
        area.y + 5.0,
        320.0,
        22.0,
        TextStyle::PageHeading,
        palette.text_primary.with_alpha(alpha),
    );
    painter.draw_text(
        &format!(
            "30 日总计：{} · ${:.2}",
            format_tokens(prov.month_tokens),
            prov.month_cost_usd
        ),
        area.x + area.w - 230.0,
        area.y + 6.0,
        226.0,
        20.0,
        TextStyle::CaptionRight,
        palette.text_secondary.with_alpha(alpha),
    );
    painter.draw_line(
        area.x,
        area.y + 34.0,
        area.x + area.w,
        area.y + 34.0,
        0.75,
        palette.card_border.with_alpha(0.75 * alpha),
    );

    if prov.top_models.is_empty() {
        painter.draw_text(
            "暂无按模型拆分的明细记录",
            area.x + 12.0,
            area.y + 64.0,
            area.w - 24.0,
            20.0,
            TextStyle::Body,
            palette.text_muted.with_alpha(alpha),
        );
    } else {
        let max_t = prov
            .top_models
            .iter()
            .map(|m| m.tokens)
            .max()
            .unwrap_or(1)
            .max(1) as f32;
        for (i, row) in prov.top_models.iter().take(5).enumerate() {
            let y = area.y + 44.0 + i as f32 * 40.0;
            painter.draw_text(
                &row.model,
                area.x + 4.0,
                y,
                320.0,
                18.0,
                TextStyle::BodyBold,
                palette.text_primary.with_alpha(alpha),
            );
            painter.draw_text(
                &format!("{} tokens · ${:.2}", format_tokens(row.tokens), row.cost_usd),
                area.x + area.w - 220.0,
                y,
                216.0,
                18.0,
                TextStyle::CaptionRight,
                palette.text_secondary.with_alpha(alpha),
            );
            let bw = area.w - 8.0;
            painter.fill_round_rect(
                area.x + 4.0,
                y + 22.0,
                bw,
                6.0,
                3.0,
                palette.track.with_alpha(palette.track.a * alpha),
            );
            painter.fill_round_rect(
                area.x + 4.0,
                y + 22.0,
                (bw * (row.tokens as f32 / max_t)).max(6.0),
                6.0,
                3.0,
                Color4::new(prov.color.r, prov.color.g, prov.color.b, 0.92 * alpha),
            );
        }
    }
}

pub fn hit_test(
    area: RectDip,
    x: f32,
    y: f32,
    snap: &UsageSnapshot,
    ui: &UiViewState,
) -> UiAction {
    if ui.usage_detail_idx.is_some() {
        let back = RectDip::new(area.x + 2.0, area.y + 4.0, 62.0, 24.0);
        if back.contains(x, y) {
            return UiAction::SelectUsageDetail(None);
        }
        return UiAction::None;
    }

    let count = snap.providers.len().min(4);
    if count == 0 {
        return UiAction::None;
    }
    let col_w = area.w / count as f32;
    for i in 0..count {
        let r = RectDip::new(area.x + i as f32 * col_w, area.y, col_w, area.h);
        if r.contains(x, y) {
            return UiAction::SelectUsageDetail(Some(i));
        }
    }
    UiAction::None
}
