use glint_core::{AgentPhase, AgentProvider, AgentSession, AgentSnapshot, Color4, ThemePalette};
use glint_render::{IconKind, TextStyle, UiPainter};

use crate::state::{AgentFilter, RectDip, UiAction, UiViewState};

const RECENT_PER_PAGE: usize = 6;

fn format_duration(sec: u64) -> String {
    let m = sec / 60;
    let s = sec % 60;
    if m >= 60 {
        format!("{}:{:02}:{:02}", m / 60, m % 60, s)
    } else {
        format!("{}:{:02}", m, s)
    }
}

fn format_age(sec: u64) -> String {
    if sec < 60 {
        "刚刚".to_string()
    } else if sec < 3600 {
        format!("{} 分钟前", sec / 60)
    } else {
        format!("{} 小时前", sec / 3600)
    }
}

fn filtered_sessions<'a>(snap: &'a AgentSnapshot, ui: &UiViewState) -> Vec<(usize, &'a AgentSession)> {
    snap.sessions
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            if let Some(pf) = ui.agent_provider_filter {
                if s.provider != pf {
                    return false;
                }
            }
            match ui.agent_filter {
                AgentFilter::All => true,
                AgentFilter::Active => s.phase.is_active(),
                AgentFilter::Ended => !s.phase.is_active(),
            }
        })
        .collect()
}

