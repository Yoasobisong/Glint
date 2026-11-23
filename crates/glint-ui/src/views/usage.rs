use glint_core::{ThemePalette, UsagePeriod, UsageSnapshot, format_tokens};
use glint_render::{IconKind, TextStyle, UiPainter};

use crate::state::{RectDip, UiAction, UiViewState};

/// BrimDeck AI Usage Dashboard (用量): Today/7d/30d switcher + 4-provider cards + click-to-model breakdown.
pub fn draw(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    snap: &UsageSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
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
            "正在扫描 Claude / Codex / Antigravity / Cursor 本地会话日志…",
            area.x + 16.0,
            area.y + 20.0,
            area.w - 32.0,
            24.0,
            TextStyle::Body,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );
        return;
    }

    // Detail model breakdown view when a provider card was clicked
    if let Some(idx) = ui.usage_detail_idx {
        if let Some(prov) = snap.providers.get(idx) {
            draw_model_detail(painter, area, prov, palette, alpha);
            return;
        }
    }

    // Top summary bar with clickable period switcher (今日 / 近 7 日 / 近 30 日)
    let period_btn = RectDip::new(area.x + area.w - 86.0, area.y, 86.0, 22.0);
    let total_tok = match ui.usage_period {
        UsagePeriod::Today => snap.total_today_tokens,
        UsagePeriod::Week => snap.total_week_tokens,
        UsagePeriod::Month => snap.total_month_tokens,
    };
    painter.draw_text(
        &format!(
            "{}合计：{} tokens · 点击任意卡片查看模型明细",
            ui.usage_period.label(),
            format_tokens(total_tok)
        ),
        area.x + 4.0,
        area.y,
        area.w - 100.0,
        22.0,
        TextStyle::Caption,
        palette.text_muted.with_alpha(palette.text_muted.a * alpha),
    );
    painter.fill_round_rect(
        period_btn.x,
        period_btn.y,
        period_btn.w,
        period_btn.h,
        7.0,
        palette.pill_fill.with_alpha(palette.pill_fill.a * alpha),
    );
    painter.draw_text(
        &format!("{} ▾", ui.usage_period.label()),
        period_btn.x,
        period_btn.y,
        period_btn.w,
        period_btn.h,
        TextStyle::CaptionCenter,
        palette.text_primary.with_alpha(alpha),
    );

    let cards = RectDip::new(area.x, area.y + 28.0, area.w, (area.h - 28.0).max(40.0));
    let gap = 10.0;
    let count = snap.providers.len().min(4);
    let col_w = (cards.w - gap * (count - 1) as f32) / count as f32;

    for (i, prov) in snap.providers.iter().take(count).enumerate() {
        let r = RectDip::new(cards.x + i as f32 * (col_w + gap), cards.y, col_w, cards.h);
        let hovered = ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));
        let fill = if hovered {
            palette.card_hover
        } else {
            palette.card_fill
        };
        painter.fill_round_rect(r.x, r.y, r.w, r.h, 14.0, fill.with_alpha(fill.a * alpha));
        painter.stroke_round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            14.0,
            0.85,
            palette.card_border.with_alpha(palette.card_border.a * alpha),
        );

        painter.fill_circle(r.x + 15.0, r.y + 18.0, 4.5, prov.color.with_alpha(alpha));
        painter.draw_text(
            &prov.name,
            r.x + 25.0,
            r.y + 8.0,
            r.w - 32.0,
            20.0,
            TextStyle::PageHeading,
            palette.text_primary.with_alpha(palette.text_primary.a * alpha),
        );
        painter.draw_text(
            &prov.status_label,
            r.x + 12.0,
            r.y + 30.0,
            r.w - 24.0,
            16.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );

        let (shown_tok, shown_cost) = match ui.usage_period {
            UsagePeriod::Today => (prov.today_tokens, prov.today_cost_usd),
            UsagePeriod::Week => (prov.week_tokens, prov.week_cost_usd),
            UsagePeriod::Month => (prov.month_tokens, prov.month_cost_usd),
        };
        painter.draw_text(
            &format_tokens(shown_tok),
            r.x + 12.0,
            r.y + 54.0,
            r.w - 24.0,
            26.0,
            TextStyle::MetricBig,
            palette.text_primary.with_alpha(palette.text_primary.a * alpha),
        );
        painter.draw_text(
            &format!("约 ${:.2}", shown_cost),
            r.x + 12.0,
            r.y + 84.0,
            r.w - 24.0,
            16.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );

        let bar_y = r.y + 106.0;
        let bar_w = r.w - 24.0;
        painter.fill_round_rect(
            r.x + 12.0,
            bar_y,
            bar_w,
            5.0,
            2.5,
            palette.track.with_alpha(palette.track.a * alpha),
        );
        let frac = prov.quota_fraction.unwrap_or(0.0);
        if frac > 0.005 {
            painter.fill_round_rect(
                r.x + 12.0,
                bar_y,
                (bar_w * frac).max(5.0),
                5.0,
                2.5,
                prov.color.with_alpha(0.92 * alpha),
            );
        }

        let foot_y = r.y + r.h - 52.0;
        painter.draw_line(
            r.x + 12.0,
            foot_y,
            r.x + r.w - 12.0,
            foot_y,
            0.7,
            palette.card_border.with_alpha(palette.card_border.a * alpha),
        );
        painter.draw_text(
            "今日",
            r.x + 12.0,
            foot_y + 6.0,
            34.0,
            18.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );
        painter.draw_text(
            &format!("{} · ${:.2}", format_tokens(prov.today_tokens), prov.today_cost_usd),
            r.x + 46.0,
            foot_y + 6.0,
            r.w - 58.0,
            18.0,
            TextStyle::CaptionRight,
            palette.text_secondary.with_alpha(palette.text_secondary.a * alpha),
        );
        painter.draw_text(
            "七日",
            r.x + 12.0,
            foot_y + 26.0,
            34.0,
            18.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );
        painter.draw_text(
            &format!("{} · ${:.2}", format_tokens(prov.week_tokens), prov.week_cost_usd),
            r.x + 46.0,
            foot_y + 26.0,
            r.w - 58.0,
            18.0,
            TextStyle::CaptionRight,
            palette.text_primary.with_alpha(palette.text_primary.a * alpha),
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
    painter.fill_round_rect(
        area.x,
        area.y,
        area.w,
        area.h,
        14.0,
        palette.card_fill.with_alpha(palette.card_fill.a * alpha),
    );
    painter.stroke_round_rect(
        area.x,
        area.y,
        area.w,
        area.h,
        14.0,
        0.85,
        palette.card_border.with_alpha(palette.card_border.a * alpha),
    );
    let back = RectDip::new(area.x + 12.0, area.y + 10.0, 62.0, 24.0);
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
        area.x + 86.0,
        area.y + 12.0,
        320.0,
        20.0,
        TextStyle::PageHeading,
        palette.text_primary.with_alpha(alpha),
    );
    painter.draw_text(
        &format!(
            "30 日总计：{} · ${:.2}",
            format_tokens(prov.month_tokens),
            prov.month_cost_usd
        ),
        area.x + area.w - 220.0,
        area.y + 12.0,
        204.0,
        20.0,
        TextStyle::CaptionRight,
        palette.text_secondary.with_alpha(alpha),
    );

    if prov.top_models.is_empty() {
        painter.draw_text(
            "暂无按模型拆分的明细记录",
            area.x + 16.0,
            area.y + 58.0,
            area.w - 32.0,
            20.0,
            TextStyle::Body,
            palette.text_muted.with_alpha(alpha),
        );
    } else {
        let max_t = prov.top_models.iter().map(|m| m.tokens).max().unwrap_or(1).max(1) as f32;
        for (i, row) in prov.top_models.iter().take(4).enumerate() {
            let y = area.y + 50.0 + i as f32 * 44.0;
            painter.draw_text(
                &row.model,
                area.x + 16.0,
                y,
                280.0,
                18.0,
                TextStyle::Body,
                palette.text_primary.with_alpha(alpha),
            );
            painter.draw_text(
                &format!("{} tokens · ${:.2}", format_tokens(row.tokens), row.cost_usd),
                area.x + area.w - 220.0,
                y,
                204.0,
                18.0,
                TextStyle::CaptionRight,
                palette.text_secondary.with_alpha(alpha),
            );
            let bw = area.w - 32.0;
            painter.fill_round_rect(
                area.x + 16.0,
                y + 22.0,
                bw,
                7.0,
                3.5,
                palette.track.with_alpha(palette.track.a * alpha),
            );
            painter.fill_round_rect(
                area.x + 16.0,
                y + 22.0,
                (bw * (row.tokens as f32 / max_t)).max(6.0),
                7.0,
                3.5,
                prov.color.with_alpha(0.92 * alpha),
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
        if RectDip::new(area.x + 12.0, area.y + 10.0, 62.0, 24.0).contains(x, y) {
            return UiAction::SelectUsageDetail(None);
        }
        return UiAction::None;
    }
    if RectDip::new(area.x + area.w - 86.0, area.y, 86.0, 22.0).contains(x, y) {
        return UiAction::CycleUsagePeriod;
    }
    let cards = RectDip::new(area.x, area.y + 28.0, area.w, (area.h - 28.0).max(40.0));
    let count = snap.providers.len().min(4);
    if count == 0 {
        return UiAction::None;
    }
    let gap = 10.0;
    let col_w = (cards.w - gap * (count - 1) as f32) / count as f32;
    for i in 0..count {
        let r = RectDip::new(cards.x + i as f32 * (col_w + gap), cards.y, col_w, cards.h);
        if r.contains(x, y) {
            return UiAction::SelectUsageDetail(Some(i));
        }
    }
    UiAction::None
}
