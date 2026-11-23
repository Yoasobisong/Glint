use glint_core::{Color4, IslandState, PageKind, ThemePalette};
use glint_render::context::UiPainter;
use glint_render::{TextStyle, draw_audio_wave};
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, ID2D1Factory1};

#[derive(Debug, Clone, Copy)]
pub struct RectDip {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectDip {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Debug, Clone, Copy)]
pub struct IslandLayout {
    pub island: RectDip,
    pub radius: f32,
    pub header_y: f32,
    pub header_h: f32,
    pub tabs_left: f32,
    pub tab_w: f32,
    pub tab_gap: f32,
    pub theme_btn: RectDip,
    pub wave_btn: RectDip,
    pub collapse_btn: RectDip,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HitTarget {
    Outside,
    CollapsedPill,
    Tab(PageKind),
    CycleTheme,
    ToggleWave,
    Collapse,
    Body { u: f32, v: f32 },
}

pub fn compute_layout(state: &IslandState) -> IslandLayout {
    let m = state.metrics();
    let x = (IslandState::MAX_CANVAS_WIDTH - m.width_dip) * 0.5;
    let y = 6.0;
    let island = RectDip {
        x,
        y,
        w: m.width_dip,
        h: m.height_dip,
    };

    let pad_x = 14.0;
    let header_y = y + 12.0;
    let header_h = 28.0;

    let collapse_btn = RectDip {
        x: island.x + island.w - pad_x - 28.0,
        y: header_y,
        w: 28.0,
        h: header_h,
    };
    let theme_btn = RectDip {
        x: collapse_btn.x - 6.0 - 66.0,
        y: header_y,
        w: 66.0,
        h: header_h,
    };
    let wave_btn = RectDip {
        x: theme_btn.x - 6.0 - 46.0,
        y: header_y,
        w: 46.0,
        h: header_h,
    };

    let tabs_left = island.x + pad_x;
    let tabs_avail = (wave_btn.x - 10.0 - tabs_left).max(120.0);
    let pages = state.visible_pages();
    let count = pages.len().max(1) as f32;
    let tab_gap = 4.0;
    let tab_w = ((tabs_avail - tab_gap * (count - 1.0)) / count).clamp(44.0, 68.0);

    IslandLayout {
        island,
        radius: m.radius_dip,
        header_y,
        header_h,
        tabs_left,
        tab_w,
        tab_gap,
        theme_btn,
        wave_btn,
        collapse_btn,
    }
}

pub fn hit_test(state: &IslandState, x_dip: f32, y_dip: f32) -> HitTarget {
    let layout = compute_layout(state);
    if !layout.island.contains(x_dip, y_dip) {
        return HitTarget::Outside;
    }
    if !state.expanded {
        return HitTarget::CollapsedPill;
    }
    if layout.collapse_btn.contains(x_dip, y_dip) {
        return HitTarget::Collapse;
    }
    if layout.theme_btn.contains(x_dip, y_dip) {
        return HitTarget::CycleTheme;
    }
    if layout.wave_btn.contains(x_dip, y_dip) {
        return HitTarget::ToggleWave;
    }
    for (idx, &page) in state.visible_pages().iter().enumerate() {
        let tx = layout.tabs_left + idx as f32 * (layout.tab_w + layout.tab_gap);
        let tab_rect = RectDip {
            x: tx,
            y: layout.header_y,
            w: layout.tab_w,
            h: layout.header_h,
        };
        if tab_rect.contains(x_dip, y_dip) {
            return HitTarget::Tab(page);
        }
    }
    let u = ((x_dip - layout.island.x) / layout.island.w.max(1.0)).clamp(0.0, 1.0);
    let v = ((y_dip - layout.island.y) / layout.island.h.max(1.0)).clamp(0.0, 1.0);
    HitTarget::Body { u, v }
}

pub fn draw_island_ui(
    factory: &ID2D1Factory1,
    d2d: &ID2D1DeviceContext,
    painter: &mut UiPainter<'_>,
    state: &IslandState,
    wave_color: Color4,
    hovered_pt: Option<(f32, f32)>,
) {
    let layout = compute_layout(state);
    let palette = state.theme.palette();
    let exp = state.expand_progress();

    // 1. Collapsed-only LocalSend-style audio plasma wave (dissolves smoothly over ~180 ms on expand)
    if state.wave.is_visible() {
        draw_audio_wave(
            factory,
            d2d,
            layout.island.x,
            layout.island.y,
            layout.island.w,
            layout.island.h,
            layout.radius,
            &state.wave,
            wave_color,
        );
    }

    // 2. Collapsed pill foreground content
    let pill_alpha = (1.0 - exp * 2.2).clamp(0.0, 1.0);
    if pill_alpha > 0.01 {
        draw_collapsed_pill(painter, &layout, state, &palette, wave_color, pill_alpha);
    }

    // 3. Expanded dock header & directional cross-fading page body
    let body_alpha = ((exp - 0.18) / 0.82).clamp(0.0, 1.0);
    if body_alpha > 0.01 {
        draw_expanded_header(painter, &layout, state, &palette, hovered_pt, body_alpha);
        draw_expanded_body(painter, &layout, state, &palette, body_alpha);
    }
}

fn draw_collapsed_pill(
    painter: &mut UiPainter<'_>,
    layout: &IslandLayout,
    state: &IslandState,
    palette: &ThemePalette,
    wave_color: Color4,
    alpha: f32,
) {
    let cy = layout.island.y + layout.island.h * 0.5;
    let dot_x = layout.island.x + 19.0;
    let accent = if state.wave.is_visible() {
        wave_color
    } else {
        palette.accent
    };
    // Luminous droplet emblem
    painter.fill_circle(dot_x, cy, 6.2, accent.with_alpha(0.24 * alpha));
    painter.fill_circle(dot_x, cy, 3.6, accent.with_alpha(0.95 * alpha));

    painter.draw_text(
        "Glint",
        dot_x + 12.0,
        layout.island.y,
        64.0,
        layout.island.h,
        TextStyle::PillTitle,
        palette.text_primary.with_alpha(palette.text_primary.a * alpha),
    );

    let right_tag = if state.demo_audio_active {
        "声波律动"
    } else {
        state.theme.display_name()
    };
    let badge_w = 62.0;
    let badge_x = layout.island.x + layout.island.w - badge_w - 10.0;
    let badge_y = cy - 10.5;
    painter.fill_round_rect(
        badge_x,
        badge_y,
        badge_w,
        21.0,
        10.5,
        palette.pill_fill.with_alpha(palette.pill_fill.a * alpha),
    );
    painter.draw_text(
        right_tag,
        badge_x,
        badge_y,
        badge_w,
        21.0,
        TextStyle::TabLabel,
        palette
            .text_secondary
            .with_alpha(palette.text_secondary.a * alpha),
    );
}

fn draw_expanded_header(
    painter: &mut UiPainter<'_>,
    layout: &IslandLayout,
    state: &IslandState,
    palette: &ThemePalette,
    hovered_pt: Option<(f32, f32)>,
    alpha: f32,
) {
    // Sliding unified-ease active tab capsule
    let cap_pos = state.capsule_position();
    let cap_x = layout.tabs_left + cap_pos * (layout.tab_w + layout.tab_gap);
    painter.fill_round_rect(
        cap_x,
        layout.header_y,
        layout.tab_w,
        layout.header_h,
        14.0,
        palette.pill_fill.with_alpha(palette.pill_fill.a * alpha),
    );
    painter.stroke_round_rect(
        cap_x,
        layout.header_y,
        layout.tab_w,
        layout.header_h,
        14.0,
        0.9,
        palette.card_border.with_alpha(palette.card_border.a * alpha),
    );

    // Tab labels
    for (idx, &page) in state.visible_pages().iter().enumerate() {
        let tx = layout.tabs_left + idx as f32 * (layout.tab_w + layout.tab_gap);
        let is_active = page == state.current_page;
        let col = if is_active {
            palette.text_primary
        } else {
            palette.text_secondary
        };
        painter.draw_text(
            page.label(),
            tx,
            layout.header_y,
            layout.tab_w,
            layout.header_h,
            TextStyle::TabLabel,
            col.with_alpha(col.a * alpha),
        );
    }

    // Quick wave preview pill
    let draw_pill_btn = |painter: &mut UiPainter<'_>, rect: RectDip, label: &str, active: bool| {
        let hovered = hovered_pt.is_some_and(|(x, y)| rect.contains(x, y));
        let fill = if active {
            palette.accent.with_alpha(0.28 * alpha)
        } else if hovered {
            palette.pill_fill.with_alpha(palette.pill_fill.a * 1.25 * alpha)
        } else {
            palette.card_fill.with_alpha(palette.card_fill.a * alpha)
        };
        painter.fill_round_rect(rect.x, rect.y, rect.w, rect.h, 14.0, fill);
        painter.stroke_round_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            14.0,
            0.8,
            palette.card_border.with_alpha(palette.card_border.a * alpha),
        );
        let tc = if active {
            palette.text_primary
        } else {
            palette.text_secondary
        };
        painter.draw_text(
            label,
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            TextStyle::TabLabel,
            tc.with_alpha(tc.a * alpha),
        );
    };

    draw_pill_btn(painter, layout.wave_btn, "声波", state.demo_audio_active);
    draw_pill_btn(painter, layout.theme_btn, state.theme.display_name(), false);
    draw_pill_btn(painter, layout.collapse_btn, "×", false);
}

