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
                ..Default::default()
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
    assert!(col_orbs[0].alpha == 0.0 && col_orbs[1].alpha == 0.0, "task circles must not receive GPU glass");
    assert!((col_orbs[0].cy_px - col_orbs[1].cy_px).abs() < 0.5);
    assert!(col_orbs[1].cx_px > col_orbs[0].cx_px + 30.0);

    // Expanded: vertical stack beside expanded dock (same cx, different cy, larger 52px diameter!)
    state.set_expanded(true);
    for _ in 0..80 {
        state.tick(0.016);
    }
    let exp_orbs = compute_orb_uniforms(&state, &data, &cfg, 1.0, 0.0);
    assert!(exp_orbs[0].alpha == 0.0 && exp_orbs[1].alpha == 0.0);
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
    let mut data = AppSnapshot::default();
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

    // Pure click on Brightness vertical slider MUST NOT jump brightness (relative drag only!)
    let bri_x = gx + 4.0 * 74.0 + 32.0;
    let bri_y = gy + 18.0;
    let (bri_act, slider) = hit_test_click(&state, &data, &cfg, &ui, bri_x, bri_y);
    assert_eq!(bri_act, UiAction::None);
    assert_eq!(slider, Some(glint_ui::SliderKind::Brightness));

    // Vertical drag adjusts brightness smoothly relative to starting value
    assert!(glint_ui::begin_slider_drag(&state, &data, &cfg, bri_x, bri_y).is_none(), "unreadable brightness must not start writes");
    data.controls.brightness_supported = true;
    data.controls.brightness_reading = false;
    let mut drag_ui = ui.clone();
    let drag = glint_ui::begin_slider_drag(&state, &data, &cfg, bri_x, bri_y)
        .expect("brightness drag starts");
    let target_y = bri_y + drag.track_h * 0.25;
    drag_ui.dragging_slider = Some(drag);
    let dragged = glint_ui::hit_test_drag(&state, &cfg, &mut drag_ui, bri_x, target_y);
    assert!(matches!(dragged, Some(UiAction::SetBrightness(p)) if p < data.controls.brightness_percent));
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
    data.hub.localsend_active = true;
    data.hub.clips.push(ClipEntry {
        id: 1,
        preview: "Hello BrimDeck".to_string(),
        full_text: "Hello BrimDeck".to_string(),
        time_label: "12:46".to_string(),
        kind_label: "文本".to_string(),
        source_app: "Edge".to_string(),
        lines: 1,
        ..Default::default()
    });
    let ui = UiViewState::default();
    let layout = compute_layout(&state, 0);

    // Click permanent search pill in top toolbar -> FocusHubSearch
    let (search_act, _) = hit_test_click(
        &state,
        &data,
        &cfg,
        &ui,
        layout.hub_search_btn.x + 20.0,
        layout.hub_search_btn.y + 10.0,
    );
    assert_eq!(search_act, UiAction::FocusHubSearch);

    // Click LocalSend toggle pill inside right file tray header -> ToggleLocalSend
    let (ls_act, _) = hit_test_click(
        &state,
        &data,
        &cfg,
        &ui,
        layout.body.x + layout.body.w - 30.0,
        layout.body.y + 14.0,
    );
    assert_eq!(ls_act, UiAction::ToggleLocalSend);

    // Click first clipboard row -> triggers CopyClip(0)
    let (paste_act, _) = hit_test_click(&state, &data, &cfg, &ui, layout.body.x + 40.0, layout.body.y + 44.0);
    assert_eq!(paste_act, UiAction::CopyClip(0));

    // Ctrl+Click first clipboard row -> multi-select ToggleSelectClip(1)
    let (sel_act, _) = glint_ui::hit_test_click_with_mods(
        &state,
        &data,
        &cfg,
        &ui,
        layout.body.x + 40.0,
        layout.body.y + 44.0,
        true,
    );
    assert_eq!(sel_act, UiAction::ToggleSelectClip(1));
}

#[test]
fn agent_workbench_filter_chips_and_provider_toggles_hit_cleanly() {
    let mut state = IslandState::new(ThemeKind::Glass, true, false);
    state.set_expanded(true);
    state.switch_page(PageKind::Agents, false);
    for _ in 0..80 {
        state.tick(0.016);
    }
    let mut data = AppSnapshot::default();
    data.agents.sessions.push(AgentSession{key:"fixture-ended".into(),id:"fixture".into(),phase:AgentPhase::Done,ended_epoch_sec:Some(100),updated_epoch_sec:100,..Default::default()});
    let cfg = GlintConfig::default(); let ui = UiViewState::default(); let layout = compute_layout(&state, 0);
    let plan=glint_ui::views::agents::AgentPagePlan::new(layout.body,&data.agents,&ui,&cfg);
    let chip=plan.chips.iter().find(|(f,_,_)|*f==AgentFilter::Active).unwrap().1;
    let (act,_)=hit_test_click(&state,&data,&cfg,&ui,chip.x+chip.w/2.0,chip.y+chip.h/2.0);
    assert_eq!(act,UiAction::SetAgentFilter(AgentFilter::Active));
    let (act,_)=hit_test_click(&state,&data,&cfg,&ui,plan.read.x+13.0,plan.read.y+13.0);
    assert_eq!(act,UiAction::MarkAllAgentsRead);
    let (act,_)=hit_test_click(&state,&data,&cfg,&ui,plan.settings.x+13.0,plan.settings.y+13.0);
    assert_eq!(act,UiAction::OpenSettings);

}
