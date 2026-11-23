use glint_core::{AppSnapshot, Color4, IslandState, PageKind, ThemePalette};
use glint_render::{IconKind, TextStyle, UiPainter, draw_audio_wave};
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, ID2D1Factory1};

use crate::state::{RectDip, SliderKind, UiAction, UiViewState};
use crate::views;

#[derive(Debug, Clone, Copy)]
pub struct IslandLayout {
    pub island: RectDip,
    pub radius_top: f32,
    pub radius_bot: f32,
    pub toolbar_h: f32,
    pub switch_box: RectDip,
    pub tab_w: f32,
    pub tab_h: f32,
    pub tab_gap: f32,
    pub refresh_btn: RectDip,
    pub theme_btn: RectDip,
    pub settings_btn: RectDip,
    pub body: RectDip,
    /// Bounding box including independent floating Agent orbs to the right of the collapsed pill.
    pub hit_bounds: RectDip,
}

fn page_icon(page: PageKind) -> IconKind {
    match page {
        PageKind::Controls => IconKind::Controls,
        PageKind::Monitor => IconKind::Monitor,
        PageKind::Hub => IconKind::Hub,
        PageKind::Usage => IconKind::Usage,
        PageKind::Agents => IconKind::Agents,
        PageKind::Assistant => IconKind::Assistant,
        PageKind::Music => IconKind::Music,
    }
}

pub fn compute_layout(state: &IslandState, active_agent_orbs: usize) -> IslandLayout {
    let m = state.metrics();
    let x = (IslandState::MAX_CANVAS_WIDTH - m.width_dip) * 0.5;
    let y = 2.0;
    let island = RectDip::new(x, y, m.width_dip, m.height_dip);

    let toolbar_h = 36.0;
    let tab_w = 28.0;
    let tab_h = 24.0;
    let tab_gap = 1.0;
    let pages = state.visible_pages().len() as f32;
    let switch_w = pages * tab_w + (pages - 1.0).max(0.0) * tab_gap + 4.0;
    let switch_box = RectDip::new(island.x + 10.0, island.y + 4.0, switch_w, 28.0);

    let btn_w = 26.0;
    let btn_h = 24.0;
    let btn_y = island.y + 6.0;
    let settings_btn = RectDip::new(island.x + island.w - 12.0 - btn_w, btn_y, btn_w, btn_h);
    let theme_btn = RectDip::new(settings_btn.x - 4.0 - btn_w, btn_y, btn_w, btn_h);
    let refresh_btn = RectDip::new(theme_btn.x - 4.0 - btn_w, btn_y, btn_w, btn_h);

    let body = RectDip::new(
        island.x + 10.0,
        island.y + toolbar_h + 2.0,
        (island.w - 20.0).max(40.0),
        (island.h - toolbar_h - 12.0).max(20.0),
    );

    let orb_count = if !state.expanded {
        active_agent_orbs.min(3)
    } else {
        0
    };
    let extra_w = if orb_count > 0 {
        8.0 + orb_count as f32 * 41.0
    } else {
        0.0
    };
    let hit_bounds = RectDip::new(island.x, island.y, island.w + extra_w, island.h);

    IslandLayout {
        island,
        radius_top: m.radius_top_dip,
        radius_bot: m.radius_bottom_dip,
        toolbar_h,
        switch_box,
        tab_w,
        tab_h,
        tab_gap,
        refresh_btn,
        theme_btn,
        settings_btn,
        body,
        hit_bounds,
    }
}

pub fn hit_test_point(state: &IslandState, data: &AppSnapshot, x: f32, y: f32) -> bool {
    let active_orbs = data.agents.sessions.iter().filter(|s| s.phase.is_active()).count();
    let layout = compute_layout(state, active_orbs);
    if layout.island.contains(x, y) {
        return true;
    }
    if !state.expanded && active_orbs > 0 {
        let count = active_orbs.min(3);
        let cy = layout.island.y + layout.island.h * 0.5;
        for i in 0..count {
            let cx = layout.island.x + layout.island.w + 8.0 + 17.0 + i as f32 * 41.0;
            let dx = x - cx;
            let dy = y - cy;
            if dx * dx + dy * dy <= 18.0 * 18.0 {
                return true;
            }
        }
    }
    false
}

pub fn hit_test_drag(
    state: &IslandState,
    ui: &UiViewState,
    x: f32,
    y: f32,
) -> Option<UiAction> {
    if !state.expanded || state.current_page != PageKind::Controls {
        return None;
    }
    let layout = compute_layout(state, 0);
    let _ = ui;
    let (act, _) = views::controls::hit_test(layout.body, x, y, true);
    if act != UiAction::None {
        Some(act)
    } else {
        None
    }
}

