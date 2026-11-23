use glint_core::{HubSnapshot, ThemePalette};
use glint_render::{IconKind, TextStyle, UiPainter};

use crate::state::{RectDip, UiAction, UiViewState};

/// BrimDeck Transfer Hub (中转站): Left = Clipboard History, Right = File Drop Shelf + LocalSend LAN.
pub fn draw(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    snap: &HubSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
    alpha: f32,
) {
    let gap = 10.0;
    let col_w = (area.w - gap) * 0.5;
    let left = RectDip::new(area.x, area.y, col_w, area.h);
    let right = RectDip::new(area.x + col_w + gap, area.y, col_w, area.h);

    // Left: Clipboard History
    painter.fill_round_rect(
        left.x,
        left.y,
        left.w,
        left.h,
        12.0,
        palette.card_fill.with_alpha(palette.card_fill.a * alpha),
    );
    painter.stroke_round_rect(
        left.x,
        left.y,
        left.w,
        left.h,
        12.0,
        0.85,
        palette.card_border.with_alpha(palette.card_border.a * alpha),
    );
    painter.draw_text(
        &format!("剪贴板 ({})", snap.clips.len()),
        left.x + 12.0,
        left.y + 8.0,
        140.0,
        20.0,
        TextStyle::Body,
        palette.text_primary.with_alpha(palette.text_primary.a * alpha),
    );
    if !snap.clips.is_empty() {
        let clr = RectDip::new(left.x + left.w - 48.0, left.y + 8.0, 38.0, 20.0);
        painter.fill_round_rect(
            clr.x,
            clr.y,
            clr.w,
            clr.h,
            6.0,
            palette.pill_fill.with_alpha(palette.pill_fill.a * alpha),
        );
        painter.draw_text(
            "清空",
            clr.x,
            clr.y,
            clr.w,
            clr.h,
            TextStyle::CaptionCenter,
            palette.text_secondary.with_alpha(palette.text_secondary.a * alpha),
        );
    }
    painter.draw_line(
        left.x + 10.0,
        left.y + 34.0,
        left.x + left.w - 10.0,
        left.y + 34.0,
        0.7,
        palette.card_border.with_alpha(palette.card_border.a * alpha),
    );

    if snap.clips.is_empty() {
        painter.draw_text(
            "复制任意文字后将自动出现在这里（点击即回填）",
            left.x + 12.0,
            left.y + 52.0,
            left.w - 24.0,
            20.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );
    } else {
        let row_h = 30.0;
        let max_rows = (((left.h - 42.0) / row_h).floor().max(0.0)) as usize;
        for (i, clip) in snap.clips.iter().take(max_rows).enumerate() {
            let ry = left.y + 38.0 + i as f32 * row_h;
            let rr = RectDip::new(left.x + 6.0, ry, left.w - 12.0, row_h - 3.0);
            let hovered = ui.hovered_pt.is_some_and(|(x, y)| rr.contains(x, y));
            if hovered {
                painter.fill_round_rect(
                    rr.x,
                    rr.y,
                    rr.w,
                    rr.h,
                    7.0,
                    palette.card_hover.with_alpha(palette.card_hover.a * alpha),
                );
            }
            painter.draw_text(
                &clip.preview,
                rr.x + 8.0,
                rr.y,
                rr.w - 58.0,
                rr.h,
                TextStyle::Caption,
                palette.text_primary.with_alpha(palette.text_primary.a * alpha),
            );
            let is_copied = ui.copied_clip_id == Some(clip.id);
            painter.draw_text(
                if is_copied { "已复制" } else { &clip.time_label },
                rr.x + rr.w - 48.0,
                rr.y,
                42.0,
                rr.h,
                TextStyle::CaptionRight,
                if is_copied {
                    palette.good.with_alpha(alpha)
                } else {
                    palette.text_muted.with_alpha(palette.text_muted.a * alpha)
                },
            );
        }
    }

    // Right: File Drop Shelf + LocalSend LAN Discovery
    painter.fill_round_rect(
        right.x,
        right.y,
        right.w,
        right.h,
        12.0,
        palette.card_fill.with_alpha(palette.card_fill.a * alpha),
    );
    painter.stroke_round_rect(
        right.x,
        right.y,
        right.w,
        right.h,
        12.0,
        0.85,
        palette.card_border.with_alpha(palette.card_border.a * alpha),
    );
    painter.draw_text(
        &format!("文件暂存 ({})", snap.files.len()),
        right.x + 12.0,
        right.y + 8.0,
        120.0,
        20.0,
        TextStyle::Body,
        palette.text_primary.with_alpha(palette.text_primary.a * alpha),
    );

    // LocalSend toggle pill
    let ls_btn = RectDip::new(right.x + right.w - 112.0, right.y + 6.0, 102.0, 22.0);
    let ls_fill = if snap.localsend_active {
        palette.accent.with_alpha(0.28 * alpha)
    } else {
        palette.pill_fill.with_alpha(palette.pill_fill.a * alpha)
    };
    painter.fill_round_rect(ls_btn.x, ls_btn.y, ls_btn.w, ls_btn.h, 8.0, ls_fill);
    painter.fill_circle(
        ls_btn.x + 11.0,
        ls_btn.y + 11.0,
        3.2,
        if snap.localsend_active {
            palette.good.with_alpha(alpha)
        } else {
            palette.text_muted.with_alpha(0.6 * alpha)
        },
    );
    painter.draw_text(
        if snap.localsend_active {
            "LocalSend 开"
        } else {
            "LocalSend 关"
        },
        ls_btn.x + 18.0,
        ls_btn.y,
        ls_btn.w - 22.0,
        ls_btn.h,
        TextStyle::Caption,
        palette.text_primary.with_alpha(palette.text_primary.a * alpha),
    );
    painter.draw_line(
        right.x + 10.0,
        right.y + 34.0,
        right.x + right.w - 10.0,
        right.y + 34.0,
        0.7,
        palette.card_border.with_alpha(palette.card_border.a * alpha),
    );

    if snap.localsend_active {
        painter.draw_icon(
            IconKind::LocalSend,
            right.x + 12.0,
            right.y + 42.0,
            14.0,
            palette.accent.with_alpha(alpha),
        );
        let peer_msg = if snap.localsend_peers.is_empty() {
            format!("{} · 端口 {} · 正在搜索局域网设备…", snap.localsend_alias, snap.localsend_port)
        } else {
            format!("附近设备：{}", snap.localsend_peers.join("、"))
        };
        painter.draw_text(
            &peer_msg,
            right.x + 30.0,
            right.y + 40.0,
            right.w - 40.0,
            18.0,
            TextStyle::Caption,
            palette.text_secondary.with_alpha(palette.text_secondary.a * alpha),
        );
    }

    let files_top = right.y + if snap.localsend_active { 66.0 } else { 42.0 };
    if snap.files.is_empty() {
        painter.draw_text(
            "将文件直接拖到灵动岛上即可暂存",
            right.x + 12.0,
            files_top + 8.0,
            right.w - 24.0,
            20.0,
            TextStyle::Caption,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );
    } else {
        let row_h = 28.0;
        let max_rows = (((right.y + right.h - files_top - 8.0) / row_h).floor().max(0.0)) as usize;
        for (i, f) in snap.files.iter().take(max_rows).enumerate() {
            let fy = files_top + i as f32 * row_h;
            painter.draw_text(
                &f.name,
                right.x + 12.0,
                fy,
                right.w - 78.0,
                row_h,
                TextStyle::Caption,
                palette.text_primary.with_alpha(palette.text_primary.a * alpha),
            );
            let kb = (f.size_bytes as f64 / 1024.0).max(1.0);
            let sz = if kb >= 1024.0 {
                format!("{:.1} MB", kb / 1024.0)
            } else {
                format!("{:.0} KB", kb)
            };
            painter.draw_text(
                &sz,
                right.x + right.w - 64.0,
                fy,
                54.0,
                row_h,
                TextStyle::CaptionRight,
                palette.text_muted.with_alpha(palette.text_muted.a * alpha),
            );
        }
    }
}

