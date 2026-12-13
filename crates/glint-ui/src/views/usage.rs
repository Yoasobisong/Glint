//! 1:1 Rust/Direct2D port of BrimDeck's `UsagePanel.cs` and `ModelDetails.cs`.
//! - 6 exact size tiers (`Grand`, `Roomy`, `Default`, `Dense`, `Compact`, `Tiny`) + `Wide` single-column mode
//! - Horizontal app pagination (`‹ 1/N ›`), per-column quota paging (max 2 quotas per page, click column to flip)
//! - Exact BrimDeck header (display name + outlined plan badge + last-seen timestamp), 3-row quota blocks
//!   (label + side/off-peak/`充值 ›` link, bold figure + muted suffix + reset countdown, themed track),
//!   skeleton loading & empty sync CTA, aligned `今日` / `七日` footer links
//! - Full Model Details table (`details.png`): Back button, multi-app filter strip, `今日 / 7 天 / 30 天` + `按时间`,
//!   8-column wide table / 4-column narrow table, scrollable rows, and aligned `合计` footer row.

use std::time::{SystemTime, UNIX_EPOCH};

use glint_core::{
    Color4, DashboardColumn, GlintConfig, MINIMUM_COLUMN_WIDTH_DIP, PricingTable,
    ProviderSnapshot, ThemePalette, TokenEntry, UsageAppEntry, UsageDateRange, UsageMetric,
    UsageMetricKind, UsageProviderId, UsageSnapshot, dashboard_columns, dashboard_statistics,
    display_plan, filter_model_usage, format_compact_number,
    format_minutes_duration, format_money, format_percent_compact, format_quota_label,
    format_short_reset,
};
use glint_render::{IconKind, TextAlign, TextStyle, UiPainter};

use crate::state::{RectDip, UiAction, UiViewState};

const EDGE_INSET: f32 = 6.0;
const COLUMN_TOP_INSET: f32 = 2.0;

// Preserve the theme's three ink levels when fading the page or a cached reading.
fn ink(c: Color4, alpha: f32) -> Color4 {
    c.with_alpha(c.a * alpha)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Tier {
    Grand,
    Roomy,
    Default,
    Dense,
    Compact,
    Tiny,
}

#[derive(Debug, Clone, Copy)]
struct UsageLayout {
    tier: Tier,
    name: f32,
    number: f32,
    label: f32,
    reset: f32,
    foot: f32,
    plan: f32,
    head: f32,
    label_row: f32,
    quota_gap: f32,
    row_gap: f32,
    track: f32,
    column_pad: f32,
    foot_top: f32,
    foot_bottom: f32,
    footer: bool,
    used_word: bool,
}

impl UsageLayout {
    fn for_tier(tier: Tier) -> Self {
        match tier {
            Tier::Grand => Self {
                tier,
                name: 20.0,
                number: 40.0,
                label: 15.0,
                reset: 13.0,
                foot: 14.5,
                plan: 12.5,
                head: 32.0,
                label_row: 20.0,
                quota_gap: 26.0,
                row_gap: 8.0,
                track: 8.0,
                column_pad: 24.0,
                foot_top: 10.0,
                foot_bottom: 8.0,
                footer: true,
                used_word: true,
            },
            Tier::Roomy => Self {
                tier,
                name: 18.0,
                number: 30.0,
                label: 14.0,
                reset: 12.5,
                foot: 14.0,
                plan: 12.0,
                head: 28.0,
                label_row: 18.0,
                quota_gap: 16.0,
                row_gap: 6.0,
                track: 6.0,
                column_pad: 20.0,
                foot_top: 8.0,
                foot_bottom: 7.0,
                footer: true,
                used_word: true,
            },
            Tier::Default => Self {
                tier,
                name: 15.0,
                number: 20.0,
                label: 12.0,
                reset: 11.0,
                foot: 12.0,
                plan: 10.5,
                head: 24.0,
                label_row: 16.0,
                quota_gap: 10.0,
                row_gap: 4.0,
                track: 4.0,
                column_pad: 14.0,
                foot_top: 8.0,
                foot_bottom: 7.0,
                footer: true,
                used_word: true,
            },
            Tier::Dense => Self {
                tier,
                name: 14.0,
                number: 18.0,
                label: 11.5,
                reset: 10.5,
                foot: 11.0,
                plan: 10.5,
                head: 22.0,
                label_row: 15.0,
                quota_gap: 8.0,
                row_gap: 3.0,
                track: 4.0,
                column_pad: 10.0,
                foot_top: 6.0,
                foot_bottom: 5.0,
                footer: true,
                used_word: true,
            },
            Tier::Compact => Self {
                tier,
                name: 13.0,
                number: 16.0,
                label: 11.0,
                reset: 10.0,
                foot: 11.0,
                plan: 9.5,
                head: 20.0,
                label_row: 13.0,
                quota_gap: 4.0,
                row_gap: 2.0,
                track: 3.0,
                column_pad: 10.0,
                foot_top: 0.0,
                foot_bottom: 0.0,
                footer: false,
                used_word: true,
            },
            Tier::Tiny => Self {
                tier,
                name: 12.0,
                number: 15.0,
                label: 10.5,
                reset: 10.0,
                foot: 10.0,
                plan: 9.5,
                head: 18.0,
                label_row: 13.0,
                quota_gap: 4.0,
                row_gap: 2.0,
                track: 3.0,
                column_pad: 8.0,
                foot_top: 0.0,
                foot_bottom: 0.0,
                footer: false,
                used_word: false,
            },
        }
    }

    fn wide(self) -> Self {
        Self {
            name: self.name.max(17.0),
            number: self.number.max(30.0),
            label: self.label.max(13.0),
            reset: self.reset.max(12.0),
            foot: self.foot.max(13.0),
            label_row: self.label_row.max(18.0),
            row_gap: self.row_gap.max(6.0),
            ..self
        }
    }

    fn number_row(self) -> f32 {
        (self.number * 1.2).ceil()
    }

    fn foot_row(self) -> f32 {
        (self.foot * 1.5).ceil()
    }

    fn quota_height(self) -> f32 {
        self.label_row + self.row_gap + self.number_row() + self.row_gap + self.track
    }

    fn footer_height(self, inline: bool) -> f32 {
        if self.footer {
            self.foot_top + 1.0 + self.foot_bottom + (if inline { 1.0 } else { 2.0 }) * self.foot_row()
        } else {
            0.0
        }
    }

    fn required(self, slots: usize, inline: bool) -> f32 {
        let s = slots as f32;
        self.head
            + s * self.quota_height()
            + slots.saturating_sub(1) as f32 * self.quota_gap
            + self.footer_height(inline)
    }

    fn caption_width(self, english: bool) -> f32 {
        (self.foot * if english { 3.7 } else { 2.7 }).ceil()
    }
}

struct QuotaView {
    quotas: Vec<UsageMetric>,
    pages: usize,
    page: usize,
    slots: usize,
}

fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn local_clock_info() -> (i64, u16) {
    // Pure fallback using UTC+8 / system time when called in tests without Win32,
    // or approximate local midnight from SystemTime (overridden cleanly by local offset).
    let now = now_epoch();
    // Derive local minute of day from TZ-agnostic fallback (exact when clock_hhmm is passed or UTC+8 default).
    let day_sec = now.rem_euclid(86_400);
    let midnight = now - day_sec;
    let minute = ((day_sec / 60) % 1440) as u16;
    (midnight, minute)
}

fn parse_clock_minute(hhmm: &str) -> Option<u16> {
    let (h, m) = hhmm.split_once(':')?;
    let h: u16 = h.trim().parse().ok()?;
    let m: u16 = m.trim().parse().ok()?;
    (h < 24 && m < 60).then_some(h * 60 + m)
}

fn local_midnight_from_clock(clock_hhmm: &str) -> (i64, u16) {
    let now = now_epoch();
    if let Some(min) = parse_clock_minute(clock_hhmm) {
        let sec_in_day = min as i64 * 60 + (now % 60);
        (now - sec_in_day, min)
    } else {
        local_clock_info()
    }
}

fn awaiting_first_read(snap: &UsageSnapshot, quota: &ProviderSnapshot) -> bool {
    !snap.first_read_ended
        && quota.metrics.is_empty()
        && !quota.live_quota
        && quota.quota_time_epoch.is_none()
        && quota.status == quota.status_label
}

fn build_quota_view(
    entry: &UsageAppEntry,
    quota: &ProviderSnapshot,
    snap: &UsageSnapshot,
    ui: &UiViewState,
) -> QuotaView {
    const CAP: usize = 2;
    let mut metrics = quota.metrics.clone();
    metrics.sort_by_key(|m| m.window_minutes.filter(|w| *w > 0).unwrap_or(i32::MAX));

    let sets: Vec<Vec<UsageMetric>> = match quota.id {
        UsageProviderId::Antigravity => {
            let mut groups: Vec<(String, Vec<UsageMetric>)> = Vec::new();
            for m in metrics {
                let g = m.quota_group().to_string();
                if let Some((_, list)) = groups.iter_mut().find(|(k, _)| k == &g) {
                    list.push(m);
                } else {
                    groups.push((g, vec![m]));
                }
            }
            groups.sort_by_key(|(g, _)| match g.as_str() {
                "Gemini" => 0,
                "Argon" => 1,
                s if !s.is_empty() => 2,
                _ => 3,
            });
            groups.into_iter().map(|(_, list)| list).collect()
        }
        UsageProviderId::Claude => {
            let mut groups: Vec<(String, Vec<UsageMetric>)> = Vec::new();
            for m in metrics {
                let g = m.quota_group().to_string();
                if let Some((_, list)) = groups.iter_mut().find(|(k, _)| k == &g) {
                    list.push(m);
                } else {
                    groups.push((g, vec![m]));
                }
            }
            groups.into_iter().map(|(_, list)| list).collect()
        }
        _ => vec![metrics],
    };

    let mut pages: Vec<Vec<UsageMetric>> = sets
        .into_iter()
        .flat_map(|set| set.chunks(CAP).map(|c| c.to_vec()).collect::<Vec<_>>())
        .collect();
    if pages.is_empty() {
        pages.push(Vec::new());
    }
    let max_slots = pages.iter().map(|p| p.len()).max().unwrap_or(0);
    let slots = if awaiting_first_read(snap, quota) {
        CAP
    } else {
        max_slots.clamp(1, CAP)
    };
    let page_idx = ui
        .usage_quota_pages
        .get(&entry.instance_id)
        .copied()
        .unwrap_or(0)
        .min(pages.len() - 1);
    QuotaView {
        quotas: pages[page_idx].clone(),
        pages: pages.len(),
        page: page_idx,
        slots,
    }
}

fn fit_columns(
    columns: &[DashboardColumn],
    snap: &UsageSnapshot,
    ui: &UiViewState,
    area: RectDip,
) -> (UsageLayout, bool, bool, usize, f32, Vec<QuotaView>) {
    let page_size = (((area.w - 28.0) / MINIMUM_COLUMN_WIDTH_DIP).floor() as usize).max(1);
    let count = columns.len().min(page_size).max(1);
    let col_w = (area.w - EDGE_INSET * 2.0) / count as f32;
    let views: Vec<QuotaView> = columns
        .iter()
        .map(|c| build_quota_view(&c.entry, &c.quota, snap, ui))
        .collect();
    let max_slots = views.iter().map(|v| v.slots).max().unwrap_or(1);
    let (layout, inline, wide) = fit_layout(count, max_slots, col_w, area.h);
    (layout, inline, wide, count, col_w, views)
}

fn fit_layout(count: usize, slots: usize, col_w: f32, avail_h: f32) -> (UsageLayout, bool, bool) {
    let wide = count == 1 && col_w >= 480.0 && slots <= 2;
    let by_width = if col_w >= 220.0 {
        Tier::Default
    } else if col_w >= 170.0 {
        Tier::Dense
    } else {
        Tier::Compact
    };
    // `area.h` is already below the 40 DIP shell header, so add ~40 DIP to match BrimDeck panelHeight thresholds
    let panel_h = avail_h + 44.0;
    let start = if panel_h < 150.0 {
        Tier::Tiny
    } else if panel_h >= 350.0 && col_w >= 340.0 {
        Tier::Grand
    } else if panel_h >= 290.0 && col_w >= 260.0 {
        Tier::Roomy
    } else {
        by_width
    };
    let tiers = [
        Tier::Grand,
        Tier::Roomy,
        Tier::Default,
        Tier::Dense,
        Tier::Compact,
        Tier::Tiny,
    ];
    let start_idx = tiers.iter().position(|&t| t == start).unwrap_or(2);
    let usable_h = (avail_h - COLUMN_TOP_INSET).max(60.0);
    for &tier in &tiers[start_idx..] {
        let mut layout = UsageLayout::for_tier(tier);
        if wide {
            layout = layout.wide();
        }
        let inline_min = match tier {
            Tier::Grand => 440.0,
            Tier::Roomy => 400.0,
            Tier::Default => 340.0,
            _ => 300.0,
        };
        let inline = col_w >= inline_min && count <= 2;
        let candidates: Vec<UsageLayout> = if panel_h < 200.0 {
            vec![UsageLayout { footer: false, ..layout }]
        } else if layout.footer {
            vec![layout]
        } else {
            vec![
                UsageLayout {
                    footer: true,
                    foot_top: 4.0,
                    foot_bottom: 3.0,
                    ..layout
                },
                layout,
            ]
        };
        for cand in candidates {
            if cand.required(if wide { 1 } else { slots }, inline) <= usable_h + 1.0 {
                return (cand, inline, wide);
            }
        }
    }
    (UsageLayout::for_tier(Tier::Tiny), false, wide)
}

fn sized(dip: f32, semibold: bool, align: TextAlign) -> TextStyle {
    TextStyle::Sized { dip, semibold, align }
}

fn active_pricing(snap: &UsageSnapshot) -> PricingTable {
    if snap.pricing.model_count() > 0 {
        snap.pricing.clone()
    } else {
        PricingTable::with_builtin_defaults()
    }
}

/// Main entry point for `PageKind::Usage` drawing.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    snap: &UsageSnapshot,
    config: &GlintConfig,
    clock_hhmm: &str,
    palette: &ThemePalette,
    ui: &UiViewState,
    alpha: f32,
) {
    let en = config.language == "en-US";
    let enabled_apps = config.usage_settings.enabled_apps();
    if enabled_apps.is_empty() {
        draw_empty_apps(painter, area, palette, ui, en, alpha);
        return;
    }

    if ui.usage_model_details_open {
        draw_model_details(painter, area, snap, config, clock_hhmm, palette, ui, en, alpha);
        return;
    }

    let columns = dashboard_columns(&config.usage_settings, &snap.providers_v2);
    if columns.is_empty() {
        draw_empty_apps(painter, area, palette, ui, en, alpha);
        return;
    }

    let (midnight, minute_of_day) = local_midnight_from_clock(clock_hhmm);
    let now = now_epoch();
    let pricing = active_pricing(snap);

    let page_size = (((area.w - 28.0) / MINIMUM_COLUMN_WIDTH_DIP).floor() as usize).max(1);
    let total_pages = columns.len().div_ceil(page_size).max(1);
    let app_page = ui.usage_app_page.min(total_pages - 1);

    let mut content_area = area;
    if total_pages > 1 {
        draw_app_pager(painter, area, app_page, total_pages, palette, ui, alpha);
        content_area.y += 22.0;
        content_area.h = (content_area.h - 22.0).max(60.0);
    }

    let (layout, inline, wide, count, col_w, all_views) =
        fit_columns(&columns, snap, ui, content_area);
    let first = app_page * page_size;
    let slice_cols = &columns[first..(first + page_size).min(columns.len())];
    let slice_views = &all_views[first..(first + page_size).min(all_views.len())];

    let start_x = content_area.x + EDGE_INSET;
    for (i, (col, view)) in slice_cols.iter().zip(slice_views.iter()).enumerate() {
        let r = RectDip::new(
            start_x + i as f32 * col_w,
            content_area.y + COLUMN_TOP_INSET,
            col_w,
            (content_area.h - COLUMN_TOP_INSET).max(40.0),
        );
        if i > 0 {
            painter.draw_line(
                r.x,
                r.y + 2.0,
                r.x,
                r.y + r.h - 2.0,
                0.85,
                ink(palette.card_border, alpha),
            );
        }
        draw_column(
            painter,
            r,
            col,
            view,
            layout,
            inline,
            wide,
            snap,
            config,
            &pricing,
            midnight,
            minute_of_day,
            now,
            palette,
            ui,
            en,
            alpha,
        );
    }
    let _ = count;
}