pub fn hit_test_click(
    state: &IslandState,
    data: &AppSnapshot,
    ui: &UiViewState,
    x: f32,
    y: f32,
) -> (UiAction, Option<SliderKind>) {
    let active_orbs = data.agents.sessions.iter().filter(|s| s.phase.is_active()).count();
    let layout = compute_layout(state, active_orbs);

    // Check independent circular Agent droplets beside collapsed pill
    if !state.expanded && active_orbs > 0 {
        let count = active_orbs.min(3);
        let cy = layout.island.y + layout.island.h * 0.5;
        for i in 0..count {
            let cx = layout.island.x + layout.island.w + 8.0 + 17.0 + i as f32 * 41.0;
            let dx = x - cx;
            let dy = y - cy;
            if dx * dx + dy * dy <= 18.0 * 18.0 {
                return (UiAction::OpenAgentsFromOrb, None);
            }
        }
    }

    if !layout.island.contains(x, y) {
        return (UiAction::None, None);
    }

    if !state.expanded {
        let u = ((x - layout.island.x) / layout.island.w.max(1.0)).clamp(0.0, 1.0);
        let v = ((y - layout.island.y) / layout.island.h.max(1.0)).clamp(0.0, 1.0);
        return (UiAction::ExpandFromPill { u, v }, None);
    }

    // BrimDeck left PageSwitch icon bar
    for (idx, &page) in state.visible_pages().iter().enumerate() {
        let tx = layout.switch_box.x + 2.0 + idx as f32 * (layout.tab_w + layout.tab_gap);
        let tr = RectDip::new(tx, layout.switch_box.y + 2.0, layout.tab_w, layout.tab_h);
        if tr.contains(x, y) {
            return (UiAction::SwitchPage(page), None);
        }
    }

    // BrimDeck right toolbar action icons
    if layout.settings_btn.contains(x, y) {
        return (UiAction::OpenSettings, None);
    }
    if layout.theme_btn.contains(x, y) {
        return (UiAction::CycleTheme, None);
    }
    if layout.refresh_btn.contains(x, y) {
        return (UiAction::RefreshAll, None);
    }

    // Delegate into active page body
    if layout.body.contains(x, y) {
        match state.current_page {
            PageKind::Controls => {
                let (act, slider) = views::controls::hit_test(layout.body, x, y, false);
                if act != UiAction::None {
                    return (act, slider);
                }
            }
            PageKind::Monitor => {
                let act = views::monitor::hit_test(layout.body, x, y, &data.monitor, ui);
                if act != UiAction::None {
                    return (act, None);
                }
            }
            PageKind::Hub => {
                let act = views::hub::hit_test(layout.body, x, y, &data.hub);
                if act != UiAction::None {
                    return (act, None);
                }
            }
            PageKind::Music => {
                let act = views::music::hit_test(layout.body, x, y);
                if act != UiAction::None {
                    return (act, None);
                }
            }
            PageKind::Usage | PageKind::Agents | PageKind::Assistant => {}
        }
    }

    // Click on non-interactive island surface -> tactile click-only liquid water ripple
    let u = ((x - layout.island.x) / layout.island.w.max(1.0)).clamp(0.0, 1.0);
    let v = ((y - layout.island.y) / layout.island.h.max(1.0)).clamp(0.0, 1.0);
    (UiAction::RippleOnly { u, v }, None)
}