fn draw_expanded_body(
    painter: &mut UiPainter<'_>,
    layout: &IslandLayout,
    state: &IslandState,
    palette: &ThemePalette,
    alpha: f32,
) {
    let body = RectDip {
        x: layout.island.x + 14.0,
        y: layout.header_y + layout.header_h + 12.0,
        w: (layout.island.w - 28.0).max(40.0),
        h: (layout.island.h - (layout.header_h + 38.0)).max(24.0),
    };

    painter.push_clip(body.x, body.y, body.w, body.h);

    if let Some(tr) = state.transition {
        let p = tr.eased_progress();
        let shift = 22.0;
        let out_alpha = (1.0 - p).clamp(0.0, 1.0) * alpha;
        let in_alpha = p.clamp(0.0, 1.0) * alpha;
        if out_alpha > 0.01 {
            draw_page_content(
                painter,
                RectDip {
                    x: body.x - tr.direction * shift * p,
                    ..body
                },
                tr.from,
                palette,
                out_alpha,
            );
        }
        if in_alpha > 0.01 {
            draw_page_content(
                painter,
                RectDip {
                    x: body.x + tr.direction * shift * (1.0 - p),
                    ..body
                },
                tr.to,
                palette,
                in_alpha,
            );
        }
    } else {
        draw_page_content(painter, body, state.current_page, palette, alpha);
    }

    painter.pop_clip();
}