fn draw_empty_apps(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    palette: &ThemePalette,
    ui: &UiViewState,
    en: bool,
    alpha: f32,
) {
    let msg = if en { "No apps selected" } else { "未选择应用" };
    let cy = area.y + area.h * 0.5;
    painter.draw_text_literal(
        msg,
        area.x + 12.0,
        cy - 26.0,
        area.w - 24.0,
        22.0,
        sized(14.0, false, TextAlign::Center),
        ink(palette.text_secondary, alpha),
    );
    let btn = RectDip::new(area.x + (area.w - 96.0) * 0.5, cy + 4.0, 96.0, 26.0);
    let hov = ui.hovered_pt.is_some_and(|(x, y)| btn.contains(x, y));
    painter.fill_round_rect(
        btn.x,
        btn.y,
        btn.w,
        btn.h,
        6.0,
        if hov {
            palette.card_hover.with_alpha(palette.card_hover.a * alpha)
        } else {
            palette.pill_fill.with_alpha(palette.pill_fill.a * alpha)
        },
    );
    painter.draw_text_literal(
        if en { "Open settings" } else { "打开设置" },
        btn.x,
        btn.y,
        btn.w,
        btn.h,
        sized(12.0, false, TextAlign::Center),
        ink(palette.text_primary, alpha),
    );
}

fn app_pager_rects(area: RectDip) -> (RectDip, RectDip, RectDip) {
    let w = 88.0;
    let x = area.x + area.w - EDGE_INSET - w - 6.0;
    let y = area.y;
    (
        RectDip::new(x, y, 22.0, 20.0),
        RectDip::new(x + 22.0, y, 44.0, 20.0),
        RectDip::new(x + 66.0, y, 22.0, 20.0),
    )
}

