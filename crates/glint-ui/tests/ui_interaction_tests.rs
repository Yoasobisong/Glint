use glint_core::{
    AgentPhase, AgentProvider, AgentSession, AgentSnapshot, AppSnapshot, ClipEntry,
    GlintConfig, IslandState, MonitorDetailKind, PageKind, ProcEntry, ProcessSort, ThemeKind,
};
use glint_ui::{UiAction, UiViewState, compute_layout, hit_test_click, hit_test_point};

fn sample_data_with_two_agents() -> AppSnapshot {
    let mut data = AppSnapshot::default();
    data.agents = AgentSnapshot {
        sessions: vec![
            AgentSession {
                key: "c1".into(),
                provider: AgentProvider::Claude,
                phase: AgentPhase::Thinking,
                title: "Refactor".into(),
                directory: "Glint".into(),
                model: "Claude".into(),
                effort: String::new(),
                status_detail: "思考中".into(),
                resume_command: "claude --resume c1".into(),
                duration_sec: 42,
                age_sec: 4,
                updated_epoch_sec: 100,
                ..Default::default()
            },
            AgentSession {
                key: "a1".into(),
                provider: AgentProvider::Antigravity,
                phase: AgentPhase::Tool,
                title: "Build".into(),
                directory: "Glint".into(),
                model: "Gemini".into(),
                effort: String::new(),
                status_detail: "执行工具".into(),
                resume_command: "agy open a1".into(),
                duration_sec: 65,
                age_sec: 2,
                updated_epoch_sec: 99,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    data.monitor.top_cpu_procs = vec![ProcEntry {
        pid: 4242,
        name: "rust-analyzer".into(),
        exe_path: r"C:\Windows\System32\notepad.exe".into(),
        cpu_percent: 12.5,
        mem_mb: 512.0,
        icon_bgra: None,
        created_at:100,
        cpu_available:true,
        memory_available:true,
        ..Default::default()
    }];
    data.hub.clips = vec![ClipEntry {
        id: 1,
        preview: "hello glint".into(),
        full_text: "hello glint".into(),
        time_label: "23:40".into(),
        kind_label: "文本".into(),
        source_app: "Notepad".into(),
        lines: 1,
        ..Default::default()
    }];
    data
}

#[test]
fn collapsed_pill_and_independent_agent_orbs_keep_gap_clickthrough() {
    let state = IslandState::new(ThemeKind::Glass, true, false);
    let data = sample_data_with_two_agents();
    let cfg = GlintConfig::default();
    let ui = UiViewState::default();
    let layout = compute_layout(&state, 2);

    // Center of collapsed pill -> ExpandFromPill
    let px = layout.island.x + layout.island.w * 0.5;
    let py = layout.island.y + layout.island.h * 0.5;
    let (act, _) = hit_test_click(&state, &data, &cfg, &ui, px, py);
    assert!(matches!(act, UiAction::ExpandFromPill { .. }));

    // Independent circular orb #1 & #2 hit cleanly
    let orbs=glint_ui::compute_orb_uniforms(&state,&data,&cfg,1.0,0.0);
    let orb1_x = orbs[0].cx_px;
    let orb2_x = orbs[1].cx_px;
    assert!(hit_test_point(&state, &data, &cfg, orb1_x, py));
    assert!(hit_test_point(&state, &data, &cfg, orb2_x, py));
    assert_eq!(
        hit_test_click(&state, &data, &cfg, &ui, orb2_x, py).0,
        UiAction::BounceAgentOrb
    );

    // Empty gap between pill and orb1 (and between orb1 and orb2) MUST pass through (never stadium!)
    let gap_between_orbs = (orb1_x+orb2_x)*0.5;
    let native_regions=glint_ui::input_regions(&state,&data,&cfg);
    assert!(!native_regions.iter().any(|r|r.contains(gap_between_orbs,py)));
    assert!(!glint_ui::input_regions_with_ui(&state,&data,&cfg,&ui).iter().any(|r|r.contains(gap_between_orbs,py)));
    assert!(native_regions.iter().any(|r|r.contains(orb1_x,py)));
    assert!(
        !hit_test_point(&state, &data, &cfg, gap_between_orbs, py),
        "independent orbs must not merge into a stadium hit area"
    );

    // Turning agent_show_orbs OFF in config immediately disables orb hit zones
    let mut cfg_no_orbs = cfg.clone();
    cfg_no_orbs.agent_show_orbs = false;
    assert!(!hit_test_point(&state, &data, &cfg_no_orbs, orb1_x, py));
}

#[test]
fn toolbar_tabs_switch_all_six_default_pages_without_ripple() {
    let mut state = IslandState::new(ThemeKind::Glass, true, false);
    state.set_expanded(true);
    for _ in 0..80 {
        state.tick(0.016);
    }
    let data = AppSnapshot::default();
    let cfg = GlintConfig::default();
    let ui = UiViewState::default();
    let layout = compute_layout(&state, 0);

    for (idx, &expected) in PageKind::DEFAULT_VISIBLE.iter().enumerate() {
        let tx = layout.switch_box.x + 2.0 + idx as f32 * (layout.tab_w + layout.tab_gap) + 14.0;
        let ty = layout.switch_box.y + 14.0;
        let (act, _) = hit_test_click(&state, &data, &cfg, &ui, tx, ty);
        assert_eq!(act, UiAction::SwitchPage(expected));
        state.switch_page(expected, false);
    }
    assert!(
        state.ripples.is_empty(),
        "switching pages must never trigger water ripples"
    );
}

#[test]
fn monitor_overview_detail_rail_and_dual_process_interactions_work() {
    let mut state = IslandState::new(ThemeKind::Glass, true, false);
    state.set_expanded(true);
    state.switch_page(PageKind::Monitor, false);
    for _ in 0..80 {
        state.tick(0.016);
    }
    let data = sample_data_with_two_agents();
    let cfg = GlintConfig::default();
    let mut ui = UiViewState::default();
    let layout = compute_layout(&state, 0);

    // Click CPU tile (top-left of monitor overview body)
    let (act, _) = hit_test_click(&state, &data, &cfg, &ui, layout.body.x + 40.0, layout.body.y + 30.0);
    assert_eq!(act, UiAction::SelectMonitorDetail(Some(MonitorDetailKind::Cpu)));

    // Enter detail view, verify Esc returns to overview
    ui.monitor_detail = Some(MonitorDetailKind::Cpu);
    assert!(ui.escape());
    assert_eq!(ui.monitor_detail, None);

    // Click process Memory sort header
    let mem_hdr_x = layout.body.x + layout.body.w - 30.0;
    let mem_hdr_y = layout.body.y + 14.0;
    let (act_sort, _) = hit_test_click(&state, &data, &cfg, &ui, mem_hdr_x, mem_hdr_y);
    assert_eq!(act_sort, UiAction::SetProcessSort(ProcessSort::Memory));
}

#[test]
fn hub_clipboard_and_localsend_controls_hit_test_cleanly() {
    let mut state = IslandState::new(ThemeKind::Glass, true, false);
    state.set_expanded(true);
    state.switch_page(PageKind::Hub, false);
    for _ in 0..80 {
        state.tick(0.016);
    }
    let mut data = sample_data_with_two_agents();
    let cfg = GlintConfig::default();
    let mut ui = UiViewState::default();
    let layout = compute_layout(&state, 0);

    // When files are empty and LocalSend is off, right tray collapses to 38px rail
    assert_eq!(glint_ui::hub_tray_target_width(&state, &data), glint_core::ShelfTier::RAIL_WIDTH);

    // Click first clipboard row in left column -> CopyClip(0) (copy only; no synthetic Ctrl+V)
    let (act_paste, _) =
        hit_test_click(&state, &data, &cfg, &ui, layout.body.x + 40.0, layout.body.y + 44.0);
    assert_eq!(act_paste, UiAction::CopyClip(0));

    // Clicking the collapsed right rail toggles LocalSend / opens file tray
    let (act_rail, _) = hit_test_click(
        &state,
        &data,
        &cfg,
        &ui,
        layout.body.x + layout.body.w - 16.0,
        layout.body.y + layout.body.h * 0.5,
    );
    assert_eq!(act_rail, UiAction::ToggleLocalSend);

    // Open long-text detail and verify Esc closes it cleanly
    ui.clip_detail_idx = Some(0);
    assert!(ui.escape());
    assert_eq!(ui.clip_detail_idx, None);

    // Click permanent search pill in top toolbar -> FocusHubSearch
    let (act_search, _) = hit_test_click(
        &state,
        &data,
        &cfg,
        &ui,
        layout.hub_search_btn.x + 24.0,
        layout.hub_search_btn.y + 11.0,
    );
    assert_eq!(act_search, UiAction::FocusHubSearch);

    // Enable LocalSend -> tray expands and header LocalSend pill toggles it cleanly
    data.hub.localsend_active = true;
    assert!(glint_ui::hub_tray_target_width(&state, &data) >= 170.0);
    let (act_ls, _) = hit_test_click(
        &state,
        &data,
        &cfg,
        &ui,
        layout.body.x + layout.body.w - 28.0,
        layout.body.y + 14.0,
    );
    assert_eq!(act_ls, UiAction::ToggleLocalSend);
}