/// 1:1 BrimDeck Agent Workbench (AgentWorkbenchView.cs + AgentTaskRow.cs / media_1795409193142_185a9743.png):
/// - Sub-toolbar: [Agent] pill + filter chips (全部 N / 进行中 M / K 已结束) + provider icons + mark-all-read ✓✓
/// - 2-column active task cards (60 DIP) with living liquid orb, duration, model
/// - 2-column paginated "最近记录 N · M 条未读" compact rows (29 DIP)
#[allow(clippy::too_many_arguments)]
pub fn draw(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    snap: &AgentSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
    is_glass: bool,
    is_light: bool,
    time_sec: f32,
    alpha: f32,
) {
    let total_all = snap.sessions.len();
    let total_active = snap.sessions.iter().filter(|s| s.phase.is_active()).count();
    let total_ended = total_all.saturating_sub(total_active);

    // ==================== SUB-TOOLBAR (exact media_1795409193142_185a9743.png) ====================
    let bar_h = 26.0;
    let y0 = area.y + 2.0;

    // [Agent] badge pill (low-contrast dark surface matching BrimDeck, never white blob!)
    let badge_r = RectDip::new(area.x, y0, 52.0, bar_h);
    painter.draw_glass_tile(
        badge_r.x,
        badge_r.y,
        badge_r.w,
        badge_r.h,
        8.0,
        is_glass,
        is_light,
        false,
        alpha,
    );
    painter.draw_text("Agent", badge_r.x, badge_r.y, badge_r.w, badge_r.h, TextStyle::CaptionCenter, palette.text_primary.with_alpha(alpha));

    // Filter chips: 全部 N | 进行中 M | K 已结束
    let chip_all = RectDip::new(area.x + 62.0, y0, 54.0, bar_h);
    let chip_act = RectDip::new(area.x + 120.0, y0, 62.0, bar_h);
    let chip_end = RectDip::new(area.x + 186.0, y0, 64.0, bar_h);
    let chips = [
        (AgentFilter::All, chip_all, format!("全部 {total_all}")),
        (AgentFilter::Active, chip_act, format!("进行中 {total_active}")),
        (AgentFilter::Ended, chip_end, format!("{total_ended} 已结束")),
    ];
    for (f, r, label) in chips {
        let on = ui.agent_filter == f;
        let hov = ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));
        if on {
            painter.fill_round_rect(r.x, r.y, r.w, r.h, 13.0, palette.pill_fill.with_alpha(palette.pill_fill.a * alpha));
        } else if hov {
            painter.fill_round_rect(r.x, r.y, r.w, r.h, 13.0, palette.card_hover.with_alpha(palette.card_hover.a * alpha));
        }
        painter.draw_text(
            &label,
            r.x,
            r.y,
            r.w,
            r.h,
            TextStyle::CaptionCenter,
            if on {
                palette.text_primary.with_alpha(alpha)
            } else {
                palette.text_secondary.with_alpha(alpha)
            },
        );
    }

    // Right-side source filter vector icons (Codex <>, Claude *, Antigravity orbit) + Mark All Read ✓✓
    let mark_r = RectDip::new(area.x + area.w - 26.0, y0, 24.0, bar_h);
    let provs = [
        (AgentProvider::Codex, IconKind::ProviderCodex, area.x + area.w - 112.0),
        (AgentProvider::Claude, IconKind::ProviderClaude, area.x + area.w - 84.0),
        (AgentProvider::Antigravity, IconKind::ProviderAntigravity, area.x + area.w - 56.0),
    ];
    for (prov, icon, px) in provs {
        let pr = RectDip::new(px, y0, 24.0, bar_h);
        let active = ui.agent_provider_filter == Some(prov);
        let dimmed = ui.agent_provider_filter.is_some() && !active;
        let hov = ui.hovered_pt.is_some_and(|(x, y)| pr.contains(x, y));
        if active || hov {
            painter.fill_round_rect(pr.x, pr.y, pr.w, pr.h, 6.0, palette.pill_fill.with_alpha((if active { 0.9 } else { 0.45 }) * alpha));
        }
        let col = prov.accent().with_alpha((if dimmed { 0.30 } else { 0.96 }) * alpha);
        painter.draw_icon(icon, pr.x + 4.5, pr.y + 5.5, 15.0, col);
    }
    if ui.hovered_pt.is_some_and(|(x, y)| mark_r.contains(x, y)) {
        painter.fill_round_rect(mark_r.x, mark_r.y, mark_r.w, mark_r.h, 6.0, palette.card_hover.with_alpha(palette.card_hover.a * alpha));
    }
    painter.draw_icon(
        IconKind::CheckDouble,
        mark_r.x + 5.0,
        mark_r.y + 6.0,
        14.0,
        palette.text_secondary.with_alpha(alpha),
    );

    // ==================== BODY: ACTIVE 2-COL CARDS + RECENT 2-COL PAGED ROWS ====================
    let filtered = filtered_sessions(snap, ui);
    let body_y = y0 + bar_h + 12.0;

    if filtered.is_empty() {
        painter.draw_glass_tile(area.x, body_y, area.w, area.h - (body_y - area.y), 12.0, is_glass, is_light, false, alpha);
        painter.draw_droplet(
            area.x + 42.0,
            body_y + (area.h - (body_y - area.y)) * 0.5,
            18.0,
            palette.antigravity,
            (time_sec * 2.0).sin() * 0.5 + 0.5,
            alpha,
        );
        painter.draw_text(
            "当前筛选下暂无 Agent 会话",
            area.x + 74.0,
            body_y + (area.h - (body_y - area.y)) * 0.5 - 16.0,
            area.w - 90.0,
            20.0,
            TextStyle::BodyBold,
            palette.text_primary.with_alpha(alpha),
        );
        painter.draw_text(
            "自动监听 Claude Code / Codex / Antigravity，活跃任务将在胶囊与展开面板右侧以独立圆形水滴球呈现",
            area.x + 74.0,
            body_y + (area.h - (body_y - area.y)) * 0.5 + 6.0,
            area.w - 90.0,
            16.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(alpha),
        );
        return;
    }

    let active_list: Vec<_> = filtered.iter().copied().filter(|(_, s)| s.phase.is_active()).collect();
    let recent_list: Vec<_> = filtered.iter().copied().filter(|(_, s)| !s.phase.is_active()).collect();

    let mut cur_y = body_y;
    let col_gap = 10.0;
    let col_w = (area.w - col_gap) * 0.5;

    // 1. Active 2-column cards (height 60 DIP)
    if !active_list.is_empty() {
        let card_h = 60.0;
        let max_cards = if recent_list.is_empty() { 6 } else { 2 };
        for (slot, &(_, s)) in active_list.iter().take(max_cards).enumerate() {
            let col = slot % 2;
            let row = slot / 2;
            let r = RectDip::new(
                area.x + col as f32 * (col_w + col_gap),
                cur_y + row as f32 * (card_h + 8.0),
                col_w,
                card_h,
            );
            let hovered = ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));
            let needs_attn = s.phase == AgentPhase::Approval;
            let accent = s.phase.accent_override(s.provider);

            if needs_attn {
                painter.fill_round_rect(r.x, r.y, r.w, r.h, 12.0, accent.with_alpha(0.14 * alpha));
                painter.stroke_round_rect(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, 11.5, 1.0, accent.with_alpha(0.45 * alpha));
            } else {
                painter.draw_glass_tile(r.x, r.y, r.w, r.h, 12.0, is_glass, is_light, hovered, alpha);
            }

            let pulse = (time_sec * 3.4 + slot as f32 * 1.1).sin() * 0.5 + 0.5;
            let cx = r.x + 25.0;
            let cy = r.y + r.h * 0.5;
            painter.draw_droplet(cx, cy, 14.5, accent, pulse, alpha);
            painter.draw_text(
                s.provider.glyph(),
                cx - 10.0,
                cy - 9.0,
                20.0,
                18.0,
                TextStyle::CaptionCenter,
                Color4::new(1.0, 1.0, 1.0, alpha),
            );

            painter.draw_text(
                &s.title,
                r.x + 48.0,
                r.y + 10.0,
                (r.w - 132.0).max(60.0),
                18.0,
                TextStyle::BodyBold,
                palette.text_primary.with_alpha(alpha),
            );
            painter.draw_text(
                &format!("{} · {}", s.directory, s.phase.label()),
                r.x + 48.0,
                r.y + 32.0,
                (r.w - 132.0).max(60.0),
                16.0,
                TextStyle::Caption,
                if needs_attn {
                    accent.with_alpha(alpha)
                } else {
                    palette.text_secondary.with_alpha(alpha)
                },
            );

            if hovered {
                let copy_r = RectDip::new(r.x + r.w - 58.0, r.y + 8.0, 46.0, 20.0);
                painter.fill_round_rect(copy_r.x, copy_r.y, copy_r.w, copy_r.h, 5.0, palette.pill_fill.with_alpha(palette.pill_fill.a * alpha));
                painter.draw_text(
                    "复制命令",
                    copy_r.x,
                    copy_r.y,
                    copy_r.w,
                    copy_r.h,
                    TextStyle::MicroCenter,
                    palette.text_primary.with_alpha(alpha),
                );
            } else {
                painter.draw_text(
                    &format_duration(s.duration_sec),
                    r.x + r.w - 78.0,
                    r.y + 10.0,
                    66.0,
                    18.0,
                    TextStyle::BodyRight,
                    palette.text_primary.with_alpha(alpha),
                );
            }
            painter.draw_text(
                &s.model,
                r.x + r.w - 86.0,
                r.y + 32.0,
                74.0,
                16.0,
                TextStyle::MicroRight,
                s.provider.accent().with_alpha(alpha),
            );
        }
        let used_rows = active_list.len().min(max_cards).div_ceil(2);
        cur_y += used_rows as f32 * (card_h + 8.0) + 6.0;
    }

    // 2. Recently ended 2-column compact rows ("最近记录 N · M 条未读" + pagination)
    if !recent_list.is_empty() {
        let unread_count = recent_list
            .iter()
            .filter(|(_, s)| s.updated_epoch_sec > ui.agents_read_before_epoch)
            .count();
        let header_lbl = if unread_count > 0 {
            format!("最近记录 {} · {} 条未读", recent_list.len(), unread_count)
        } else {
            format!("最近记录 {}", recent_list.len())
        };
        painter.draw_text(
            &header_lbl,
            area.x + 2.0,
            cur_y,
            240.0,
            18.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(alpha),
        );

        let total_pages = recent_list.len().div_ceil(RECENT_PER_PAGE).max(1);
        let page = ui.agent_recent_page.min(total_pages - 1);
        if total_pages > 1 {
            let prev_r = RectDip::new(area.x + area.w - 116.0, cur_y, 38.0, 18.0);
            let next_r = RectDip::new(area.x + area.w - 38.0, cur_y, 38.0, 18.0);
            painter.draw_text(
                "上一页",
                prev_r.x,
                prev_r.y,
                prev_r.w,
                prev_r.h,
                TextStyle::MicroCenter,
                if page > 0 {
                    palette.text_secondary.with_alpha(alpha)
                } else {
                    palette.text_muted.with_alpha(0.45 * alpha)
                },
            );
            painter.draw_text(
                &format!("{} / {}", page + 1, total_pages),
                prev_r.x + prev_r.w,
                cur_y,
                40.0,
                18.0,
                TextStyle::MicroCenter,
                palette.text_muted.with_alpha(alpha),
            );
            painter.draw_text(
                "下一页",
                next_r.x,
                next_r.y,
                next_r.w,
                next_r.h,
                TextStyle::MicroCenter,
                if page + 1 < total_pages {
                    palette.text_secondary.with_alpha(alpha)
                } else {
                    palette.text_muted.with_alpha(0.45 * alpha)
                },
            );
        }

        cur_y += 24.0;
        let row_h = 30.0;
        let start = page * RECENT_PER_PAGE;
        for (slot, &(_, s)) in recent_list.iter().skip(start).take(RECENT_PER_PAGE).enumerate() {
            let col = slot % 2;
            let row = slot / 2;
            let r = RectDip::new(
                area.x + col as f32 * (col_w + col_gap),
                cur_y + row as f32 * (row_h + 4.0),
                col_w,
                row_h,
            );
            if r.y + r.h > area.y + area.h + 2.0 {
                break;
            }
            let hovered = ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));
            if hovered {
                painter.fill_round_rect(r.x, r.y, r.w, r.h, 8.0, palette.card_hover.with_alpha(palette.card_hover.a * alpha));
            }
            let unread = s.updated_epoch_sec > ui.agents_read_before_epoch;
            let badge_col = if unread {
                s.provider.accent()
            } else {
                palette.track
            };
            painter.fill_circle(r.x + 15.0, r.y + r.h * 0.5, 8.5, badge_col.with_alpha(0.88 * alpha));
            painter.draw_text(
                s.provider.glyph(),
                r.x + 7.0,
                r.y + r.h * 0.5 - 7.0,
                16.0,
                14.0,
                TextStyle::MicroCenter,
                Color4::new(0.08, 0.09, 0.12, alpha),
            );
            painter.draw_text(
                &s.title,
                r.x + 31.0,
                r.y,
                (r.w - 154.0).max(50.0),
                r.h,
                if unread { TextStyle::BodyBold } else { TextStyle::Body },
                if unread {
                    palette.text_primary.with_alpha(alpha)
                } else {
                    palette.text_secondary.with_alpha(alpha)
                },
            );
            if hovered {
                let copy_r = RectDip::new(r.x + r.w - 54.0, r.y + 5.0, 48.0, 20.0);
                painter.fill_round_rect(copy_r.x, copy_r.y, copy_r.w, copy_r.h, 5.0, palette.pill_fill.with_alpha(palette.pill_fill.a * alpha));
                painter.draw_text(
                    "恢复命令",
                    copy_r.x,
                    copy_r.y,
                    copy_r.w,
                    copy_r.h,
                    TextStyle::MicroCenter,
                    palette.text_primary.with_alpha(alpha),
                );
            } else {
                let time_s = format!("{} · 用时 {}", format_age(s.age_sec), format_duration(s.duration_sec));
                painter.draw_text(
                    &time_s,
                    r.x + r.w - 120.0,
                    r.y,
                    114.0,
                    r.h,
                    TextStyle::MicroRight,
                    palette.text_muted.with_alpha(alpha),
                );
            }
        }
    }
}