fn draw_page_content(
    painter: &mut UiPainter<'_>,
    rect: RectDip,
    page: PageKind,
    palette: &ThemePalette,
    alpha: f32,
) {
    painter.draw_text(
        page.label(),
        rect.x + 2.0,
        rect.y,
        rect.w,
        24.0,
        TextStyle::PageHeading,
        palette.text_primary.with_alpha(palette.text_primary.a * alpha),
    );
    painter.draw_text(
        page.subtitle(),
        rect.x + 2.0,
        rect.y + 24.0,
        rect.w,
        18.0,
        TextStyle::Caption,
        palette.text_muted.with_alpha(palette.text_muted.a * alpha),
    );

    let area = RectDip {
        x: rect.x,
        y: rect.y + 48.0,
        w: rect.w,
        h: (rect.h - 52.0).max(20.0),
    };

    match page {
        PageKind::Controls => draw_controls_preview(painter, area, palette, alpha),
        PageKind::Monitor => draw_monitor_preview(painter, area, palette, alpha),
        PageKind::Hub => draw_hub_preview(painter, area, palette, alpha),
        PageKind::Usage => draw_usage_preview(painter, area, palette, alpha),
        PageKind::Agents => draw_agents_preview(painter, area, palette, alpha),
        PageKind::Assistant => draw_assistant_blank_shell(painter, area, palette, alpha),
        PageKind::Music => draw_music_preview(painter, area, palette, alpha),
    }
}

fn draw_card(painter: &mut UiPainter<'_>, r: RectDip, palette: &ThemePalette, alpha: f32) {
    painter.fill_round_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        14.0,
        palette.card_fill.with_alpha(palette.card_fill.a * alpha),
    );
    painter.stroke_round_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        14.0,
        0.9,
        palette.card_border.with_alpha(palette.card_border.a * alpha),
    );
}

