use glint_core::{AgentSnapshot, ThemePalette};
use glint_render::{TextStyle, UiPainter};

use crate::state::RectDip;

/// Agent Workbench view: independent circular glass droplets + real-time session list.
pub fn draw(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    snap: &AgentSnapshot,
    palette: &ThemePalette,
    time_sec: f32,
    alpha: f32,
) {
    if snap.sessions.is_empty() {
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
        painter.draw_droplet(
            area.x + 42.0,
            area.y + area.h * 0.5,
            20.0,
            palette.antigravity,
            (time_sec * 2.0).sin() * 0.5 + 0.5,
            alpha,
        );
        painter.draw_text(
            "暂未检测到运行中的 Agent 会话",
            area.x + 76.0,
            area.y + area.h * 0.5 - 20.0,
            area.w - 92.0,
            20.0,
            TextStyle::Body,
            palette.text_primary.with_alpha(palette.text_primary.a * alpha),
        );
        painter.draw_text(
            "自动监听 Claude Code / Codex / Antigravity，活跃时在胶囊右侧以独立圆形水滴球呈现",
            area.x + 76.0,
            area.y + area.h * 0.5 + 4.0,
            area.w - 92.0,
            18.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );
        return;
    }

    let gap = 8.0;
    let row_h = 48.0;
    let max_rows = (((area.h + gap) / (row_h + gap)).floor().max(1.0)) as usize;

    for (i, s) in snap.sessions.iter().take(max_rows).enumerate() {
        let r = RectDip::new(area.x, area.y + i as f32 * (row_h + gap), area.w, row_h);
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

        let accent = s.phase.accent_override(s.provider);
        let pulse = if s.phase.is_active() {
            (time_sec * 3.4 + i as f32 * 1.1).sin() * 0.5 + 0.5
        } else {
            0.15
        };
        let cx = r.x + 26.0;
        let cy = r.y + r.h * 0.5;
        painter.draw_droplet(cx, cy, 15.0, accent, pulse, alpha);
        painter.draw_text(
            s.provider.glyph(),
            cx - 12.0,
            cy - 10.0,
            24.0,
            20.0,
            TextStyle::TabLabel,
            palette.text_primary.with_alpha(alpha),
        );

        painter.draw_text(
            &s.title,
            r.x + 52.0,
            r.y + 7.0,
            r.w - 150.0,
            18.0,
            TextStyle::Body,
            palette.text_primary.with_alpha(palette.text_primary.a * alpha),
        );
        painter.draw_text(
            &format!("{} · {}", s.provider.name(), s.directory),
            r.x + 52.0,
            r.y + 26.0,
            r.w - 150.0,
            16.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );

        let badge = RectDip::new(r.x + r.w - 84.0, r.y + 13.0, 72.0, 22.0);
        painter.fill_round_rect(
            badge.x,
            badge.y,
            badge.w,
            badge.h,
            11.0,
            accent.with_alpha(0.22 * alpha),
        );
        painter.draw_text(
            s.phase.label(),
            badge.x,
            badge.y,
            badge.w,
            badge.h,
            TextStyle::CaptionCenter,
            palette.text_primary.with_alpha(alpha),
        );
    }
}
