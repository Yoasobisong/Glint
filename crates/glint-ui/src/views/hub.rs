use glint_core::{
    ClipEntry, ClipKind, ClipLayoutKind, Color4, HubSnapshot, ShelfTier, ThemePalette,
    TransferPhase, color_forms, split_link,
};
use glint_render::{IconKind, TextStyle, UiPainter};

use crate::state::{HubDrag, HubDragSource, RectDip, UiAction, UiViewState};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HubDropTarget {
    Category(String), // "fav" or category id
    FileTray,
    Peer(usize),
}

/// Computes the target right-side tray width: 38 DIP collapsed rail when empty & LocalSend OFF,
/// else `clamp(panel_w * 0.36, 170, 300)` matching `shelf-redesign-v1.html`.
pub fn tray_target_width(area: RectDip, snap: &HubSnapshot) -> f32 {
    let railed = snap.files.is_empty() && !snap.localsend_active && snap.incoming_offer.is_none();
    if railed {
        ShelfTier::RAIL_WIDTH
    } else {
        ShelfTier::tray_width(area.w + 44.0).min((area.w * 0.46).max(166.0))
    }
}

pub fn effective_tray_width(area: RectDip, snap: &HubSnapshot, ui: &UiViewState) -> f32 {
    if ui.hub_tray_synced {
        ui.hub_tray_w.value().clamp(ShelfTier::RAIL_WIDTH, (area.w * 0.48).max(ShelfTier::RAIL_WIDTH))
    } else {
        tray_target_width(area, snap)
    }
}

fn split_columns(area: RectDip, snap: &HubSnapshot, ui: &UiViewState) -> (RectDip, RectDip, bool, ShelfTier) {
    let panel_h = area.h + 52.0;
    let tier = ShelfTier::for_height(panel_h);
    let tray_w = effective_tray_width(area, snap, ui);
    let gap = 10.0;
    let max_tray = (area.w - 140.0 - gap).max(ShelfTier::RAIL_WIDTH);
    let tray_w = tray_w.min(max_tray);
    let left_w = (area.w - tray_w - gap).max(120.0);
    let left = RectDip::new(area.x, area.y, left_w, area.h);
    let right = RectDip::new(area.x + left_w + gap, area.y, (area.w - left_w - gap).max(ShelfTier::RAIL_WIDTH), area.h);
    let is_railed = tray_w <= 64.0 && snap.files.is_empty() && !snap.localsend_active && snap.incoming_offer.is_none();
    (left, right, is_railed, tier)
}

pub fn clip_list_rect(area: RectDip, snap: &HubSnapshot, ui: &UiViewState) -> RectDip {
    let (left, _, _, _) = split_columns(area, snap, ui);
    left
}

pub fn file_list_rect(area: RectDip, snap: &HubSnapshot, ui: &UiViewState) -> RectDip {
    let (_, right, _, _) = split_columns(area, snap, ui);
    right
}

fn clip_matches_query(c: &ClipEntry, q_lower: &str) -> bool {
    if q_lower.is_empty() {
        return true;
    }
    c.preview.to_lowercase().contains(q_lower)
        || c.full_text.to_lowercase().contains(q_lower)
        || c.source_app.to_lowercase().contains(q_lower)
        || c.kind.label().to_lowercase().contains(q_lower)
}

pub fn shown_clip_indices(snap: &HubSnapshot, ui: &UiViewState) -> Vec<usize> {
    let q = ui.hub_query.trim().to_lowercase();
    snap.clips
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            if let Some(kind) = ui.hub_kind_filter {
                if c.kind != kind {
                    return false;
                }
            }
            if let Some(cat) = ui.hub_cat_filter.as_deref() {
                if cat == "fav" {
                    if !c.pinned {
                        return false;
                    }
                } else if !c.categories.iter().any(|x| x == cat) {
                    return false;
                }
            } else if ui.clip_favorites_only && !c.pinned {
                return false;
            }
            clip_matches_query(c, &q)
        })
        .map(|(i, _)| i)
        .collect()
}

pub fn shown_file_indices(snap: &HubSnapshot, ui: &UiViewState) -> Vec<usize> {
    let q = ui.hub_query.trim().to_lowercase();
    snap.files
        .iter()
        .enumerate()
        .filter(|(_, f)| {
            q.is_empty()
                || f.name.to_lowercase().contains(&q)
                || f.fresh_label
                    .as_deref()
                    .is_some_and(|s| s.to_lowercase().contains(&q))
                || "文件".contains(&q)
        })
        .map(|(i, _)| i)
        .collect()
}

fn present_kinds(snap: &HubSnapshot) -> Vec<(ClipKind, usize)> {
    let mut out = Vec::new();
    for kind in ClipKind::ORDER {
        let count = snap.clips.iter().filter(|c| c.kind == kind).count();
        if count > 0 {
            out.push((kind, count));
        }
    }
    out
}

#[derive(Clone)]
struct HeaderTabLayout {
    rect: RectDip,
    label: String,
    count: Option<usize>,
    color: Option<Color4>,
    active: bool,
    action: UiAction,
    drop_cat_id: Option<String>,
}

struct ClipHeaderLayout {
    tabs: Vec<HeaderTabLayout>,
    divider_x: f32,
    plus_rect: RectDip,
    adding_box: Option<RectDip>,
    pause_rect: RectDip,
    clear_rect: RectDip,
}

fn text_width_est(s: &str, font_scale: f32) -> f32 {
    let mut w = 0.0_f32;
    for ch in s.chars() {
        w += if ch.is_ascii() { 6.2 } else { 11.4 };
    }
    w * font_scale
}

fn compute_clip_header(left: RectDip, snap: &HubSnapshot, ui: &UiViewState, tier: ShelfTier) -> ClipHeaderLayout {
    let h = 20.0;
    let y = left.y + (tier.head_h - h) * 0.5;
    let clear_rect = RectDip::new(left.x + left.w - 22.0, y, 22.0, h);
    let pause_rect = RectDip::new(clear_rect.x - 24.0, y, 22.0, h);
    let right_limit = pause_rect.x - 6.0;

    let mut tabs = Vec::new();
    let mut x = left.x;
    let present = present_kinds(snap);

    // Segment 1: automatic content-type filter (collapses to cycling button when narrow < 400 DIP)
    if left.w < 400.0 {
        let label = format!(
            "{} ⌄",
            ui.hub_kind_filter.map_or("全部", |k| k.label())
        );
        let w = (text_width_est(&label, 1.0) + 12.0).max(46.0);
        tabs.push(HeaderTabLayout {
            rect: RectDip::new(x, y, w, h),
            label,
            count: None,
            color: None,
            active: true,
            action: UiAction::CycleHubKindFilter,
            drop_cat_id: None,
        });
        x += w + 2.0;
    } else {
        let all_w = 36.0;
        tabs.push(HeaderTabLayout {
            rect: RectDip::new(x, y, all_w, h),
            label: "全部".into(),
            count: None,
            color: None,
            active: ui.hub_kind_filter.is_none(),
            action: UiAction::SetHubKindFilter(None),
            drop_cat_id: None,
        });
        x += all_w + 2.0;
        for (kind, count) in present {
            let label = kind.label().to_string();
            let cnt_str = count.to_string();
            let w = text_width_est(&label, 1.0) + text_width_est(&cnt_str, 0.88) + 14.0;
            if x + w + 90.0 > right_limit {
                break;
            }
            tabs.push(HeaderTabLayout {
                rect: RectDip::new(x, y, w, h),
                label,
                count: Some(count),
                color: None,
                active: ui.hub_kind_filter == Some(kind),
                action: UiAction::SetHubKindFilter(Some(kind)),
                drop_cat_id: None,
            });
            x += w + 2.0;
        }
    }

    let divider_x = x + 3.0;
    x = divider_x + 7.0;

    // Segment 2: ★ 常用 + user categories + '+' inline creator
    let fav_active = ui.hub_cat_filter.as_deref() == Some("fav") || ui.clip_favorites_only;
    let fav_w = 48.0;
    if x + fav_w <= right_limit {
        tabs.push(HeaderTabLayout {
            rect: RectDip::new(x, y, fav_w, h),
            label: "★ 常用".into(),
            count: None,
            color: None,
            active: fav_active,
            action: UiAction::SetHubCategoryFilter(1),
            drop_cat_id: Some("fav".into()),
        });
        x += fav_w + 2.0;
    }

    if left.w >= 310.0 {
        for (idx, cat) in snap.categories.iter().enumerate() {
            let w = (text_width_est(&cat.name, 1.0) + 20.0).clamp(38.0, 88.0);
            if x + w + 24.0 > right_limit {
                break;
            }
            tabs.push(HeaderTabLayout {
                rect: RectDip::new(x, y, w, h),
                label: cat.name.clone(),
                count: None,
                color: Some(Color4::from_hex(cat.color_hex, 1.0)),
                active: ui.hub_cat_filter.as_deref() == Some(cat.id.as_str()),
                action: UiAction::SetHubCategoryFilter(idx + 2),
                drop_cat_id: Some(cat.id.clone()),
            });
            x += w + 2.0;
        }
    }

    let (plus_rect, adding_box) = if ui.hub_adding_cat {
        let bw = 78.0_f32.min((right_limit - x).max(48.0));
        let r = RectDip::new(x, y + 1.0, bw, h - 2.0);
        (RectDip::new(0.0, 0.0, 0.0, 0.0), Some(r))
    } else if x + 22.0 <= right_limit {
        (RectDip::new(x, y, 22.0, h), None)
    } else {
        (RectDip::new(0.0, 0.0, 0.0, 0.0), None)
    };

    ClipHeaderLayout {
        tabs,
        divider_x,
        plus_rect,
        adding_box,
        pause_rect,
        clear_rect,
    }
}

struct PaletteTokens {
    tile: Color4,
    tile_h: Color4,
    tile_s: Color4,
    track: Color4,
    line: Color4,
    ink1: Color4,
    ink2: Color4,
    ink3: Color4,
    acc: Color4,
    sel: Color4,
    flash: Color4,
    danger: Color4,
    ok: Color4,
    warn: Color4,
}

