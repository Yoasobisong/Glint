use glint_core::{
    AgentPhase, AgentProvider, AgentSession, AppSnapshot, ClipEntry, GlintConfig, IslandState,
    PageKind, PowerPlan, ThemeKind,
};
use glint_ui::{
    AgentFilter, UiAction, UiViewState, compute_layout, compute_orb_uniforms, hit_test_click,
    hit_test_point,
};

fn sample_agent(key: &str, provider: AgentProvider, phase: AgentPhase) -> AgentSession {
    AgentSession {
        key: key.to_string(),
        provider,
        phase,
        title: format!("Task {key}"),
        directory: "Glint".to_string(),
        model: "Gemini".to_string(),
        effort: String::new(),
        status_detail: phase.label().to_string(),
        resume_command: format!("claude --resume {key}"),
        duration_sec: 95,
        age_sec: 12,
        updated_epoch_sec: 1000,
    }
}

#[test]
fn agent_orbs_stay_horizontal_collapsed_and_morph_to_vertical_stack_expanded() {
    let mut state = IslandState::new(ThemeKind::Glass, true, false);
    let mut data = AppSnapshot::default();
    let cfg = GlintConfig::default();
    data.agents.sessions = vec![
        sample_agent("a1", AgentProvider::Claude, AgentPhase::Thinking),
        sample_agent("a2", AgentProvider::Codex, AgentPhase::Tool),
    ];

    // Collapsed: horizontal row (same cy, different cx)
    let col_orbs = compute_orb_uniforms(&state, &data, &cfg, 1.0, 0.0);
    assert!(col_orbs[0].alpha > 0.9 && col_orbs[1].alpha > 0.9);
    assert!((col_orbs[0].cy_px - col_orbs[1].cy_px).abs() < 0.5);
    assert!(col_orbs[1].cx_px > col_orbs[0].cx_px + 30.0);

    // Expanded: vertical stack beside expanded dock (same cx, different cy, larger 52px diameter!)
    state.set_expanded(true);
    for _ in 0..80 {
        state.tick(0.016);
    }
    let exp_orbs = compute_orb_uniforms(&state, &data, &cfg, 1.0, 0.0);
    assert!(exp_orbs[0].alpha > 0.9 && exp_orbs[1].alpha > 0.9);
    assert!((exp_orbs[0].cx_px - exp_orbs[1].cx_px).abs() < 0.5);
    assert!(exp_orbs[1].cy_px > exp_orbs[0].cy_px + 50.0);
    assert!(exp_orbs[0].radius_px > 22.0);
    assert!(hit_test_point(&state, &data, &cfg, exp_orbs[1].cx_px, exp_orbs[1].cy_px));
}

#[test]
fn control_center_10x3_grid_handles_vertical_sliders_music_and_4_power_plans() {
    let mut state = IslandState::new(ThemeKind::Glass, true, false);
    state.set_expanded(true);
    for _ in 0..80 {
        state.tick(0.016);
    }
    let data = AppSnapshot::default();
    let cfg = GlintConfig::default();
    let ui = UiViewState::default();
    let layout = compute_layout(&state, 0);

    // Hit power plan 4th segment (Ultimate / 卓越) near col 8.5, row 2.7
    let gx = layout.body.x + (layout.body.w - 730.0) * 0.5;
    let gy = layout.body.y + (layout.body.h - 230.0) * 0.5;
    let ult_x = gx + 6.0 * 74.0 + 185.0;
    let ult_y = gy + 2.0 * 80.0 + 52.0;
    let (act, _) = hit_test_click(&state, &data, &cfg, &ui, ult_x, ult_y);
    assert_eq!(act, UiAction::SetPowerPlan(PowerPlan::Ultimate));

    // Hit Brightness vertical slider near top (col 4, row 0.15) -> high brightness %
    let bri_x = gx + 4.0 * 74.0 + 32.0;
    let bri_y = gy + 18.0;
    let (bri_act, slider) = hit_test_click(&state, &data, &cfg, &ui, bri_x, bri_y);
    assert!(matches!(bri_act, UiAction::SetBrightness(p) if p >= 80));
    assert_eq!(slider, Some(glint_ui::SliderKind::Brightness));
}

#[test]
fn hub_toolbar_and_tabs_work_without_ripples() {
    let mut state = IslandState::new(ThemeKind::Glass, true, false);
    state.set_expanded(true);
    state.switch_page(PageKind::Hub, false);
    for _ in 0..80 {
        state.tick(0.016);
    }
    let mut data = AppSnapshot::default();
    let cfg = GlintConfig::default();
    data.hub.clips.push(ClipEntry {
        id: 1,
        preview: "Hello BrimDeck".to_string(),
        full_text: "Hello BrimDeck".to_string(),
        time_label: "12:46".to_string(),
        kind_label: "文本".to_string(),
        pinned: false,
        is_image: false,
        image_w: 0,
        image_h: 0,
        image_bgra: None,
    });
    let ui = UiViewState::default();
    let layout = compute_layout(&state, 0);

    // Click LocalSend pill in top toolbar
    let (ls_act, _) = hit_test_click(
        &state,
        &data,
        &cfg,
        &ui,
        layout.hub_localsend_btn.x + 20.0,
        layout.hub_localsend_btn.y + 10.0,
    );
    assert_eq!(ls_act, UiAction::ToggleLocalSend);

    // Click "常用" tab in clipboard column
    let (fav_act, _) = hit_test_click(&state, &data, &cfg, &ui, layout.body.x + 118.0, layout.body.y + 12.0);
    assert_eq!(fav_act, UiAction::SetClipTab(true));

    // Click first clipboard card -> triggers PasteClip(0)
    let (paste_act, _) = hit_test_click(&state, &data, &cfg, &ui, layout.body.x + 40.0, layout.body.y + 70.0);
    assert_eq!(paste_act, UiAction::PasteClip(0));
}

#[test]
fn agent_workbench_filter_chips_and_provider_toggles_hit_cleanly() {
    let mut state = IslandState::new(ThemeKind::Glass, true, false);
    state.set_expanded(true);
    state.switch_page(PageKind::Agents, false);
    for _ in 0..80 {
        state.tick(0.016);
    }
    let data = AppSnapshot::default();
    let cfg = GlintConfig::default();
    let ui = UiViewState::default();
    let layout = compute_layout(&state, 0);

    let (act, _) = hit_test_click(&state, &data, &cfg, &ui, layout.body.x + 145.0, layout.body.y + 14.0);
    assert_eq!(act, UiAction::SetAgentFilter(AgentFilter::Active));

    let (mark_act, _) = hit_test_click(
        &state,
        &data,
        &cfg,
        &ui,
        layout.body.x + layout.body.w - 14.0,
        layout.body.y + 14.0,
    );
    assert_eq!(mark_act, UiAction::MarkAllAgentsRead);
}