pub fn hit_test(
    area: RectDip,
    x: f32,
    y: f32,
    snap: &AgentSnapshot,
    ui: &UiViewState,
) -> UiAction {
    let bar_h = 26.0;
    let y0 = area.y + 2.0;

    let chip_all = RectDip::new(area.x + 62.0, y0, 54.0, bar_h);
    let chip_act = RectDip::new(area.x + 120.0, y0, 62.0, bar_h);
    let chip_end = RectDip::new(area.x + 186.0, y0, 64.0, bar_h);
    if chip_all.contains(x, y) {
        return UiAction::SetAgentFilter(AgentFilter::All);
    }
    if chip_act.contains(x, y) {
        return UiAction::SetAgentFilter(AgentFilter::Active);
    }
    if chip_end.contains(x, y) {
        return UiAction::SetAgentFilter(AgentFilter::Ended);
    }

    let provs = [
        (AgentProvider::Codex, area.x + area.w - 112.0),
        (AgentProvider::Claude, area.x + area.w - 84.0),
        (AgentProvider::Antigravity, area.x + area.w - 56.0),
    ];
    for (prov, px) in provs {
        if RectDip::new(px, y0, 24.0, bar_h).contains(x, y) {
            return UiAction::ToggleAgentProvider(prov);
        }
    }
    if RectDip::new(area.x + area.w - 26.0, y0, 24.0, bar_h).contains(x, y) {
        return UiAction::MarkAllAgentsRead;
    }

    // Active / Recent clicks + pager
    let filtered = filtered_sessions(snap, ui);
    let active_list: Vec<_> = filtered.iter().copied().filter(|(_, s)| s.phase.is_active()).collect();
    let recent_list: Vec<_> = filtered.iter().copied().filter(|(_, s)| !s.phase.is_active()).collect();

    let mut cur_y = y0 + bar_h + 12.0;
    let col_gap = 10.0;
    let col_w = (area.w - col_gap) * 0.5;

    if !active_list.is_empty() {
        let card_h = 60.0;
        let max_cards = if recent_list.is_empty() { 6 } else { 2 };
        for (slot, &(orig_idx, _)) in active_list.iter().take(max_cards).enumerate() {
            let col = slot % 2;
            let row = slot / 2;
            let r = RectDip::new(
                area.x + col as f32 * (col_w + col_gap),
                cur_y + row as f32 * (card_h + 8.0),
                col_w,
                card_h,
            );
            if r.contains(x, y) {
                let copy_r = RectDip::new(r.x + r.w - 58.0, r.y + 8.0, 46.0, 20.0);
                if copy_r.contains(x, y) {
                    return UiAction::CopyAgentResume(orig_idx);
                }
                return UiAction::ActivateAgentWindow(orig_idx);
            }
        }
        let used_rows = active_list.len().min(max_cards).div_ceil(2);
        cur_y += used_rows as f32 * (card_h + 8.0) + 6.0;
    }

    if !recent_list.is_empty() {
        let total_pages = recent_list.len().div_ceil(RECENT_PER_PAGE).max(1);
        let page = ui.agent_recent_page.min(total_pages - 1);
        if total_pages > 1 {
            let prev_r = RectDip::new(area.x + area.w - 116.0, cur_y, 38.0, 18.0);
            let next_r = RectDip::new(area.x + area.w - 38.0, cur_y, 38.0, 18.0);
            if prev_r.contains(x, y) {
                return UiAction::AgentPrevPage;
            }
            if next_r.contains(x, y) {
                return UiAction::AgentNextPage;
            }
        }
        cur_y += 24.0;
        let row_h = 30.0;
        let start = page * RECENT_PER_PAGE;
        for (slot, &(orig_idx, _)) in recent_list.iter().skip(start).take(RECENT_PER_PAGE).enumerate() {
            let col = slot % 2;
            let row = slot / 2;
            let r = RectDip::new(
                area.x + col as f32 * (col_w + col_gap),
                cur_y + row as f32 * (row_h + 4.0),
                col_w,
                row_h,
            );
            if r.contains(x, y) {
                let copy_r = RectDip::new(r.x + r.w - 54.0, r.y + 5.0, 48.0, 20.0);
                if copy_r.contains(x, y) {
                    return UiAction::CopyAgentResume(orig_idx);
                }
                return UiAction::ActivateAgentWindow(orig_idx);
            }
        }
    }

    UiAction::None
}
