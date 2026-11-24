use glint_core::{ClipLayoutKind, Color4, HubSnapshot, ThemePalette};
use glint_render::{IconKind, TextStyle, UiPainter};

use crate::state::{RectDip, UiAction, UiViewState};

pub fn clip_list_rect(area: RectDip) -> RectDip {
    let left_w = (area.w * 0.59).floor();
    RectDip::new(area.x, area.y, left_w, area.h)
}

fn filtered_clip_indices(snap: &HubSnapshot, ui: &UiViewState) -> Vec<usize> {
    let q = ui.hub_query.trim().to_ascii_lowercase();
    snap.clips
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            if ui.clip_favorites_only && !c.pinned {
                return false;
            }
            if !q.is_empty() {
                return c.preview.to_ascii_lowercase().contains(&q)
                    || c.full_text.to_ascii_lowercase().contains(&q);
            }
            true
        })
        .map(|(i, _)| i)
        .collect()
}

fn filtered_file_indices(snap: &HubSnapshot, ui: &UiViewState) -> Vec<usize> {
    let q = ui.hub_query.trim().to_ascii_lowercase();
    snap.files
        .iter()
        .enumerate()
        .filter(|(_, f)| q.is_empty() || f.name.to_ascii_lowercase().contains(&q))
        .map(|(i, _)| i)
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    snap: &HubSnapshot,
    palette: &ThemePalette,
    clip_layout: ClipLayoutKind,
    ui: &UiViewState,
    is_glass: bool,
    is_light: bool,
    alpha: f32,
) {
    let left_w = (area.w * 0.59).floor();
    let div_x = area.x + left_w + 10.0;
    let left = RectDip::new(area.x, area.y, left_w, area.h);
    let right = RectDip::new(div_x + 12.0, area.y, (area.w - left_w - 22.0).max(100.0), area.h);

    // Subtle vertical divider between Clipboard and File Transfer (exact BrimDeck Shelf!)
    painter.draw_line(
        div_x,
        area.y + 4.0,
        div_x,
        area.y + area.h - 4.0,
        0.75,
        palette.card_border.with_alpha(0.75 * alpha),
    );

    // ==================== LEFT COLUMN: 剪贴板 (BrimDeck Blocks Card Grid) ====================
    painter.draw_text(
        "剪贴板",
        left.x + 2.0,
        left.y + 2.0,
        52.0,
        22.0,
        TextStyle::PageHeading,
        palette.text_primary.with_alpha(alpha),
    );
    painter.draw_line(
        left.x + 56.0,
        left.y + 7.0,
        left.x + 56.0,
        left.y + 19.0,
        0.8,
        palette.card_border.with_alpha(0.8 * alpha),
    );

    // "全部" / "常用" category tabs with signature blue underline
    let tab_all = RectDip::new(left.x + 64.0, left.y + 2.0, 34.0, 22.0);
    let tab_fav = RectDip::new(left.x + 104.0, left.y + 2.0, 34.0, 22.0);
    let all_active = !ui.clip_favorites_only;
    painter.draw_text(
        "全部",
        tab_all.x,
        tab_all.y,
        tab_all.w,
        tab_all.h,
        TextStyle::BodyCenter,
        if all_active {
            palette.text_primary.with_alpha(alpha)
        } else {
            palette.text_muted.with_alpha(alpha)
        },
    );
    painter.draw_text(
        "常用",
        tab_fav.x,
        tab_fav.y,
        tab_fav.w,
        tab_fav.h,
        TextStyle::BodyCenter,
        if !all_active {
            palette.text_primary.with_alpha(alpha)
        } else {
            palette.text_muted.with_alpha(alpha)
        },
    );
    let ul = if all_active { tab_all } else { tab_fav };
    painter.fill_round_rect(
        ul.x + 2.0,
        ul.y + ul.h - 1.0,
        ul.w - 4.0,
        2.2,
        1.1,
        Color4::from_hex(0x2584FF, alpha),
    );

    // Trash clear button at right of Clipboard header
    if !snap.clips.is_empty() {
        let trash_r = RectDip::new(left.x + left.w - 24.0, left.y + 2.0, 22.0, 22.0);
        let th = ui.hovered_pt.is_some_and(|(x, y)| trash_r.contains(x, y));
        if th {
            painter.fill_round_rect(
                trash_r.x,
                trash_r.y,
                trash_r.w,
                trash_r.h,
                6.0,
                palette.card_hover.with_alpha(palette.card_hover.a * alpha),
            );
        }
        painter.draw_icon(
            IconKind::Trash,
            trash_r.x + 4.0,
            trash_r.y + 4.0,
            14.0,
            if th {
                palette.text_primary.with_alpha(alpha)
            } else {
                palette.text_muted.with_alpha(alpha)
            },
        );
    }

    let indices = filtered_clip_indices(snap, ui);
    let grid_top = left.y + 32.0;
    let grid_h = (left.h - 34.0).max(60.0);

    // Optional BrimDeck long-text detail overlay inside the Clipboard column
    if let Some(detail_idx) = ui.clip_detail_idx
        && let Some(clip) = snap.clips.get(detail_idx)
    {
        painter.draw_glass_tile(left.x, grid_top, left.w, grid_h, 11.0, is_glass, is_light, false, alpha);
        let back_r = RectDip::new(left.x + 8.0, grid_top + 7.0, 52.0, 22.0);
        let back_hov = ui.hovered_pt.is_some_and(|(x, y)| back_r.contains(x, y));
        painter.fill_round_rect(
            back_r.x,
            back_r.y,
            back_r.w,
            back_r.h,
            6.0,
            if back_hov {
                palette.pill_fill.with_alpha(palette.pill_fill.a * alpha)
            } else {
                palette.card_hover.with_alpha(palette.card_hover.a * alpha)
            },
        );
        painter.draw_text(
            "← 返回",
            back_r.x,
            back_r.y,
            back_r.w,
            back_r.h,
            TextStyle::MicroCenter,
            palette.text_primary.with_alpha(alpha),
        );
        let meta = format!("{} · {} 字", clip.time_label, clip.full_text.chars().count());
        painter.draw_text(
            &meta,
            left.x + 68.0,
            grid_top + 7.0,
            left.w - 78.0,
            22.0,
            TextStyle::MicroRight,
            palette.text_muted.with_alpha(alpha),
        );
        painter.draw_line(
            left.x + 10.0,
            grid_top + 34.0,
            left.x + left.w - 10.0,
            grid_top + 34.0,
            0.7,
            palette.card_border.with_alpha(0.7 * alpha),
        );
        let body_text: String = clip.full_text.chars().take(600).collect();
        painter.draw_text(
            &body_text,
            left.x + 12.0,
            grid_top + 40.0,
            left.w - 24.0,
            (grid_h - 80.0).max(40.0),
            TextStyle::WrapCaption,
            palette.text_primary.with_alpha(0.95 * alpha),
        );
        // Bottom action buttons: 粘贴 / 复制 / 收藏
        let foot_y = grid_top + grid_h - 32.0;
        let btn_paste = RectDip::new(left.x + left.w - 64.0, foot_y, 54.0, 24.0);
        let btn_copy = RectDip::new(left.x + left.w - 124.0, foot_y, 54.0, 24.0);
        let btn_pin = RectDip::new(left.x + 10.0, foot_y, 58.0, 24.0);
        painter.fill_round_rect(btn_paste.x, btn_paste.y, btn_paste.w, btn_paste.h, 6.0, Color4::from_hex(0x2584FF, 0.90 * alpha));
        painter.draw_text("粘贴", btn_paste.x, btn_paste.y, btn_paste.w, btn_paste.h, TextStyle::MicroCenter, Color4::new(1.0, 1.0, 1.0, alpha));
        painter.fill_round_rect(btn_copy.x, btn_copy.y, btn_copy.w, btn_copy.h, 6.0, palette.pill_fill.with_alpha(palette.pill_fill.a * alpha));
        painter.draw_text("复制", btn_copy.x, btn_copy.y, btn_copy.w, btn_copy.h, TextStyle::MicroCenter, palette.text_primary.with_alpha(alpha));
        painter.fill_round_rect(btn_pin.x, btn_pin.y, btn_pin.w, btn_pin.h, 6.0, palette.card_hover.with_alpha(palette.card_hover.a * alpha));
        painter.draw_text(
            if clip.pinned { "★ 已收藏" } else { "☆ 收藏" },
            btn_pin.x,
            btn_pin.y,
            btn_pin.w,
            btn_pin.h,
            TextStyle::MicroCenter,
            if clip.pinned { palette.warning.with_alpha(alpha) } else { palette.text_secondary.with_alpha(alpha) },
        );
    } else if indices.is_empty() {
        let msg = if !ui.hub_query.is_empty() {
            "没有匹配的内容"
        } else if ui.clip_favorites_only {
            "悬停任意卡片点击 ★ 加入常用"
        } else {
            "复制文字或截图后自动出现在这里 · 单击直接粘贴"
        };
        painter.draw_text(
            msg,
            left.x + 8.0,
            grid_top + grid_h * 0.40,
            left.w - 16.0,
            24.0,
            TextStyle::CaptionCenter,
            palette.text_muted.with_alpha(alpha),
        );
    } else if clip_layout == ClipLayoutKind::List {
        // BrimDeck Compact List view (single-line rows)
        let row_h = 31.0;
        let max_rows = (grid_h / row_h).floor().max(1.0) as usize;
        let start_idx = ui.clip_scroll;
        for (slot, &orig_idx) in indices.iter().skip(start_idx).take(max_rows).enumerate() {
            let clip = &snap.clips[orig_idx];
            let r = RectDip::new(left.x, grid_top + slot as f32 * row_h, left.w, row_h - 4.0);
            let hovered = ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));
            let pasted = ui.copied_clip_id == Some(clip.id);
            painter.draw_glass_tile(r.x, r.y, r.w, r.h, 8.0, is_glass, is_light, hovered, alpha);
            if pasted {
                painter.stroke_round_rect(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, 7.5, 1.0, Color4::from_hex(0x2584FF, 0.85 * alpha));
            }
            if clip.pinned {
                painter.draw_icon(IconKind::Star, r.x + 8.0, r.y + 7.5, 12.0, palette.warning.with_alpha(alpha));
            } else {
                painter.draw_icon(
                    if clip.is_image { IconKind::Image } else { IconKind::Hub },
                    r.x + 8.0,
                    r.y + 7.5,
                    12.0,
                    palette.text_muted.with_alpha(alpha),
                );
            }
            let right_reserve = if hovered { 72.0 } else { 52.0 };
            painter.draw_text(
                &clip.preview,
                r.x + 25.0,
                r.y,
                (r.w - 28.0 - right_reserve).max(40.0),
                r.h,
                TextStyle::Caption,
                palette.text_primary.with_alpha(0.94 * alpha),
            );
            if hovered {
                if !clip.is_image {
                    let det_r = RectDip::new(r.x + r.w - 64.0, r.y + 4.5, 18.0, 18.0);
                    painter.fill_round_rect(det_r.x, det_r.y, det_r.w, det_r.h, 5.0, palette.pill_fill.with_alpha(palette.pill_fill.a * alpha));
                    painter.draw_icon(IconKind::ChevronRight, det_r.x + 3.0, det_r.y + 3.0, 12.0, palette.text_primary.with_alpha(alpha));
                }
                let pin_r = RectDip::new(r.x + r.w - 43.0, r.y + 4.5, 18.0, 18.0);
                let del_r = RectDip::new(r.x + r.w - 22.0, r.y + 4.5, 18.0, 18.0);
                painter.fill_round_rect(pin_r.x, pin_r.y, pin_r.w, pin_r.h, 5.0, palette.pill_fill.with_alpha(palette.pill_fill.a * alpha));
                painter.draw_icon(IconKind::Star, pin_r.x + 3.0, pin_r.y + 3.0, 12.0, if clip.pinned { palette.warning.with_alpha(alpha) } else { palette.text_secondary.with_alpha(alpha) });
                painter.fill_round_rect(del_r.x, del_r.y, del_r.w, del_r.h, 5.0, palette.pill_fill.with_alpha(palette.pill_fill.a * alpha));
                painter.draw_icon(IconKind::Close, del_r.x + 3.5, del_r.y + 3.5, 11.0, palette.text_secondary.with_alpha(alpha));
            } else {
                painter.draw_text(
                    if pasted { "已粘贴" } else { &clip.time_label },
                    r.x + r.w - 50.0,
                    r.y,
                    42.0,
                    r.h,
                    TextStyle::MicroRight,
                    if pasted { Color4::from_hex(0x3B9BFF, alpha) } else { palette.text_muted.with_alpha(alpha) },
                );
            }
        }
    } else {
        // 3-column BrimDeck Blocks grid (matches media_1795409184607_dd3da3db.png!)
        let cols = 3usize;
        let gap = 8.0;
        let card_w = ((left.w - gap * (cols - 1) as f32) / cols as f32).floor();
        let card_h = ((grid_h - gap) * 0.5).clamp(84.0, 114.0);
        let rows_vis = 2usize;
        let start_idx = ui.clip_scroll.saturating_mul(cols);

        for (slot, &orig_idx) in indices.iter().skip(start_idx).take(cols * rows_vis).enumerate() {
            let clip = &snap.clips[orig_idx];
            let col = slot % cols;
            let row = slot / cols;
            let r = RectDip::new(
                left.x + col as f32 * (card_w + gap),
                grid_top + row as f32 * (card_h + gap),
                card_w,
                card_h,
            );
            let hovered = ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));
            let pasted = ui.copied_clip_id == Some(clip.id);

            if clip.is_image {
                if let Some(bgra) = clip.image_bgra.as_deref() {
                    painter.draw_bgra_bitmap(
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        10.0,
                        clip.image_w,
                        clip.image_h,
                        bgra,
                        alpha,
                    );
                } else {
                    painter.draw_glass_tile(r.x, r.y, r.w, r.h, 10.0, is_glass, is_light, hovered, alpha);
                }
                painter.stroke_round_rect(
                    r.x + 0.5,
                    r.y + 0.5,
                    r.w - 1.0,
                    r.h - 1.0,
                    9.5,
                    0.85,
                    if pasted {
                        Color4::from_hex(0x2584FF, alpha)
                    } else {
                        Color4::new(1.0, 1.0, 1.0, (if hovered { 0.34 } else { 0.14 }) * alpha)
                    },
                );
                // Bottom scrim pill for timestamp / "已粘贴"
                let badge = if pasted { "已粘贴" } else { &clip.time_label };
                let bw = (badge.chars().count() as f32 * 8.0 + 12.0).clamp(40.0, 74.0);
                painter.fill_round_rect(
                    r.x + r.w - bw - 6.0,
                    r.y + r.h - 22.0,
                    bw,
                    16.0,
                    5.0,
                    if pasted {
                        Color4::from_hex(0x2584FF, 0.90 * alpha)
                    } else {
                        Color4::new(0.0, 0.0, 0.0, 0.62 * alpha)
                    },
                );
                painter.draw_text(
                    badge,
                    r.x + r.w - bw - 6.0,
                    r.y + r.h - 22.0,
                    bw,
                    16.0,
                    TextStyle::MicroCenter,
                    Color4::new(1.0, 1.0, 1.0, alpha),
                );
            } else {
                painter.draw_glass_tile(r.x, r.y, r.w, r.h, 10.0, is_glass, is_light, hovered, alpha);
                if pasted {
                    painter.stroke_round_rect(
                        r.x + 0.5,
                        r.y + 0.5,
                        r.w - 1.0,
                        r.h - 1.0,
                        9.5,
                        1.1,
                        Color4::from_hex(0x2584FF, 0.85 * alpha),
                    );
                }
                painter.draw_text(
                    &clip.preview,
                    r.x + 10.0,
                    r.y + 9.0,
                    r.w - 20.0,
                    (r.h - 32.0).max(24.0),
                    TextStyle::WrapCaption,
                    palette.text_primary.with_alpha(0.95 * alpha),
                );
                // Footer: star + time or blue "已粘贴"
                let foot_text = if pasted {
                    "已粘贴".to_string()
                } else if clip.pinned {
                    format!("★ {}", clip.time_label)
                } else {
                    clip.time_label.clone()
                };
                painter.draw_text(
                    &foot_text,
                    r.x + 10.0,
                    r.y + r.h - 21.0,
                    r.w - 20.0,
                    15.0,
                    TextStyle::MicroRight,
                    if pasted {
                        Color4::from_hex(0x3B9BFF, alpha)
                    } else if clip.pinned {
                        palette.warning.with_alpha(alpha)
                    } else {
                        palette.text_muted.with_alpha(0.85 * alpha)
                    },
                );
            }

            // Hover corner actions: › detail (text) + ★ favorite + × delete
            if hovered {
                if !clip.is_image {
                    let det_r = RectDip::new(r.x + r.w - 65.0, r.y + 5.0, 18.0, 18.0);
                    painter.fill_round_rect(det_r.x, det_r.y, det_r.w, det_r.h, 5.0, Color4::new(0.08, 0.09, 0.12, 0.82 * alpha));
                    painter.draw_icon(
                        IconKind::ChevronRight,
                        det_r.x + 3.0,
                        det_r.y + 3.0,
                        12.0,
                        Color4::new(1.0, 1.0, 1.0, 0.88 * alpha),
                    );
                }
                let pin_r = RectDip::new(r.x + r.w - 44.0, r.y + 5.0, 18.0, 18.0);
                let del_r = RectDip::new(r.x + r.w - 23.0, r.y + 5.0, 18.0, 18.0);
                painter.fill_round_rect(pin_r.x, pin_r.y, pin_r.w, pin_r.h, 5.0, Color4::new(0.08, 0.09, 0.12, 0.82 * alpha));
                painter.draw_icon(
                    IconKind::Star,
                    pin_r.x + 3.0,
                    pin_r.y + 3.0,
                    12.0,
                    if clip.pinned {
                        palette.warning.with_alpha(alpha)
                    } else {
                        Color4::new(1.0, 1.0, 1.0, 0.85 * alpha)
                    },
                );
                painter.fill_round_rect(del_r.x, del_r.y, del_r.w, del_r.h, 5.0, Color4::new(0.08, 0.09, 0.12, 0.82 * alpha));
                painter.draw_icon(
                    IconKind::Close,
                    del_r.x + 3.5,
                    del_r.y + 3.5,
                    11.0,
                    Color4::new(1.0, 1.0, 1.0, 0.85 * alpha),
                );
            }
        }
    }

    // ==================== RIGHT COLUMN: 文件中转 ====================
    painter.draw_text(
        "文件中转",
        right.x,
        right.y + 2.0,
        74.0,
        22.0,
        TextStyle::PageHeading,
        palette.text_primary.with_alpha(alpha),
    );
    if snap.localsend_active {
        let peer_sub = if let Some(p) = snap.transfer_progress {
            format!("{} {:.0}%", snap.transfer_label, p * 100.0)
        } else if !snap.localsend_peers.is_empty() {
            format!("发现：{}", snap.localsend_peers.join("、"))
        } else {
            format!("{} · :{}", snap.localsend_alias, snap.localsend_port)
        };
        painter.draw_text(
            &peer_sub,
            right.x + 74.0,
            right.y + 4.0,
            (right.w - 74.0).max(40.0),
            18.0,
            TextStyle::MicroRight,
            Color4::from_hex(0x4ADE80, 0.9 * alpha),
        );
    }

    let files = filtered_file_indices(snap, ui);
    let file_top = right.y + 32.0;
    let file_h = (right.h - 34.0).max(60.0);

    if files.is_empty() {
        // BrimDeck signature 3-overlapping-card empty drop illustration (exact media_1795409184607_dd3da3db.png!)
        let cx = right.x + right.w * 0.5;
        let cy = file_top + file_h * 0.42;
        let cw = 46.0;
        let ch = 54.0;
        // Left back card (Image)
        painter.draw_glass_tile(cx - 50.0, cy - 22.0, cw, ch, 10.0, is_glass, is_light, false, 0.72 * alpha);
        painter.draw_icon(IconKind::Image, cx - 39.0, cy - 8.0, 20.0, Color4::from_hex(0xD9A760, 0.78 * alpha));
        // Right back card (Doc)
        painter.draw_glass_tile(cx + 4.0, cy - 20.0, cw, ch, 10.0, is_glass, is_light, false, 0.72 * alpha);
        painter.draw_icon(IconKind::FileDoc, cx + 19.0, cy - 6.0, 20.0, Color4::from_hex(0x60A5FA, 0.78 * alpha));
        // Front center card (Folder)
        painter.fill_round_rect(
            cx - 24.0,
            cy - 28.0,
            48.0,
            58.0,
            11.0,
            if is_light {
                Color4::new(0.92, 0.92, 0.95, 0.96 * alpha)
            } else {
                Color4::new(0.11, 0.12, 0.15, 0.96 * alpha)
            },
        );
        painter.stroke_round_rect(
            cx - 23.5,
            cy - 27.5,
            47.0,
            57.0,
            10.5,
            0.9,
            Color4::new(1.0, 1.0, 1.0, (if is_glass { 0.30 } else { 0.14 }) * alpha),
        );
        painter.draw_icon(IconKind::Folder, cx - 11.0, cy - 10.0, 22.0, palette.text_primary.with_alpha(0.9 * alpha));

        painter.draw_text(
            "把文件拖到这里",
            right.x,
            cy + 40.0,
            right.w,
            20.0,
            TextStyle::BodyCenter,
            palette.text_secondary.with_alpha(0.88 * alpha),
        );
    } else {
        let row_h = 34.0;
        let max_rows = (file_h / row_h).floor().max(1.0) as usize;
        for (slot, &orig_idx) in files.iter().take(max_rows).enumerate() {
            let f = &snap.files[orig_idx];
            let fy = file_top + slot as f32 * row_h;
            let fr = RectDip::new(right.x, fy, right.w, row_h - 4.0);
            let hovered = ui.hovered_pt.is_some_and(|(x, y)| fr.contains(x, y));
            painter.draw_glass_tile(fr.x, fr.y, fr.w, fr.h, 8.0, is_glass, is_light, hovered, alpha);
            painter.draw_icon(
                IconKind::FileDoc,
                fr.x + 8.0,
                fr.y + (fr.h - 15.0) * 0.5,
                15.0,
                palette.accent.with_alpha(alpha),
            );
            painter.draw_text(
                &f.name,
                fr.x + 28.0,
                fr.y,
                (fr.w - 92.0).max(40.0),
                fr.h,
                TextStyle::Caption,
                palette.text_primary.with_alpha(alpha),
            );
            if hovered {
                let can_send = snap.localsend_active && !snap.localsend_peers.is_empty();
                if can_send {
                    let send_r = RectDip::new(fr.x + fr.w - 62.0, fr.y + 5.0, 34.0, 20.0);
                    painter.fill_round_rect(send_r.x, send_r.y, send_r.w, send_r.h, 5.0, Color4::from_hex(0x2584FF, 0.90 * alpha));
                    painter.draw_text("发送", send_r.x, send_r.y, send_r.w, send_r.h, TextStyle::MicroCenter, Color4::new(1.0, 1.0, 1.0, alpha));
                }
                let del = RectDip::new(fr.x + fr.w - 24.0, fr.y + 5.0, 20.0, 20.0);
                painter.fill_round_rect(del.x, del.y, del.w, del.h, 5.0, palette.pill_fill.with_alpha(palette.pill_fill.a * alpha));
                painter.draw_icon(IconKind::Close, del.x + 4.0, del.y + 4.0, 12.0, palette.text_secondary.with_alpha(alpha));
            } else {
                let sz = format_size(f.size_bytes);
                painter.draw_text(
                    &sz,
                    fr.x + fr.w - 60.0,
                    fr.y,
                    52.0,
                    fr.h,
                    TextStyle::MicroRight,
                    palette.text_muted.with_alpha(alpha),
                );
            }
        }
    }
}

fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

pub fn hit_test(
    area: RectDip,
    x: f32,
    y: f32,
    snap: &HubSnapshot,
    clip_layout: ClipLayoutKind,
    ui: &UiViewState,
) -> UiAction {
    let left_w = (area.w * 0.59).floor();
    let div_x = area.x + left_w + 10.0;
    let left = RectDip::new(area.x, area.y, left_w, area.h);
    let right = RectDip::new(div_x + 12.0, area.y, (area.w - left_w - 22.0).max(100.0), area.h);

    // Clipboard header tabs & trash
    let tab_all = RectDip::new(left.x + 64.0, left.y + 2.0, 34.0, 22.0);
    let tab_fav = RectDip::new(left.x + 104.0, left.y + 2.0, 34.0, 22.0);
    if tab_all.contains(x, y) {
        return UiAction::SetClipTab(false);
    }
    if tab_fav.contains(x, y) {
        return UiAction::SetClipTab(true);
    }
    if !snap.clips.is_empty() {
        let trash_r = RectDip::new(left.x + left.w - 24.0, left.y + 2.0, 22.0, 22.0);
        if trash_r.contains(x, y) {
            return UiAction::ClearClips;
        }
    }

    let grid_top = left.y + 32.0;
    let grid_h = (left.h - 34.0).max(60.0);

    // Long-text detail panel hit test
    if let Some(detail_idx) = ui.clip_detail_idx
        && detail_idx < snap.clips.len()
        && x >= left.x
        && x <= left.x + left.w
    {
        let back_r = RectDip::new(left.x + 8.0, grid_top + 7.0, 52.0, 22.0);
        if back_r.contains(x, y) {
            return UiAction::SelectClipDetail(None);
        }
        let foot_y = grid_top + grid_h - 32.0;
        let btn_paste = RectDip::new(left.x + left.w - 64.0, foot_y, 54.0, 24.0);
        let btn_copy = RectDip::new(left.x + left.w - 124.0, foot_y, 54.0, 24.0);
        let btn_pin = RectDip::new(left.x + 10.0, foot_y, 58.0, 24.0);
        if btn_paste.contains(x, y) {
            return UiAction::PasteClip(detail_idx);
        }
        if btn_copy.contains(x, y) {
            return UiAction::CopyClip(detail_idx);
        }
        if btn_pin.contains(x, y) {
            return UiAction::PinClip(detail_idx);
        }
        return UiAction::None;
    }

    // Clipboard entries (List or 3-col Blocks grid)
    let indices = filtered_clip_indices(snap, ui);
    if clip_layout == ClipLayoutKind::List {
        let row_h = 31.0;
        let max_rows = (grid_h / row_h).floor().max(1.0) as usize;
        for (slot, &orig_idx) in indices.iter().skip(ui.clip_scroll).take(max_rows).enumerate() {
            let r = RectDip::new(left.x, grid_top + slot as f32 * row_h, left.w, row_h - 4.0);
            if r.contains(x, y) {
                let clip = &snap.clips[orig_idx];
                if !clip.is_image {
                    let det_r = RectDip::new(r.x + r.w - 64.0, r.y + 4.5, 18.0, 18.0);
                    if det_r.contains(x, y) {
                        return UiAction::SelectClipDetail(Some(orig_idx));
                    }
                }
                let pin_r = RectDip::new(r.x + r.w - 43.0, r.y + 4.5, 18.0, 18.0);
                let del_r = RectDip::new(r.x + r.w - 22.0, r.y + 4.5, 18.0, 18.0);
                if pin_r.contains(x, y) {
                    return UiAction::PinClip(orig_idx);
                }
                if del_r.contains(x, y) {
                    return UiAction::DeleteClip(orig_idx);
                }
                return UiAction::PasteClip(orig_idx);
            }
        }
    } else {
        let cols = 3usize;
        let gap = 8.0;
        let card_w = ((left.w - gap * (cols - 1) as f32) / cols as f32).floor();
        let card_h = ((grid_h - gap) * 0.5).clamp(84.0, 114.0);
        let start_idx = ui.clip_scroll.saturating_mul(cols);

        for (slot, &orig_idx) in indices.iter().skip(start_idx).take(cols * 2).enumerate() {
            let col = slot % cols;
            let row = slot / cols;
            let r = RectDip::new(
                left.x + col as f32 * (card_w + gap),
                grid_top + row as f32 * (card_h + gap),
                card_w,
                card_h,
            );
            if r.contains(x, y) {
                let clip = &snap.clips[orig_idx];
                if !clip.is_image {
                    let det_r = RectDip::new(r.x + r.w - 65.0, r.y + 5.0, 18.0, 18.0);
                    if det_r.contains(x, y) {
                        return UiAction::SelectClipDetail(Some(orig_idx));
                    }
                }
                let pin_r = RectDip::new(r.x + r.w - 44.0, r.y + 5.0, 18.0, 18.0);
                let del_r = RectDip::new(r.x + r.w - 23.0, r.y + 5.0, 18.0, 18.0);
                if pin_r.contains(x, y) {
                    return UiAction::PinClip(orig_idx);
                }
                if del_r.contains(x, y) {
                    return UiAction::DeleteClip(orig_idx);
                }
                return UiAction::PasteClip(orig_idx);
            }
        }
    }

    // File transfer rows
    let files = filtered_file_indices(snap, ui);
    let file_top = right.y + 32.0;
    let file_h = (right.h - 34.0).max(60.0);
    let row_h = 34.0;
    let max_rows = (file_h / row_h).floor().max(1.0) as usize;
    let can_send = snap.localsend_active && !snap.localsend_peers.is_empty();
    for (slot, &orig_idx) in files.iter().take(max_rows).enumerate() {
        let fy = file_top + slot as f32 * row_h;
        let fr = RectDip::new(right.x, fy, right.w, row_h - 4.0);
        if fr.contains(x, y) {
            if can_send {
                let send_r = RectDip::new(fr.x + fr.w - 62.0, fr.y + 5.0, 34.0, 20.0);
                if send_r.contains(x, y) {
                    return UiAction::SendFileToPeer(orig_idx);
                }
            }
            let del = RectDip::new(fr.x + fr.w - 24.0, fr.y + 5.0, 20.0, 20.0);
            if del.contains(x, y) {
                return UiAction::RemoveStagedFile(orig_idx);
            }
            return UiAction::OpenStagedFile(orig_idx);
        }
    }

    UiAction::None
}