pub fn draw_island_ui(
    factory: &ID2D1Factory1,
    d2d: &ID2D1DeviceContext,
    painter: &mut UiPainter<'_>,
    state: &IslandState,
    data: &AppSnapshot,
    ui: &UiViewState,
    wave_color: Color4,
    time_sec: f32,
) {
    let active_agents: Vec<_> = data
        .agents
        .sessions
        .iter()
        .filter(|s| s.phase.is_active())
        .collect();
    let layout = compute_layout(state, active_agents.len());
    let palette = state.theme.palette();
    let exp = state.expand_progress();

    // 1. Collapsed-only LocalSend-style audio plasma wave (~180 ms smooth dissolve on expand)
    if state.wave.is_visible() {
        draw_audio_wave(
            factory,
            d2d,
            layout.island.x,
            layout.island.y,
            layout.island.w,
            layout.island.h,
            layout.radius_bot,
            &state.wave,
            wave_color,
        );
    }

    // 2. Collapsed pill foreground + independent circular Agent water droplets beside it
    let pill_alpha = (1.0 - exp * 2.4).clamp(0.0, 1.0);
    if pill_alpha > 0.01 {
        draw_collapsed_pill(
            painter,
            &layout,
            state,
            data,
            &palette,
            wave_color,
            pill_alpha,
        );

        // Independent circular floating droplets (never merged stadium!)
        if !active_agents.is_empty() {
            let cy = layout.island.y + layout.island.h * 0.5;
            for (i, sess) in active_agents.iter().take(3).enumerate() {
                let cx = layout.island.x + layout.island.w + 8.0 + 17.0 + i as f32 * 41.0;
                let accent = sess.phase.accent_override(sess.provider);
                let pulse = (time_sec * 3.4 + i as f32 * 1.1).sin() * 0.5 + 0.5;
                painter.draw_droplet(cx, cy, 16.5, accent, pulse, pill_alpha);
                let glyph = if i == 2 && active_agents.len() > 3 {
                    format!("+{}", active_agents.len() - 2)
                } else {
                    sess.provider.glyph().to_string()
                };
                painter.draw_text(
                    &glyph,
                    cx - 14.0,
                    cy - 10.0,
                    28.0,
                    20.0,
                    TextStyle::TabLabel,
                    palette.text_primary.with_alpha(pill_alpha),
                );
            }
        }
    }

    // 3. Expanded BrimDeck toolbar + directional cross-fading page body
    let body_alpha = ((exp - 0.16) / 0.84).clamp(0.0, 1.0);
    if body_alpha > 0.01 {
        draw_brimdeck_toolbar(painter, &layout, state, data, &palette, ui, body_alpha);
        draw_expanded_body(
            painter,
            &layout,
            state,
            data,
            &palette,
            ui,
            wave_color,
            time_sec,
            body_alpha,
        );
    }
}

fn draw_collapsed_pill(
    painter: &mut UiPainter<'_>,
    layout: &IslandLayout,
    state: &IslandState,
    data: &AppSnapshot,
    palette: &ThemePalette,
    wave_color: Color4,
    alpha: f32,
) {
    let cy = layout.island.y + layout.island.h * 0.5;
    let dot_col = if state.wave.is_visible() {
        wave_color
    } else if data.agents.active_count() > 0 {
        palette.codex
    } else {
        palette.accent
    };
    painter.fill_circle(layout.island.x + 17.0, cy, 5.2, dot_col.with_alpha(0.22 * alpha));
    painter.fill_circle(layout.island.x + 17.0, cy, 2.8, dot_col.with_alpha(0.95 * alpha));

    // Centered crisp clock (BrimDeck compact centerpiece)
    painter.draw_text(
        &data.clock_hhmm,
        layout.island.x,
        layout.island.y,
        layout.island.w,
        layout.island.h,
        TextStyle::ClockCenter,
        palette.text_primary.with_alpha(palette.text_primary.a * alpha),
    );

    // Compact right telemetry badge (CPU %)
    let cpu = data.monitor.cpu_percent;
    let cpu_col = if cpu >= 90.0 {
        palette.critical
    } else if cpu >= 75.0 {
        palette.warning
    } else {
        palette.text_muted
    };
    painter.draw_text(
        &format!("{:.0}%", cpu),
        layout.island.x + layout.island.w - 46.0,
        layout.island.y,
        34.0,
        layout.island.h,
        TextStyle::CaptionRight,
        cpu_col.with_alpha(cpu_col.a * alpha),
    );
}

