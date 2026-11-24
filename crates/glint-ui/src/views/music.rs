use glint_core::{AudioSnapshot, Color4, ThemePalette};
use glint_render::{IconKind, TextStyle, UiPainter};

use crate::state::{RectDip, UiAction};

/// Music expanded page (retained in settings, disabled by default).
pub fn draw(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    audio: &AudioSnapshot,
    wave_color: Color4,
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

    // Album visual tile (real SMTC thumbnail when available)
    let art = RectDip::new(area.x + 16.0, area.y + 18.0, 96.0, 96.0);
    if let Some(bgra) = audio.cover_bgra.as_deref()
        && audio.cover_w > 0
        && audio.cover_h > 0
    {
        painter.draw_bgra_bitmap(
            art.x,
            art.y,
            art.w,
            art.h,
            16.0,
            audio.cover_w,
            audio.cover_h,
            bgra,
            alpha,
        );
    } else {
        painter.fill_round_rect(
            art.x,
            art.y,
            art.w,
            art.h,
            16.0,
            wave_color.with_alpha(0.24 * alpha),
        );
        painter.draw_icon(
            IconKind::Music,
            art.x + 30.0,
            art.y + 30.0,
            36.0,
            wave_color.with_alpha(0.95 * alpha),
        );
    }

    let tx = art.x + art.w + 18.0;
    let tw = area.x + area.w - tx - 16.0;
    painter.draw_text(
        &audio.title,
        tx,
        area.y + 22.0,
        tw,
        24.0,
        TextStyle::PageHeading,
        palette.text_primary.with_alpha(palette.text_primary.a * alpha),
    );
    painter.draw_text(
        &format!("{} · {}", audio.artist, audio.source_app),
        tx,
        area.y + 48.0,
        tw,
        18.0,
        TextStyle::Caption,
        palette.text_muted.with_alpha(palette.text_muted.a * alpha),
    );

    // Transport buttons (Prev / Play-Pause / Next)
    let by = area.y + 80.0;
    let btns = [
        (RectDip::new(tx, by, 34.0, 34.0), IconKind::Prev),
        (
            RectDip::new(tx + 44.0, by, 38.0, 34.0),
            if audio.playing {
                IconKind::Pause
            } else {
                IconKind::Play
            },
        ),
        (RectDip::new(tx + 92.0, by, 34.0, 34.0), IconKind::Next),
    ];
    for (r, ic) in btns {
        painter.fill_round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            10.0,
            palette.pill_fill.with_alpha(palette.pill_fill.a * alpha),
        );
        painter.draw_icon(
            ic,
            r.x + (r.w - 16.0) * 0.5,
            r.y + (r.h - 16.0) * 0.5,
            16.0,
            palette.text_primary.with_alpha(alpha),
        );
    }

    // Mini 6-band live level visualization
    let eq_x = tx + 150.0;
    let eq_y = by + 30.0;
    for (i, &lvl) in audio.levels.iter().enumerate() {
        let h = (4.0 + lvl * 24.0).clamp(4.0, 28.0);
        painter.fill_round_rect(
            eq_x + i as f32 * 9.0,
            eq_y - h,
            5.0,
            h,
            2.5,
            wave_color.with_alpha(0.85 * alpha),
        );
    }
}

pub fn hit_test(area: RectDip, x: f32, y: f32) -> UiAction {
    let tx = area.x + 16.0 + 96.0 + 18.0;
    let by = area.y + 80.0;
    if RectDip::new(tx, by, 34.0, 34.0).contains(x, y) {
        return UiAction::MediaPrev;
    }
    if RectDip::new(tx + 44.0, by, 38.0, 34.0).contains(x, y) {
        return UiAction::MediaPlayPause;
    }
    if RectDip::new(tx + 92.0, by, 34.0, 34.0).contains(x, y) {
        return UiAction::MediaNext;
    }
    UiAction::None
}