fn draw_controls_preview(painter: &mut UiPainter<'_>, area: RectDip, p: &ThemePalette, a: f32) {
    let gap = 10.0;
    let left_w = area.w * 0.54;
    let right_w = area.w - left_w - gap;
    let tile_w = (left_w - gap) * 0.5;
    let tile_h = (area.h - gap) * 0.5;
    let tiles = ["Wi-Fi", "蓝牙", "音量 64%", "亮度 80%"];
    for (i, label) in tiles.iter().enumerate() {
        let col = (i % 2) as f32;
        let row = (i / 2) as f32;
        let r = RectDip {
            x: area.x + col * (tile_w + gap),
            y: area.y + row * (tile_h + gap),
            w: tile_w,
            h: tile_h,
        };
        draw_card(painter, r, p, a);
        painter.draw_text(
            label,
            r.x + 12.0,
            r.y + 12.0,
            r.w - 24.0,
            22.0,
            TextStyle::Body,
            p.text_primary.with_alpha(p.text_primary.a * a),
        );
    }
    let dev_card = RectDip {
        x: area.x + left_w + gap,
        y: area.y,
        w: right_w,
        h: area.h,
    };
    draw_card(painter, dev_card, p, a);
    painter.draw_text(
        "外设电量圆环",
        dev_card.x + 14.0,
        dev_card.y + 12.0,
        dev_card.w - 28.0,
        20.0,
        TextStyle::Body,
        p.text_primary.with_alpha(p.text_primary.a * a),
    );
    painter.draw_text(
        "M2 接入真实设备电量与快捷开关",
        dev_card.x + 14.0,
        dev_card.y + 38.0,
        dev_card.w - 28.0,
        20.0,
        TextStyle::Caption,
        p.text_muted.with_alpha(p.text_muted.a * a),
    );
}

fn draw_monitor_preview(painter: &mut UiPainter<'_>, area: RectDip, p: &ThemePalette, a: f32) {
    let gap = 10.0;
    let top_h = area.h * 0.44;
    let bot_h = area.h - top_h - gap;
    let card_w = (area.w - gap * 3.0) / 4.0;
    let metrics = [("CPU", "0.1%"), ("GPU", "2%"), ("内存", "19 MB"), ("网络", "0 KB/s")];
    for (i, (title, val)) in metrics.iter().enumerate() {
        let r = RectDip {
            x: area.x + i as f32 * (card_w + gap),
            y: area.y,
            w: card_w,
            h: top_h,
        };
        draw_card(painter, r, p, a);
        painter.draw_text(
            title,
            r.x + 12.0,
            r.y + 10.0,
            r.w - 24.0,
            18.0,
            TextStyle::Caption,
            p.text_muted.with_alpha(p.text_muted.a * a),
        );
        painter.draw_text(
            val,
            r.x + 12.0,
            r.y + 32.0,
            r.w - 24.0,
            24.0,
            TextStyle::PageHeading,
            p.accent.with_alpha(p.accent.a * a),
        );
    }
    let proc_w = (area.w - gap) * 0.5;
    for (i, title) in ["CPU 占用排行（双列进程表）", "内存占用排行（双列进程表）"]
        .iter()
        .enumerate()
    {
        let r = RectDip {
            x: area.x + i as f32 * (proc_w + gap),
            y: area.y + top_h + gap,
            w: proc_w,
            h: bot_h,
        };
        draw_card(painter, r, p, a);
        painter.draw_text(
            title,
            r.x + 12.0,
            r.y + 10.0,
            r.w - 24.0,
            20.0,
            TextStyle::Body,
            p.text_secondary.with_alpha(p.text_secondary.a * a),
        );
    }
}

fn draw_hub_preview(painter: &mut UiPainter<'_>, area: RectDip, p: &ThemePalette, a: f32) {
    let gap = 10.0;
    let col_w = (area.w - gap) * 0.5;
    for (i, (title, desc)) in [
        ("剪贴板历史", "复制即现 · 单击回填 · 拖拽导出"),
        ("文件暂存 / LocalSend", "拖入文件暂存 · 局域网高速互传"),
    ]
    .iter()
    .enumerate()
    {
        let r = RectDip {
            x: area.x + i as f32 * (col_w + gap),
            y: area.y,
            w: col_w,
            h: area.h,
        };
        draw_card(painter, r, p, a);
        painter.draw_text(
            title,
            r.x + 14.0,
            r.y + 14.0,
            r.w - 28.0,
            22.0,
            TextStyle::Body,
            p.text_primary.with_alpha(p.text_primary.a * a),
        );
        painter.draw_text(
            desc,
            r.x + 14.0,
            r.y + 40.0,
            r.w - 28.0,
            20.0,
            TextStyle::Caption,
            p.text_muted.with_alpha(p.text_muted.a * a),
        );
    }
}