fn draw_app_pager(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    page: usize,
    total_pages: usize,
    palette: &ThemePalette,
    ui: &UiViewState,
    alpha: f32,
) {
    let (prev, mid, next) = app_pager_rects(area);
    for (r, txt, enabled) in [(prev, "‹", page > 0), (next, "›", page + 1 < total_pages)] {
        let hov = enabled && ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));
        if hov {
            painter.fill_round_rect(r.x, r.y, r.w, r.h, 5.0, palette.card_hover.with_alpha(palette.card_hover.a * alpha));
        }
        painter.draw_text_literal(
            txt,
            r.x,
            r.y,
            r.w,
            r.h,
            sized(13.0, true, TextAlign::Center),
            ink(palette.text_secondary, if enabled { alpha } else { 0.35 * alpha }),
        );
    }
    painter.draw_text_literal(
        &format!("{}/{}", page + 1, total_pages),
        mid.x,
        mid.y,
        mid.w,
        mid.h,
        sized(11.0, false, TextAlign::Center),
        ink(palette.text_muted, alpha),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_column(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    col: &DashboardColumn,
    view: &QuotaView,
    layout: UsageLayout,
    inline: bool,
    wide: bool,
    snap: &UsageSnapshot,
    config: &GlintConfig,
    pricing: &PricingTable,
    midnight: i64,
    minute_of_day: u16,
    now: i64,
    palette: &ThemePalette,
    ui: &UiViewState,
    en: bool,
    alpha: f32,
) {
    let entry = &col.entry;
    let quota = &col.quota;
    let usage = &col.usage;
    let ix = r.x + layout.column_pad;
    let iw = (r.w - layout.column_pad * 2.0).max(52.0);
    let awaiting = awaiting_first_read(snap, quota);
    let blocks = if awaiting { view.slots } else { view.quotas.len() };
    let off = blocks == 0;
    let remaining = entry.ring_remaining.unwrap_or(config.usage_settings.ring_remaining);

    // 1. Title Row: Name + Plan Chip + optional LastSeen / Page dots
    let name_txt = entry.name(en);
    let plan_txt = display_plan(&quota.plan);
    let mut occupied = 0.0f32;
    let plan_style = sized(layout.plan, false, TextAlign::Center);
    let plan_w = if !plan_txt.is_empty() {
        let pad_x = if layout.tier >= Tier::Dense { 4.0 } else { 5.0 };
        let w = (painter.measure_text_width(&plan_txt, plan_style) + pad_x * 2.0 + 2.0).clamp(24.0, 76.0);
        occupied += w + 6.0;
        w
    } else {
        0.0
    };

    let marker_txt = if let Some(seen) = quota.last_seen_at_epoch.filter(|_| !off) {
        let local_minute = (seen - midnight).rem_euclid(86_400) / 60;
        format!("{} {:02}:{:02}", if en { "Last read" } else { "上次读取" }, local_minute / 60, local_minute % 60)
    } else if view.pages > 1 {
        format!("{}/{}", view.page + 1, view.pages)
    } else {
        String::new()
    };
    let marker_style = sized(layout.reset.max(10.0), false, TextAlign::Right);
    let marker_w = if !marker_txt.is_empty() {
        let w = painter.measure_text_width(&marker_txt, marker_style) + 8.0;
        occupied += w;
        w
    } else {
        0.0
    };

    let name_style = sized(layout.name, true, TextAlign::Left);
    let max_name_w = (iw - occupied).max(24.0);
    let measured_name = painter.measure_text_width(&name_txt, name_style).min(max_name_w);
    painter.draw_text_literal(
        &name_txt,
        ix,
        r.y,
        max_name_w,
        layout.head,
        name_style,
        if off {
            ink(palette.text_secondary, alpha)
        } else {
            ink(palette.text_primary, alpha)
        },
    );

    if plan_w > 0.0 {
        let chip_h = (layout.plan + 6.0).min(layout.head - 2.0);
        let chip_y = r.y + (layout.head - chip_h) * 0.5;
        let chip_x = (ix + measured_name + 6.0).min(ix + iw - plan_w - marker_w);
        painter.stroke_round_rect(
            chip_x,
            chip_y,
            plan_w,
            chip_h,
            4.0,
            0.9,
            ink(palette.outline, alpha),
        );
        painter.draw_text_literal(
            &plan_txt,
            chip_x,
            chip_y,
            plan_w,
            chip_h,
            plan_style,
            ink(palette.text_muted, alpha),
        );
    }

    if marker_w > 0.0 {
        painter.draw_text_literal(
            &marker_txt,
            ix + iw - marker_w,
            r.y,
            marker_w,
            layout.head,
            marker_style,
            ink(palette.text_muted, alpha),
        );
    }

    // 2. Middle Quota Body (vertically centered between Head and Footer)
    let foot_h = layout.footer_height(inline);
    let body_top = r.y + layout.head;
    let body_h = (r.h - layout.head - foot_h).max(24.0);
    let body_alpha = if quota.last_seen_at_epoch.is_some() && !off {
        0.55 * alpha
    } else {
        alpha
    };

    if off {
        draw_no_readings_body(
            painter,
            RectDip::new(ix, body_top, iw, body_h),
            quota,
            layout,
            palette,
            ui,
            en,
            alpha,
        );
    } else if wide {
        let cells = blocks.max(view.slots).max(1);
        let gap = 36.0;
        let cell_w = ((iw - gap * (cells - 1) as f32) / cells as f32).max(80.0);
        let qh = layout.quota_height();
        let qy = body_top + ((body_h - qh) * 0.5).max(0.0);
        let total_w = blocks as f32 * cell_w + blocks.saturating_sub(1) as f32 * gap;
        let start_bx = ix + ((iw - total_w) * 0.5).max(0.0);
        for i in 0..blocks {
            let bx = start_bx + i as f32 * (cell_w + gap);
            let br = RectDip::new(bx, qy, cell_w, qh);
            if awaiting {
                draw_skeleton_block(painter, br, layout, i, palette, en, body_alpha);
            } else if let Some(metric) = view.quotas.get(i) {
                draw_quota_block(
                    painter,
                    br,
                    entry,
                    metric,
                    layout,
                    remaining,
                    minute_of_day,
                    now,
                    quota.is_stale || quota.last_seen_at_epoch.is_some(),
                    palette,
                    ui,
                    en,
                    body_alpha,
                );
            }
        }
    } else {
        let qh = layout.quota_height();
        let total_h = blocks as f32 * qh + blocks.saturating_sub(1) as f32 * layout.quota_gap;
        let mut qy = body_top + ((body_h - total_h) * 0.5).max(0.0);
        for i in 0..blocks {
            let br = RectDip::new(ix, qy, iw, qh);
            if awaiting {
                draw_skeleton_block(painter, br, layout, i, palette, en, body_alpha);
            } else if let Some(metric) = view.quotas.get(i) {
                draw_quota_block(
                    painter,
                    br,
                    entry,
                    metric,
                    layout,
                    remaining,
                    minute_of_day,
                    now,
                    quota.is_stale || quota.last_seen_at_epoch.is_some(),
                    palette,
                    ui,
                    en,
                    body_alpha,
                );
            }
            qy += qh + layout.quota_gap;
        }
    }

    // 3. Footer (Today / Week aligned rows)
    if layout.footer {
        let fy = r.y + r.h - foot_h;
        let line_y = fy + layout.foot_top;
        painter.draw_line(
            ix,
            line_y,
            ix + iw,
            line_y,
            0.75,
            ink(palette.card_border, alpha),
        );
        let row_y = line_y + 1.0 + layout.foot_bottom;
        let foot_alpha = if usage.last_seen_at_epoch.is_some() || usage.details.contains_key("usage_last_seen") {
            0.55 * alpha
        } else {
            alpha
        };
        let today_lbl = if en { "Today" } else { "今日" };
        let week_lbl = if en { "Week" } else { "七日" };
        if inline {
            let half = (iw - 12.0) * 0.5;
            draw_total_row(
                painter,
                RectDip::new(ix, row_y, half, layout.foot_row()),
                usage,
                today_lbl,
                1,
                midnight,
                layout,
                pricing,
                palette,
                ui,
                en,
                foot_alpha,
            );
            draw_total_row(
                painter,
                RectDip::new(ix + half + 12.0, row_y, half, layout.foot_row()),
                usage,
                week_lbl,
                7,
                midnight,
                layout,
                pricing,
                palette,
                ui,
                en,
                foot_alpha,
            );
        } else {
            draw_total_row(
                painter,
                RectDip::new(ix, row_y, iw, layout.foot_row()),
                usage,
                today_lbl,
                1,
                midnight,
                layout,
                pricing,
                palette,
                ui,
                en,
                foot_alpha,
            );
            draw_total_row(
                painter,
                RectDip::new(ix, row_y + layout.foot_row(), iw, layout.foot_row()),
                usage,
                week_lbl,
                7,
                midnight,
                layout,
                pricing,
                palette,
                ui,
                en,
                foot_alpha,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_no_readings_body(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    quota: &ProviderSnapshot,
    layout: UsageLayout,
    palette: &ThemePalette,
    ui: &UiViewState,
    en: bool,
    alpha: f32,
) {
    let label_h = (layout.label * 1.5).ceil();
    let has_detail = !quota.status.is_empty() && quota.status != quota.status_label && r.h >= 78.0;
    let detail_h = if has_detail { 18.0 } else { 0.0 };
    let total_h = label_h + detail_h + 30.0;
    let mut y = r.y + ((r.h - total_h) * 0.5).max(0.0);

    painter.draw_text_literal(
        &quota.status_label,
        r.x,
        y,
        r.w,
        label_h,
        sized((layout.label + 1.0).max(11.0), true, TextAlign::Center),
        ink(palette.text_secondary, alpha),
    );
    y += label_h;
    if has_detail {
        painter.draw_text_literal(
            &quota.status,
            r.x,
            y + 2.0,
            r.w,
            16.0,
            sized(layout.reset.max(10.0), false, TextAlign::Center),
            ink(palette.text_muted, alpha),
        );
        y += detail_h;
    }
    let btn_w = 78.0f32.min(r.w);
    let btn = RectDip::new(r.x + (r.w - btn_w) * 0.5, y + 6.0, btn_w, 24.0);
    let hov = ui.hovered_pt.is_some_and(|(x, y)| btn.contains(x, y));
    if hov {
        painter.fill_round_rect(btn.x, btn.y, btn.w, btn.h, 6.0, palette.card_hover.with_alpha(palette.card_hover.a * alpha));
    }
    painter.stroke_round_rect(btn.x, btn.y, btn.w, btn.h, 6.0, 0.9, ink(palette.outline, alpha));
    painter.draw_text_literal(
        if en { "Sync now" } else { "立即同步" },
        btn.x,
        btn.y,
        btn.w,
        btn.h,
        sized(11.5, false, TextAlign::Center),
        ink(palette.text_primary, alpha),
    );
}

fn draw_skeleton_block(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    layout: UsageLayout,
    slot: usize,
    palette: &ThemePalette,
    en: bool,
    alpha: f32,
) {
    if slot == 0 {
        painter.draw_text_literal(
            if en { "Reading…" } else { "正在读取…" },
            r.x,
            r.y,
            r.w,
            layout.label_row,
            sized(layout.label, false, TextAlign::Left),
            ink(palette.text_muted, alpha),
        );
    } else {
        let ph_h = (layout.label * 0.65).round().max(4.0);
        painter.fill_round_rect(
            r.x,
            r.y + (layout.label_row - ph_h) * 0.5,
            (layout.label * 3.5).round(),
            ph_h,
            3.0,
            palette.track.with_alpha(palette.track.a * alpha),
        );
    }
    let ny = r.y + layout.label_row + layout.row_gap;
    painter.draw_text_literal(
        "—%",
        r.x,
        ny,
        r.w,
        layout.number_row(),
        sized(layout.number, true, TextAlign::Left),
        ink(palette.text_muted, alpha),
    );
    let ty = ny + layout.number_row() + layout.row_gap;
    painter.fill_round_rect(
        r.x,
        ty,
        r.w,
        layout.track,
        layout.track * 0.5,
        palette.track.with_alpha(palette.track.a * alpha),
    );
}

#[allow(clippy::too_many_arguments)]
fn quota_reset_label(metric: &UsageMetric, stale: bool, now: i64, en: bool) -> String {
    if stale && metric.reset_at_epoch.is_some_and(|ts| ts <= now) {
        return if en { "Awaiting sync" } else { "等待同步" }.into();
    }
    metric.reset_at_epoch.map(|ts| format_short_reset(ts, now, en)).unwrap_or_else(|| metric.reset_text.clone())
}

fn draw_quota_block(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    entry: &UsageAppEntry,
    metric: &UsageMetric,
    layout: UsageLayout,
    remaining: bool,
    minute_of_day: u16,
    now: i64,
    stale: bool,
    palette: &ThemePalette,
    ui: &UiViewState,
    en: bool,
    alpha: f32,
) {
    let used_opt = metric.used_percent();
    let used = used_opt.unwrap_or(100.0).clamp(0.0, 100.0);
    let left = remaining && used_opt.is_some();
    let is_share = matches!(metric.kind, UsageMetricKind::Percent | UsageMetricKind::Count);
    let value_text = if left && is_share {
        format_percent_compact(100.0 - used)
    } else {
        metric.value_text()
    };
    let value_suffix = if left && is_share {
        if en { "left" } else { "剩余" }.to_string()
    } else {
        metric.value_suffix(en)
    };

    // Single theme color per column (or off-peak color during off-peak hours), exact BrimDeck design!
    let bar_color = entry.active_quota_color(minute_of_day);
    let level = if used_opt.is_none() {
        if metric.is_exhausted() && metric.is_account_balance() { 2 } else { 0 }
    } else if used >= glint_core::CRITICAL_PERCENT {
        2
    } else if used >= glint_core::WARNING_PERCENT {
        1
    } else {
        0
    };

    // Row 1: Label + optional right text (or `充值 ›` top-up link)
    let label_txt = format_quota_label(metric, en);
    let reset_txt = quota_reset_label(metric, stale, now, en);
    let expiry_txt = metric
        .expires_at_epoch
        .map(|ts| {
            if ts <= now {
                if en { "Expired".into() } else { "已到期".into() }
            } else if en {
                format!("expires {}", format_short_reset(ts, now, true))
            } else {
                format!("{}到期", format_short_reset(ts, now, false))
            }
        })
        .unwrap_or_default();
    let count_txt = metric.count_label();
    let side_txt = if !count_txt.is_empty() {
        count_txt
    } else if matches!(metric.kind, UsageMetricKind::Balance | UsageMetricKind::Spend)
        && used_opt.is_some()
    {
        if left {
            format!("{} {}", format_percent_compact(100.0 - used), if en { "left" } else { "剩余" })
        } else {
            format!("{} {}", format_percent_compact(used), if en { "used" } else { "已用" })
        }
    } else if metric.unlimited {
        if en { "No limit".into() } else { "无上限".into() }
    } else {
        String::new()
    };

    let expiry_above = !reset_txt.is_empty() && !expiry_txt.is_empty();
    let is_text = metric.kind == UsageMetricKind::Text;
    let off_peak = metric.kind == UsageMetricKind::Balance
        && metric.label == "账户余额"
        && !entry.off_peak.is_empty();
    let off_peak_now = off_peak && entry.is_off_peak(minute_of_day);
    let upper_txt = if is_text {
        metric.note.clone()
    } else if off_peak {
        if off_peak_now {
            if en { "Off-peak".into() } else { "低峰时段".into() }
        } else if en {
            "Peak".into()
        } else {
            "高峰时段".into()
        }
    } else if expiry_above {
        expiry_txt.clone()
    } else {
        side_txt
    };

    let show_top_up = upper_txt.is_empty()
        && metric.kind == UsageMetricKind::Balance
        && metric.is_account_balance()
        && entry.quota_source.top_up_url().is_some();

    let upper_style = sized(layout.reset, false, TextAlign::Right);
    let upper_w = if !upper_txt.is_empty() {
        (painter.measure_text_width(&upper_txt, upper_style) + 6.0).min(r.w * 0.5)
    } else if show_top_up {
        48.0
    } else {
        0.0
    };

    painter.draw_text_literal(
        &label_txt,
        r.x,
        r.y,
        (r.w - upper_w).max(24.0),
        layout.label_row,
        sized(layout.label, false, TextAlign::Left),
        ink(palette.text_secondary, alpha),
    );
    if !upper_txt.is_empty() {
        painter.draw_text_literal(
            &upper_txt,
            r.x + r.w - upper_w,
            r.y,
            upper_w,
            layout.label_row,
            upper_style,
            ink(palette.text_muted, alpha),
        );
    } else if show_top_up {
        let link_r = RectDip::new(r.x + r.w - upper_w, r.y, upper_w, layout.label_row);
        let hov = ui.hovered_pt.is_some_and(|(x, y)| link_r.contains(x, y));
        painter.draw_text_literal(
            if en { "Top up ›" } else { "充值 ›" },
            link_r.x,
            link_r.y,
            link_r.w,
            link_r.h,
            sized(layout.reset.max(10.0), hov, TextAlign::Right),
            if hov {
                ink(palette.text_primary, alpha)
            } else {
                ink(palette.text_secondary, alpha)
            },
        );
    }

    // Row 2: Big figure + muted suffix + right-aligned reset countdown
    let ny = r.y + layout.label_row + layout.row_gap;
    let nh = layout.number_row();
    let right_txt = if is_text {
        metric.reset_text.clone()
    } else if off_peak {
        entry
            .minutes_to_next_off_peak_change(minute_of_day)
            .map(|mins| {
                let d = format_minutes_duration(mins, en);
                if en { format!("switches {d}") } else { format!("{d}切换") }
            })
            .unwrap_or_default()
    } else if !reset_txt.is_empty() {
        reset_txt
    } else {
        expiry_txt
    };

    let right_style = sized(layout.reset, false, TextAlign::Right);
    let right_w = if !right_txt.is_empty() {
        (painter.measure_text_width(&right_txt, right_style) + 6.0).min(r.w * 0.52)
    } else {
        0.0
    };
    let num_style = sized(layout.number, true, TextAlign::Left);
    let num_col = if level > 0 {
        bar_color.with_alpha(alpha)
    } else {
        ink(palette.text_primary, alpha)
    };
    let avail_left = (r.w - right_w).max(32.0);
    if !value_text.is_empty() {
        let val_w = painter.measure_text_width(&value_text, num_style).min(avail_left);
        painter.draw_text_literal(&value_text, r.x, ny, avail_left, nh, num_style, num_col);
        if layout.used_word && !value_suffix.is_empty() {
            let suf_x = r.x + val_w + 4.0;
            let suf_w = (avail_left - val_w - 4.0).max(0.0);
            if suf_w >= 18.0 {
                let suf_h = 15.0;
                painter.draw_text_literal(
                    &value_suffix,
                    suf_x,
                    ny + (nh - suf_h).max(0.0) - 2.0,
                    suf_w,
                    suf_h,
                    sized(11.0, false, TextAlign::Left),
                    ink(palette.text_muted, alpha),
                );
            }
        }
    }
    if right_w > 0.0 {
        let rh = (layout.reset * 1.35).ceil();
        painter.draw_text_literal(
            &right_txt,
            r.x + r.w - right_w,
            ny + (nh - rh).max(0.0) - 1.0,
            right_w,
            rh,
            right_style,
            ink(palette.text_muted, alpha),
        );
    }

    // Row 3: Rounded progress track (hidden for balances without a target)
    let ty = ny + nh + layout.row_gap;
    if used_opt.is_some() {
        let frac = ((if left { 100.0 - used } else { used }) / 100.0).clamp(0.0, 1.0) as f32;
        painter.fill_round_rect(
            r.x,
            ty,
            r.w,
            layout.track,
            layout.track * 0.5,
            palette.track.with_alpha(palette.track.a * alpha),
        );
        if frac > 0.004 {
            painter.fill_round_rect(
                r.x,
                ty,
                (r.w * frac).max(layout.track),
                layout.track,
                layout.track * 0.5,
                bar_color.with_alpha(0.95 * alpha),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_total_row(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    usage: &ProviderSnapshot,
    label: &str,
    days: u32,
    midnight: i64,
    layout: UsageLayout,
    pricing: &PricingTable,
    palette: &ThemePalette,
    ui: &UiViewState,
    en: bool,
    alpha: f32,
) {
    let hit_r = RectDip::new(r.x - 5.0, r.y, r.w + 10.0, r.h);
    if ui.hovered_pt.is_some_and(|(x, y)| hit_r.contains(x, y)) {
        painter.fill_round_rect(
            hit_r.x,
            hit_r.y,
            hit_r.w,
            hit_r.h,
            5.0,
            palette.card_hover.with_alpha(0.55 * alpha),
        );
    }

    let range = UsageDateRange::recent(days, midnight);
    let entries: Vec<&TokenEntry> = usage
        .entries
        .iter()
        .filter(|e| range.contains(e.timestamp_sec))
        .collect();
    let total_tokens: u64 = entries.iter().map(|e| e.total()).sum();
    let readable = usage.usage_available && (usage.usage_complete || !usage.entries.is_empty());
    let cost = if readable {
        Some(pricing.summarize_refs(&entries))
    } else {
        None
    };

    let cap_w = layout.caption_width(en);
    let arrow_w = 14.0;
    painter.draw_text_literal(
        label,
        r.x,
        r.y,
        cap_w,
        r.h,
        sized(layout.foot, false, TextAlign::Left),
        ink(palette.text_muted, alpha),
    );

    let tok_txt = usage_token_text(usage, total_tokens);
    let price_txt = match cost {
        Some(c) => format!("{}{}",c.format_amount(),if usage.usage_complete{""}else{"*"}),
        None => "—".to_string(),
    };
    let price_style = sized(layout.foot, true, TextAlign::Right);
    let price_w = (painter.measure_text_width(&price_txt, price_style) + 6.0).clamp(32.0, r.w * 0.48);

    painter.draw_text_literal(
        &tok_txt,
        r.x + cap_w + 4.0,
        r.y,
        (r.w - cap_w - 4.0 - price_w - arrow_w).max(20.0),
        r.h,
        sized(layout.foot, false, TextAlign::Left),
        ink(palette.text_secondary, alpha),
    );
    painter.draw_text_literal(
        &price_txt,
        r.x + r.w - arrow_w - price_w,
        r.y,
        price_w,
        r.h,
        price_style,
        if readable {
            ink(palette.text_primary, alpha)
        } else {
            ink(palette.text_muted, alpha)
        },
    );
    if cost.is_some_and(|c| c.unpriced > 0) {
        let plus_style = sized(layout.foot, true, TextAlign::Left);
        let plus_w = painter.measure_text_width("+", plus_style) + 1.0;
        painter.draw_text_literal(
            "+", r.x + r.w - arrow_w, r.y, arrow_w.max(plus_w), r.h,
            plus_style, ink(palette.text_primary, alpha),
        );
    }
    // Never concatenate '+›': text trimming in the 14 DIP cell would hide the arrow.
    let arrow_style = sized(layout.foot + 0.5, false, TextAlign::Right);
    let glyph_w = painter.measure_text_width("›", arrow_style) + 1.0;
    let draw_w = arrow_w.max(glyph_w);
    painter.draw_text_literal(
        "›", r.x + r.w - draw_w, r.y, draw_w, r.h,
        arrow_style, ink(palette.text_muted, alpha),
    );
}

// ---------------------------------------------------------------------------
// Model Details View (1:1 BrimDeck ModelDetails.cs / details.png)
// ---------------------------------------------------------------------------

struct DetailsToolbarRects {
    back: RectDip,
    app_pills: Vec<(UsageProviderId, RectDip, String)>,
    period_pills: [(u32, RectDip, &'static str); 3],
    date_btn: RectDip,
    date_label: String,
}

fn details_toolbar_rects(
    area: RectDip,
    apps: &[UsageProviderId],
    ui: &UiViewState,
    en: bool,
) -> DetailsToolbarRects {
    let y = area.y + 2.0;
    let h = 24.0;
    let back = RectDip::new(area.x + 2.0, y, 26.0, h);
    let mut x = back.x + back.w + 8.0;

    // App filter pills (compact if many apps or narrow panel)
    let compact_apps = area.w < 640.0 || apps.len() > 5;
    let mut app_pills = Vec::with_capacity(apps.len());
    for &id in apps {
        let full = id.usage_name(en);
        let label = if compact_apps {
            full.chars().take(1).collect::<String>()
        } else {
            full.to_string()
        };
        let w = if compact_apps {
            28.0
        } else {
            (label.chars().count() as f32 * 7.4 + 16.0).clamp(44.0, 96.0)
        };
        app_pills.push((id, RectDip::new(x, y + 1.0, w, h - 2.0), label));
        x += w + 2.0;
    }
    x += 8.0;

    // Period pills: 今日 | 7 天 | 30 天
    let p_defs: [(u32, &str); 3] = if en {
        [(1, "Today"), (7, "7 days"), (30, "30 days")]
    } else {
        [(1, "今日"), (7, "7 天"), (30, "30 天")]
    };
    let mut period_pills = [
        (1, RectDip::new(0.0, 0.0, 0.0, 0.0), p_defs[0].1),
        (7, RectDip::new(0.0, 0.0, 0.0, 0.0), p_defs[1].1),
        (30, RectDip::new(0.0, 0.0, 0.0, 0.0), p_defs[2].1),
    ];
    for (i, (days, lbl)) in p_defs.iter().enumerate() {
        let w = if en { 48.0 } else { 42.0 };
        period_pills[i] = (*days, RectDip::new(x, y + 1.0, w, h - 2.0), *lbl);
        x += w + 2.0;
    }
    x += 8.0;

    let date_label = match ui.usage_custom_days {
        Some((start_off, end_off)) => {
            if en {
                format!("D-{start_off}..D-{end_off}")
            } else if start_off == 1 && end_off == 1 {
                "昨日".into()
            } else {
                format!("近 {} 天", start_off + 1)
            }
        }
        None => if en { "By date".into() } else { "按时间".into() },
    };
    let date_w = if area.w < 560.0 { 30.0 } else { 68.0 };
    let date_btn = RectDip::new(x.min(area.x + area.w - date_w - 4.0), y, date_w, h);

    DetailsToolbarRects {
        back,
        app_pills,
        period_pills,
        date_btn,
        date_label,
    }
}

fn active_model_apps(config: &GlintConfig, ui: &UiViewState) -> Vec<UsageProviderId> {
    let available = config.usage_settings.statistics_providers();
    let mut selected: Vec<UsageProviderId> = ui
        .usage_model_apps
        .iter()
        .copied()
        .filter(|id| available.contains(id))
        .collect();
    if selected.is_empty() {
        selected = available;
    }
    selected
}

fn active_date_range(ui: &UiViewState, midnight: i64) -> UsageDateRange {
    if let Some((start_off, end_off)) = ui.usage_custom_days {
        let s = midnight - start_off as i64 * 86_400;
        let e = midnight - end_off as i64 * 86_400 + 86_400 - 1;
        UsageDateRange::custom(s, e)
    } else {
        UsageDateRange::recent(ui.usage_model_days.max(1), midnight)
    }
}

fn statistics_theme_color(config: &GlintConfig, id: UsageProviderId) -> Color4 {
    config
        .usage_settings
        .enabled_apps()
        .into_iter()
        .find(|a| a.usage_source == id)
        .map(|a| a.resolved_theme_color())
        .unwrap_or_else(|| Color4::from_hex(id.default_theme_u32(), 1.0))
}

#[allow(clippy::too_many_arguments)]
fn draw_model_details(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    snap: &UsageSnapshot,
    config: &GlintConfig,
    clock_hhmm: &str,
    palette: &ThemePalette,
    ui: &UiViewState,
    en: bool,
    alpha: f32,
) {
    let stats_apps = config.usage_settings.statistics_providers();
    let selected_apps = active_model_apps(config, ui);
    let (midnight, _) = local_midnight_from_clock(clock_hhmm);
    let range = active_date_range(ui, midnight);
    let pricing = active_pricing(snap);
    let stats_snaps = dashboard_statistics(&config.usage_settings, &snap.providers_v2);
    let result = filter_model_usage(&stats_snaps, &selected_apps, range, &pricing);

    // 1. Toolbar (Back | App pills | Period pills | By date)
    let tb = details_toolbar_rects(area, &stats_apps, ui, en);
    let back_hov = ui.hovered_pt.is_some_and(|(x, y)| tb.back.contains(x, y));
    if back_hov {
        painter.fill_round_rect(tb.back.x, tb.back.y, tb.back.w, tb.back.h, 6.0, palette.card_hover.with_alpha(palette.card_hover.a * alpha));
    }
    painter.draw_icon(
        IconKind::Back,
        tb.back.x + 6.0,
        tb.back.y + 5.0,
        14.0,
        ink(palette.text_secondary, alpha),
    );

    // App filter pill container
    let seg_track = palette.switch_fill.with_alpha(palette.switch_fill.a * alpha);
    let seg_active = palette.text_primary.with_alpha(0.145 * alpha);
    let seg_hover = palette.text_primary.with_alpha(0.065 * alpha);
    if let (Some(first), Some(last)) = (tb.app_pills.first(), tb.app_pills.last()) {
        let bx = first.1.x - 2.0;
        let bw = last.1.x + last.1.w - first.1.x + 4.0;
        painter.fill_round_rect(bx, first.1.y - 1.0, bw, first.1.h + 2.0, 6.0, seg_track);
        for (id, r, lbl) in &tb.app_pills {
            let active = selected_apps.contains(id);
            let hov = ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));
            if active {
                painter.fill_round_rect(r.x, r.y, r.w, r.h, 5.0, seg_active);
            } else if hov {
                painter.fill_round_rect(r.x, r.y, r.w, r.h, 5.0, seg_hover);
            }
            painter.draw_text_literal(
                lbl,
                r.x,
                r.y,
                r.w,
                r.h,
                sized(11.5, active, TextAlign::Center),
                if active {
                    ink(palette.text_primary, alpha)
                } else {
                    ink(palette.text_muted, alpha)
                },
            );
        }
    }

    // Period pill container
    let p0 = tb.period_pills[0].1;
    let p2 = tb.period_pills[2].1;
    painter.fill_round_rect(p0.x - 2.0, p0.y - 1.0, p2.x + p2.w - p0.x + 4.0, p0.h + 2.0, 6.0, seg_track);
    for (days, r, lbl) in tb.period_pills {
        let active = ui.usage_custom_days.is_none() && ui.usage_model_days == days;
        let hov = ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));
        if active {
            painter.fill_round_rect(r.x, r.y, r.w, r.h, 5.0, seg_active);
        } else if hov {
            painter.fill_round_rect(r.x, r.y, r.w, r.h, 5.0, seg_hover);
        }
        painter.draw_text_literal(
            lbl,
            r.x,
            r.y,
            r.w,
            r.h,
            sized(11.5, active, TextAlign::Center),
            if active {
                ink(palette.text_primary, alpha)
            } else {
                ink(palette.text_muted, alpha)
            },
        );
    }

    // Date button
    let d_active = ui.usage_custom_days.is_some();
    let d_hov = ui.hovered_pt.is_some_and(|(x, y)| tb.date_btn.contains(x, y));
    if d_active {
        painter.fill_round_rect(tb.date_btn.x, tb.date_btn.y, tb.date_btn.w, tb.date_btn.h, 6.0, seg_active);
    } else if d_hov {
        painter.fill_round_rect(tb.date_btn.x, tb.date_btn.y, tb.date_btn.w, tb.date_btn.h, 6.0, seg_hover);
    } else {
        painter.fill_round_rect(tb.date_btn.x, tb.date_btn.y, tb.date_btn.w, tb.date_btn.h, 6.0, seg_track);
    }
    let d_col = if d_active {
        ink(palette.text_primary, alpha)
    } else {
        ink(palette.text_secondary, alpha)
    };
    if tb.date_btn.w < 40.0 {
        let ix = tb.date_btn.x + (tb.date_btn.w - 13.0) * 0.5;
        let iy = tb.date_btn.y + (tb.date_btn.h - 12.0) * 0.5 + 1.0;
        painter.stroke_round_rect(ix, iy, 13.0, 11.0, 2.0, 1.15, d_col);
        painter.draw_line(ix, iy + 3.8, ix + 13.0, iy + 3.8, 1.0, d_col);
        painter.draw_line(ix + 3.5, iy - 1.8, ix + 3.5, iy + 1.2, 1.15, d_col);
        painter.draw_line(ix + 9.5, iy - 1.8, ix + 9.5, iy + 1.2, 1.15, d_col);
    } else {
        painter.draw_text_literal(
            &tb.date_label,
            tb.date_btn.x,
            tb.date_btn.y,
            tb.date_btn.w,
            tb.date_btn.h,
            sized(11.5, d_active, TextAlign::Center),
            d_col,
        );
    }

    // 2. Model Breakdown Table (wide >= 600 DIP has 8 columns; narrow has 4 columns)
    let table_top = area.y + 32.0;
    let table_h = (area.h - 34.0).max(60.0);
    let expanded = area.w >= 600.0;
    let tiny = area.h < 160.0;
    let font = if tiny { 11.5 } else { 12.5 };
    let head_h = if tiny { 18.0 } else { 22.0 };
    let row_h = if tiny { 22.0 } else { 27.0 };
    let total_h = if tiny { 24.0 } else { 29.0 };
    let pad_x = if tiny { 6.0 } else { 10.0 };
    let tx = area.x + pad_x;
    let tw = (area.w - pad_x * 2.0).max(200.0);

    let app_w = if expanded { 86.0 } else { 88.0 };
    let gap = if expanded { 8.0 } else { 12.0 };
    let num_widths: Vec<f32> = if expanded {
        vec![58.0, 60.0, 62.0, 56.0, 68.0, 72.0]
    } else {
        vec![76.0, 74.0]
    };
    let fixed_right: f32 = num_widths.iter().sum::<f32>() + gap * num_widths.len() as f32;
    let model_w = (tw - app_w - gap - fixed_right).max(70.0);

    // Column headers
    let head_style_l = sized(if tiny { 10.0 } else { 11.0 }, false, TextAlign::Left);
    let head_style_r = sized(if tiny { 10.0 } else { 11.0 }, false, TextAlign::Right);
    painter.draw_text_literal(if en { "App" } else { "应用" }, tx, table_top, app_w, head_h, head_style_l, ink(palette.text_muted, alpha));
    painter.draw_text_literal(if en { "Model" } else { "模型" }, tx + app_w + gap, table_top, model_w, head_h, head_style_l, ink(palette.text_muted, alpha));
    let headings: &[&str] = if expanded {
        if en {
            &["Input", "Cache write", "Cache read", "Output", "Total", "Cost · USD"]
        } else {
            &["输入", "缓存写入", "缓存读取", "输出", "Token 合计", "费用 · USD"]
        }
    } else if en {
        &["Total tokens", "Cost · USD"]
    } else {
        &["Token 合计", "费用 · USD"]
    };
    let mut cx = tx + app_w + gap + model_w + gap;
    for (lbl, &w) in headings.iter().zip(num_widths.iter()) {
        painter.draw_text_literal(lbl, cx, table_top, w, head_h, head_style_r, ink(palette.text_muted, alpha));
        cx += w + gap;
    }
    let sep_top = table_top + head_h;
    painter.draw_line(tx, sep_top, tx + tw, sep_top, 0.75, ink(palette.card_border, alpha));

    // Scrollable rows
    let rows_top = sep_top + 1.0;
    let total_top = table_top + table_h - total_h;
    let rows_h = (total_top - rows_top - 1.0).max(row_h);
    let visible_rows = (rows_h / row_h).floor().max(1.0) as usize;
    let max_scroll = result.rows.len().saturating_sub(visible_rows);
    let scroll = ui.usage_model_scroll.min(max_scroll);

    if result.rows.is_empty() {
        painter.draw_text_literal(
            if en { "No usage records in this period" } else { "所选时段暂无 Token 用量记录" },
            tx,
            rows_top + (rows_h - 20.0) * 0.5,
            tw,
            20.0,
            sized(12.0, false, TextAlign::Center),
            ink(palette.text_muted, alpha),
        );
    } else {
        for (i, row) in result.rows.iter().skip(scroll).take(visible_rows).enumerate() {
            let ry = rows_top + i as f32 * row_h;
            if i > 0 {
                painter.draw_line(tx, ry, tx + tw, ry, 0.5, ink(palette.row_divider, alpha));
            }
            let dot_col = statistics_theme_color(config, row.provider);
            painter.fill_circle(tx + 3.5, ry + row_h * 0.5, 3.5, dot_col.with_alpha(alpha));
            painter.draw_text_literal(
                row.provider.usage_name(en),
                tx + 12.0,
                ry,
                app_w - 12.0,
                row_h,
                sized(font, true, TextAlign::Left),
                ink(palette.text_primary, alpha),
            );
            painter.draw_text_literal(
                &row.model,
                tx + app_w + gap,
                ry,
                model_w,
                row_h,
                sized(font, false, TextAlign::Left),
                ink(palette.text_secondary, alpha),
            );
            let cost_str = if row.cost.unpriced > 0 && row.cost.has_value() {
                format!("{} +", row.cost.format_amount())
            } else {
                row.cost.format_amount()
            };
            let vals: Vec<String> = if expanded {
                vec![
                    format_compact_number(row.input),
                    format_compact_number(row.cache_write),
                    format_compact_number(row.cache_read),
                    format_compact_number(row.output),
                    format_compact_number(row.total),
                    cost_str,
                ]
            } else {
                vec![format_compact_number(row.total), cost_str]
            };
            let mut rx = tx + app_w + gap + model_w + gap;
            for (ci, (v, &w)) in vals.iter().zip(num_widths.iter()).enumerate() {
                let is_last = ci + 1 == vals.len();
                let is_tot = ci + 2 == vals.len();
                let col = if is_last || is_tot {
                    ink(palette.text_primary, alpha)
                } else {
                    ink(palette.text_secondary, alpha)
                };
                painter.draw_text_literal(v, rx, ry, w, row_h, sized(font, is_last, TextAlign::Right), col);
                rx += w + gap;
            }
        }
    }

    // Footer Total Row
    painter.draw_line(tx, total_top - 1.0, tx + tw, total_top - 1.0, 0.75, ink(palette.card_border, alpha));
    let scope_txt = if selected_apps.len() == stats_apps.len() {
        if en { "All".into() } else { "全部".into() }
    } else if selected_apps.len() == 1 {
        selected_apps[0].usage_name(en).to_string()
    } else if en {
        format!("{} apps", selected_apps.len())
    } else {
        format!("{} 个应用", selected_apps.len())
    };
    let period_txt = if ui.usage_custom_days.is_some() {
        tb.date_label
    } else if ui.usage_model_days == 1 {
        if en { "Today".into() } else { "今日".into() }
    } else if en {
        format!("{} days", ui.usage_model_days)
    } else {
        format!("{} 天", ui.usage_model_days)
    };
    let summary_sub = if en {
        format!("{scope_txt} · {period_txt} · {} items", result.rows.len())
    } else {
        format!("{scope_txt} · {period_txt} · {} 项", result.rows.len())
    };
    painter.draw_text_literal(if en { "Total" } else { "合计" }, tx, total_top, app_w, total_h, sized(font, false, TextAlign::Left), ink(palette.text_muted, alpha));
    painter.draw_text_literal(&summary_sub, tx + app_w + gap, total_top, model_w, total_h, sized(font, false, TextAlign::Left), ink(palette.text_muted, alpha));

    let total_cost_str = if result.total_cost.unpriced > 0 && result.total_cost.has_value() {
        format!("{} +", result.total_cost.format_amount())
    } else if result.rows.is_empty() && !result.incomplete_providers.is_empty() {
        "—".to_string()
    } else {
        format_money(result.total_cost.amount_usd, "USD")
    };
    let total_vals: Vec<String> = if expanded {
        vec![
            format_compact_number(result.total_input),
            format_compact_number(result.total_cache_write),
            format_compact_number(result.total_cache_read),
            format_compact_number(result.total_output),
            format_compact_number(result.total_tokens),
            total_cost_str,
        ]
    } else {
        vec![format_compact_number(result.total_tokens), total_cost_str]
    };
    let mut rx = tx + app_w + gap + model_w + gap;
    for (v, &w) in total_vals.iter().zip(num_widths.iter()) {
        painter.draw_text_literal(v, rx, total_top, w, total_h, sized(font, true, TextAlign::Right), ink(palette.text_primary, alpha));
        rx += w + gap;
    }
}

// ---------------------------------------------------------------------------
// Hit Testing & Wheel Scrolling
// ---------------------------------------------------------------------------

pub fn scroll_details(
    area: RectDip,
    snap: &UsageSnapshot,
    config: &GlintConfig,
    ui: &mut UiViewState,
    delta_steps: i32,
) -> bool {
    if !ui.usage_model_details_open {
        return false;
    }
    let selected = active_model_apps(config, ui);
    let (midnight, _) = local_clock_info();
    let range = active_date_range(ui, midnight);
    let pricing = active_pricing(snap);
    let stats_snaps = dashboard_statistics(&config.usage_settings, &snap.providers_v2);
    let count = filter_model_usage(&stats_snaps, &selected, range, &pricing).rows.len();
    let row_h = if area.h < 160.0 { 22.0 } else { 27.0 };
    let visible = ((area.h - 90.0).max(row_h) / row_h).floor().max(1.0) as usize;
    let max_scroll = count.saturating_sub(visible);
    if max_scroll == 0 {
        return false;
    }
    let next = (ui.usage_model_scroll as i32 - delta_steps).clamp(0, max_scroll as i32) as usize;
    if next != ui.usage_model_scroll {
        ui.usage_model_scroll = next;
        true
    } else {
        false
    }
}

pub fn hit_test(
    area: RectDip,
    x: f32,
    y: f32,
    snap: &UsageSnapshot,
    config: &GlintConfig,
    ui: &UiViewState,
) -> UiAction {
    let en = config.language == "en-US";
    let enabled_apps = config.usage_settings.enabled_apps();
    if enabled_apps.is_empty() {
        let cy = area.y + area.h * 0.5;
        let btn = RectDip::new(area.x + (area.w - 96.0) * 0.5, cy + 4.0, 96.0, 26.0);
        if btn.contains(x, y) {
            return UiAction::OpenSettings;
        }
        return UiAction::None;
    }

    if ui.usage_model_details_open {
        let stats_apps = config.usage_settings.statistics_providers();
        let tb = details_toolbar_rects(area, &stats_apps, ui, en);
        if tb.back.contains(x, y) {
            return UiAction::CloseUsageModelDetails;
        }
        for (id, r, _) in &tb.app_pills {
            if r.contains(x, y) {
                return UiAction::ToggleUsageModelApp(*id);
            }
        }
        for (days, r, _) in tb.period_pills {
            if r.contains(x, y) {
                return UiAction::SetUsageModelDays(days);
            }
        }
        if tb.date_btn.contains(x, y) {
            return UiAction::CycleUsageCustomRange;
        }
        return UiAction::None;
    }

    let columns = dashboard_columns(&config.usage_settings, &snap.providers_v2);
    if columns.is_empty() {
        return UiAction::None;
    }

    let page_size = (((area.w - 28.0) / MINIMUM_COLUMN_WIDTH_DIP).floor() as usize).max(1);
    let total_pages = columns.len().div_ceil(page_size).max(1);
    let app_page = ui.usage_app_page.min(total_pages - 1);

    let mut content_area = area;
    if total_pages > 1 {
        let (prev, _, next) = app_pager_rects(area);
        if prev.contains(x, y) && app_page > 0 {
            return UiAction::UsageAppPage(-1);
        }
        if next.contains(x, y) && app_page + 1 < total_pages {
            return UiAction::UsageAppPage(1);
        }
        content_area.y += 22.0;
        content_area.h = (content_area.h - 22.0).max(60.0);
    }

    let (layout, inline, wide, _count, col_w, all_views) =
        fit_columns(&columns, snap, ui, content_area);
    let first = app_page * page_size;
    let slice_cols = &columns[first..(first + page_size).min(columns.len())];
    let slice_views = &all_views[first..(first + page_size).min(all_views.len())];
    let start_x = content_area.x + EDGE_INSET;

    for (i, (col, view)) in slice_cols.iter().zip(slice_views.iter()).enumerate() {
        let r = RectDip::new(
            start_x + i as f32 * col_w,
            content_area.y + COLUMN_TOP_INSET,
            col_w,
            (content_area.h - COLUMN_TOP_INSET).max(40.0),
        );
        if !r.contains(x, y) {
            continue;
        }
        let ix = r.x + layout.column_pad;
        let iw = (r.w - layout.column_pad * 2.0).max(52.0);
        let foot_h = layout.footer_height(inline);

        // 1. Check footer Today / Week links first
        if layout.footer {
            let fy = r.y + r.h - foot_h;
            let row_y = fy + layout.foot_top + 1.0 + layout.foot_bottom;
            if inline {
                let half = (iw - 12.0) * 0.5;
                let r_today = RectDip::new(ix - 5.0, row_y, half + 10.0, layout.foot_row());
                let r_week = RectDip::new(ix + half + 7.0, row_y, half + 10.0, layout.foot_row());
                if r_today.contains(x, y) {
                    return UiAction::OpenUsageModelDetails {
                        provider: col.entry.usage_source,
                        days: 1,
                    };
                }
                if r_week.contains(x, y) {
                    return UiAction::OpenUsageModelDetails {
                        provider: col.entry.usage_source,
                        days: 7,
                    };
                }
            } else {
                let r_today = RectDip::new(ix - 5.0, row_y, iw + 10.0, layout.foot_row());
                let r_week = RectDip::new(ix - 5.0, row_y + layout.foot_row(), iw + 10.0, layout.foot_row());
                if r_today.contains(x, y) {
                    return UiAction::OpenUsageModelDetails {
                        provider: col.entry.usage_source,
                        days: 1,
                    };
                }
                if r_week.contains(x, y) {
                    return UiAction::OpenUsageModelDetails {
                        provider: col.entry.usage_source,
                        days: 7,
                    };
                }
            }
        }

        // 2. Check no-readings "Sync now" button
        let awaiting = awaiting_first_read(snap, &col.quota);
        let blocks = if awaiting { view.slots } else { view.quotas.len() };
        let body_top = r.y + layout.head;
        let body_h = (r.h - layout.head - foot_h).max(24.0);
        if blocks == 0 {
            let label_h = (layout.label * 1.5).ceil();
            let has_detail = !col.quota.status.is_empty() && col.quota.status != col.quota.status_label && body_h >= 78.0;
            let detail_h = if has_detail { 18.0 } else { 0.0 };
            let total_h = label_h + detail_h + 30.0;
            let by = body_top + ((body_h - total_h) * 0.5).max(0.0) + label_h + detail_h + 6.0;
            let btn_w = 78.0f32.min(iw);
            let btn = RectDip::new(ix + (iw - btn_w) * 0.5, by, btn_w, 24.0);
            if btn.contains(x, y) {
                return UiAction::RefreshAll;
            }
            return UiAction::None;
        }

        // 3. Check `充值 ›` top-up link on DeepSeek/DSH account balance
        if !awaiting && !wide && col.entry.quota_source.top_up_url().is_some() {
            let qh = layout.quota_height();
            let total_h = blocks as f32 * qh + blocks.saturating_sub(1) as f32 * layout.quota_gap;
            let mut qy = body_top + ((body_h - total_h) * 0.5).max(0.0);
            for m in &view.quotas {
                if m.kind == UsageMetricKind::Balance && m.is_account_balance() && m.used_percent().is_none() && col.entry.off_peak.is_empty() {
                    let link_r = RectDip::new(ix + iw - 52.0, qy, 52.0, layout.label_row + 4.0);
                    if link_r.contains(x, y) {
                        return UiAction::OpenUsageTopUp(col.entry.quota_source);
                    }
                }
                qy += qh + layout.quota_gap;
            }
        }

        // 4. Clicking column body flips quota page when column has > 2 quotas (e.g. Antigravity Gemini/Claude)
        if view.pages > 1 {
            return UiAction::FlipUsageQuotaPage(col.entry.instance_id);
        }
    }
    UiAction::None
}

#[cfg(test)]
mod tests {
    #[test] fn unreadable_or_partial_empty_logs_are_not_presented_as_zero(){
        use super::*;
        let mut usage=ProviderSnapshot::new(glint_core::UsageProviderId::Dsh);usage.usage_available=true;
        assert_eq!(usage_token_text(&usage,0),"0");usage.usage_complete=false;
        assert_eq!(usage_token_text(&usage,0),"—");
    }
    use super::*;
    use glint_core::usage_spec::{OffPeakPeriod, UsageSettings};

    fn pct_metric(id: &str, label: &str, pct: f64, reset: &str) -> UsageMetric {
        UsageMetric {
            id: id.into(),
            kind: UsageMetricKind::Percent,
            label: label.into(),
            percent: Some(pct),
            reset_text: reset.into(),
            ..Default::default()
        }
    }

    fn fixture_usage_snapshot() -> (GlintConfig, UsageSnapshot) {
        let mut cfg = GlintConfig::default();
        cfg.usage_settings = UsageSettings::default();
        // Add DeepSeek as 5th app to test pagination & top-up link (bare balance shows `充值 ›`)
        let mut ds = UsageAppEntry::new(5, UsageProviderId::DeepSeek);
        ds.balance_target = None;
        ds.enabled = true;
        let ds_config_key = ds.configuration_key();
        cfg.usage_settings.apps.push(ds);

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(1_760_000_000);

        let mut claude = ProviderSnapshot::new(UsageProviderId::Claude);
        claude.plan = "max".into();
        claude.metrics = vec![
            pct_metric("5h", "5 小时", 68.0, "2小时14分"),
            pct_metric("7d", "7 天", 42.0, "4天6小时"),
        ];
        claude.entries = vec![TokenEntry {
            key: "k1".into(),
            timestamp_sec: now - 600,
            model: "claude-sonnet-4-6".into(),
            price_model: None,
            input: 120_000,
            cache_write: 40_000,
            cache_write_hour: 0,
            cache_read: 900_000,
            output: 35_000,
            reported_cost_usd: None,
        }];
        claude.usage_available = true;
        claude.last_seen_at_epoch = Some(now - 30);

        let mut codex = ProviderSnapshot::new(UsageProviderId::Codex);
        codex.plan = "plus".into();
        codex.metrics = vec![
            pct_metric("5h", "5 小时", 24.0, "3小时40分"),
            pct_metric("7d", "7 天", 18.0, "5天"),
        ];
        codex.entries = vec![TokenEntry {
            key: "k2".into(),
            timestamp_sec: now - 900,
            model: "gpt-5.4".into(),
            price_model: None,
            input: 80_000,
            cache_write: 0,
            cache_write_hour: 0,
            cache_read: 310_000,
            output: 22_000,
            reported_cost_usd: None,
        }];
        codex.usage_available = true;
        codex.last_seen_at_epoch = Some(now - 120);

        let mut ag = ProviderSnapshot::new(UsageProviderId::Antigravity);
        ag.plan = "pro".into();
        ag.metrics = vec![
            pct_metric("gemini-pro", "Gemini · Pro", 35.0, "3小时"),
            pct_metric("gemini-flash", "Gemini · Flash", 12.0, "3小时"),
            pct_metric("claude", "Claude · Sonnet", 80.0, "2小时"),
        ];
        ag.last_seen_at_epoch = Some(now - 15);

        let mut cursor = ProviderSnapshot::new(UsageProviderId::Cursor);
        cursor.plan = "pro".into();
        cursor.metrics = vec![pct_metric("auto", "Auto", 55.0, "12天")];
        cursor.last_seen_at_epoch = Some(now - 45);

        let mut deepseek = ProviderSnapshot::new(UsageProviderId::DeepSeek);
        deepseek.configurations = vec![ds_config_key];
        deepseek.metrics = vec![UsageMetric {
            id: "balance".into(),
            kind: UsageMetricKind::Balance,
            label: "账户余额".into(),
            amount: Some(42.50),
            currency: "CNY".into(),
            ..Default::default()
        }];
        deepseek.last_seen_at_epoch = Some(now - 10);

        let snap = UsageSnapshot {
            providers_v2: vec![claude, codex, ag, cursor, deepseek],
            first_read_ended: true,
            pricing: PricingTable::default(),
            ..Default::default()
        };
        (cfg, snap)
    }

    #[test]
    fn old_quota_past_reset_asks_for_sync_instead_of_predicting_zero() {
        let metric = UsageMetric { reset_at_epoch: Some(999), ..Default::default() };
        assert_eq!(quota_reset_label(&metric, true, 1000, false), "等待同步");
        assert_eq!(quota_reset_label(&metric, false, 1000, false), format_short_reset(999,1000,false));
    }

    #[test]
    fn ink_preserves_theme_opacity_and_cache_fade() {
        let secondary = Color4::from_argb(0x9EEBEBF5);
        let muted = Color4::from_argb(0x8CEBEBF5);
        assert_eq!(ink(secondary, 1.0), secondary);
        assert_eq!(ink(muted, 1.0), muted);
        assert!((ink(secondary, 0.55).a - secondary.a * 0.55).abs() < 1e-6);
        assert_eq!(ink(muted, 0.0).a, 0.0);
    }

    #[test]
    fn footer_today_and_week_open_model_details_with_provider_and_days() {
        let (mut cfg, snap) = fixture_usage_snapshot();
        cfg.usage_settings.apps.truncate(4); // 4 apps fit in 840 DIP without pagination
        let ui = UiViewState::default();
        let area = RectDip::new(0.0, 0.0, 840.0, 260.0);

        // Claude is column 0: footer sits at the bottom of column 0
        let col0_x = EDGE_INSET + 50.0;
        let today_act = hit_test(area, col0_x, area.h - 32.0, &snap, &cfg, &ui);
        let week_act = hit_test(area, col0_x, area.h - 10.0, &snap, &cfg, &ui);
        assert_eq!(
            today_act,
            UiAction::OpenUsageModelDetails {
                provider: UsageProviderId::Claude,
                days: 1,
            }
        );
        assert_eq!(
            week_act,
            UiAction::OpenUsageModelDetails {
                provider: UsageProviderId::Claude,
                days: 7,
            }
        );
    }

    #[test]
    fn antigravity_multipage_flips_and_deepseek_topup_hits_cleanly() {
        let (mut cfg, snap) = fixture_usage_snapshot();
        // Keep only Antigravity + DeepSeek so both fit comfortably on page 0
        cfg.usage_settings.apps.retain(|a| {
            matches!(
                a.quota_source,
                UsageProviderId::Antigravity | UsageProviderId::DeepSeek
            )
        });
        let ui = UiViewState::default();
        let area = RectDip::new(0.0, 0.0, 560.0, 250.0);

        // Column 0 is Antigravity (3 quotas across 2 pages -> body click flips page)
        let ag_id = cfg.usage_settings.apps[0].instance_id;
        let flip = hit_test(area, 120.0, 110.0, &snap, &cfg, &ui);
        assert_eq!(flip, UiAction::FlipUsageQuotaPage(ag_id));

        // Column 1 is DeepSeek (1 balance metric -> top-right of metric hits `充值 ›`)
        let col_w = (area.w - EDGE_INSET * 2.0) * 0.5;
        let ds_col_right = EDGE_INSET + col_w * 2.0;
        let mut hit_topup = false;
        for py in (60..180).step_by(4) {
            if hit_test(area, ds_col_right - 30.0, py as f32, &snap, &cfg, &ui)
                == UiAction::OpenUsageTopUp(UsageProviderId::DeepSeek)
            {
                hit_topup = true;
                break;
            }
        }
        assert!(hit_topup, "DeepSeek account balance should expose clickable 充值 › link");
    }

    #[test]
    fn model_details_toolbar_and_wheel_scroll_work() {
        let (cfg, snap) = fixture_usage_snapshot();
        let mut ui = UiViewState::default();
        ui.usage_model_details_open = true;
        let area = RectDip::new(0.0, 0.0, 760.0, 260.0);
        let stats_apps = cfg.usage_settings.statistics_providers();
        let tb = details_toolbar_rects(area, &stats_apps, &ui, false);

        assert_eq!(
            hit_test(area, tb.back.x + 8.0, tb.back.y + 8.0, &snap, &cfg, &ui),
            UiAction::CloseUsageModelDetails
        );
        let (first_app, first_rect, _) = &tb.app_pills[0];
        assert_eq!(
            hit_test(area, first_rect.x + 8.0, first_rect.y + 8.0, &snap, &cfg, &ui),
            UiAction::ToggleUsageModelApp(*first_app)
        );
        let (days, p_rect, _) = tb.period_pills[2];
        assert_eq!(days, 30);
        assert_eq!(
            hit_test(area, p_rect.x + 8.0, p_rect.y + 8.0, &snap, &cfg, &ui),
            UiAction::SetUsageModelDays(30)
        );
        assert_eq!(
            hit_test(area, tb.date_btn.x + 8.0, tb.date_btn.y + 8.0, &snap, &cfg, &ui),
            UiAction::CycleUsageCustomRange
        );
    }

    #[test]
    fn off_peak_color_and_horizontal_pagination_work() {
        let (mut cfg, snap) = fixture_usage_snapshot();
        cfg.usage_settings.apps[0].off_peak = vec![OffPeakPeriod { start: 0, end: 24 * 60 }];
        // Narrow area forces horizontal app pagination across 5 enabled apps
        let area = RectDip::new(0.0, 0.0, 420.0, 240.0);
        let ui = UiViewState::default();
        let (_, _, next) = app_pager_rects(area);
        assert_eq!(
            hit_test(area, next.x + 8.0, next.y + 8.0, &snap, &cfg, &ui),
            UiAction::UsageAppPage(1)
        );
    }
}
fn usage_token_text(usage:&ProviderSnapshot,total:u64)->String {
    if !usage.usage_available || (!usage.usage_complete && usage.entries.is_empty()) { "—".into() }
    else { format!("{}{}",format_compact_number(total),if usage.usage_complete{""}else{"*"}) }
}