pub fn hit_test(area: RectDip, x: f32, y: f32, snap: &HubSnapshot) -> UiAction {
    let gap = 10.0;
    let col_w = (area.w - gap) * 0.5;
    let left = RectDip::new(area.x, area.y, col_w, area.h);
    let right = RectDip::new(area.x + col_w + gap, area.y, col_w, area.h);

    if left.contains(x, y) {
        if !snap.clips.is_empty()
            && RectDip::new(left.x + left.w - 48.0, left.y + 8.0, 38.0, 20.0).contains(x, y)
        {
            return UiAction::ClearClips;
        }
        let row_h = 30.0;
        let max_rows = (((left.h - 42.0) / row_h).floor().max(0.0)) as usize;
        for i in 0..snap.clips.len().min(max_rows) {
            let ry = left.y + 38.0 + i as f32 * row_h;
            if RectDip::new(left.x + 6.0, ry, left.w - 12.0, row_h - 3.0).contains(x, y) {
                return UiAction::CopyClip(i);
            }
        }
    }

    if right.contains(x, y) {
        let ls_btn = RectDip::new(right.x + right.w - 112.0, right.y + 6.0, 102.0, 22.0);
        if ls_btn.contains(x, y) {
            return UiAction::ToggleLocalSend;
        }
    }
    UiAction::None
}
