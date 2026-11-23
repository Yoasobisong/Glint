use glint_core::ThemePalette;
use glint_render::{IconKind, TextStyle, UiPainter};

use crate::state::RectDip;

/// Clean blank Assistant shell per user spec:
/// Does NOT copy the old BrimDeck chat page; reserves shortcut launch flow & deepseek-voice slot.
pub fn draw(painter: &mut UiPainter<'_>, area: RectDip, palette: &ThemePalette, alpha: f32) {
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

    let cx = area.x + area.w * 0.5;
    let cy = area.y + area.h * 0.38;
    painter.draw_icon(
        IconKind::Assistant,
        cx - 14.0,
        cy - 14.0,
        28.0,
        palette.accent.with_alpha(0.85 * alpha),
    );
    painter.draw_text(
        "小助手（全新重写占位）",
        area.x + 20.0,
        cy + 20.0,
        area.w - 40.0,
        22.0,
        TextStyle::TabLabel,
        palette.text_primary.with_alpha(palette.text_primary.a * alpha),
    );
    painter.draw_text(
        "功能留空待重新设计 · 已预留全局快捷键 (Alt+A) 与 deepseek-voice 语音接口",
        area.x + 20.0,
        cy + 44.0,
        area.w - 40.0,
        18.0,
        TextStyle::CaptionCenter,
        palette.text_muted.with_alpha(palette.text_muted.a * alpha),
    );
}
