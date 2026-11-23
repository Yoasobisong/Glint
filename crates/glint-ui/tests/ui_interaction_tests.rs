use glint_core::{
    AgentPhase, AgentProvider, AgentSession, AgentSnapshot, AppSnapshot, ClipEntry, IslandState,
    MonitorDetailKind, PageKind, ProcEntry, ProcessSort, ThemeKind,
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
                updated_epoch_sec: 100,
            },
            AgentSession {
                key: "a1".into(),
                provider: AgentProvider::Antigravity,
                phase: AgentPhase::Tool,
                title: "Build".into(),
                directory: "Glint".into(),
                model: "Gemini".into(),
                updated_epoch_sec: 99,
            },
        ],
    };
    data.monitor.top_cpu_procs = vec![ProcEntry {
        pid: 4242,
        name: "rust-analyzer".into(),
        exe_path: r"C:\Windows\System32\notepad.exe".into(),
        cpu_percent: 12.5,
        mem_mb: 512.0,
    }];
    data.hub.clips = vec![ClipEntry {
        id: 1,
        preview: "hello glint".into(),
        full_text: "hello glint".into(),
        time_label: "23:40".into(),
        kind_label: "文本".into(),
        pinned: false,
    }];
    data
}

#[test]
fn collapsed_pill_and_independent_agent_orbs_keep_gap_clickthrough() {
    let state = IslandState::new(ThemeKind::Glass, true, false);
    let data = sample_data_with_two_agents();
    let ui = UiViewState::default();
    let layout = compute_layout(&state, 2);

    // Center of collapsed pill -> ExpandFromPill
    let px = layout.island.x + layout.island.w * 0.5;
    let py = layout.island.y + layout.island.h * 0.5;
    let (act, _) = hit_test_click(&state, &data, &ui, px, py);
    assert!(matches!(act, UiAction::ExpandFromPill { .. }));

    // Independent circular orb #1 & #2 hit cleanly
    let orb1_x = layout.island.x + layout.island.w + 8.0 + 17.0;
    let orb2_x = orb1_x + 41.0;
    assert!(hit_test_point(&state, &data, orb1_x, py));
    assert!(hit_test_point(&state, &data, orb2_x, py));
    assert_eq!(
        hit_test_click(&state, &data, &ui, orb2_x, py).0,
        UiAction::OpenAgentsFromOrb
    );

    // Empty gap between pill and orb1 (and between orb1 and orb2) MUST pass through (never stadium!)
    let gap_between_orbs = orb1_x + 20.5;
    assert!(
        !hit_test_point(&state, &data, gap_between_orbs, py),
        "independent orbs must not merge into a stadium hit area"
    );
}

#[test]
fn toolbar_tabs_switch_all_six_default_pages_without_ripple() {
    let mut state = IslandState::new(ThemeKind::Glass, true, false);
    state.set_expanded(true);
    for _ in 0..80 {
        state.tick(0.016);
    }
    let data = AppSnapshot::default();
    let ui = UiViewState::default();
    let layout = compute_layout(&state, 0);

    for (idx, &expected) in PageKind::DEFAULT_VISIBLE.iter().enumerate() {
        let tx = layout.switch_box.x + 2.0 + idx as f32 * (layout.tab_w + layout.tab_gap) + 14.0;
        let ty = layout.switch_box.y + 14.0;
        let (act, _) = hit_test_click(&state, &data, &ui, tx, ty);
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
    let mut ui = UiViewState::default();
    let layout = compute_layout(&state, 0);

    // Click CPU tile (top-left of monitor overview body)
    let (act, _) = hit_test_click(&state, &data, &ui, layout.body.x + 40.0, layout.body.y + 30.0);
    assert_eq!(act, UiAction::SelectMonitorDetail(Some(MonitorDetailKind::Cpu)));

    // Enter detail view, verify Esc returns to overview
    ui.monitor_detail = Some(MonitorDetailKind::Cpu);
    assert!(ui.escape());
    assert_eq!(ui.monitor_detail, None);

    // Click process Memory sort header
    let mem_hdr_x = layout.body.x + layout.body.w - 30.0;
    let mem_hdr_y = layout.body.y + 14.0;
    let (act_sort, _) = hit_test_click(&state, &data, &ui, mem_hdr_x, mem_hdr_y);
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
    let data = sample_data_with_two_agents();
    let ui = UiViewState::default();
    let layout = compute_layout(&state, 0);

    // Click first clipboard entry in left column
    let (act_copy, _) =
        hit_test_click(&state, &data, &ui, layout.body.x + 40.0, layout.body.y + 50.0);
    assert_eq!(act_copy, UiAction::CopyClip(0));

    // Click LocalSend toggle pill at top-right of right column
    let (act_ls, _) = hit_test_click(
        &state,
        &data,
        &ui,
        layout.body.x + layout.body.w - 50.0,
        layout.body.y + 16.0,
    );
    assert_eq!(act_ls, UiAction::ToggleLocalSend);
}