fn hub_tokens(is_light: bool, is_glass: bool, alpha: f32) -> PaletteTokens {
    if is_light {
        PaletteTokens {
            tile: Color4::from_hex(0xE8E8EC, (if is_glass { 0.72 } else { 0.96 }) * alpha),
            tile_h: Color4::from_hex(0xDFDFE5, 0.94 * alpha),
            tile_s: Color4::from_hex(0xD5D5DD, 0.96 * alpha),
            track: Color4::from_hex(0xCFCFD8, 0.96 * alpha),
            line: Color4::from_hex(0xD6D6DD, 0.90 * alpha),
            ink1: Color4::from_hex(0x111113, alpha),
            ink2: Color4::from_hex(0x46464D, alpha),
            ink3: Color4::from_hex(0x70707A, alpha),
            acc: Color4::from_hex(0x1F5FE0, alpha),
            sel: Color4::from_hex(0xCFDCF7, 0.95 * alpha),
            flash: Color4::from_hex(0xBCD0F5, 0.98 * alpha),
            danger: Color4::from_hex(0xD23F31, alpha),
            ok: Color4::from_hex(0x0B8F5E, alpha),
            warn: Color4::from_hex(0xB26A00, alpha),
        }
    } else {
        PaletteTokens {
            tile: Color4::from_hex(0x141416, (if is_glass { 0.62 } else { 0.96 }) * alpha),
            tile_h: Color4::from_hex(0x1C1C1F, (if is_glass { 0.76 } else { 0.96 }) * alpha),
            tile_s: Color4::from_hex(0x232327, (if is_glass { 0.82 } else { 0.98 }) * alpha),
            track: Color4::from_hex(0x2B2B30, 0.96 * alpha),
            line: Color4::from_hex(0x26262B, 0.92 * alpha),
            ink1: Color4::from_hex(0xF5F5F7, alpha),
            ink2: Color4::from_hex(0xB9B9C0, alpha),
            ink3: Color4::from_hex(0x7F7F88, alpha),
            acc: Color4::from_hex(0x0A84FF, alpha),
            sel: Color4::from_hex(0x10294A, 0.95 * alpha),
            flash: Color4::from_hex(0x0D2F57, 0.98 * alpha),
            danger: Color4::from_hex(0xF2777F, alpha),
            ok: Color4::from_hex(0x3ECF8E, alpha),
            warn: Color4::from_hex(0xE5C890, alpha),
        }
    }
}

