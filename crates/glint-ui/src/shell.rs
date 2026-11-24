use glint_core::{AppSnapshot, Color4, GlintConfig, IslandState, PageKind, ThemePalette};
use glint_render::{DropletOrbUniform, IconKind, TextStyle, UiPainter, draw_audio_wave};
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, ID2D1Factory1};

use crate::state::{RectDip, SliderKind, UiAction, UiViewState};
use crate::views;

fn effective_orb_count(state: &IslandState, data: &AppSnapshot, config: &GlintConfig) -> usize {
    if !config.agent_show_orbs {
        return 0;
    }
    if state.expanded && !config.agent_expanded_vertical_orbs {
        return 0;
    }
    data.agents.active_count().min(3)
}

#[derive(Debug, Clone, Copy)]
pub struct IslandLayout {
    pub island: RectDip,
    pub radius_top: f32,
    pub radius_bot: f32,
    pub shoulder: f32,
    pub toolbar_h: f32,
    pub switch_box: RectDip,
    pub tab_w: f32,
    pub tab_h: f32,
    pub tab_gap: f32,
    pub sync_btn: RectDip,
    pub hub_localsend_btn: RectDip,
    pub hub_search_btn: RectDip,
    pub settings_btn: RectDip,
    pub body: RectDip,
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

/// Computes live positions `(cx, cy, radius)` for up to 3 independent circular Agent orbs:
/// - Collapsed (`exp = 0`): horizontal row beside the pill (`r = 16.5`, step `41.0`)
/// - Expanded (`exp = 1`): vertical stack beside the expanded dock (`ExpandedSide = 52.0`, `ExpandedGap = 12.0`)
/// NEVER merged into a stadium/racetrack shape!
fn compute_orb_geometries(
    island: RectDip,
    exp: f32,
    count: usize,
) -> [(f32, f32, f32); 3] {
    let mut out = [(0.0_f32, 0.0_f32, 0.0_f32); 3];
    let n = count.min(3);
    if n == 0 {
        return out;
    }
    let e = exp.clamp(0.0, 1.0);
    let smooth_e = e * e * (3.0 - 2.0 * e);

    // Expanded vertical stack metrics (matching BrimDeck AgentDock.cs)
    let exp_side = 52.0_f32;
    let exp_gap = 12.0_f32;
    let stack_h = n as f32 * exp_side + (n.saturating_sub(1) as f32) * exp_gap;
    let top_offset = ((island.h - stack_h) * 0.36).clamp(16.0, (island.h - stack_h - 16.0).max(16.0));

    for (i, slot) in out.iter_mut().take(n).enumerate() {
        let col_cx = island.x + island.w + 8.0 + 17.0 + i as f32 * 41.0;
        let col_cy = island.y + island.h * 0.5;
        let col_r = 16.5_f32;

        let exp_cx = island.x + island.w + 12.0 + exp_side * 0.5;
        let exp_cy = island.y + top_offset + exp_side * 0.5 + i as f32 * (exp_side + exp_gap);
        let exp_r = 25.0_f32;

        *slot = (
            col_cx + (exp_cx - col_cx) * smooth_e,
            col_cy + (exp_cy - col_cy) * smooth_e,
            col_r + (exp_r - col_r) * smooth_e,
        );
    }
    out
}

pub fn compute_layout(state: &IslandState, active_agent_orbs: usize) -> IslandLayout {
    let m = state.metrics();
    let x = (IslandState::MAX_CANVAS_WIDTH - m.width_dip) * 0.5;
    let y = if state.notch_mode { 0.0 } else { 2.0 };
    let island = RectDip::new(x, y, m.width_dip, m.height_dip);

    let toolbar_h = 36.0;
    let tab_w = 28.0;
    let tab_h = 24.0;
    let tab_gap = 1.0;
    let pages = state.visible_pages().len() as f32;
    let switch_w = pages * tab_w + (pages - 1.0).max(0.0) * tab_gap + 4.0;
    let side_inset = if state.notch_mode { 20.0 } else { 12.0 };
    let switch_box = RectDip::new(island.x + side_inset, island.y + 5.0, switch_w, 28.0);

    let btn_y = island.y + 6.0;
    let settings_btn = RectDip::new(island.x + island.w - side_inset - 26.0, btn_y, 26.0, 24.0);
    let sync_btn = RectDip::new(settings_btn.x - 6.0 - 26.0, btn_y, 26.0, 24.0);
    let hub_search_btn = RectDip::new(settings_btn.x - 4.0 - 26.0, btn_y, 26.0, 24.0);
    let hub_localsend_btn = RectDip::new(hub_search_btn.x - 6.0 - 92.0, btn_y, 92.0, 24.0);

    let body = RectDip::new(
        island.x + 14.0,
        island.y + toolbar_h + 2.0,
        (island.w - 28.0).max(40.0),
        (island.h - toolbar_h - 14.0).max(20.0),
    );

    let orb_count = active_agent_orbs.min(3);
    let mut hit_right = island.x + island.w;
    let mut hit_bottom = island.y + island.h;
    if orb_count > 0 {
        let geos = compute_orb_geometries(island, state.expand_progress(), orb_count);
        for (cx, cy, r) in geos.iter().take(orb_count) {
            hit_right = hit_right.max(cx + r + 4.0);
            hit_bottom = hit_bottom.max(cy + r + 4.0);
        }
    }
    let hit_bounds = RectDip::new(
        island.x,
        island.y,
        hit_right - island.x,
        hit_bottom - island.y,
    );

    IslandLayout {
        island,
        radius_top: m.radius_top_dip,
        radius_bot: m.radius_bottom_dip,
        shoulder: m.shoulder_dip,
        toolbar_h,
        switch_box,
        tab_w,
        tab_h,
        tab_gap,
        sync_btn,
        hub_localsend_btn,
        hub_search_btn,
        settings_btn,
        body,
        hit_bounds,
    }
}

/// Builds GPU spherical droplet uniforms for up to 3 independent floating Agent orbs
/// in BOTH collapsed (horizontal row) AND expanded (vertical stack) states!
pub fn compute_orb_uniforms(
    state: &IslandState,
    data: &AppSnapshot,
    config: &GlintConfig,
    scale: f32,
    time_sec: f32,
) -> [DropletOrbUniform; 3] {
    let mut out = [DropletOrbUniform::default(); 3];
    let orb_n = effective_orb_count(state, data, config);
    if orb_n == 0 {
        return out;
    }
    let active: Vec<_> = data
        .agents
        .sessions
        .iter()
        .filter(|s| s.phase.is_active())
        .take(orb_n)
        .collect();
    if active.is_empty() {
        return out;
    }
    let layout = compute_layout(state, active.len());
    let geos = compute_orb_geometries(layout.island, state.expand_progress(), active.len());
    for (i, sess) in active.iter().take(3).enumerate() {
        let (cx, cy, r) = geos[i];
        let accent = sess.phase.accent_override(sess.provider);
        let pulse = (time_sec * 3.2 + i as f32 * 1.1).sin() * 0.5 + 0.5;
        out[i] = DropletOrbUniform {
            cx_px: cx * scale,
            cy_px: cy * scale,
            radius_px: r * scale,
            alpha: 1.0,
            r: accent.r,
            g: accent.g,
            b: accent.b,
            pulse,
        };
    }
    out
}

pub fn hit_test_point(
    state: &IslandState,
    data: &AppSnapshot,
    config: &GlintConfig,
    x: f32,
    y: f32,
) -> bool {
    let active_orbs = effective_orb_count(state, data, config);
    let layout = compute_layout(state, active_orbs);
    if layout.island.contains(x, y) {
        return true;
    }
    if active_orbs > 0 {
        let count = active_orbs.min(3);
        let geos = compute_orb_geometries(layout.island, state.expand_progress(), count);
        for (cx, cy, r) in geos.iter().take(count) {
            let dx = x - cx;
            let dy = y - cy;
            let hit_r = r + 3.0;
            if dx * dx + dy * dy <= hit_r * hit_r {
                return true;
            }
        }
    }
    false
}

/// Routes mouse wheel intelligently: scrolls lists when hovering a list, switches pages otherwise.
pub fn handle_wheel(
    state: &mut IslandState,
    data: &AppSnapshot,
    config: &GlintConfig,
    ui: &mut UiViewState,
    delta_steps: i32,
) {
    if state.expanded {
        let layout = compute_layout(state, effective_orb_count(state, data, config));
        if let Some((hx, hy)) = ui.hovered_pt {
            if state.current_page == PageKind::Monitor
                && config.monitor_show_processes
                && views::monitor::process_list_rect(layout.body).contains(hx, hy)
            {
                let max_scroll = data.monitor.top_cpu_procs.len().saturating_sub(7);
                ui.proc_scroll =
                    (ui.proc_scroll as isize + delta_steps as isize).clamp(0, max_scroll as isize)
                        as usize;
                return;
            }
            if state.current_page == PageKind::Hub
                && views::hub::clip_list_rect(layout.body).contains(hx, hy)
            {
                let max_scroll = data.hub.clips.len().saturating_sub(3);
                ui.clip_scroll =
                    (ui.clip_scroll as isize + delta_steps as isize).clamp(0, max_scroll as isize)
                        as usize;
                return;
            }
        }
    }
    state.step_page_wheel(delta_steps as isize);
}

pub fn hit_test_drag(state: &IslandState, ui: &UiViewState, x: f32, y: f32) -> Option<UiAction> {
    if !state.expanded || state.current_page != PageKind::Controls {
        return None;
    }
    let layout = compute_layout(state, 0);
    let (act, _) = views::controls::hit_test(layout.body, x, y, ui.dragging_slider);
    if act != UiAction::None {
        Some(act)
    } else {
        None
    }
}

pub fn hit_test_click(
    state: &IslandState,
    data: &AppSnapshot,
    config: &GlintConfig,
    ui: &UiViewState,
    x: f32,
    y: f32,
) -> (UiAction, Option<SliderKind>) {
    let active_orbs = effective_orb_count(state, data, config);
    let layout = compute_layout(state, active_orbs);

    if active_orbs > 0 {
        let count = active_orbs.min(3);
        let geos = compute_orb_geometries(layout.island, state.expand_progress(), count);
        for (cx, cy, r) in geos.iter().take(count) {
            let dx = x - cx;
            let dy = y - cy;
            let hit_r = r + 3.0;
            if dx * dx + dy * dy <= hit_r * hit_r {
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

    // Page switch capsule buttons
    for (idx, &page) in state.visible_pages().iter().enumerate() {
        let tx = layout.switch_box.x + 2.0 + idx as f32 * (layout.tab_w + layout.tab_gap);
        let tr = RectDip::new(tx, layout.switch_box.y + 2.0, layout.tab_w, layout.tab_h);
        if tr.contains(x, y) {
            return (UiAction::SwitchPage(page), None);
        }
    }

    // Context-aware right toolbar buttons (exact BrimDeck MainWindow.xaml)
    if layout.settings_btn.contains(x, y) {
        return (UiAction::OpenSettings, None);
    }
    if state.current_page == PageKind::Usage && layout.sync_btn.contains(x, y) {
        return (UiAction::RefreshAll, None);
    }
    if state.current_page == PageKind::Hub {
        if layout.hub_search_btn.contains(x, y) {
            return (UiAction::ToggleHubSearch, None);
        }
        if layout.hub_localsend_btn.contains(x, y) {
            return (UiAction::ToggleLocalSend, None);
        }
    }

    if layout.body.contains(x, y) {
        match state.current_page {
            PageKind::Controls => {
                let (act, slider) = views::controls::hit_test(layout.body, x, y, None);
                if act != UiAction::None {
                    return (act, slider);
                }
            }
            PageKind::Monitor => {
                let act = views::monitor::hit_test(
                    layout.body,
                    x,
                    y,
                    &data.monitor,
                    config.monitor_show_processes,
                    ui,
                );
                if act != UiAction::None {
                    return (act, None);
                }
            }
            PageKind::Hub => {
                let act = views::hub::hit_test(
                    layout.body,
                    x,
                    y,
                    &data.hub,
                    config.clipboard_layout,
                    ui,
                );
                if act != UiAction::None {
                    return (act, None);
                }
            }
            PageKind::Usage => {
                let act = views::usage::hit_test(layout.body, x, y, &data.usage, ui);
                if act != UiAction::None {
                    return (act, None);
                }
            }
            PageKind::Agents => {
                let act = views::agents::hit_test(layout.body, x, y, &data.agents, ui);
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
            PageKind::Assistant => {}
        }
    }

    let u = ((x - layout.island.x) / layout.island.w.max(1.0)).clamp(0.0, 1.0);
    let v = ((y - layout.island.y) / layout.island.h.max(1.0)).clamp(0.0, 1.0);
    (UiAction::RippleOnly { u, v }, None)
}

#[allow(clippy::too_many_arguments)]
pub fn draw_island_ui(
    factory: &ID2D1Factory1,
    d2d: &ID2D1DeviceContext,
    painter: &mut UiPainter<'_>,
    state: &IslandState,
    data: &AppSnapshot,
    config: &GlintConfig,
    ui: &UiViewState,
    wave_color: Color4,
    time_sec: f32,
) {
    let orb_limit = effective_orb_count(state, data, config);
    let active_agents: Vec<_> = data
        .agents
        .sessions
        .iter()
        .filter(|s| s.phase.is_active())
        .take(orb_limit)
        .collect();
    let layout = compute_layout(state, active_agents.len());
    let palette = state.theme.palette();
    let is_glass = state.theme.is_glass();
    let is_light = state.theme.is_light();
    let exp = state.expand_progress();

    // 1. Collapsed-only LocalSend Transfer Conduit OR Audio Plasma Wave (~180 ms smooth dissolve on expand)
    if !state.expanded && data.hub.transfer_progress.is_some() {
        let conduit_wave = glint_core::WaveDissolveState {
            opacity: 1.0,
            energy: 0.85,
            phase: time_sec * 4.2,
            levels: [0.55, 0.78, 0.92, 0.80, 0.65, 0.50],
        };
        draw_audio_wave(
            factory,
            d2d,
            layout.island.x,
            layout.island.y,
            layout.island.w,
            layout.island.h,
            layout.radius_bot,
            &conduit_wave,
            Color4::from_hex(0x38D5FF, 1.0),
        );
    } else if config.audio_wave_enabled && state.wave.opacity > 0.005 {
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

    // 2. Collapsed pill BrimDeck compact telemetry strip (fully config-driven!)
    let pill_alpha = (1.0 - exp * 2.4).clamp(0.0, 1.0);
    if pill_alpha > 0.01 {
        draw_collapsed_pill_content(painter, layout.island, state, data, config, &palette, pill_alpha);
    }

    // 3. Expanded BrimDeck toolbar + smooth QuarticEase Out page cross-fade/slide
    let exp_alpha = ((exp - 0.18) / 0.82).clamp(0.0, 1.0);
    if exp_alpha > 0.01 {
        draw_toolbar(painter, &layout, state, data, ui, &palette, exp_alpha);

        painter.push_clip(
            layout.body.x - 4.0,
            layout.body.y - 2.0,
            layout.body.w + 8.0,
            layout.body.h + 6.0,
        );
        if let Some(tr) = state.transition {
            let p = tr.eased_progress();
            let shift = 16.0;
            let from_alpha = (1.0 - p) * exp_alpha;
            let to_alpha = p * exp_alpha;
            if from_alpha > 0.01 {
                let mut r = layout.body;
                r.x -= tr.direction * p * shift;
                draw_page(painter, tr.from, r, data, config, &palette, ui, wave_color, is_glass, is_light, time_sec, from_alpha);
            }
            if to_alpha > 0.01 {
                let mut r = layout.body;
                r.x += tr.direction * (1.0 - p) * shift;
                draw_page(painter, tr.to, r, data, config, &palette, ui, wave_color, is_glass, is_light, time_sec, to_alpha);
            }
        } else {
            draw_page(
                painter,
                state.current_page,
                layout.body,
                data,
                config,
                &palette,
                ui,
                wave_color,
                is_glass,
                is_light,
                time_sec,
                exp_alpha,
            );
        }
        painter.pop_clip();

        // Subtle floating status toast (e.g. "已粘贴" / "已复制恢复命令")
        if let Some(msg) = ui.status_toast.as_deref() {
            let toast_a = (ui.status_toast_sec / 0.35).clamp(0.0, 1.0) * exp_alpha;
            let tw = (msg.chars().count() as f32 * 11.0 + 26.0).clamp(86.0, 220.0);
            let tx = layout.island.x + (layout.island.w - tw) * 0.5;
            let ty = layout.island.y + layout.island.h - 34.0;
            painter.fill_round_rect(tx, ty, tw, 24.0, 12.0, palette.accent.with_alpha(0.92 * toast_a));
            painter.draw_text(
                msg,
                tx,
                ty,
                tw,
                24.0,
                TextStyle::CaptionCenter,
                Color4::new(1.0, 1.0, 1.0, toast_a),
            );
        }
    }

    // 4. Independent circular Agent droplet orb overlays (rendered in BOTH collapsed horizontal & expanded vertical!)
    if !active_agents.is_empty() {
        let geos = compute_orb_geometries(layout.island, exp, active_agents.len());
        for (i, sess) in active_agents.iter().take(3).enumerate() {
            let (cx, cy, r) = geos[i];
            let accent = sess.phase.accent_override(sess.provider);
            // Animated subtle activity arc inside the glass sphere
            let arc_frac = if sess.phase == glint_core::AgentPhase::Approval {
                1.0
            } else {
                0.28 + 0.52 * ((time_sec * 1.4 + i as f32 * 0.9).sin() * 0.5 + 0.5)
            };
            painter.draw_ring(
                cx,
                cy,
                r - 4.0,
                if exp > 0.5 { 2.2 } else { 1.6 },
                arc_frac,
                Color4::new(1.0, 1.0, 1.0, 0.14),
                accent.with_alpha(0.92),
            );
            painter.draw_text(
                sess.provider.glyph(),
                cx - 12.0,
                cy - 10.0,
                24.0,
                20.0,
                if exp > 0.5 { TextStyle::BodyCenter } else { TextStyle::TabLabel },
                Color4::new(1.0, 1.0, 1.0, 0.96),
            );
        }
    }
}

fn draw_collapsed_pill_content(
    painter: &mut UiPainter<'_>,
    r: RectDip,
    state: &IslandState,
    data: &AppSnapshot,
    config: &GlintConfig,
    palette: &ThemePalette,
    alpha: f32,
) {
    // Minimal Line indicator style: clean luminous center bar only
    if state.line_mode && r.h <= 16.0 {
        let bar_w = (r.w * 0.45).clamp(28.0, 90.0);
        painter.fill_round_rect(
            r.x + (r.w - bar_w) * 0.5,
            r.y + (r.h - 3.0) * 0.5,
            bar_w,
            3.0,
            1.5,
            palette.text_secondary.with_alpha(0.55 * alpha),
        );
        return;
    }

    let pad_x = if state.notch_mode { 22.0 } else { 12.0 };
    let cy = r.y + r.h * 0.5;

    // Priority 1: Live LocalSend transfer conduit notice inside pill
    if let Some(prog) = data.hub.transfer_progress {
        painter.draw_icon(
            IconKind::LocalSend,
            r.x + pad_x,
            cy - 7.5,
            15.0,
            Color4::from_hex(0x38D5FF, alpha),
        );
        painter.draw_text(
            &data.hub.transfer_label,
            r.x + pad_x + 20.0,
            r.y,
            r.w - pad_x * 2.0 - 70.0,
            r.h,
            TextStyle::PillTitle,
            palette.text_primary.with_alpha(alpha),
        );
        painter.draw_text(
            &format!("{:.0}%", prog * 100.0),
            r.x + r.w - pad_x - 48.0,
            r.y,
            48.0,
            r.h,
            TextStyle::BodyRight,
            Color4::from_hex(0x55E2FF, alpha),
        );
        return;
    }

    // Priority 2: Fully config-driven BrimDeck compact telemetry strip
    let mut x = r.x + pad_x;
    let ring_r = 7.5_f32;
    let track = palette.track.with_alpha(0.70 * alpha);
    let clock_w = if config.compact_show_clock {
        if config.compact_clock_seconds { 58.0_f32 } else { 42.0_f32 }
    } else {
        0.0
    };
    let max_x = r.x + r.w - pad_x - clock_w - 4.0;

    // 1. Quota mini ring (Antigravity / highest active provider)
    if config.compact_show_quota
        && x + 22.0 <= max_x
        && let Some(first_prov) = data.usage.providers.first()
    {
        let qf = first_prov
            .primary_frac
            .or(first_prov.quota_fraction)
            .unwrap_or(0.15)
            .clamp(0.05, 1.0);
        painter.draw_ring(x + ring_r, cy, ring_r, 2.0, qf, track, first_prov.color.with_alpha(alpha));
        let letter = first_prov.name.chars().next().unwrap_or('A').to_string();
        painter.draw_text(
            &letter,
            x,
            cy - 7.0,
            ring_r * 2.0,
            14.0,
            TextStyle::MicroCenter,
            palette.text_primary.with_alpha(0.9 * alpha),
        );
        x += ring_r * 2.0 + 10.0;
    }

    // 2. CPU mini ring (C) + percent
    if config.compact_show_cpu && x + 46.0 <= max_x {
        let cpu_col = if data.monitor.cpu_percent >= 85.0 {
            palette.critical
        } else if data.monitor.cpu_percent >= 65.0 {
            palette.warning
        } else {
            Color4::from_hex(0x4ADE80, 1.0)
        };
        painter.draw_ring(
            x + ring_r,
            cy,
            ring_r,
            2.0,
            (data.monitor.cpu_percent / 100.0).clamp(0.04, 1.0),
            track,
            cpu_col.with_alpha(alpha),
        );
        painter.draw_text(
            "C",
            x,
            cy - 7.0,
            ring_r * 2.0,
            14.0,
            TextStyle::MicroCenter,
            palette.text_primary.with_alpha(0.9 * alpha),
        );
        x += ring_r * 2.0 + 4.0;
        painter.draw_text(
            &format!("{:.0}%", data.monitor.cpu_percent),
            x,
            r.y,
            30.0,
            r.h,
            TextStyle::Caption,
            palette.text_primary.with_alpha(0.92 * alpha),
        );
        x += 30.0;
    }

    // 3. GPU mini ring (G) + percent
    if config.compact_show_gpu && x + 44.0 <= max_x {
        let gpu_pct = data
            .monitor
            .gpus
            .first()
            .map(|g| g.util_percent)
            .unwrap_or(data.monitor.gpu_percent);
        painter.draw_ring(
            x + ring_r,
            cy,
            ring_r,
            2.0,
            (gpu_pct / 100.0).clamp(0.04, 1.0),
            track,
            Color4::from_hex(0x4ADE80, alpha),
        );
        painter.draw_text(
            "G",
            x,
            cy - 7.0,
            ring_r * 2.0,
            14.0,
            TextStyle::MicroCenter,
            palette.text_primary.with_alpha(0.9 * alpha),
        );
        x += ring_r * 2.0 + 4.0;
        painter.draw_text(
            &format!("{:.0}%", gpu_pct),
            x,
            r.y,
            28.0,
            r.h,
            TextStyle::Caption,
            palette.text_primary.with_alpha(0.92 * alpha),
        );
        x += 28.0;
    }

    // 4. Memory ring (M)
    if config.compact_show_mem && x + 18.0 <= max_x {
        let mem_col = if data.monitor.mem_percent >= 88.0 {
            palette.critical
        } else if data.monitor.mem_percent >= 72.0 {
            palette.warning
        } else {
            Color4::from_hex(0xA3E635, 1.0)
        };
        painter.draw_ring(
            x + ring_r,
            cy,
            ring_r,
            2.0,
            (data.monitor.mem_percent / 100.0).clamp(0.04, 1.0),
            track,
            mem_col.with_alpha(alpha),
        );
        painter.draw_text(
            "M",
            x,
            cy - 7.0,
            ring_r * 2.0,
            14.0,
            TextStyle::MicroCenter,
            palette.text_primary.with_alpha(0.9 * alpha),
        );
        x += ring_r * 2.0 + 6.0;
    }

    // 5. Live Network Down speed
    if config.compact_show_net && x + 42.0 <= max_x {
        let net_txt = if data.monitor.net_down_kbps >= 1024.0 {
            format!("↓{:.1}M", data.monitor.net_down_kbps / 1024.0)
        } else {
            format!("↓{:.0}K", data.monitor.net_down_kbps)
        };
        painter.draw_text(
            &net_txt,
            x,
            r.y,
            44.0,
            r.h,
            TextStyle::Caption,
            Color4::from_hex(0x4ADE80, 0.92 * alpha),
        );
        x += 44.0;
    }

    // 6. Device battery ring (if any Bluetooth/laptop battery present)
    if config.compact_show_battery
        && x + 20.0 <= max_x
        && let Some(bat) = data.controls.batteries.first()
    {
        let bat_col = if bat.percent <= 20 {
            palette.warning
        } else {
            Color4::from_hex(0x22C55E, 1.0)
        };
        painter.draw_ring(
            x + ring_r,
            cy,
            ring_r,
            2.0,
            bat.percent as f32 / 100.0,
            track,
            bat_col.with_alpha(alpha),
        );
        let ic = if bat.name.to_ascii_lowercase().contains("mouse") || bat.name.contains("鼠标") {
            IconKind::Mouse
        } else {
            IconKind::Headphones
        };
        painter.draw_icon(ic, x + 3.0, cy - 4.5, 9.0, palette.text_primary.with_alpha(0.92 * alpha));
        x += ring_r * 2.0 + 8.0;
    }

    // 7. Subtle equalizer dots (when audio is silent; plasma wave takes over when audio plays!)
    let clock_x = r.x + r.w - pad_x - clock_w;
    if config.audio_wave_enabled && state.wave.opacity < 0.08 && clock_x - x >= 34.0 {
        let dots_x = x + 2.0;
        let max_dots = (((clock_x - dots_x - 8.0) / 5.5).floor() as usize).min(6);
        for d in 0..max_dots {
            painter.fill_circle(
                dots_x + d as f32 * 5.5,
                cy,
                1.5,
                palette.text_muted.with_alpha(0.55 * alpha),
            );
        }
    }

    // 8. Styled BrimDeck clock (HH:mm:ss or HH:mm, user-selectable color!)
    if config.compact_show_clock {
        let clock_str = if config.compact_clock_seconds && !data.clock_hhmmss.is_empty() {
            &data.clock_hhmmss
        } else {
            &data.clock_hhmm
        };
        let clock_col = if state.theme.is_light() && config.clock_color_hex == 0xEAA4C8 {
            Color4::from_hex(0x6D4AFF, alpha)
        } else {
            Color4::from_hex(config.clock_color_hex, alpha)
        };
        painter.draw_text(
            clock_str,
            clock_x,
            r.y,
            clock_w,
            r.h,
            TextStyle::BodyRight,
            clock_col,
        );
    }
}

fn draw_toolbar(
    painter: &mut UiPainter<'_>,
    layout: &IslandLayout,
    state: &IslandState,
    data: &AppSnapshot,
    ui: &UiViewState,
    palette: &ThemePalette,
    alpha: f32,
) {
    let sb = layout.switch_box;
    painter.fill_round_rect(
        sb.x,
        sb.y,
        sb.w,
        sb.h,
        9.0,
        palette.card_fill.with_alpha(palette.card_fill.a * alpha),
    );
    painter.stroke_round_rect(
        sb.x,
        sb.y,
        sb.w,
        sb.h,
        9.0,
        0.75,
        palette.card_border.with_alpha(palette.card_border.a * alpha),
    );

    // Gliding capsule under active tab (unified QuarticEase Out, ZERO ripples)
    let cap_pos = state.capsule_position();
    let cap_x = sb.x + 2.0 + cap_pos * (layout.tab_w + layout.tab_gap);
    painter.fill_round_rect(
        cap_x,
        sb.y + 2.0,
        layout.tab_w,
        layout.tab_h,
        7.0,
        palette.pill_fill.with_alpha(palette.pill_fill.a * alpha),
    );

    for (idx, &page) in state.visible_pages().iter().enumerate() {
        let tx = sb.x + 2.0 + idx as f32 * (layout.tab_w + layout.tab_gap);
        let tr = RectDip::new(tx, sb.y + 2.0, layout.tab_w, layout.tab_h);
        let is_cur = page == state.current_page;
        let is_hov = ui.hovered_pt.is_some_and(|(x, y)| tr.contains(x, y));
        let col = if is_cur {
            palette.text_primary
        } else if is_hov {
            palette.text_secondary
        } else {
            palette.text_muted
        };
        painter.draw_icon(
            page_icon(page),
            tx + (layout.tab_w - 16.0) * 0.5,
            sb.y + 2.0 + (layout.tab_h - 16.0) * 0.5,
            16.0,
            col.with_alpha(col.a * alpha),
        );
        // Subtle unread accent dot on Assistant / Agents icon matching BrimDeck
        if page == PageKind::Agents && data.agents.active_count() > 0 {
            painter.fill_circle(
                tx + layout.tab_w - 5.5,
                sb.y + 6.0,
                2.5,
                palette.accent.with_alpha(alpha),
            );
        }
    }

    // Center: either Hub inline search bar OR BrimDeck crisp HH:mm clock
    if state.current_page == PageKind::Hub && ui.hub_searching {
        let box_w = 220.0;
        let bx = layout.island.x + (layout.island.w - box_w) * 0.5;
        let by = layout.island.y + 6.0;
        painter.fill_round_rect(
            bx,
            by,
            box_w,
            24.0,
            7.0,
            palette.card_fill.with_alpha(0.95 * alpha),
        );
        painter.stroke_round_rect(
            bx,
            by,
            box_w,
            24.0,
            7.0,
            0.9,
            palette.accent.with_alpha(0.75 * alpha),
        );
        painter.draw_icon(IconKind::Search, bx + 7.0, by + 5.5, 13.0, palette.text_muted.with_alpha(alpha));
        let label = if ui.hub_query.is_empty() {
            "搜索剪贴板或文件… (Esc 退出)".to_string()
        } else {
            format!("{}|", ui.hub_query)
        };
        let col = if ui.hub_query.is_empty() {
            palette.text_muted
        } else {
            palette.text_primary
        };
        painter.draw_text(
            &label,
            bx + 24.0,
            by,
            box_w - 30.0,
            24.0,
            TextStyle::Caption,
            col.with_alpha(col.a * alpha),
        );
    } else {
        painter.draw_text(
            &data.clock_hhmm,
            layout.island.x + layout.island.w * 0.5 - 40.0,
            layout.island.y + 6.0,
            80.0,
            24.0,
            TextStyle::ClockCenter,
            palette.text_muted.with_alpha(palette.text_muted.a * alpha),
        );
    }

    // Context-aware right toolbar controls (exact BrimDeck MainWindow.xaml)
    if state.current_page == PageKind::Usage {
        let r = layout.sync_btn;
        let hov = ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));
        if hov {
            painter.fill_round_rect(r.x, r.y, r.w, r.h, 7.0, palette.card_hover.with_alpha(palette.card_hover.a * alpha));
        }
        painter.draw_ring(
            r.x + r.w * 0.5,
            r.y + r.h * 0.5,
            10.5,
            1.1,
            0.78,
            palette.track.with_alpha(0.55 * alpha),
            palette.text_muted.with_alpha(0.7 * alpha),
        );
        let col = if hov { palette.text_primary } else { palette.text_secondary };
        painter.draw_icon(
            IconKind::Refresh,
            r.x + (r.w - 13.0) * 0.5,
            r.y + (r.h - 13.0) * 0.5,
            13.0,
            col.with_alpha(col.a * alpha),
        );
    }

    if state.current_page == PageKind::Hub {
        let ls = layout.hub_localsend_btn;
        let ls_hov = ui.hovered_pt.is_some_and(|(x, y)| ls.contains(x, y));
        let ls_fill = if data.hub.localsend_active {
            palette.pill_fill
        } else if ls_hov {
            palette.card_hover
        } else {
            palette.card_fill
        };
        painter.fill_round_rect(ls.x, ls.y, ls.w, ls.h, 8.0, ls_fill.with_alpha(ls_fill.a * alpha));
        painter.stroke_round_rect(
            ls.x,
            ls.y,
            ls.w,
            ls.h,
            8.0,
            0.75,
            palette.card_border.with_alpha(palette.card_border.a * alpha),
        );
        painter.fill_circle(
            ls.x + 12.0,
            ls.y + ls.h * 0.5,
            3.2,
            if data.hub.localsend_active {
                Color4::from_hex(0x22C55E, alpha)
            } else {
                palette.text_muted.with_alpha(0.65 * alpha)
            },
        );
        painter.draw_text(
            "LocalSend",
            ls.x + 20.0,
            ls.y,
            ls.w - 24.0,
            ls.h,
            TextStyle::Caption,
            palette.text_primary.with_alpha(alpha),
        );

        let sb = layout.hub_search_btn;
        let sb_hov = ui.hovered_pt.is_some_and(|(x, y)| sb.contains(x, y));
        if sb_hov || ui.hub_searching {
            painter.fill_round_rect(sb.x, sb.y, sb.w, sb.h, 7.0, palette.card_hover.with_alpha(palette.card_hover.a * alpha));
        }
        let sc = if ui.hub_searching {
            palette.accent
        } else if sb_hov {
            palette.text_primary
        } else {
            palette.text_secondary
        };
        painter.draw_icon(
            IconKind::Search,
            sb.x + (sb.w - 14.0) * 0.5,
            sb.y + (sb.h - 14.0) * 0.5,
            14.0,
            sc.with_alpha(sc.a * alpha),
        );
    }

    // Settings gear (always rightmost)
    let sr = layout.settings_btn;
    let sr_hov = ui.hovered_pt.is_some_and(|(x, y)| sr.contains(x, y));
    if sr_hov {
        painter.fill_round_rect(
            sr.x,
            sr.y,
            sr.w,
            sr.h,
            7.0,
            palette.card_hover.with_alpha(palette.card_hover.a * alpha),
        );
    }
    let gear_col = if sr_hov {
        palette.text_primary
    } else {
        palette.text_secondary
    };
    painter.draw_icon(
        IconKind::Settings,
        sr.x + (sr.w - 16.0) * 0.5,
        sr.y + (sr.h - 16.0) * 0.5,
        16.0,
        gear_col.with_alpha(gear_col.a * alpha),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_page(
    painter: &mut UiPainter<'_>,
    page: PageKind,
    area: RectDip,
    data: &AppSnapshot,
    config: &GlintConfig,
    palette: &ThemePalette,
    ui: &UiViewState,
    wave_color: Color4,
    is_glass: bool,
    is_light: bool,
    time_sec: f32,
    alpha: f32,
) {
    match page {
        PageKind::Controls => {
            views::controls::draw(painter, area, &data.controls, &data.audio, palette, ui, is_glass, is_light, alpha)
        }
        PageKind::Monitor => views::monitor::draw(
            painter,
            area,
            &data.monitor,
            palette,
            config.monitor_palette,
            config.monitor_show_processes,
            ui,
            is_glass,
            is_light,
            alpha,
        ),
        PageKind::Hub => views::hub::draw(
            painter,
            area,
            &data.hub,
            palette,
            config.clipboard_layout,
            ui,
            is_glass,
            is_light,
            alpha,
        ),
        PageKind::Usage => views::usage::draw(painter, area, &data.usage, palette, ui, alpha),
        PageKind::Agents => views::agents::draw(painter, area, &data.agents, palette, ui, is_glass, is_light, time_sec, alpha),
        PageKind::Assistant => views::assistant::draw(painter, area, palette, alpha),
        PageKind::Music => views::music::draw(painter, area, &data.audio, wave_color, palette, alpha),
    }
}