fn draw_usage_preview(painter: &mut UiPainter<'_>, area: RectDip, p: &ThemePalette, a: f32) {
    draw_card(painter, area, p, a);
    let providers = ["Claude", "Codex", "Cursor", "Antigravity"];
    for (i, name) in providers.iter().enumerate() {
        let y = area.y + 16.0 + i as f32 * 38.0;
        if y + 24.0 > area.y + area.h {
            break;
        }
        painter.draw_text(
            name,
            area.x + 16.0,
            y,
            110.0,
            20.0,
            TextStyle::Body,
            p.text_primary.with_alpha(p.text_primary.a * a),
        );
        let bar_x = area.x + 126.0;
        let bar_w = (area.w - 150.0).max(40.0);
        painter.fill_round_rect(
            bar_x,
            y + 6.0,
            bar_w,
            8.0,
            4.0,
            p.pill_fill.with_alpha(p.pill_fill.a * a),
        );
        let frac = 0.25 + (i as f32) * 0.17;
        painter.fill_round_rect(
            bar_x,
            y + 6.0,
            bar_w * frac,
            8.0,
            4.0,
            p.accent.with_alpha(0.75 * a),
        );
    }
}

fn draw_agents_preview(painter: &mut UiPainter<'_>, area: RectDip, p: &ThemePalette, a: f32) {
    draw_card(painter, area, p, a);
    painter.draw_text(
        "独立水滴玻璃球排布（永不合并操场形）",
        area.x + 14.0,
        area.y + 12.0,
        area.w - 28.0,
        20.0,
        TextStyle::Body,
        p.text_primary.with_alpha(p.text_primary.a * a),
    );
    let colors = [
        Color4::from_hex(0x4EA1FF, 0.9),
        Color4::from_hex(0x3CD39A, 0.9),
        Color4::from_hex(0xF5B547, 0.9),
    ];
    for (i, c) in colors.iter().enumerate() {
        let cx = area.x + 38.0 + i as f32 * 52.0;
        let cy = area.y + 68.0;
        painter.fill_circle(cx, cy, 18.0, c.with_alpha(0.18 * a));
        painter.fill_circle(cx, cy, 13.0, c.with_alpha(0.78 * a));
        painter.fill_circle(cx - 4.0, cy - 4.0, 3.8, Color4::rgba(1.0, 1.0, 1.0, 0.55 * a));
    }
}

fn draw_assistant_blank_shell(painter: &mut UiPainter<'_>, area: RectDip, p: &ThemePalette, a: f32) {
    draw_card(painter, area, p, a);
    painter.draw_text(
        "小助手（全新重写占位）",
        area.x + 16.0,
        area.y + 18.0,
        area.w - 32.0,
        22.0,
        TextStyle::Body,
        p.text_primary.with_alpha(p.text_primary.a * a),
    );
    painter.draw_text(
        "不照搬旧版，功能暂留空 · 后续接入快捷键唤醒流与 deepseek-voice",
        area.x + 16.0,
        area.y + 46.0,
        area.w - 32.0,
        20.0,
        TextStyle::Caption,
        p.text_muted.with_alpha(p.text_muted.a * a),
    );
}

fn draw_music_preview(painter: &mut UiPainter<'_>, area: RectDip, p: &ThemePalette, a: f32) {
    draw_card(painter, area, p, a);
    painter.draw_text(
        "音乐控制页（已在设置中手动开启）",
        area.x + 16.0,
        area.y + 18.0,
        area.w - 32.0,
        22.0,
        TextStyle::Body,
        p.text_primary.with_alpha(p.text_primary.a * a),
    );
    painter.draw_text(
        "收起态胶囊在播放音频时呈现自定义配色液态波浪，展开时 180ms 平滑消隐",
        area.x + 16.0,
        area.y + 46.0,
        area.w - 32.0,
        20.0,
        TextStyle::Caption,
        p.text_muted.with_alpha(p.text_muted.a * a),
    );
}