struct ClipRowButtons {
    items: Vec<(RectDip, &'static str, UiAction, bool)>,
}

fn clip_row_hover_actions(r: RectDip, clip: &ClipEntry, orig_idx: usize) -> ClipRowButtons {
    let mut items = Vec::new();
    let bh = 18.0;
    let by = r.y + (r.h - bh) * 0.5;
    let mut rx = r.x + r.w - 6.0;

    // Rightmost: ★ / ☆ toggle
    let star_w = 22.0;
    rx -= star_w;
    items.push((
        RectDip::new(rx, by, star_w, bh),
        if clip.pinned { "★" } else { "☆" },
        UiAction::PinClip(orig_idx),
        false,
    ));
    rx -= 3.0;

    match clip.kind {
        ClipKind::Link => {
            let w = 34.0;
            rx -= w;
            items.push((
                RectDip::new(rx, by, w, bh),
                "打开",
                UiAction::OpenClipUrl(orig_idx),
                false,
            ));
        }
        ClipKind::Color => {
            let w_hsl = 34.0;
            rx -= w_hsl;
            items.push((
                RectDip::new(rx, by, w_hsl, bh),
                "HSL",
                UiAction::PasteClipColorHsl(orig_idx),
                false,
            ));
            rx -= 3.0;
            let w_rgb = 34.0;
            rx -= w_rgb;
            items.push((
                RectDip::new(rx, by, w_rgb, bh),
                "RGB",
                UiAction::PasteClipColorRgb(orig_idx),
                false,
            ));
        }
        ClipKind::Image => {
            let w = 54.0;
            rx -= w;
            items.push((
                RectDip::new(rx, by, w, bh),
                "存为文件",
                UiAction::SaveClipToFile(orig_idx),
                false,
            ));
        }
        ClipKind::Text | ClipKind::Code => {
            let w = 44.0;
            rx -= w;
            items.push((
                RectDip::new(rx, by, w, bh),
                "纯文本",
                UiAction::PasteClipPlain(orig_idx),
                false,
            ));
            if clip.full_text.chars().count() > 42 || clip.lines > 2 {
                rx -= 3.0;
                let dw = 34.0;
                rx -= dw;
                items.push((
                    RectDip::new(rx, by, dw, bh),
                    "详情",
                    UiAction::SelectClipDetail(Some(orig_idx)),
                    false,
                ));
            }
        }
    }
    ClipRowButtons { items }
}

fn file_row_hover_actions(r: RectDip, missing: bool, orig_idx: usize) -> Vec<(RectDip, &'static str, UiAction, bool)> {
    let mut out = Vec::new();
    let bh = 18.0;
    let by = r.y + (r.h - bh) * 0.5;
    let mut rx = r.x + r.w - 6.0;
    let rw = 34.0;
    rx -= rw;
    out.push((
        RectDip::new(rx, by, rw, bh),
        "移除",
        UiAction::RemoveStagedFile(orig_idx),
        true,
    ));
    if !missing {
        rx -= 3.0;
        let lw = 34.0;
        rx -= lw;
        out.push((
            RectDip::new(rx, by, lw, bh),
            "位置",
            UiAction::RevealStagedFile(orig_idx),
            false,
        ));
    }
    out
}

fn tray_header_rects(right: RectDip, snap: &HubSnapshot, tier: ShelfTier) -> (Option<RectDip>, RectDip, Option<RectDip>) {
    let h = 20.0;
    let y = right.y + (tier.head_h - h) * 0.5;
    let mut rx = right.x + right.w - 8.0;
    let clear_r = if !snap.files.is_empty() {
        rx -= 22.0;
        let r = RectDip::new(rx, y, 22.0, h);
        rx -= 4.0;
        Some(r)
    } else {
        None
    };
    let ls_w = 64.0;
    rx -= ls_w;
    let ls_r = RectDip::new(rx, y, ls_w, h);

    let gone_count = snap.files.iter().filter(|f| f.missing).count();
    let clean_r = if gone_count > 0 {
        let label = format!("清理 {gone_count} 个失效");
        let cw = (text_width_est(&label, 0.90) + 10.0).min((ls_r.x - (right.x + 40.0) - 4.0).max(0.0));
        if cw >= 52.0 {
            Some(RectDip::new(right.x + 40.0, y + 1.0, cw, 18.0))
        } else {
            None
        }
    } else {
        None
    };
    (clean_r, ls_r, clear_r)
}

fn peer_pill_rects(right: RectDip, snap: &HubSnapshot) -> Vec<RectDip> {
    if !snap.localsend_active || snap.localsend_peers.is_empty() {
        return Vec::new();
    }
    let y = right.y + right.h - 32.0;
    let inner_x = right.x + 8.0;
    let inner_w = (right.w - 16.0).max(20.0);
    let n = snap.localsend_peers.len().min(4);
    let gap = 4.0;
    let pill_w = ((inner_w - gap * (n.saturating_sub(1)) as f32) / n as f32).max(26.0);
    (0..n)
        .map(|i| RectDip::new(inner_x + i as f32 * (pill_w + gap), y, pill_w, 26.0))
        .collect()
}

fn incoming_offer_rect(right: RectDip, tier: ShelfTier) -> RectDip {
    RectDip::new(right.x + 6.0, right.y + tier.head_h + 2.0, (right.w - 12.0).max(60.0), 46.0)
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    snap: &HubSnapshot,
    palette: &ThemePalette,
    _clip_layout: ClipLayoutKind,
    ui: &UiViewState,
    is_glass: bool,
    is_light: bool,
    time_sec: f32,
    alpha: f32,
) {
    let tok = hub_tokens(is_light, is_glass, alpha);
    let (left, right, is_railed, tier) = split_columns(area, snap, ui);
    let active_drag = ui.hub_drag.as_ref().filter(|d| d.active);
    let drop_target = active_drag.and_then(|d| hit_drop_target(area, snap, ui, d.cur_x, d.cur_y));

    // ==================== LEFT COLUMN: 剪贴板主体 ====================
    draw_clip_column(
        painter,
        left,
        snap,
        palette,
        &tok,
        ui,
        tier,
        is_glass,
        is_light,
        drop_target.as_ref(),
        alpha,
    );

    // ==================== RIGHT COLUMN: 文件托盘 / 38px 窄边 ====================
    if is_railed {
        draw_file_rail(
            painter,
            right,
            &tok,
            ui,
            drop_target == Some(HubDropTarget::FileTray),
            alpha,
        );
    } else {
        draw_file_tray(
            painter,
            right,
            snap,
            &tok,
            ui,
            tier,
            drop_target.as_ref(),
            is_light,
            time_sec,
            alpha,
        );
    }

    // ==================== FLOATING DRAG GHOST ====================
    if let Some(drag) = active_drag {
        let gw = (text_width_est(&drag.label, 0.95) + 22.0).clamp(72.0, 200.0);
        let gx = (drag.cur_x - gw * 0.5).clamp(area.x, area.x + area.w - gw);
        let gy = (drag.cur_y - 26.0).clamp(area.y, area.y + area.h - 24.0);
        painter.fill_round_rect(gx, gy, gw, 22.0, 11.0, tok.acc.with_alpha(0.92 * alpha));
        painter.draw_text(
            &drag.label,
            gx + 8.0,
            gy,
            gw - 16.0,
            22.0,
            TextStyle::MicroCenter,
            Color4::new(1.0, 1.0, 1.0, alpha),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_clip_column(
    painter: &mut UiPainter<'_>,
    left: RectDip,
    snap: &HubSnapshot,
    palette: &ThemePalette,
    tok: &PaletteTokens,
    ui: &UiViewState,
    tier: ShelfTier,
    is_glass: bool,
    is_light: bool,
    drop_target: Option<&HubDropTarget>,
    alpha: f32,
) {
    let hdr = compute_clip_header(left, snap, ui, tier);

    // Header tabs (Segment 1: Types | Segment 2: Favorites & Categories)
    for t in &hdr.tabs {
        let hovered = ui.hovered_pt.is_some_and(|(x, y)| t.rect.contains(x, y));
        let drag_over = t
            .drop_cat_id
            .as_ref()
            .is_some_and(|id| drop_target == Some(&HubDropTarget::Category(id.clone())));
        if drag_over {
            painter.fill_round_rect(t.rect.x, t.rect.y, t.rect.w, t.rect.h, 6.0, tok.sel);
        } else if hovered && !t.active {
            painter.fill_round_rect(t.rect.x, t.rect.y, t.rect.w, t.rect.h, 6.0, tok.tile);
        }
        let mut tx = t.rect.x + 5.0;
        if let Some(dot_col) = t.color {
            painter.fill_circle(tx + 3.0, t.rect.y + t.rect.h * 0.5, 3.0, dot_col.with_alpha(alpha));
            tx += 9.0;
        }
        let ink = if t.active || drag_over {
            tok.ink1
        } else if hovered {
            tok.ink2
        } else {
            tok.ink3
        };
        let label_text = if let Some(c) = t.count {
            format!("{} {c}", t.label)
        } else {
            t.label.clone()
        };
        painter.draw_text(
            &label_text,
            tx,
            t.rect.y,
            (t.rect.x + t.rect.w - tx - 3.0).max(16.0),
            t.rect.h,
            TextStyle::Caption,
            ink,
        );
        if t.active {
            painter.fill_round_rect(
                t.rect.x + 5.0,
                t.rect.y + t.rect.h - 1.5,
                (t.rect.w - 10.0).max(8.0),
                2.0,
                1.0,
                tok.acc,
            );
        }
    }

    // 1px vertical divider between Types and Categories
    painter.draw_line(
        hdr.divider_x,
        left.y + (tier.head_h - 12.0) * 0.5,
        hdr.divider_x,
        left.y + (tier.head_h + 12.0) * 0.5,
        1.0,
        tok.line,
    );

    // '+' button or inline category creation input
    if let Some(box_r) = hdr.adding_box {
        painter.fill_round_rect(box_r.x, box_r.y, box_r.w, box_r.h, 6.0, tok.tile_s);
        painter.stroke_round_rect(box_r.x, box_r.y, box_r.w, box_r.h, 6.0, 1.0, tok.acc);
        let text = if ui.hub_new_cat_name.is_empty() {
            "分类名，回车".to_string()
        } else {
            format!("{}|", ui.hub_new_cat_name)
        };
        painter.draw_text(
            &text,
            box_r.x + 5.0,
            box_r.y,
            box_r.w - 8.0,
            box_r.h,
            TextStyle::Micro,
            if ui.hub_new_cat_name.is_empty() { tok.ink3 } else { tok.ink1 },
        );
    } else if hdr.plus_rect.w > 0.0 {
        let hov = ui.hovered_pt.is_some_and(|(x, y)| hdr.plus_rect.contains(x, y));
        if hov {
            painter.fill_round_rect(hdr.plus_rect.x, hdr.plus_rect.y, hdr.plus_rect.w, hdr.plus_rect.h, 6.0, tok.tile_s);
        }
        painter.draw_icon(
            IconKind::Plus,
            hdr.plus_rect.x + 4.5,
            hdr.plus_rect.y + 3.5,
            13.0,
            if hov { tok.ink1 } else { tok.ink3 },
        );
    }

    // Segment 3: Pause/Resume & Clear icon buttons
    let pause_hov = ui.hovered_pt.is_some_and(|(x, y)| hdr.pause_rect.contains(x, y));
    if pause_hov {
        painter.fill_round_rect(hdr.pause_rect.x, hdr.pause_rect.y, hdr.pause_rect.w, hdr.pause_rect.h, 6.0, tok.tile_s);
    }
    painter.draw_icon(
        if snap.clipboard_paused { IconKind::Play } else { IconKind::Pause },
        hdr.pause_rect.x + 4.5,
        hdr.pause_rect.y + 3.5,
        13.0,
        if snap.clipboard_paused { tok.warn } else if pause_hov { tok.ink1 } else { tok.ink3 },
    );

    let clear_hov = ui.hovered_pt.is_some_and(|(x, y)| hdr.clear_rect.contains(x, y));
    if clear_hov {
        painter.fill_round_rect(hdr.clear_rect.x, hdr.clear_rect.y, hdr.clear_rect.w, hdr.clear_rect.h, 6.0, tok.tile_s);
    }
    painter.draw_icon(
        IconKind::Trash,
        hdr.clear_rect.x + 4.5,
        hdr.clear_rect.y + 3.5,
        13.0,
        if clear_hov { tok.ink1 } else { tok.ink3 },
    );

    let mut list_top = left.y + tier.head_h + 2.0;

    // Paused notice banner
    if snap.clipboard_paused {
        let br = RectDip::new(left.x, list_top, left.w, 22.0);
        painter.fill_round_rect(br.x, br.y, br.w, br.h, 6.0, tok.tile);
        painter.draw_text(
            "记录已暂停，新复制的内容不会进来",
            br.x + 8.0,
            br.y,
            (br.w - 50.0).max(40.0),
            br.h,
            TextStyle::Micro,
            tok.warn,
        );
        let resume_r = RectDip::new(br.x + br.w - 40.0, br.y, 34.0, br.h);
        painter.draw_text(
            "继续",
            resume_r.x,
            resume_r.y,
            resume_r.w,
            resume_r.h,
            TextStyle::MicroCenter,
            tok.ink1,
        );
        list_top += 24.0;
    }

    let has_bottom_bar = ui.hub_paste_queue.is_some() || ui.hub_selected_clips.len() > 1;
    let bottom_reserve = if has_bottom_bar { 32.0 } else { 0.0 };
    let list_h = (left.y + left.h - list_top - bottom_reserve).max(40.0);

    // Optional long-text detail overlay
    if let Some(detail_idx) = ui.clip_detail_idx
        && let Some(clip) = snap.clips.get(detail_idx)
    {
        draw_clip_detail(painter, RectDip::new(left.x, list_top, left.w, list_h), clip, palette, tok, ui, is_glass, is_light, alpha);
        return;
    }

    let indices = shown_clip_indices(snap, ui);
    if indices.is_empty() {
        let title = if !ui.hub_query.is_empty() {
            "没有匹配的内容"
        } else if ui.hub_cat_filter.is_some() || ui.clip_favorites_only {
            "这个分类还没有内容"
        } else {
            "复制的内容会显示在这里"
        };
        let sub = if !ui.hub_query.is_empty() {
            "试试来源或类型，例如“微信”“链接”"
        } else if ui.hub_cat_filter.is_some() || ui.clip_favorites_only {
            "把条目拖到分类名上即可归类"
        } else {
            "单击粘贴，Ctrl+单击多选，拖给设备发送"
        };
        let cy = list_top + list_h * 0.42;
        painter.draw_text(title, left.x + 8.0, cy - 10.0, left.w - 16.0, 18.0, TextStyle::CaptionCenter, tok.ink2);
        painter.draw_text(sub, left.x + 8.0, cy + 10.0, left.w - 16.0, 16.0, TextStyle::MicroCenter, tok.ink3);
    } else {
        let row_h = tier.clip_row_height();
        let max_rows = (list_h / row_h).floor().max(1.0) as usize;
        let max_scroll = indices.len().saturating_sub(max_rows);
        let start = ui.clip_scroll.min(max_scroll);

        painter.push_clip(left.x - 2.0, list_top, left.w + 4.0, list_h);
        for (slot, &orig_idx) in indices.iter().skip(start).take(max_rows).enumerate() {
            let clip = &snap.clips[orig_idx];
            let r = RectDip::new(left.x, list_top + slot as f32 * row_h, left.w, row_h);
            let selected = ui.hub_selected_clips.contains(&clip.id);
            let flashing = ui.copied_clip_id == Some(clip.id);
            let hovered = ui.hub_drag.as_ref().is_none_or(|d| !d.active)
                && ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));

            if flashing {
                painter.fill_round_rect(r.x, r.y + 0.5, r.w, r.h - 1.0, 6.0, tok.flash);
            } else if selected {
                painter.fill_round_rect(r.x, r.y + 0.5, r.w, r.h - 1.0, 6.0, tok.sel);
            } else if hovered {
                painter.fill_round_rect(r.x, r.y + 0.5, r.w, r.h - 1.0, 6.0, tok.tile_h);
            }

            // Left type badge (or 1..9 hotkey badge)
            let kx = r.x + 8.0;
            let ky = r.y + (r.h - 14.0) * 0.5;
            if ui.hub_key_mode && slot < 9 {
                painter.fill_round_rect(kx, ky, 14.0, 14.0, 4.0, tok.tile_s);
                painter.draw_text(
                    &(slot + 1).to_string(),
                    kx,
                    ky,
                    14.0,
                    14.0,
                    TextStyle::MicroCenter,
                    tok.ink1,
                );
            } else {
                let ic = match clip.kind {
                    ClipKind::Text => IconKind::TextLines,
                    ClipKind::Link => IconKind::Link,
                    ClipKind::Code => IconKind::Code,
                    ClipKind::Image => IconKind::Image,
                    ClipKind::Color => IconKind::Theme,
                };
                if clip.kind == ClipKind::Color {
                    if let Some((cr, cg, cb)) = clip.color_rgb {
                        painter.fill_round_rect(
                            kx + 1.0,
                            ky + 1.0,
                            12.0,
                            12.0,
                            3.0,
                            Color4::new(cr as f32 / 255.0, cg as f32 / 255.0, cb as f32 / 255.0, alpha),
                        );
                        painter.stroke_round_rect(kx + 1.0, ky + 1.0, 12.0, 12.0, 3.0, 0.75, tok.line);
                    } else {
                        painter.draw_icon(ic, kx + 1.0, ky + 1.0, 12.0, tok.ink3);
                    }
                } else {
                    painter.draw_icon(ic, kx + 1.0, ky + 1.0, 12.0, tok.ink3);
                }
            }

            // Right side: hover actions OR flash label / timestamp + marks
            let right_edge = r.x + r.w - 6.0;
            let mut body_right = right_edge;
            if hovered && !flashing {
                let acts = clip_row_hover_actions(r, clip, orig_idx);
                for (br, label, _, _) in &acts.items {
                    let bhov = ui.hovered_pt.is_some_and(|(x, y)| br.contains(x, y));
                    painter.fill_round_rect(
                        br.x,
                        br.y,
                        br.w,
                        br.h,
                        9.0,
                        if bhov { tok.acc } else { tok.track },
                    );
                    painter.draw_text(
                        label,
                        br.x,
                        br.y,
                        br.w,
                        br.h,
                        TextStyle::MicroCenter,
                        if bhov { Color4::new(1.0, 1.0, 1.0, alpha) } else { tok.ink1 },
                    );
                    body_right = body_right.min(br.x - 6.0);
                }
            } else {
                let aux_text = if flashing {
                    if ui.hub_flash_text.is_empty() { "已粘贴" } else { &ui.hub_flash_text }
                } else if tier.two_line_clip {
                    ""
                } else {
                    &clip.time_label
                };
                if !aux_text.is_empty() {
                    let aw = (text_width_est(aux_text, 0.88) + 4.0).clamp(32.0, 74.0);
                    painter.draw_text(
                        aux_text,
                        right_edge - aw,
                        r.y,
                        aw,
                        r.h,
                        TextStyle::MicroRight,
                        if flashing { tok.ink1 } else { tok.ink3 },
                    );
                    body_right = right_edge - aw - 6.0;
                }
            }

            // Category color dots & star mark
            let mut mx = body_right;
            for cid in clip.categories.iter().take(3).rev() {
                if let Some(cat) = snap.categories.iter().find(|c| &c.id == cid) {
                    mx -= 8.0;
                    painter.fill_circle(mx + 2.5, r.y + r.h * 0.5, 2.5, Color4::from_hex(cat.color_hex, alpha));
                }
            }
            if clip.pinned {
                mx -= 12.0;
                painter.draw_text("★", mx, r.y, 12.0, r.h, TextStyle::MicroCenter, tok.warn);
            }
            body_right = mx - 4.0;

            // Body content
            let mut bx = kx + 21.0;
            let l1_y = if tier.two_line_clip { r.y + 4.0 } else { r.y };
            let l1_h = if tier.two_line_clip { 19.0 } else { r.h };
            let bw = (body_right - bx).max(30.0);

            match clip.kind {
                ClipKind::Link => {
                    let (host, path) = split_link(&clip.full_text);
                    let host_w = (text_width_est(&host, 1.0) + 2.0).min(bw);
                    painter.draw_text(&host, bx, l1_y, host_w, l1_h, TextStyle::Caption, tok.ink1);
                    if !path.is_empty() && bw - host_w > 16.0 {
                        painter.draw_text(&path, bx + host_w, l1_y, bw - host_w, l1_h, TextStyle::Caption, tok.ink3);
                    }
                }
                ClipKind::Image => {
                    let thumb_w = 22.0;
                    let thumb_h = 14.0;
                    let ty = l1_y + (l1_h - thumb_h) * 0.5;
                    if let Some(bgra) = clip.image_bgra.as_deref() {
                        painter.draw_bgra_bitmap(bx, ty, thumb_w, thumb_h, 3.0, clip.image_w, clip.image_h, bgra, alpha);
                    } else {
                        painter.fill_round_rect(bx, ty, thumb_w, thumb_h, 3.0, tok.track);
                    }
                    bx += thumb_w + 6.0;
                    painter.draw_text(&clip.preview, bx, l1_y, (body_right - bx).max(24.0), l1_h, TextStyle::Caption, tok.ink1);
                }
                ClipKind::Color => {
                    painter.draw_text(&clip.preview, bx, l1_y, bw, l1_h, TextStyle::Caption, tok.ink1);
                }
                ClipKind::Text | ClipKind::Code => {
                    let more_tag = if clip.lines > 1 && !tier.two_line_clip {
                        format!(" +{} 行", clip.lines - 1)
                    } else {
                        String::new()
                    };
                    let tag_w = if more_tag.is_empty() { 0.0 } else { text_width_est(&more_tag, 0.88) + 4.0 };
                    painter.draw_text(
                        &clip.preview,
                        bx,
                        l1_y,
                        (bw - tag_w).max(24.0),
                        l1_h,
                        TextStyle::Caption,
                        tok.ink1,
                    );
                    if !more_tag.is_empty() && bw > tag_w + 26.0 {
                        let used = text_width_est(&clip.preview, 1.0).min(bw - tag_w);
                        painter.draw_text(
                            &more_tag,
                            bx + used,
                            l1_y,
                            tag_w,
                            l1_h,
                            TextStyle::Micro,
                            tok.ink3,
                        );
                    }
                }
            }

            // Two-line fact row (spacious height >= 280 DIP): Source · When · Char count / lines
            if tier.two_line_clip {
                let mut facts = Vec::new();
                if !clip.source_app.is_empty() {
                    facts.push(clip.source_app.clone());
                }
                if !clip.time_label.is_empty() {
                    facts.push(clip.time_label.clone());
                }
                if clip.kind == ClipKind::Color {
                    facts.push("HEX".into());
                } else if clip.kind != ClipKind::Image {
                    let chars = clip.full_text.chars().filter(|&c| c != '\r' && c != '\n').count();
                    let mut cnt = format!("{chars} 字");
                    if clip.lines > 1 {
                        cnt.push_str(&format!(" · {} 行", clip.lines));
                    }
                    facts.push(cnt);
                }
                let line2 = facts.join(" · ");
                painter.draw_text(
                    &line2,
                    kx + 21.0,
                    r.y + 23.0,
                    (body_right - (kx + 21.0)).max(30.0),
                    16.0,
                    TextStyle::Micro,
                    tok.ink3,
                );
            }
        }
        painter.pop_clip();
    }

    // Bottom capsule bar: Sequential Paste Queue OR Multi-Select actions
    if has_bottom_bar {
        let bar = RectDip::new(left.x, left.y + left.h - 28.0, left.w, 28.0);
        painter.fill_round_rect(bar.x, bar.y, bar.w, bar.h, 14.0, tok.tile_s);
        draw_bottom_capsule(painter, bar, snap, tok, ui, alpha);
    }
}

fn bottom_capsule_buttons(bar: RectDip, ui: &UiViewState) -> Vec<(RectDip, &'static str, UiAction, u8)> {
    // kind: 0 = normal, 1 = primary, 2 = danger
    let mut btns = Vec::new();
    let bh = 22.0;
    let by = bar.y + 3.0;
    let mut rx = bar.x + bar.w - 4.0;

    if ui.hub_paste_queue.is_some() {
        let w_end = 42.0;
        rx -= w_end;
        btns.push((RectDip::new(rx, by, w_end, bh), "结束", UiAction::StopSequentialPaste, 0));
        rx -= 4.0;
        let w_next = 72.0;
        rx -= w_next;
        btns.push((RectDip::new(rx, by, w_next, bh), "贴下一条", UiAction::StepSequentialPaste, 1));
    } else if ui.hub_selected_clips.len() > 1 {
        let specs: [(&str, f32, UiAction, u8); 5] = [
            ("✕", 24.0, UiAction::ClearClipSelection, 0),
            ("删除", 40.0, UiAction::DeleteSelectedClips, 2),
            ("★", 26.0, UiAction::PinSelectedClips, 0),
            ("依次粘贴", 62.0, UiAction::StartSequentialPaste, 0),
            ("合并粘贴", 62.0, UiAction::MergePasteSelected, 1),
        ];
        for (label, w, act, kind) in specs {
            rx -= w;
            btns.push((RectDip::new(rx, by, w, bh), label, act, kind));
            rx -= 3.0;
        }
    }
    btns
}

fn draw_bottom_capsule(
    painter: &mut UiPainter<'_>,
    bar: RectDip,
    snap: &HubSnapshot,
    tok: &PaletteTokens,
    ui: &UiViewState,
    alpha: f32,
) {
    let btns = bottom_capsule_buttons(bar, ui);
    let mut text_right = bar.x + bar.w - 8.0;
    for (r, label, _, kind) in &btns {
        let hov = ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));
        let bg = if *kind == 1 {
            tok.ink1
        } else if hov {
            tok.track
        } else {
            Color4::new(0.0, 0.0, 0.0, 0.0)
        };
        if bg.a > 0.01 {
            painter.fill_round_rect(r.x, r.y, r.w, r.h, 11.0, bg);
        }
        let fg = if *kind == 1 {
            if tok.ink1.r > 0.5 {
                Color4::new(0.04, 0.04, 0.05, alpha)
            } else {
                Color4::new(0.98, 0.98, 0.99, alpha)
            }
        } else if *kind == 2 {
            tok.danger
        } else {
            tok.ink1
        };
        painter.draw_text(label, r.x, r.y, r.w, r.h, TextStyle::MicroCenter, fg);
        text_right = text_right.min(r.x - 6.0);
    }

