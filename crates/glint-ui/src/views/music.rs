//! Music page shares its geometry with hit testing. No equalizer or fabricated progress.
use crate::state::{RectDip, UiAction};
use glint_core::{AudioSnapshot, Color4, GlintConfig, ThemePalette};
use glint_render::{IconKind, TextAlign, TextStyle, UiPainter};
#[derive(Debug, Clone, Copy)]
pub struct MusicGeometry {
    pub cover: RectDip,
    pub text: RectDip,
    pub lyrics: RectDip,
    pub seek: RectDip,
    pub times: RectDip,
    pub prev: RectDip,
    pub play: RectDip,
    pub next: RectDip,
    pub mode: RectDip,
    pub source: RectDip,
    pub title_size: f32,
    pub artist_size: f32,
    pub lyric_size: f32,
    pub columns: bool,
    pub title_line: f32,
    pub artist_line: f32,
    pub lyric_line: f32,
    pub merge_title: bool,
    pub centered: bool,
    pub show_album: bool,
    pub divider: Option<RectDip>,
}
pub fn geometry(area: RectDip, cfg: &GlintConfig) -> MusicGeometry {
    geometry_with_timeline(area, cfg, true)
}
fn geometry_with_timeline(area: RectDip, cfg: &GlintConfig, timeline: bool) -> MusicGeometry {
    // Original presets: 440x140, 440x200, 760x300. The shared dock already removes its toolbar/margins.
    let height = area.h + 56.0;
    let width = area.w + 28.0;
    let by_height = if height <= 200.0 {
        (height - 140.0) / 60.0
    } else {
        1.0 + (height - 200.0) / 100.0
    };
    let d = by_height
        .clamp(0.0, 3.0)
        .min((1.0 + 2.0 * (width - 440.0) / 320.0).clamp(1.0, 3.0));
    let value = |v: [f32; 4]| {
        let i = (d as usize).min(2);
        v[i] + (v[i + 1] - v[i]) * (d - i as f32)
    };
    let whole = |v| value(v).round();
    let half = |v| (value(v) * 2.0).round() / 2.0;
    let gap = whole([18.0, 24.0, 30.0, 36.0]);
    let middle_gap = whole([4.0, 8.0, 12.0, 16.0]);
    let play_size = whole([24.0, 30.0, 38.0, 44.0]);
    let skip = whole([18.0, 22.0, 28.0, 32.0]);
    let title_line = whole([21.0, 25.0, 32.0, 40.0]);
    let artist_line = whole([16.0, 18.0, 21.0, 26.0]);
    let lyric_line = whole([16.0, 19.0, 23.0, 28.0]);
    let time_line = whole([12.0, 15.0, 16.0, 18.0]);
    let seek_h = whole([12.0, 16.0, 18.0, 20.0]);
    let control_y = area.y + area.h - play_size;
    let times_y = control_y - whole([2.0, 6.0, 8.0, 10.0]) - time_line;
    let bar_y = times_y - whole([6.0, 8.0, 8.0, 10.0]) * 0.5 - 2.0 - seek_h * 0.5;
    let upper =
        ((if timeline { bar_y } else { control_y }) - area.y - whole([6.0, 10.0, 14.0, 18.0]))
            .max(16.0);
    let columns = cfg.music_layout_split && (cfg.music_show_cover || cfg.music.show_lyrics);
    let mut cover = RectDip::new(area.x, area.y, 0.0, 0.0);
    let mut divider = None;
    let mut text = RectDip::new(area.x, area.y, area.w, upper);
    let mut lyrics = RectDip::new(area.x, area.y, area.w, 0.0);
    let merge_title;
    let mut centered = !cfg.music_show_cover && (cfg.music.centered || !cfg.music.show_lyrics);
    let mut show_album = false;
    if columns {
        let info = if cfg.music.show_lyrics {
            (area.w * 0.36)
                .round()
                .clamp(120.0, 480.0)
                .min((area.w - 2.0 * gap - 65.0).max(100.0))
        } else {
            area.w
        };
        text.w = info;
        centered = true;
        if cfg.music.show_lyrics {
            let lx = area.x + info + 2.0 * gap + 1.0;
            lyrics = RectDip::new(lx, area.y, (area.x + area.w - lx).max(1.0), upper);
            divider = Some(RectDip::new(area.x + info + gap, area.y, 1.0, upper));
        }
        show_album = title_line + 2.0 * artist_line <= upper;
        if cfg.music_show_cover {
            let widest = upper.min(info);
            let above = (upper - title_line - artist_line - middle_gap)
                .min(widest)
                .floor();
            let wanted = (upper * 0.45).round().min(widest).max(24.0);
            if above >= wanted {
                show_album =
                    (upper - title_line - 2.0 * artist_line - middle_gap).min(widest) >= wanted;
                let size = (upper
                    - title_line
                    - artist_line * (if show_album { 2.0 } else { 1.0 })
                    - middle_gap)
                    .min(widest)
                    .floor();
                cover = RectDip::new(area.x + (info - size) * 0.5, area.y, size, size);
                text.y = area.y + size + middle_gap;
                text.h = upper - size - middle_gap;
            } else {
                let size = upper.min(info * 0.42).floor();
                if size >= 24.0 && info >= size + middle_gap + 40.0 {
                    cover = RectDip::new(area.x, area.y + (upper - size) * 0.5, size, size);
                    text.x = area.x + size + middle_gap;
                    text.w = info - size - middle_gap;
                    centered = false;
                }
            }
        }
        let header = title_line + artist_line * (if show_album { 2.0 } else { 1.0 });
        merge_title = text.h < header.min(title_line + artist_line);
        if merge_title {
            show_album = false;
        }
        let head = if merge_title {
            title_line
        } else {
            title_line + artist_line * (if show_album { 2.0 } else { 1.0 })
        };
        text.y += (text.h - head).max(0.0) * 0.5;
    } else {
        let size = if cfg.music_show_cover {
            upper
                .min((area.w - gap - whole([200.0, 220.0, 260.0, 300.0])).max(20.0))
                .max(20.0)
        } else {
            upper
        };
        if cfg.music_show_cover {
            cover = RectDip::new(area.x, area.y + (upper - size) * 0.5, size, size);
            text.x = area.x + size + gap;
            text.w = (area.w - size - gap).max(1.0);
        }
        text.y = area.y + (upper - size) * 0.5;
        text.h = size;
        merge_title = size - title_line - artist_line - middle_gap
            < if cfg.music.show_lyrics {
                lyric_line
            } else {
                0.0
            };
        let head = if merge_title {
            title_line
        } else {
            title_line + artist_line
        };
        if cfg.music.show_lyrics {
            lyrics = RectDip::new(
                text.x,
                text.y + head + middle_gap,
                text.w,
                (size - head - middle_gap).max(0.0),
            );
        } else {
            text.y += (size - head).max(0.0) * 0.5;
        }
    }
    let control_gap = (area.w * 0.14)
        .round()
        .clamp(play_size * 1.2, play_size * 2.6);
    let triplet_w = skip * 2.0 + play_size + control_gap * 2.0;
    let triplet_x = area.x + ((area.w - triplet_w) * 0.5).round();
    let mode_size = whole([14.0, 17.0, 21.0, 24.0]);
    MusicGeometry {
        cover,
        text,
        lyrics,
        seek: RectDip::new(area.x, bar_y, area.w, if timeline { seek_h } else { 0.0 }),
        times: RectDip::new(area.x, times_y, area.w, time_line),
        prev: RectDip::new(
            triplet_x - 4.0,
            control_y + (play_size - skip) * 0.5,
            skip + 8.0,
            skip,
        ),
        play: RectDip::new(
            triplet_x + skip + control_gap - 4.0,
            control_y,
            play_size + 8.0,
            play_size,
        ),
        next: RectDip::new(
            triplet_x + skip + play_size + 2.0 * control_gap - 4.0,
            control_y + (play_size - skip) * 0.5,
            skip + 8.0,
            skip,
        ),
        mode: RectDip::new(
            (triplet_x - control_gap - mode_size).max(area.x),
            control_y,
            mode_size + 8.0,
            play_size,
        ),
        source: RectDip::new(area.x + area.w - 172.0, area.y - 23.0, 150.0, 20.0),
        title_size: half([15.5, 19.0, 25.0, 31.0]),
        artist_size: half([12.0, 13.0, 15.5, 19.0]),
        lyric_size: half([12.0, 12.5, 14.0, 16.5]),
        columns,
        title_line,
        artist_line,
        lyric_line,
        merge_title,
        centered,
        show_album,
        divider,
    }
}
fn style(size: f32, bold: bool, align: TextAlign) -> TextStyle {
    TextStyle::Sized {
        dip: size,
        semibold: bold,
        align,
    }
}
pub fn draw_source(
    p: &mut UiPainter<'_>,
    area: RectDip,
    a: &AudioSnapshot,
    cfg: &GlintConfig,
    pal: &ThemePalette,
    alpha: f32,
) {
    let r = geometry(area, cfg).source;
    let name = if !a.has_session && !cfg.music.preferred_source.is_empty() {
        if cfg.language == "en-US" {
            "Waiting for player"
        } else {
            "等待所选播放器"
        }
    } else {
        &a.source_app
    };
    let label = if !a.media.sources.is_empty() {
        format!("{name} ▾")
    } else {
        name.to_string()
    };
    p.draw_text_literal(
        &label,
        r.x,
        r.y,
        r.w,
        r.h,
        style(11.0, false, TextAlign::Right),
        pal.text_muted.with_alpha(alpha),
    );
}
pub(crate) fn draw_cover(
    p: &mut UiPainter<'_>,
    r: RectDip,
    a: &AudioSnapshot,
    pal: &ThemePalette,
    alpha: f32,
    radius: f32,
) {
    if let Some(bgra) = a.cover_bgra.as_deref().filter(|b| {
        a.cover_w > 0 && a.cover_h > 0 && b.len() >= a.cover_w as usize * a.cover_h as usize * 4
    }) {
        p.draw_bgra_bitmap(
            r.x, r.y, r.w, r.h, radius, a.cover_w, a.cover_h, bgra, alpha,
        );
    } else {
        p.fill_round_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            radius,
            pal.cover_placeholder
                .with_alpha(pal.cover_placeholder.a * alpha),
        );
        p.draw_icon(
            IconKind::MusicNote,
            r.x + r.w * 0.28,
            r.y + r.h * 0.28,
            r.w * 0.44,
            pal.text_muted.with_alpha(alpha),
        );
    }
}
pub fn draw(
    p: &mut UiPainter<'_>,
    area: RectDip,
    a: &AudioSnapshot,
    cfg: &GlintConfig,
    pal: &ThemePalette,
    alpha: f32,
) {
    draw_with_seek(p, area, a, cfg, pal, alpha, None);
}
pub fn draw_with_seek(
    p: &mut UiPainter<'_>,
    area: RectDip,
    a: &AudioSnapshot,
    cfg: &GlintConfig,
    pal: &ThemePalette,
    alpha: f32,
    seek_preview: Option<f64>,
) {
    let g = geometry_with_timeline(area, cfg, a.media.duration_sec > 0.0);
    let primary = pal.text_primary.with_alpha(alpha);
    let muted = pal.text_muted.with_alpha(alpha);
    p.push_clip(area.x, area.y, area.w, area.h);
    if !a.has_session {
        p.draw_icon(
            IconKind::MusicNote,
            area.x + area.w * 0.5 - 18.0,
            area.y + area.h * 0.35 - 18.0,
            36.0,
            muted,
        );
        p.draw_text(
            if cfg.language == "en-US" {
                "No music playing"
            } else {
                "暂无播放音乐"
            },
            area.x,
            area.y + area.h * 0.5,
            area.w,
            24.0,
            style(13.0, false, TextAlign::Center),
            muted,
        );
        p.pop_clip();
        return;
    }
    if cfg.music_show_cover && g.cover.w > 0.0 {
        draw_cover(
            p,
            g.cover,
            a,
            pal,
            alpha,
            (g.cover.w * 0.07).clamp(4.0, 12.0),
        );
    }
    let align = if g.centered {
        TextAlign::Center
    } else {
        TextAlign::Left
    };
    if let Some(d) = g.divider {
        p.draw_line(
            d.x,
            d.y,
            d.x,
            d.y + d.h,
            1.0,
            pal.ring_track.with_alpha(pal.ring_track.a * alpha),
        );
    }
    let title = if g.merge_title && !a.artist.is_empty() {
        format!("{} · {}", a.title, a.artist)
    } else {
        a.title.clone()
    };
    let title_style = style(g.title_size, true, TextAlign::Left);
    let title_width = p.measure_text_width(&title, title_style);
    let overflow = (title_width - g.text.w).max(0.0);
    let offset = if cfg.animations_enabled {
        glint_core::music::marquee_offset(overflow, a.media.display_age())
    } else {
        0.0
    };
    p.push_clip(g.text.x, g.text.y, g.text.w, g.title_line);
    p.draw_text_literal(
        &title,
        g.text.x - offset,
        g.text.y,
        if cfg.animations_enabled && overflow > 1.0 {
            title_width + 1.0
        } else {
            g.text.w
        },
        g.title_line,
        if cfg.animations_enabled && overflow > 1.0 {
            title_style
        } else {
            style(g.title_size, true, align)
        },
        primary,
    );
    p.pop_clip();
    if !g.merge_title {
        p.draw_text_literal(
            &a.artist,
            g.text.x,
            g.text.y + g.title_line,
            g.text.w,
            g.artist_line,
            style(g.artist_size, false, align),
            muted,
        );
    }
    if g.show_album && !a.media.album.is_empty() {
        p.draw_text_literal(
            &a.media.album,
            g.text.x,
            g.text.y + g.title_line + g.artist_line,
            g.text.w,
            g.artist_line,
            style(g.artist_size, false, align),
            muted,
        );
    }
    if cfg.music.show_lyrics && g.lyrics.h >= g.lyric_line {
        let line = g.lyric_line;
        let count = (g.lyrics.h / line)
            .floor()
            .max(1.0)
            .min(if g.columns { 7.0 } else { 3.0 }) as usize;
        let index = a.media.lyric_index(cfg.lyrics_offset_ms);
        let current = index.unwrap_or(0);
        let order: Vec<usize> = if g.columns {
            let start = current.saturating_sub(count / 2);
            (start..a.media.lyrics.len()).take(count).collect()
        } else {
            std::iter::once(current)
                .chain(std::iter::once(current + 1))
                .chain(current.checked_sub(1))
                .take(count)
                .filter(|i| *i < a.media.lyrics.len())
                .collect()
        };
        p.push_clip(g.lyrics.x, g.lyrics.y, g.lyrics.w, g.lyrics.h);
        let lyric_align = if !g.columns && g.centered {
            TextAlign::Center
        } else {
            TextAlign::Left
        };
        if a.media.lyrics.is_empty() {
            p.draw_text(
                if cfg.language == "en-US" {
                    "Lyrics unavailable"
                } else {
                    "暂无歌词"
                },
                g.lyrics.x,
                g.lyrics.y,
                g.lyrics.w,
                line,
                style(g.lyric_size, false, lyric_align),
                muted,
            );
        } else {
            for (row, i) in order.into_iter().enumerate() {
                let selected = index == Some(i);
                let l = &a.media.lyrics[i];
                let color = if selected {
                    if cfg.music.lyric_cover_color {
                        a.cover_tint()
                            .map(|c| c.with_alpha(alpha))
                            .unwrap_or(primary)
                    } else {
                        cfg.music
                            .lyric_color
                            .map(|c| Color4::from_hex(c, alpha))
                            .unwrap_or(primary)
                    }
                } else {
                    muted.with_alpha(alpha * 0.6)
                };
                let size = if selected && g.columns {
                    (g.lyric_size * 1.15 * 2.0).round() / 2.0
                } else {
                    g.lyric_size
                };
                p.draw_text_literal(
                    &l.text,
                    g.lyrics.x,
                    if g.columns {
                        g.lyrics.y + (g.lyrics.h - line) * 0.5 + (i as f32 - current as f32) * line
                    } else {
                        g.lyrics.y + row as f32 * line
                    },
                    g.lyrics.w,
                    line,
                    style(size, selected, lyric_align),
                    color,
                );
            }
        }
        p.pop_clip();
    }
    let m = &a.media;
    let position = seek_preview
        .unwrap_or_else(|| m.display_position())
        .clamp(0.0, m.duration_sec.max(0.0));
    let fraction = if m.duration_sec > 0.0 {
        (position / m.duration_sec).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    if g.seek.h > 0.0 {
        let by = g.seek.y + (g.seek.h - 4.0) * 0.5;
        p.fill_round_rect(
            g.seek.x,
            by,
            g.seek.w,
            4.0,
            2.0,
            pal.ring_track.with_alpha(pal.ring_track.a * alpha),
        );
        if fraction > 0.0 {
            p.fill_round_rect(g.seek.x, by, g.seek.w * fraction, 4.0, 2.0, primary);
        }
    }
    if m.duration_sec > 0.0 {
        p.draw_text(
            &glint_core::music::time_label(position),
            g.times.x,
            g.times.y,
            80.0,
            16.0,
            style(10.5, false, TextAlign::Left),
            muted,
        );
        p.draw_text(
            &glint_core::music::time_label(m.duration_sec),
            g.times.x + g.times.w - 80.0,
            g.times.y,
            80.0,
            16.0,
            style(10.5, false, TextAlign::Right),
            muted,
        );
    }
    let buttons = [
        (g.prev, IconKind::Prev, m.can_prev),
        (
            g.play,
            if a.playing {
                IconKind::Pause
            } else {
                IconKind::Play
            },
            m.can_play_pause,
        ),
        (g.next, IconKind::Next, m.can_next),
    ];
    for (r, icon, enabled) in buttons {
        let size = r.h;
        p.draw_icon(
            icon,
            r.x + (r.w - size) * 0.5,
            r.y + (r.h - size) * 0.5,
            size,
            if enabled {
                primary
            } else {
                muted.with_alpha(alpha * 0.35)
            },
        );
    }
    if m.can_repeat || m.can_shuffle {
        p.draw_icon(
            IconKind::Repeat,
            g.mode.x + 5.0,
            g.mode.y + (g.mode.h - 18.0) * 0.5,
            18.0,
            if m.shuffle || m.repeat > 0 {
                pal.accent.with_alpha(alpha)
            } else {
                muted
            },
        );
        if m.repeat == 2 {
            p.draw_text(
                "1",
                g.mode.x + 11.0,
                g.mode.y,
                14.0,
                g.mode.h,
                style(8.0, true, TextAlign::Center),
                primary,
            );
        }
    }
    p.pop_clip();
}
pub fn hit_test(area: RectDip, a: &AudioSnapshot, cfg: &GlintConfig, x: f32, y: f32) -> UiAction {
    let g = geometry_with_timeline(area, cfg, a.media.duration_sec > 0.0);
    if g.source.contains(x, y) && !a.media.sources.is_empty() {
        return UiAction::OpenMediaSources;
    }
    if !a.has_session {
        return UiAction::None;
    }
    if g.seek.contains(x, y) && a.media.can_seek && a.media.duration_sec > 0.0 {
        return UiAction::MediaSeek(
            ((x - g.seek.x) / g.seek.w).clamp(0.0, 1.0) as f64 * a.media.duration_sec,
        );
    }
    if g.prev.contains(x, y) && a.media.can_prev {
        return UiAction::MediaPrev;
    }
    if g.play.contains(x, y) && a.media.can_play_pause {
        return UiAction::MediaPlayPause;
    }
    if g.next.contains(x, y) && a.media.can_next {
        return UiAction::MediaNext;
    }
    if g.mode.contains(x, y) && (a.media.can_repeat || a.media.can_shuffle) {
        return UiAction::MediaRepeat;
    }
    UiAction::None
}
pub fn gesture(action: u8) -> UiAction {
    match action {
        1 => UiAction::MediaPrev,
        2 => UiAction::MediaNext,
        3 => UiAction::MediaSource(false),
        4 => UiAction::MediaSource(true),
        5 => UiAction::MediaPlayPause,
        6 => UiAction::AdjustVolume(5),
        7 => UiAction::AdjustVolume(-5),
        _ => UiAction::None,
    }
}
pub fn drag_action(dx: f32, dy: f32, cfg: &GlintConfig) -> UiAction {
    if dx.abs().max(dy.abs()) < 28.0 {
        return UiAction::None;
    }
    gesture(if dx.abs() >= dy.abs() {
        if dx < 0.0 {
            cfg.drag_left_act
        } else {
            cfg.drag_right_act
        }
    } else if dy < 0.0 {
        cfg.drag_up_act
    } else {
        cfg.drag_down_act
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn four_drag_directions_use_the_configured_actions_and_ignore_jitter() {
        let mut c = GlintConfig::default();
        c.drag_left_act = 1;
        c.drag_right_act = 2;
        c.drag_up_act = 6;
        c.drag_down_act = 7;
        assert_eq!(drag_action(27.0, 5.0, &c), UiAction::None);
        for (dx, dy, action) in [
            (-29.0, 4.0, UiAction::MediaPrev),
            (29.0, 4.0, UiAction::MediaNext),
            (4.0, -29.0, UiAction::AdjustVolume(5)),
            (4.0, 29.0, UiAction::AdjustVolume(-5)),
        ] {
            assert_eq!(drag_action(dx, dy, &c), action);
        }
    }
    #[test]
    fn source_menu_is_available_when_the_fixed_player_is_disconnected() {
        let c = GlintConfig::default();
        let area = RectDip::new(14.0, 42.0, 412.0, 144.0);
        let g = geometry(area, &c);
        let mut a = AudioSnapshot::default();
        a.media.sources = vec![glint_core::music::MediaSource {
            id: "Other.exe".into(),
            ..Default::default()
        }];
        assert_eq!(
            hit_test(area, &a, &c, g.source.x + 5.0, g.source.y + 5.0),
            UiAction::OpenMediaSources
        );
    }
    #[test]
    fn absent_cover_and_lyrics_center_the_title_and_drop_unused_columns() {
        let mut c = GlintConfig::default();
        c.music_show_cover = false;
        c.music.show_lyrics = false;
        c.music.centered = false;
        c.music_layout_split = true;
        let g = geometry(RectDip::new(0.0, 0.0, 412.0, 84.0), &c);
        assert!(g.centered);
        assert!(!g.columns);
        assert_eq!(g.cover.w, 0.0);
        assert!(g.lyrics.h < 1.0);
    }
    #[test]
    fn layout_and_hit_testing_share_all_music_settings() {
        let mut c = GlintConfig::default();
        c.music_show_cover = false;
        c.music_layout_split = false;
        c.music.centered = true;
        let area = RectDip::new(0.0, 0.0, 740.0, 260.0);
        let g = geometry(area, &c);
        assert_eq!(g.cover.w, 0.0);
        assert_eq!(g.text.x, area.x);
        let mut a = AudioSnapshot::default();
        a.has_session = true;
        a.media.can_play_pause = true;
        a.media.can_seek = true;
        a.media.duration_sec = 100.0;
        assert_eq!(
            hit_test(area, &a, &c, g.play.x + g.play.w / 2.0, g.play.y + 2.0),
            UiAction::MediaPlayPause
        );
        assert_eq!(
            hit_test(area, &a, &c, g.seek.x + g.seek.w / 2.0, g.seek.y + 5.0),
            UiAction::MediaSeek(50.0)
        );
    }
    #[test]
    fn unknown_timeline_cannot_seek_or_toggle_fake_repeat() {
        let c = GlintConfig::default();
        let a = AudioSnapshot {
            has_session: true,
            ..Default::default()
        };
        let area = RectDip::new(0.0, 0.0, 440.0, 140.0);
        let g = geometry(area, &c);
        assert_eq!(
            hit_test(area, &a, &c, g.seek.x + 20.0, g.seek.y + 4.0),
            UiAction::None
        );
        assert_eq!(
            hit_test(area, &a, &c, g.mode.x + 5.0, g.mode.y + 5.0),
            UiAction::None
        );
    }
    #[test]
    fn smallest_and_largest_panels_keep_transport_inside_body() {
        for (w, h) in [(400.0, 90.0), (740.0, 250.0), (1160.0, 350.0)] {
            let g = geometry(RectDip::new(0.0, 0.0, w, h), &GlintConfig::default());
            assert!(g.prev.x >= 0.0 && g.next.x + g.next.w <= w);
            assert!(g.play.y + g.play.h <= h + 0.01);
        }
    }
}