fn draw_brimdeck_toolbar(
    painter: &mut UiPainter<'_>,
    layout: &IslandLayout,
    state: &IslandState,
    data: &AppSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
    alpha: f32,
) {
    // Left: BrimDeck PageSwitch pill (CornerRadius=8, Padding=2, 28x24 icon buttons)
    let sw = layout.switch_box;
    painter.fill_round_rect(
        sw.x,
        sw.y,
        sw.w,
        sw.h,
        8.0,
        palette.switch_fill.with_alpha(palette.switch_fill.a * alpha),
    );

    // Gliding PageCapsule behind active icon button
    let cap_pos = state.capsule_position();
    let cap_x = sw.x + 2.0 + cap_pos * (layout.tab_w + layout.tab_gap);
    painter.fill_round_rect(
        cap_x,
        sw.y + 2.0,
        layout.tab_w,
        layout.tab_h,
        6.0,
        palette.pill_fill.with_alpha(palette.pill_fill.a * alpha),
    );

    for (idx, &page) in state.visible_pages().iter().enumerate() {
        let tx = sw.x + 2.0 + idx as f32 * (layout.tab_w + layout.tab_gap);
        let tr = RectDip::new(tx, sw.y + 2.0, layout.tab_w, layout.tab_h);
        let active = page == state.current_page;
        let hovered = ui.hovered_pt.is_some_and(|(x, y)| tr.contains(x, y));
        if !active && hovered {
            painter.fill_round_rect(
                tr.x,
                tr.y,
                tr.w,
                tr.h,
                6.0,
                palette.card_hover.with_alpha(palette.card_hover.a * alpha),
            );
        }
        let col = if active {
            palette.text_primary
        } else if hovered {
            palette.text_secondary
        } else {
            palette.text_muted
        };
        painter.draw_icon(
            page_icon(page),
            tx + (layout.tab_w - 16.0) * 0.5,
            tr.y + (layout.tab_h - 16.0) * 0.5,
            16.0,
            col.with_alpha(col.a * alpha),
        );
    }

    // Center: Live clock + current page name subtle readout (exact BrimDeck Toolbar)
    painter.draw_text(
        &format!("{} · {}", data.clock_hhmm, state.current_page.label()),
        layout.island.x,
        layout.island.y,
        layout.island.w,
        layout.toolbar_h,
        TextStyle::ClockCenter,
        palette.text_muted.with_alpha(palette.text_muted.a * alpha),
    );

    // Right: Refresh, Theme cycle, Settings gear icon buttons
    let draw_tool_icon = |painter: &mut UiPainter<'_>, r: RectDip, icon: IconKind| {
        let hovered = ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));
        if hovered {
            painter.fill_round_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                7.0,
                palette.card_hover.with_alpha(palette.card_hover.a * alpha),
            );
        }
        let col = if hovered {
            palette.text_primary
        } else {
            palette.text_muted
        };
        painter.draw_icon(
            icon,
            r.x + (r.w - 15.0) * 0.5,
            r.y + (r.h - 15.0) * 0.5,
            15.0,
            col.with_alpha(col.a * alpha),
        );
    };

    draw_tool_icon(painter, layout.refresh_btn, IconKind::Refresh);
    draw_tool_icon(painter, layout.theme_btn, IconKind::Theme);
    draw_tool_icon(painter, layout.settings_btn, IconKind::Settings);
}

#[allow(clippy::too_many_arguments)]
fn draw_expanded_body(
    painter: &mut UiPainter<'_>,
    layout: &IslandLayout,
    state: &IslandState,
    data: &AppSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
    wave_color: Color4,
    time_sec: f32,
    alpha: f32,
) {
    let body = layout.body;
    painter.push_clip(body.x, body.y, body.w, body.h);

    if let Some(tr) = state.transition {
        let p = tr.eased_progress();
        let shift = 24.0;
        let out_a = (1.0 - p).clamp(0.0, 1.0) * alpha;
        let in_a = p.clamp(0.0, 1.0) * alpha;
        if out_a > 0.01 {
            draw_page(
                painter,
                RectDip::new(body.x - tr.direction * shift * p, body.y, body.w, body.h),
                tr.from,
                data,
                palette,
                ui,
                wave_color,
                time_sec,
                out_a,
            );
        }
        if in_a > 0.01 {
            draw_page(
                painter,
                RectDip::new(
                    body.x + tr.direction * shift * (1.0 - p),
                    body.y,
                    body.w,
                    body.h,
                ),
                tr.to,
                data,
                palette,
                ui,
                wave_color,
                time_sec,
                in_a,
            );
        }
    } else {
        draw_page(
            painter,
            body,
            state.current_page,
            data,
            palette,
            ui,
            wave_color,
            time_sec,
            alpha,
        );
    }

    painter.pop_clip();
}

#[allow(clippy::too_many_arguments)]
fn draw_page(
    painter: &mut UiPainter<'_>,
    area: RectDip,
    page: PageKind,
    data: &AppSnapshot,
    palette: &ThemePalette,
    ui: &UiViewState,
    wave_color: Color4,
    time_sec: f32,
    alpha: f32,
) {
    match page {
        PageKind::Controls => views::controls::draw(painter, area, &data.controls, palette, ui, alpha),
        PageKind::Monitor => views::monitor::draw(painter, area, &data.monitor, palette, ui, alpha),
        PageKind::Hub => views::hub::draw(painter, area, &data.hub, palette, ui, alpha),
        PageKind::Usage => views::usage::draw(painter, area, &data.usage, palette, alpha),
        PageKind::Agents => {
            views::agents::draw(painter, area, &data.agents, palette, time_sec, alpha)
        }
        PageKind::Assistant => views::assistant::draw(painter, area, palette, alpha),
        PageKind::Music => {
            views::music::draw(painter, area, &data.audio, wave_color, palette, alpha)
        }
    }
}