    let summary = if let Some((ids, at)) = &ui.hub_paste_queue {
        let next_label = ids
            .get(*at)
            .and_then(|id| snap.clips.iter().find(|c| c.id == *id))
            .map(|c| c.preview.as_str())
            .unwrap_or("");
        format!("依次粘贴 {} / {} · {}", at + 1, ids.len(), next_label)
    } else {
        format!(
            "已选 {} 条{}",
            ui.hub_selected_clips.len(),
            if snap.localsend_active { " · 点右下角设备可发送" } else { "" }
        )
    };
    painter.draw_text(
        &summary,
        bar.x + 12.0,
        bar.y,
        (text_right - bar.x - 12.0).max(20.0),
        bar.h,
        TextStyle::Micro,
        tok.ink2,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_clip_detail(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    clip: &ClipEntry,
    palette: &ThemePalette,
    tok: &PaletteTokens,
    ui: &UiViewState,
    is_glass: bool,
    is_light: bool,
    alpha: f32,
) {
    painter.draw_glass_tile(r.x, r.y, r.w, r.h, 11.0, is_glass, is_light, false, alpha);
    let back_r = RectDip::new(r.x + 8.0, r.y + 7.0, 52.0, 22.0);
    let back_hov = ui.hovered_pt.is_some_and(|(x, y)| back_r.contains(x, y));
    painter.fill_round_rect(
        back_r.x,
        back_r.y,
        back_r.w,
        back_r.h,
        6.0,
        if back_hov { tok.track } else { tok.tile_s },
    );
    painter.draw_text("← 返回", back_r.x, back_r.y, back_r.w, back_r.h, TextStyle::MicroCenter, tok.ink1);
    let meta = format!("{} · {} 字", clip.time_label, clip.full_text.chars().count());
    painter.draw_text(&meta, r.x + 68.0, r.y + 7.0, r.w - 78.0, 22.0, TextStyle::MicroRight, tok.ink3);
    painter.draw_line(r.x + 10.0, r.y + 34.0, r.x + r.w - 10.0, r.y + 34.0, 0.75, tok.line);

    let body: String = clip.full_text.chars().take(700).collect();
    painter.draw_text(
        &body,
        r.x + 12.0,
        r.y + 40.0,
        r.w - 24.0,
        (r.h - 78.0).max(36.0),
        TextStyle::WrapCaption,
        palette.text_primary.with_alpha(0.95 * alpha),
    );

    let foot_y = r.y + r.h - 30.0;
    let btn_paste = RectDip::new(r.x + r.w - 62.0, foot_y, 52.0, 22.0);
    let btn_copy = RectDip::new(r.x + r.w - 120.0, foot_y, 52.0, 22.0);
    let btn_pin = RectDip::new(r.x + 10.0, foot_y, 58.0, 22.0);
    painter.fill_round_rect(btn_paste.x, btn_paste.y, btn_paste.w, btn_paste.h, 6.0, tok.acc);
    painter.draw_text("粘贴", btn_paste.x, btn_paste.y, btn_paste.w, btn_paste.h, TextStyle::MicroCenter, Color4::new(1.0, 1.0, 1.0, alpha));
    painter.fill_round_rect(btn_copy.x, btn_copy.y, btn_copy.w, btn_copy.h, 6.0, tok.track);
    painter.draw_text("复制", btn_copy.x, btn_copy.y, btn_copy.w, btn_copy.h, TextStyle::MicroCenter, tok.ink1);
    painter.fill_round_rect(btn_pin.x, btn_pin.y, btn_pin.w, btn_pin.h, 6.0, tok.tile_s);
    painter.draw_text(
        if clip.pinned { "★ 已收藏" } else { "☆ 收藏" },
        btn_pin.x,
        btn_pin.y,
        btn_pin.w,
        btn_pin.h,
        TextStyle::MicroCenter,
        if clip.pinned { tok.warn } else { tok.ink2 },
    );
}

fn draw_file_rail(
    painter: &mut UiPainter<'_>,
    rail: RectDip,
    tok: &PaletteTokens,
    ui: &UiViewState,
    drag_over: bool,
    alpha: f32,
) {
    let hov = ui.hovered_pt.is_some_and(|(x, y)| rail.contains(x, y));
    painter.fill_round_rect(
        rail.x,
        rail.y,
        rail.w,
        rail.h,
        14.0,
        if hov { tok.tile_h } else { tok.tile },
    );
    if drag_over {
        painter.stroke_round_rect(rail.x + 1.0, rail.y + 1.0, rail.w - 2.0, rail.h - 2.0, 13.0, 1.5, tok.acc);
    }
    painter.draw_icon(
        IconKind::Tray,
        rail.x + (rail.w - 15.0) * 0.5,
        rail.y + 9.0,
        15.0,
        if drag_over { tok.acc } else if hov { tok.ink2 } else { tok.ink3 },
    );

    // Stacked vertical label: 文 件 中 转
    let chars = ['文', '件', '中', '转'];
    let start_y = rail.y + 32.0;
    let avail_h = (rail.h - 66.0).max(0.0);
    let step = 14.0;
    for (i, ch) in chars.iter().enumerate() {
        let cy = start_y + i as f32 * step;
        if cy + step > start_y + avail_h {
            break;
        }
        painter.draw_text(
            &ch.to_string(),
            rail.x,
            cy,
            rail.w,
            step,
            TextStyle::MicroCenter,
            if hov { tok.ink2 } else { tok.ink3 },
        );
    }

    // Bottom LocalSend quick-enable dot pill
    let dot_r = RectDip::new(rail.x + 8.0, rail.y + rail.h - 26.0, rail.w - 16.0, 20.0);
    let dot_hov = ui.hovered_pt.is_some_and(|(x, y)| dot_r.contains(x, y));
    painter.fill_round_rect(
        dot_r.x,
        dot_r.y,
        dot_r.w,
        dot_r.h,
        10.0,
        if dot_hov { tok.track } else { tok.tile_s },
    );
    painter.fill_circle(
        dot_r.x + dot_r.w * 0.5,
        dot_r.y + dot_r.h * 0.5,
        3.2,
        if dot_hov { tok.ok } else { tok.ink3.with_alpha(0.9 * alpha) },
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_file_tray(
    painter: &mut UiPainter<'_>,
    right: RectDip,
    snap: &HubSnapshot,
    tok: &PaletteTokens,
    ui: &UiViewState,
    tier: ShelfTier,
    drop_target: Option<&HubDropTarget>,
    _is_light: bool,
    time_sec: f32,
    alpha: f32,
) {
    painter.fill_round_rect(right.x, right.y, right.w, right.h, 14.0, tok.tile);
    if drop_target == Some(&HubDropTarget::FileTray) {
        painter.stroke_round_rect(right.x + 1.0, right.y + 1.0, right.w - 2.0, right.h - 2.0, 13.0, 1.5, tok.acc);
    }

    // Tray header
    let (clean_r, ls_r, clear_r) = tray_header_rects(right, snap, tier);
    painter.draw_text(
        "文件",
        right.x + 10.0,
        right.y,
        34.0,
        tier.head_h,
        TextStyle::Caption,
        tok.ink1,
    );
    if let Some(cr) = clean_r {
        let gone_count = snap.files.iter().filter(|f| f.missing).count();
        let hov = ui.hovered_pt.is_some_and(|(x, y)| cr.contains(x, y));
        painter.fill_round_rect(cr.x, cr.y, cr.w, cr.h, 9.0, if hov { tok.acc } else { tok.track });
        painter.draw_text(
            &format!("清理 {gone_count} 个失效"),
            cr.x,
            cr.y,
            cr.w,
            cr.h,
            TextStyle::MicroCenter,
            if hov { Color4::new(1.0, 1.0, 1.0, alpha) } else { tok.ink1 },
        );
    } else if !snap.files.is_empty() && ls_r.x - (right.x + 42.0) > 28.0 {
        painter.draw_text(
            &format!("{} 项", snap.files.len()),
            right.x + 42.0,
            right.y,
            (ls_r.x - (right.x + 44.0)).max(24.0),
            tier.head_h,
            TextStyle::Micro,
            tok.ink3,
        );
    }

    // LocalSend toggle pill inside tray header
    let ls_hov = ui.hovered_pt.is_some_and(|(x, y)| ls_r.contains(x, y));
    painter.fill_round_rect(
        ls_r.x,
        ls_r.y,
        ls_r.w,
        ls_r.h,
        10.0,
        if ls_hov { tok.track } else { tok.tile_s },
    );
    painter.fill_circle(
        ls_r.x + 8.5,
        ls_r.y + ls_r.h * 0.5,
        2.8,
        if snap.localsend_active { tok.ok } else { tok.ink3 },
    );
    painter.draw_text(
        "LocalSend",
        ls_r.x + 14.5,
        ls_r.y,
        ls_r.w - 16.5,
        ls_r.h,
        TextStyle::Micro,
        if ls_hov || snap.localsend_active { tok.ink1 } else { tok.ink2 },
    );

    if let Some(tr) = clear_r {
        let thov = ui.hovered_pt.is_some_and(|(x, y)| tr.contains(x, y));
        if thov {
            painter.fill_round_rect(tr.x, tr.y, tr.w, tr.h, 6.0, tok.tile_s);
        }
        painter.draw_icon(IconKind::Trash, tr.x + 4.5, tr.y + 3.5, 13.0, if thov { tok.ink1 } else { tok.ink3 });
    }

    let mut list_top = right.y + tier.head_h + 2.0;

    // Inline incoming LocalSend accept/refuse bar (replaces simplified right orb animation)
    if let Some(offer) = snap.incoming_offer.as_ref() {
        let ob = incoming_offer_rect(right, tier);
        painter.fill_round_rect(ob.x, ob.y, ob.w, ob.h, 10.0, tok.sel);
        painter.stroke_round_rect(ob.x, ob.y, ob.w, ob.h, 10.0, 1.0, tok.acc.with_alpha(0.65 * alpha));
        let title = format!("{} 想发送 {}", offer.peer_alias, offer.summary);
        painter.draw_text(&title, ob.x + 8.0, ob.y + 4.0, ob.w - 16.0, 16.0, TextStyle::Micro, tok.ink1);
        let acc_r = RectDip::new(ob.x + 8.0, ob.y + 23.0, 48.0, 18.0);
        let ref_r = RectDip::new(ob.x + 60.0, ob.y + 23.0, 48.0, 18.0);
        painter.fill_round_rect(acc_r.x, acc_r.y, acc_r.w, acc_r.h, 9.0, tok.acc);
        painter.draw_text("接受", acc_r.x, acc_r.y, acc_r.w, acc_r.h, TextStyle::MicroCenter, Color4::new(1.0, 1.0, 1.0, alpha));
        painter.fill_round_rect(ref_r.x, ref_r.y, ref_r.w, ref_r.h, 9.0, tok.track);
        painter.draw_text("拒绝", ref_r.x, ref_r.y, ref_r.w, ref_r.h, TextStyle::MicroCenter, tok.ink1);
        list_top = ob.y + ob.h + 4.0;
    }

    let devs_reserve = if snap.localsend_active { 34.0 } else { 6.0 };
    let list_h = (right.y + right.h - list_top - devs_reserve).max(24.0);
    let files = shown_file_indices(snap, ui);

    if files.is_empty() {
        let title = if !ui.hub_query.is_empty() { "没有匹配的文件" } else { "把文件拖到这里" };
        let sub = if !ui.hub_query.is_empty() {
            ""
        } else if snap.localsend_active {
            "别的设备发来的也会收在这里"
        } else {
            "只记位置，不复制文件"
        };
        let cy = list_top + list_h * 0.44;
        painter.draw_text(title, right.x + 8.0, cy - 9.0, right.w - 16.0, 17.0, TextStyle::CaptionCenter, tok.ink2);
        if !sub.is_empty() {
            painter.draw_text(sub, right.x + 8.0, cy + 9.0, right.w - 16.0, 15.0, TextStyle::MicroCenter, tok.ink3);
        }
    } else {
        let row_h = tier.file_row_height();
        let max_rows = (list_h / row_h).floor().max(1.0) as usize;
        let max_scroll = files.len().saturating_sub(max_rows);
        let start = ui.file_scroll.min(max_scroll);

        painter.push_clip(right.x + 4.0, list_top, right.w - 8.0, list_h);
        for (slot, &orig_idx) in files.iter().skip(start).take(max_rows).enumerate() {
            let f = &snap.files[orig_idx];
            let r = RectDip::new(right.x + 6.0, list_top + slot as f32 * row_h, right.w - 12.0, row_h);
            let flashing = ui.hub_flash_file_id == Some(f.id);
            let hovered = ui.hub_drag.as_ref().is_none_or(|d| !d.active)
                && ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));

            if flashing {
                painter.fill_round_rect(r.x, r.y + 0.5, r.w, r.h - 1.0, 6.0, tok.flash);
            } else if hovered {
                painter.fill_round_rect(r.x, r.y + 0.5, r.w, r.h - 1.0, 6.0, tok.tile_s);
            }

            // Colored file / folder badge matching `shelf-redesign-v1.html` `.fic`
            let ic_alpha = if f.missing { 0.45 * alpha } else { alpha };
            let ic_col = Color4::from_hex(f.accent_hex, ic_alpha);
            let ix = r.x + 6.0;
            if f.is_dir {
                let iy = r.y + (r.h - 13.0) * 0.5;
                painter.fill_round_rect(ix, iy - 2.5, 7.0, 3.5, 1.5, ic_col);
                painter.fill_round_rect(ix, iy, 16.0, 13.0, 3.0, ic_col);
            } else {
                let iy = r.y + (r.h - 18.0) * 0.5;
                painter.fill_round_rect(ix, iy, 15.0, 18.0, 3.0, ic_col);
                // Dog-ear notch top-right
                painter.fill_round_rect(ix + 10.5, iy - 0.5, 5.0, 5.0, 1.0, tok.tile);
            }

            let mut right_bound = r.x + r.w - 6.0;
            if hovered && !flashing {
                for (br, label, _, is_danger) in file_row_hover_actions(r, f.missing, orig_idx) {
                    let bhov = ui.hovered_pt.is_some_and(|(x, y)| br.contains(x, y));
                    let bg = if bhov {
                        if is_danger { tok.danger } else { tok.acc }
                    } else {
                        tok.track
                    };
                    painter.fill_round_rect(br.x, br.y, br.w, br.h, 9.0, bg);
                    painter.draw_text(
                        label,
                        br.x,
                        br.y,
                        br.w,
                        br.h,
                        TextStyle::MicroCenter,
                        if bhov { Color4::new(1.0, 1.0, 1.0, alpha) } else { tok.ink1 },
                    );
                    right_bound = right_bound.min(br.x - 4.0);
                }
            }

            let meta = if f.missing {
                "已不存在".to_string()
            } else if let Some(fresh) = f.fresh_label.as_deref() {
                fresh.to_string()
            } else if f.is_dir {
                let items_s = format!("{} 项", f.item_count);
                if tier.two_line_file && !f.date_label.is_empty() {
                    format!("{items_s} · {}", f.date_label)
                } else {
                    items_s
                }
            } else {
                let sz = format_size(f.size_bytes);
                if tier.two_line_file && !f.date_label.is_empty() {
                    format!("{sz} · {}", f.date_label)
                } else {
                    sz
                }
            };

            let meta_col = if f.missing {
                tok.warn
            } else if f.fresh_label.is_some() {
                tok.ok
            } else {
                tok.ink3
            };

            let bx = ix + 22.0;
            if tier.two_line_file {
                if flashing {
                    let fw = 42.0;
                    painter.draw_text(
                        if ui.hub_flash_text.is_empty() { "已粘贴" } else { &ui.hub_flash_text },
                        r.x + r.w - fw - 4.0,
                        r.y,
                        fw,
                        r.h,
                        TextStyle::MicroRight,
                        tok.ink1,
                    );
                    right_bound = right_bound.min(r.x + r.w - fw - 8.0);
                }
                let bw = (right_bound - bx).max(24.0);
                let top_pad = ((r.h - 29.0) * 0.5).max(1.5);
                painter.draw_text(
                    &f.name,
                    bx,
                    r.y + top_pad,
                    bw,
                    15.5,
                    TextStyle::Caption,
                    if f.missing { tok.ink1.with_alpha(0.45 * alpha) } else { tok.ink1 },
                );
                painter.draw_text(&meta, bx, r.y + top_pad + 15.0, bw, 13.5, TextStyle::Micro, meta_col);
            } else {
                if !hovered || flashing {
                    let aux = if flashing { "已粘贴" } else { &meta };
                    let aw = (text_width_est(aux, 0.85) + 4.0).clamp(32.0, 72.0);
                    painter.draw_text(
                        aux,
                        r.x + r.w - aw - 4.0,
                        r.y,
                        aw,
                        r.h,
                        TextStyle::MicroRight,
                        if flashing { tok.ink1 } else { meta_col },
                    );
                    right_bound = right_bound.min(r.x + r.w - aw - 8.0);
                }
                painter.draw_text(
                    &f.name,
                    bx,
                    r.y,
                    (right_bound - bx).max(24.0),
                    r.h,
                    TextStyle::Caption,
                    if f.missing { tok.ink1.with_alpha(0.45 * alpha) } else { tok.ink1 },
                );
            }
        }
        painter.pop_clip();
    }

    // Bottom LocalSend Device Capsules row
    if snap.localsend_active {
        let dev_y = right.y + right.h - 32.0;
        if !snap.localsend_error.is_empty() {
            painter.draw_text(
                &snap.localsend_error,
                right.x + 8.0,
                dev_y,
                right.w - 16.0,
                26.0,
                TextStyle::MicroCenter,
                tok.danger,
            );
        } else if snap.localsend_peers.is_empty() {
            let hint_r = RectDip::new(right.x + 8.0, dev_y, right.w - 16.0, 26.0);
            let hhov = ui.hovered_pt.is_some_and(|(x, y)| hint_r.contains(x, y));
            painter.draw_text(
                "正在查找设备… 请在对方设备上打开 LocalSend",
                hint_r.x,
                hint_r.y,
                hint_r.w,
                hint_r.h,
                TextStyle::MicroCenter,
                if hhov { tok.ink2 } else { tok.ink3 },
            );
        } else {
            let pills = peer_pill_rects(right, snap);
            for (idx, (peer, pr)) in snap.localsend_peers.iter().zip(pills.iter()).enumerate() {
                let xfer = snap
                    .active_transfer
                    .as_ref()
                    .filter(|t| t.peer_fingerprint.eq_ignore_ascii_case(&peer.fingerprint));
                let hov = ui.hovered_pt.is_some_and(|(x, y)| pr.contains(x, y));
                let drag_over = drop_target == Some(&HubDropTarget::Peer(idx));
                let ready = xfer.is_none() && !ui.hub_selected_clips.is_empty();

                let bg = if drag_over || (ready && hov) {
                    tok.acc
                } else if hov {
                    tok.track
                } else {
                    tok.tile_s
                };
                painter.fill_round_rect(pr.x, pr.y, pr.w, pr.h, 13.0, bg);

                // Liquid is conducted only along the main island, never beneath file/peer tiles.

                let fg = if drag_over || (ready && hov) {
                    Color4::new(1.0, 1.0, 1.0, alpha)
                } else if let Some(tr) = xfer {
                    match tr.phase {
                        TransferPhase::Done => tok.ok,
                        TransferPhase::Failed => tok.danger,
                        _ => tok.ink1,
                    }
                } else if hov {
                    tok.ink1
                } else {
                    tok.ink2
                };

                let icon_alpha = if xfer.is_some_and(|t| t.phase == TransferPhase::Waiting) {
                    0.35 + 0.65 * ((time_sec * 4.0).sin() * 0.5 + 0.5)
                } else {
                    1.0
                };
                let icon = if xfer.is_some_and(|t| t.phase == TransferPhase::Done) {
                    IconKind::Check
                } else if peer.mobile {
                    IconKind::Phone
                } else {
                    IconKind::Desktop
                };

                let label = match xfer {
                    None => peer.alias.clone(),
                    Some(t) => match t.phase {
                        TransferPhase::Waiting => "等待接受".into(),
                        TransferPhase::Running => format!("{}%", (t.fraction * 100.0).round() as u32),
                        TransferPhase::Done => {
                            if t.outcome.is_empty() { "已发送".into() } else { t.outcome.clone() }
                        }
                        TransferPhase::Failed => {
                            if t.outcome.is_empty() { "已取消".into() } else { t.outcome.clone() }
                        }
                        TransferPhase::Idle => peer.alias.clone(),
                    },
                };

                let tight = pr.w < 48.0 && xfer.is_none();
                if tight {
                    painter.draw_icon(
                        icon,
                        pr.x + (pr.w - 12.0) * 0.5,
                        pr.y + (pr.h - 12.0) * 0.5,
                        12.0,
                        fg.with_alpha(fg.a * icon_alpha),
                    );
                } else {
                    let tw = text_width_est(&label, 0.88).min((pr.w - 23.0).max(14.0));
                    let total = 11.0 + 4.0 + tw;
                    let sx = pr.x + ((pr.w - total) * 0.5).max(6.0);
                    painter.draw_icon(
                        icon,
                        sx,
                        pr.y + (pr.h - 11.0) * 0.5,
                        11.0,
                        fg.with_alpha(fg.a * icon_alpha),
                    );
                    painter.draw_text(
                        &label,
                        sx + 15.0,
                        pr.y,
                        (pr.x + pr.w - (sx + 15.0) - 4.0).max(12.0),
                        pr.h,
                        TextStyle::Micro,
                        fg,
                    );
                }
            }
        }
    }
}

fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

/// Detects starting a panel-internal drag from a clipboard entry row or file row.
pub fn begin_drag(
    area: RectDip,
    snap: &HubSnapshot,
    ui: &UiViewState,
    x: f32,
    y: f32,
) -> Option<HubDrag> {
    if ui.clip_detail_idx.is_some() {
        return None;
    }
    let (left, right, is_railed, tier) = split_columns(area, snap, ui);

    // 1. Check clipboard rows
    let mut list_top = left.y + tier.head_h + 2.0;
    if snap.clipboard_paused {
        list_top += 24.0;
    }
    let has_bottom_bar = ui.hub_paste_queue.is_some() || ui.hub_selected_clips.len() > 1;
    let list_h = (left.y + left.h - list_top - if has_bottom_bar { 32.0 } else { 0.0 }).max(40.0);
    if RectDip::new(left.x, list_top, left.w, list_h).contains(x, y) {
        let indices = shown_clip_indices(snap, ui);
        let row_h = tier.clip_row_height();
        let max_rows = (list_h / row_h).floor().max(1.0) as usize;
        let start = ui.clip_scroll.min(indices.len().saturating_sub(max_rows));
        let slot = ((y - list_top) / row_h).floor() as usize;
        if let Some(&orig_idx) = indices.get(start + slot) {
            let clip = &snap.clips[orig_idx];
            let r = RectDip::new(left.x, list_top + slot as f32 * row_h, left.w, row_h);
            // Don't hijack hover action buttons
            for (br, _, _, _) in clip_row_hover_actions(r, clip, orig_idx).items {
                if br.contains(x, y) {
                    return None;
                }
            }
            let ids = if ui.hub_selected_clips.contains(&clip.id) {
                ui.hub_selected_clips.clone()
            } else {
                vec![clip.id]
            };
            let label = if ids.len() > 1 {
                format!("{} 条内容", ids.len())
            } else {
                clip.preview.chars().take(18).collect()
            };
            return Some(HubDrag {
                source: HubDragSource::Clip,
                clip_ids: ids,
                file_idx: None,
                label,
                start_x: x,
                start_y: y,
                cur_x: x,
                cur_y: y,
                active: false,
            });
        }
    }

    // 2. Check file rows (when expanded)
    if !is_railed {
        let mut f_top = right.y + tier.head_h + 2.0;
        if snap.incoming_offer.is_some() {
            f_top = incoming_offer_rect(right, tier).y + 50.0;
        }
        let f_h = (right.y + right.h - f_top - if snap.localsend_active { 34.0 } else { 6.0 }).max(24.0);
        if RectDip::new(right.x + 6.0, f_top, right.w - 12.0, f_h).contains(x, y) {
            let files = shown_file_indices(snap, ui);
            let row_h = tier.file_row_height();
            let max_rows = (f_h / row_h).floor().max(1.0) as usize;
            let start = ui.file_scroll.min(files.len().saturating_sub(max_rows));
            let slot = ((y - f_top) / row_h).floor() as usize;
            if let Some(&orig_idx) = files.get(start + slot) {
                let f = &snap.files[orig_idx];
                if f.missing {
                    return None;
                }
                let r = RectDip::new(right.x + 6.0, f_top + slot as f32 * row_h, right.w - 12.0, row_h);
                for (br, _, _, _) in file_row_hover_actions(r, f.missing, orig_idx) {
                    if br.contains(x, y) {
                        return None;
                    }
                }
                return Some(HubDrag {
                    source: HubDragSource::File,
                    clip_ids: Vec::new(),
                    file_idx: Some(orig_idx),
                    label: f.name.chars().take(18).collect(),
                    start_x: x,
                    start_y: y,
                    cur_x: x,
                    cur_y: y,
                    active: false,
                });
            }
        }
    }
    None
}

/// Resolves which drop target lies under `(x, y)` during an active panel-internal drag.
pub fn hit_drop_target(
    area: RectDip,
    snap: &HubSnapshot,
    ui: &UiViewState,
    x: f32,
    y: f32,
) -> Option<HubDropTarget> {
    let drag = ui.hub_drag.as_ref()?;
    let (left, right, is_railed, tier) = split_columns(area, snap, ui);

    // 1. LocalSend peer pills accept BOTH clips and files
    if !is_railed && snap.localsend_active {
        for (idx, pr) in peer_pill_rects(right, snap).into_iter().enumerate() {
            if pr.contains(x, y) {
                return Some(HubDropTarget::Peer(idx));
            }
        }
    }

    // 2. Clips can drop onto Category tabs (favorites or custom) OR onto File Tray / Rail (save as file)
    if drag.source == HubDragSource::Clip {
        let hdr = compute_clip_header(left, snap, ui, tier);
        for t in hdr.tabs {
            if let Some(cat_id) = t.drop_cat_id {
                if t.rect.contains(x, y) {
                    return Some(HubDropTarget::Category(cat_id));
                }
            }
        }
        if right.contains(x, y) {
            return Some(HubDropTarget::FileTray);
        }
    }
    None
}

/// Returns the staged file index if `(x, y)` double-clicked a valid file row (to reveal in Explorer).
pub fn double_click_file(
    area: RectDip,
    snap: &HubSnapshot,
    ui: &UiViewState,
    x: f32,
    y: f32,
) -> Option<usize> {
    let (_, right, is_railed, tier) = split_columns(area, snap, ui);
    if is_railed {
        return None;
    }
    let mut f_top = right.y + tier.head_h + 2.0;
    if snap.incoming_offer.is_some() {
        f_top = incoming_offer_rect(right, tier).y + 50.0;
    }
    let f_h = (right.y + right.h - f_top - if snap.localsend_active { 34.0 } else { 6.0 }).max(24.0);
    if !RectDip::new(right.x + 6.0, f_top, right.w - 12.0, f_h).contains(x, y) {
        return None;
    }
    let files = shown_file_indices(snap, ui);
    let row_h = tier.file_row_height();
    let max_rows = (f_h / row_h).floor().max(1.0) as usize;
    let start = ui.file_scroll.min(files.len().saturating_sub(max_rows));
    let slot = ((y - f_top) / row_h).floor() as usize;
    let &orig_idx = files.get(start + slot)?;
    if snap.files[orig_idx].missing {
        None
    } else {
        Some(orig_idx)
    }
}

pub fn hit_test(
    area: RectDip,
    x: f32,
    y: f32,
    snap: &HubSnapshot,
    _clip_layout: ClipLayoutKind,
    ui: &UiViewState,
    ctrl_down: bool,
) -> UiAction {
    let (left, right, is_railed, tier) = split_columns(area, snap, ui);

    // 1. Clipboard Header
    let hdr = compute_clip_header(left, snap, ui, tier);
    for t in &hdr.tabs {
        if t.rect.contains(x, y) {
            return t.action;
        }
    }
    if hdr.plus_rect.w > 0.0 && hdr.plus_rect.contains(x, y) {
        return UiAction::BeginAddHubCategory;
    }
    if hdr.pause_rect.contains(x, y) {
        return UiAction::ToggleClipPause;
    }
    if hdr.clear_rect.contains(x, y) {
        return UiAction::ClearClips;
    }

    // 2. Left Column body
    let mut list_top = left.y + tier.head_h + 2.0;
    if snap.clipboard_paused {
        let br = RectDip::new(left.x, list_top, left.w, 22.0);
        if br.contains(x, y) {
            return UiAction::ToggleClipPause;
        }
        list_top += 24.0;
    }

    let has_bottom_bar = ui.hub_paste_queue.is_some() || ui.hub_selected_clips.len() > 1;
    if has_bottom_bar {
        let bar = RectDip::new(left.x, left.y + left.h - 28.0, left.w, 28.0);
        if bar.contains(x, y) {
            for (br, _, act, _) in bottom_capsule_buttons(bar, ui) {
                if br.contains(x, y) {
                    return act;
                }
            }
            return UiAction::None;
        }
    }

    let list_h = (left.y + left.h - list_top - if has_bottom_bar { 32.0 } else { 0.0 }).max(40.0);

    // Detail overlay hits
    if let Some(detail_idx) = ui.clip_detail_idx
        && detail_idx < snap.clips.len()
        && RectDip::new(left.x, list_top, left.w, list_h).contains(x, y)
    {
        let back_r = RectDip::new(left.x + 8.0, list_top + 7.0, 52.0, 22.0);
        if back_r.contains(x, y) {
            return UiAction::SelectClipDetail(None);
        }
        let foot_y = list_top + list_h - 30.0;
        if RectDip::new(left.x + left.w - 62.0, foot_y, 52.0, 22.0).contains(x, y) {
            return UiAction::PasteClip(detail_idx);
        }
        if RectDip::new(left.x + left.w - 120.0, foot_y, 52.0, 22.0).contains(x, y) {
            return UiAction::CopyClip(detail_idx);
        }
        if RectDip::new(left.x + 10.0, foot_y, 58.0, 22.0).contains(x, y) {
            return UiAction::PinClip(detail_idx);
        }
        return UiAction::None;
    }

    // Clipboard rows hits
    if RectDip::new(left.x, list_top, left.w, list_h).contains(x, y) {
        let indices = shown_clip_indices(snap, ui);
        let row_h = tier.clip_row_height();
        let max_rows = (list_h / row_h).floor().max(1.0) as usize;
        let start = ui.clip_scroll.min(indices.len().saturating_sub(max_rows));
        let slot = ((y - list_top) / row_h).floor() as usize;
        if let Some(&orig_idx) = indices.get(start + slot) {
            let clip = &snap.clips[orig_idx];
            let r = RectDip::new(left.x, list_top + slot as f32 * row_h, left.w, row_h);
            for (br, _, act, _) in clip_row_hover_actions(r, clip, orig_idx).items {
                if br.contains(x, y) {
                    return act;
                }
            }
            if ctrl_down {
                return UiAction::ToggleSelectClip(clip.id);
            }
            return UiAction::CopyClip(orig_idx);
        } else if !ui.hub_selected_clips.is_empty() {
            return UiAction::ClearClipSelection;
        }
    }

    // 3. Right Column: collapsed rail OR expanded file tray
    if is_railed {
        if right.contains(x, y) {
            // Clicking bottom LocalSend dot (or clicking rail) turns LocalSend on / expands tray
            let dot_r = RectDip::new(right.x + 4.0, right.y + right.h - 30.0, right.w - 8.0, 26.0);
            if dot_r.contains(x, y) {
                return UiAction::ToggleLocalSend;
            }
            return UiAction::ToggleLocalSend;
        }
        return UiAction::None;
    }

    if !right.contains(x, y) {
        return UiAction::None;
    }

    let (clean_r, ls_r, clear_r) = tray_header_rects(right, snap, tier);
    if clean_r.is_some_and(|r| r.contains(x, y)) {
        return UiAction::CleanMissingFiles;
    }
    if ls_r.contains(x, y) {
        return UiAction::ToggleLocalSend;
    }
    if clear_r.is_some_and(|r| r.contains(x, y)) {
        return UiAction::ClearStagedFiles;
    }

    // Incoming LocalSend Offer accept/refuse buttons
    let mut f_top = right.y + tier.head_h + 2.0;
    if snap.incoming_offer.is_some() {
        let ob = incoming_offer_rect(right, tier);
        let acc_r = RectDip::new(ob.x + 8.0, ob.y + 23.0, 48.0, 18.0);
        let ref_r = RectDip::new(ob.x + 60.0, ob.y + 23.0, 48.0, 18.0);
        if acc_r.contains(x, y) {
            return UiAction::AcceptLocalSendOffer;
        }
        if ref_r.contains(x, y) {
            return UiAction::RefuseLocalSendOffer;
        }
        f_top = ob.y + ob.h + 4.0;
    }

    // LocalSend bottom device capsules
    if snap.localsend_active {
        let dev_y = right.y + right.h - 32.0;
        if snap.localsend_peers.is_empty() && snap.localsend_error.is_empty() {
            if RectDip::new(right.x + 8.0, dev_y, right.w - 16.0, 26.0).contains(x, y) {
                return UiAction::FindLocalSendPeers;
            }
        } else {
            for (idx, pr) in peer_pill_rects(right, snap).into_iter().enumerate() {
                if pr.contains(x, y) {
                    let peer = &snap.localsend_peers[idx];
                    let active_here = snap.active_transfer.as_ref().is_some_and(|t| {
                        t.peer_fingerprint.eq_ignore_ascii_case(&peer.fingerprint)
                            && matches!(t.phase, TransferPhase::Waiting | TransferPhase::Running)
                    });
                    if active_here {
                        return UiAction::CancelLocalSendTransfer;
                    }
                    return UiAction::ClickLocalSendPeer(idx);
                }
            }
        }
    }

    // File rows
    let f_h = (right.y + right.h - f_top - if snap.localsend_active { 34.0 } else { 6.0 }).max(24.0);
    if RectDip::new(right.x + 6.0, f_top, right.w - 12.0, f_h).contains(x, y) {
        let files = shown_file_indices(snap, ui);
        let row_h = tier.file_row_height();
        let max_rows = (f_h / row_h).floor().max(1.0) as usize;
        let start = ui.file_scroll.min(files.len().saturating_sub(max_rows));
        let slot = ((y - f_top) / row_h).floor() as usize;
        if let Some(&orig_idx) = files.get(start + slot) {
            let f = &snap.files[orig_idx];
            let r = RectDip::new(right.x + 6.0, f_top + slot as f32 * row_h, right.w - 12.0, row_h);
            for (br, _, act, _) in file_row_hover_actions(r, f.missing, orig_idx) {
                if br.contains(x, y) {
                    return act;
                }
            }
            return UiAction::PasteStagedFile(orig_idx);
        }
    }

    UiAction::None
}

/// Computes RGB & HSL paste strings for a color clip.
pub fn color_paste_text(clip: &ClipEntry, hsl: bool) -> Option<String> {
    let rgb = clip.color_rgb?;
    let (_, rgb_s, hsl_s) = color_forms(rgb);
    Some(if hsl { hsl_s } else { rgb_s })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_core::{LocalSendPeerInfo, ShelfCategory, StagedFile};
    use std::path::PathBuf;
    #[test]
    fn row_click_only_copies_and_explicit_detail_paste_remains_available() {
        let snap=sample_hub();let area=RectDip::new(22.0,40.0,760.0,260.0);
        let mut ui=UiViewState::default();let (left,_,_,tier)=split_columns(area,&snap,&ui);
        let top=left.y+tier.head_h+2.0;let h=tier.clip_row_height();
        for (slot,index) in shown_clip_indices(&snap,&ui).into_iter().enumerate() {
            let x=left.x+18.0;let y=top+(slot as f32+0.5)*h;
            assert_eq!(hit_test(area,x,y,&snap,ClipLayoutKind::List,&ui,false),UiAction::CopyClip(index));
            assert_eq!(hit_test(area,x,y,&snap,ClipLayoutKind::List,&ui,true),UiAction::ToggleSelectClip(snap.clips[index].id));
        }
        ui.clip_detail_idx=Some(0);
        let footer_y=left.y+left.h-30.0;
        assert_eq!(hit_test(area,left.x+left.w-36.0,footer_y+11.0,&snap,ClipLayoutKind::List,&ui,false),UiAction::PasteClip(0));
    }

    fn sample_hub() -> HubSnapshot {
        HubSnapshot {
            clips: vec![
                ClipEntry {
                    id: 1,
                    kind: ClipKind::Text,
                    preview: "周五下午三点评审".into(),
                    full_text: "周五下午三点评审".into(),
                    time_label: "刚刚".into(),
                    kind_label: "文本".into(),
                    source_app: "微信".into(),
                    lines: 1,
                    pinned: false,
                    ..Default::default()
                },
                ClipEntry {
                    id: 2,
                    kind: ClipKind::Link,
                    preview: "https://github.com/localsend/protocol".into(),
                    full_text: "https://github.com/localsend/protocol".into(),
                    time_label: "2 分钟前".into(),
                    kind_label: "链接".into(),
                    source_app: "Edge".into(),
                    lines: 1,
                    pinned: true,
                    ..Default::default()
                },
                ClipEntry {
                    id: 3,
                    kind: ClipKind::Color,
                    preview: "#9CB9FF".into(),
                    full_text: "#9CB9FF".into(),
                    time_label: "17:42".into(),
                    kind_label: "颜色".into(),
                    source_app: "Figma".into(),
                    lines: 1,
                    color_rgb: Some((156, 185, 255)),
                    ..Default::default()
                },
            ],
            files: vec![StagedFile {
                id: 101,
                name: "demo.pptx".into(),
                path: PathBuf::from("C:\\demo.pptx"),
                size_bytes: 2_048_000,
                is_dir: false,
                item_count: 0,
                date_label: "2026-11-25".into(),
                fresh_label: None,
                missing: false,
                accent_hex: 0xE08A5B,
            }],
            categories: vec![ShelfCategory {
                id: "c1".into(),
                name: "工作".into(),
                color_hex: 0x5B9BFF,
                keep: true,
            }],
            localsend_active: true,
            localsend_peers: vec![LocalSendPeerInfo {
                fingerprint: "fp1".into(),
                alias: "小米 14".into(),
                device_model: "Xiaomi".into(),
                mobile: true,
                ip: "192.168.1.20".into(),
                port: 53317,
                https: true,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn tray_collapses_to_rail_when_empty_and_localsend_off() {
        let area = RectDip::new(22.0, 40.0, 576.0, 168.0);
        let empty = HubSnapshot::default();
        assert_eq!(tray_target_width(area, &empty), ShelfTier::RAIL_WIDTH);

        let with_ls = HubSnapshot {
            localsend_active: true,
            ..Default::default()
        };
        assert_eq!(tray_target_width(area, &with_ls), 223.0);
    }

    #[test]
    fn hub_filters_by_kind_category_source_and_drag_targets() {
        let snap = sample_hub();
        let area = RectDip::new(22.0, 40.0, 576.0, 168.0);
        let mut ui = UiViewState::default();

        // Search matches source app name ("Figma") and kind label ("链接")
        ui.hub_query = "Figma".into();
        assert_eq!(shown_clip_indices(&snap, &ui), vec![2]);
        ui.hub_query = "链接".into();
        assert_eq!(shown_clip_indices(&snap, &ui), vec![1]);
        ui.hub_query.clear();

        // Click LocalSend toggle pill inside right tray header
        let (_, right, _, tier) = split_columns(area, &snap, &ui);
        let (_, ls_r, _) = tray_header_rects(right, &snap, tier);
        assert_eq!(
            hit_test(area, ls_r.x + 12.0, ls_r.y + 10.0, &snap, ClipLayoutKind::List, &ui, false),
            UiAction::ToggleLocalSend
        );

        // Click LocalSend peer capsule
        let peers = peer_pill_rects(right, &snap);
        assert_eq!(peers.len(), 1);
        assert_eq!(
            hit_test(area, peers[0].x + 12.0, peers[0].y + 10.0, &snap, ClipLayoutKind::List, &ui, false),
            UiAction::ClickLocalSendPeer(0)
        );

        // Dragging a clip over peer capsule resolves Peer(0); over tray resolves FileTray
        ui.hub_drag = Some(HubDrag {
            source: HubDragSource::Clip,
            clip_ids: vec![1],
            file_idx: None,
            label: "demo".into(),
            start_x: 0.0,
            start_y: 0.0,
            cur_x: peers[0].x + 10.0,
            cur_y: peers[0].y + 10.0,
            active: true,
        });
        assert_eq!(
            hit_drop_target(area, &snap, &ui, peers[0].x + 10.0, peers[0].y + 10.0),
            Some(HubDropTarget::Peer(0))
        );
        assert_eq!(
            hit_drop_target(area, &snap, &ui, right.x + 20.0, right.y + 60.0),
            Some(HubDropTarget::FileTray)
        );
    }
}
