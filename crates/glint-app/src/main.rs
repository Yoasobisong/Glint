#![windows_subsystem = "windows"]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use glint_core::{
    AgentSnapshot, AppSnapshot, GlintConfig, IslandState, MonitorDetailKind, PageKind, ProcessSort,
    StagedFile, UsageSnapshot, scan_local_agents_with_config, scan_local_usage_with_config,
};
use glint_platform::{
    AudioBackend, ClipboardHistory, DragWatcher, HOTKEY_ASSISTANT_QUICK, HOTKEY_TOGGLE_ISLAND,
    HardwareMonitor, LocalSendDiscovery, PlatformEvent, SettingsWindow, SingleInstanceGuard,
    SystemControls, TrayAction, TrayIcon, WindowHost, activate_agent_window, enable_per_monitor_dpi,
    is_foreground_fullscreen, local_clock_hhmm, local_clock_hhmmss, register_global_hotkeys,
    trim_working_set, unregister_global_hotkeys, write_clipboard_text,
};
use glint_render::{GlassDrawParams, RenderContext};
use glint_ui::{
    UiAction, UiViewState, compute_layout, compute_orb_uniforms, draw_island_ui, handle_wheel,
    hit_test_click, hit_test_drag, hit_test_point,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::WindowsAndMessaging::{MsgWaitForMultipleObjects, QS_ALLINPUT};

fn log_line(msg: &str) {
    let path = GlintConfig::default_path()
        .parent()
        .map(|p| p.join("glint.log"))
        .unwrap_or_else(|| std::path::PathBuf::from("glint.log"));
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        use std::io::Write;
        let _ = writeln!(f, "{msg}");
    }
}

fn main() {
    let _instance = match SingleInstanceGuard::acquire() {
        Some(g) => g,
        None => {
            log_line("Already running; exiting duplicate instance.");
            return;
        }
    };

    enable_per_monitor_dpi();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    log_line("=== Glint startup (Full Parity Edition) ===");
    if let Err(err) = run_app() {
        log_line(&format!("FATAL run_app error: {err:?}"));
    }

    unsafe {
        CoUninitialize();
    }
}

fn spawn_bg_scan(
    agents_slot: Arc<Mutex<Option<AgentSnapshot>>>,
    usage_slot: Arc<Mutex<Option<UsageSnapshot>>>,
    cfg: GlintConfig,
    scan_usage: bool,
) {
    std::thread::spawn(move || {
        let agents = scan_local_agents_with_config(&cfg);
        if let Ok(mut g) = agents_slot.lock() {
            *g = Some(agents);
        }
        if scan_usage {
            let usage = scan_local_usage_with_config(&cfg);
            if let Ok(mut g) = usage_slot.lock() {
                *g = Some(usage);
            }
        }
    });
}

fn page_from_default_idx(idx: u8) -> PageKind {
    match idx {
        1 => PageKind::Monitor,
        2 => PageKind::Hub,
        3 => PageKind::Usage,
        4 => PageKind::Agents,
        5 => PageKind::Assistant,
        _ => PageKind::Controls,
    }
}

fn refresh_controls_snapshot(
    audio: &mut AudioBackend,
    controls: &mut SystemControls,
    data: &mut AppSnapshot,
) {
    let (vol, muted) = audio.get_volume();
    let (mic_muted, mic_avail) = audio.get_mic_muted();
    let out_name = audio.output_device_name().to_string();
    data.controls = controls.snapshot(vol, muted, mic_muted, mic_avail, &out_name);
}

fn run_app() -> windows::core::Result<()> {
    let config_path = GlintConfig::default_path();
    let mut config = GlintConfig::load_or_default(&config_path);

    let mut host = WindowHost::create(
        IslandState::MAX_CANVAS_WIDTH,
        IslandState::MAX_CANVAS_HEIGHT,
        config.effective_top_margin(),
    )?;
    register_global_hotkeys(host.hwnd());
    let _drag_watcher = DragWatcher::install(host.hwnd());
    let tray = TrayIcon::new(host.hwnd());

    let (px_w, px_h) = host.pixel_size();
    let (sx0, sy0) = host.screen_origin();
    log_line(&format!(
        "Window created hwnd={:?} origin=({},{}) px={}x{} dpi={}",
        host.hwnd().0,
        sx0,
        sy0,
        px_w,
        px_h,
        host.monitor().dpi
    ));
    let mut renderer = RenderContext::new(host.hwnd(), px_w, px_h, host.monitor().dpi)?;
    let mut state = IslandState::new(
        config.theme,
        config.expanded_refraction,
        config.music_page_enabled,
    );
    state.hover_to_expand = config.hover_to_expand;
    state.apply_compact_style(config.compact_style, config.collapsed_width_dip);
    state.switch_page(page_from_default_idx(config.default_page_idx), false);

    let mut ui = UiViewState::default();
    if config.monitor_default_sort_mem {
        ui.process_sort = ProcessSort::Memory;
    }
    let mut settings_win: Option<SettingsWindow> = None;

    let mut audio_backend = AudioBackend::new();
    let mut controls_backend = SystemControls::default();
    let mut monitor_backend = HardwareMonitor::new();
    let mut clipboard_backend = ClipboardHistory::default();
    let shelf_path = GlintConfig::shelf_path();
    let restored_files = clipboard_backend.load_from_disk(&shelf_path);
    let mut localsend_backend = LocalSendDiscovery::default();
    if config.localsend_auto_start {
        localsend_backend.set_active(true);
    }

    let agents_bg: Arc<Mutex<Option<AgentSnapshot>>> = Arc::new(Mutex::new(None));
    let usage_bg: Arc<Mutex<Option<UsageSnapshot>>> = Arc::new(Mutex::new(None));
    spawn_bg_scan(Arc::clone(&agents_bg), Arc::clone(&usage_bg), config.clone(), true);

    let mut data = AppSnapshot {
        clock_hhmm: local_clock_hhmm(),
        clock_hhmmss: local_clock_hhmmss(),
        monitor: monitor_backend.sample(false),
        ..Default::default()
    };
    data.hub.clips = clipboard_backend.items().to_vec();
    data.hub.files = restored_files;
    data.hub.localsend_active = localsend_backend.is_active();
    refresh_controls_snapshot(&mut audio_backend, &mut controls_backend, &mut data);
    data.hub.localsend_alias = localsend_backend.alias().to_string();
    data.hub.localsend_port = localsend_backend.port();

    let start_time = Instant::now();
    let mut last_tick = Instant::now();
    let mut last_1s_poll = Instant::now();
    let mut last_5s_poll = Instant::now();
    let mut last_audio_poll = Instant::now();
    let mut last_orb_frame = Instant::now();
    let mut events = Vec::with_capacity(24);
    let mut dirty = true;
    let mut animating = true;
    let mut was_expanded = false;
    let mut hidden_for_fullscreen = false;
    let mut startup_trimmed = false;
    let mut running = true;

    while running {
        if !host.pump_events(&mut events) {
            break;
        }

        for ev in events.drain(..) {
            match ev {
                PlatformEvent::Quit => {
                    running = false;
                }
                PlatformEvent::MouseMove { x_dip, y_dip } => {
                    ui.hovered_pt = Some((x_dip, y_dip));
                    if ui.dragging_slider.is_some() {
                        if let Some(act) = hit_test_drag(&state, &ui, x_dip, y_dip) {
                            apply_action(
                                act,
                                &mut state,
                                &mut ui,
                                &mut config,
                                &config_path,
                                &shelf_path,
                                &mut host,
                                &mut audio_backend,
                                &mut controls_backend,
                                &mut clipboard_backend,
                                &mut localsend_backend,
                                &mut data,
                                &mut settings_win,
                                &agents_bg,
                                &usage_bg,
                            );
                            dirty = true;
                        }
                    } else {
                        let over = hit_test_point(&state, &data, &config, x_dip, y_dip);
                        if state.hovered != over {
                            state.set_hovered(over);
                            dirty = true;
                        } else if state.expanded {
                            dirty = true;
                        }
                    }
                }
                PlatformEvent::MouseLeave => {
                    ui.hovered_pt = None;
                    ui.dragging_slider = None;
                    if state.hovered {
                        state.set_hovered(false);
                        dirty = true;
                    }
                }
                PlatformEvent::LeftDown { x_dip, y_dip } => {
                    if state.expanded && state.current_page == PageKind::Controls {
                        let (act, slider) = hit_test_click(&state, &data, &config, &ui, x_dip, y_dip);
                        if slider.is_some() {
                            ui.dragging_slider = slider;
                            apply_action(
                                act,
                                &mut state,
                                &mut ui,
                                &mut config,
                                &config_path,
                                &shelf_path,
                                &mut host,
                                &mut audio_backend,
                                &mut controls_backend,
                                &mut clipboard_backend,
                                &mut localsend_backend,
                                &mut data,
                                &mut settings_win,
                                &agents_bg,
                                &usage_bg,
                            );
                            dirty = true;
                        }
                    }
                }
                PlatformEvent::LeftClick { x_dip, y_dip } => {
                    if ui.dragging_slider.take().is_some() {
                        dirty = true;
                    } else {
                        let (act, _) = hit_test_click(&state, &data, &config, &ui, x_dip, y_dip);
                        if act != UiAction::None {
                            apply_action(
                                act,
                                &mut state,
                                &mut ui,
                                &mut config,
                                &config_path,
                                &shelf_path,
                                &mut host,
                                &mut audio_backend,
                                &mut controls_backend,
                                &mut clipboard_backend,
                                &mut localsend_backend,
                                &mut data,
                                &mut settings_win,
                                &agents_bg,
                                &usage_bg,
                            );
                            dirty = true;
                        }
                    }
                }
                PlatformEvent::RightClick { .. } | PlatformEvent::TrayRightClick => {
                    if let Some(action) = tray.show_context_menu(
                        state.expanded,
                        state.theme,
                        state.expanded_refraction,
                        state.music_page_enabled,
                        state.demo_audio_active,
                    ) {
                        match action {
                            TrayAction::ToggleExpand => {
                                let next = !state.expanded;
                                state.set_expanded(next);
                            }
                            TrayAction::SetTheme(t) => {
                                state.theme = t;
                                config.theme = t;
                                let _ = config.save(&config_path);
                            }
                            TrayAction::ToggleExpandedRefraction => {
                                state.expanded_refraction = !state.expanded_refraction;
                                config.expanded_refraction = state.expanded_refraction;
                                let _ = config.save(&config_path);
                            }
                            TrayAction::ToggleMusicPage => {
                                let next = !state.music_page_enabled;
                                state.set_music_page_enabled(next);
                                config.music_page_enabled = next;
                                let _ = config.save(&config_path);
                            }
                            TrayAction::ToggleDemoWave => {
                                state.demo_audio_active = !state.demo_audio_active;
                            }
                            TrayAction::OpenSettings => {
                                if settings_win.is_none() {
                                    settings_win = SettingsWindow::open(host.hwnd(), &config).ok();
                                }
                            }
                            TrayAction::Quit => {
                                running = false;
                            }
                        }
                        dirty = true;
                    }
                }
                PlatformEvent::TrayLeftClick => {
                    let next = !state.expanded;
                    state.set_expanded(next);
                    dirty = true;
                }
                PlatformEvent::MouseWheel { delta_steps } => {
                    handle_wheel(&mut state, &data, &config, &mut ui, delta_steps);
                    dirty = true;
                }
                PlatformEvent::DroppedFiles(paths) => {
                    for p in paths {
                        let name = p
                            .file_name()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| p.display().to_string());
                        let size_bytes = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                        data.hub.files.insert(
                            0,
                            StagedFile {
                                name,
                                path: p,
                                size_bytes,
                            },
                        );
                    }
                    data.hub.files.truncate(24);
                    clipboard_backend.save_to_disk(&shelf_path, &data.hub.files);
                    state.set_expanded(true);
                    state.switch_page(PageKind::Hub, false);
                    dirty = true;
                }
                PlatformEvent::Hotkey(id) => {
                    if id == HOTKEY_TOGGLE_ISLAND {
                        let next = !state.expanded;
                        state.set_expanded(next);
                        dirty = true;
                    } else if id == HOTKEY_ASSISTANT_QUICK {
                        state.set_expanded(true);
                        state.switch_page(PageKind::Assistant, false);
                        dirty = true;
                    }
                }
                PlatformEvent::EscapePressed => {
                    if ui.escape() {
                        dirty = true;
                    } else if state.expanded {
                        state.set_expanded(false);
                        dirty = true;
                    }
                }
                PlatformEvent::BackspacePressed => {
                    if state.expanded && state.current_page == PageKind::Hub && ui.hub_searching {
                        ui.hub_query.pop();
                        dirty = true;
                    }
                }
                PlatformEvent::CharInput(ch) => {
                    if state.expanded && state.current_page == PageKind::Hub && ui.hub_searching {
                        if ui.hub_query.chars().count() < 32 {
                            ui.hub_query.push(ch);
                            dirty = true;
                        }
                    }
                }
                PlatformEvent::OutsideClick => {
                    if state.expanded && settings_win.is_none() {
                        state.set_expanded(false);
                        dirty = true;
                    }
                }
                PlatformEvent::DragChanged(dragging) => {
                    state.set_drag_suspended(dragging);
                    if !dragging {
                        renderer.invalidate_backdrop();
                    }
                    dirty = true;
                }
                PlatformEvent::SettingsChanged => {
                    config = GlintConfig::load_or_default(&config_path);
                    state.theme = config.theme;
                    state.expanded_refraction = config.expanded_refraction;
                    state.hover_to_expand = config.hover_to_expand;
                    state.apply_compact_style(config.compact_style, config.collapsed_width_dip);
                    state.set_music_page_enabled(config.music_page_enabled);
                    ui.process_sort = if config.monitor_default_sort_mem {
                        ProcessSort::Memory
                    } else {
                        ProcessSort::Cpu
                    };
                    if config.localsend_auto_start && !localsend_backend.is_active() {
                        localsend_backend.set_active(true);
                        data.hub.localsend_active = true;
                    }
                    host.set_top_margin(config.effective_top_margin());
                    renderer.invalidate_backdrop();
                    spawn_bg_scan(Arc::clone(&agents_bg), Arc::clone(&usage_bg), config.clone(), true);
                    dirty = true;
                }
                PlatformEvent::SettingsClosed => {
                    settings_win = None;
                    trim_working_set();
                }
                PlatformEvent::DpiOrDisplayChanged => {
                    let resized = host.refresh_monitor_placement();
                    let (w, h) = host.pixel_size();
                    let _ = renderer.resize(w, h, host.monitor().dpi);
                    if resized {
                        renderer.invalidate_backdrop();
                    }
                    dirty = true;
                }
            }
        }

        if !running {
            break;
        }

        let now = Instant::now();
        let dt = now.duration_since(last_tick).as_secs_f32();
        last_tick = now;

        // BrimDeck-style hover-to-expand & leave-to-collapse
        let hold_open = ui.dragging_slider.is_some() || settings_win.is_some();
        let hover_pending = state.step_hover_auto(dt, hold_open);
        if state.expanded != was_expanded {
            was_expanded = state.expanded;
            host.set_outside_click_watch(state.expanded);
            if state.expanded {
                refresh_controls_snapshot(&mut audio_backend, &mut controls_backend, &mut data);
            } else {
                trim_working_set();
            }
            dirty = true;
        }

        // Poll real WASAPI audio levels + SMTC metadata
        let audio_interval = if state.audio_active || !state.expanded {
            Duration::from_millis(33)
        } else {
            Duration::from_millis(250)
        };
        if now.duration_since(last_audio_poll) >= audio_interval {
            let adt = now.duration_since(last_audio_poll).as_secs_f32();
            last_audio_poll = now;
            let snap = audio_backend.sample(adt);
            if config.audio_wave_enabled {
                state.set_live_audio(snap.sound_active, snap.levels);
            } else {
                state.set_live_audio(false, [0.0; 6]);
            }
            data.audio = snap;
        }

        // 1-second lightweight telemetry tick
        if now.duration_since(last_1s_poll) >= Duration::from_secs(1) {
            last_1s_poll = now;
            let clock = local_clock_hhmm();
            let clock_sec = local_clock_hhmmss();
            if clock != data.clock_hhmm || clock_sec != data.clock_hhmmss {
                data.clock_hhmm = clock;
                data.clock_hhmmss = clock_sec;
                dirty = true;
            }
            if config.clipboard_record
                && clipboard_backend.poll_with_limit(&data.clock_hhmm, config.clipboard_max_items)
            {
                data.hub.clips = clipboard_backend.items().to_vec();
                clipboard_backend.save_to_disk(&shelf_path, &data.hub.files);
                dirty = true;
            }
            localsend_backend.poll();
            if localsend_backend.is_active() {
                data.hub.localsend_peers = localsend_backend.peers();
                let (prog, lbl) = localsend_backend.transfer_status();
                data.hub.transfer_progress = prog;
                data.hub.transfer_label = lbl;
                let recvd = localsend_backend.take_received_files();
                if !recvd.is_empty() {
                    for f in recvd {
                        data.hub.files.insert(0, f);
                    }
                    data.hub.files.truncate(24);
                    dirty = true;
                }
                if prog.is_some() || (state.expanded && state.current_page == PageKind::Hub) {
                    dirty = true;
                }
            }

            let need_procs = state.expanded && state.current_page == PageKind::Monitor;
            data.monitor = monitor_backend.sample(need_procs);
            if state.expanded && state.current_page == PageKind::Controls {
                refresh_controls_snapshot(&mut audio_backend, &mut controls_backend, &mut data);
            }
            if state.expanded || !hidden_for_fullscreen {
                dirty = true;
            }

            if config.hide_in_fullscreen && !state.expanded {
                let fs = is_foreground_fullscreen(host.hwnd(), host.monitor());
                if fs != hidden_for_fullscreen {
                    hidden_for_fullscreen = fs;
                    host.set_visible(!fs);
                }
            } else if hidden_for_fullscreen {
                hidden_for_fullscreen = false;
                host.set_visible(true);
            }
        }

        if !startup_trimmed && start_time.elapsed() >= Duration::from_secs(3) {
            startup_trimmed = true;
            trim_working_set();
        }
        if now.duration_since(last_5s_poll) >= Duration::from_secs(5) {
            last_5s_poll = now;
            let scan_usage = state.expanded && state.current_page == PageKind::Usage;
            spawn_bg_scan(Arc::clone(&agents_bg), Arc::clone(&usage_bg), config.clone(), scan_usage);
        }

        if let Ok(mut guard) = agents_bg.try_lock() {
            if let Some(a) = guard.take() {
                data.agents = a;
                dirty = true;
            }
        }
        if let Ok(mut guard) = usage_bg.try_lock() {
            if let Some(u) = guard.take() {
                data.usage = u;
                dirty = true;
            }
        }

        let was_animating = animating;
        let fast_motion = state.tick(dt)
            | ui.tick(dt)
            | hover_pending
            | (!state.expanded && data.hub.transfer_progress.is_some());
        let ambient_orb = data.agents.active_count() > 0;
        animating = fast_motion;
        if fast_motion || was_animating {
            dirty = true;
        } else if ambient_orb && now.duration_since(last_orb_frame) >= Duration::from_millis(55) {
            last_orb_frame = now;
            dirty = true;
        }

        let wants_backdrop = !hidden_for_fullscreen && state.wants_live_refraction();
        let (sx, sy) = host.screen_origin();
        let backdrop_updated = renderer.refresh_backdrop(sx, sy, wants_backdrop);
        if backdrop_updated {
            dirty = true;
        }

        if dirty && !hidden_for_fullscreen {
            dirty = false;
            let active_orbs = if !config.agent_show_orbs || (state.expanded && !config.agent_expanded_vertical_orbs) {
                0
            } else {
                data.agents.active_count()
            };
            let layout = compute_layout(&state, active_orbs);
            if let Some((ox, oy)) = host.update_hit_region(
                layout.hit_bounds.x,
                layout.hit_bounds.y,
                layout.hit_bounds.w,
                layout.hit_bounds.h,
                layout.radius_bot,
            ) {
                renderer.set_visual_offset(ox, oy);
            }

            let mon = host.monitor();
            let s = mon.scale;
            let (cw, ch) = host.pixel_size();
            let pal = state.theme.palette();
            let m = state.metrics();
            let t_now = start_time.elapsed().as_secs_f32();
            let orb_uniforms = compute_orb_uniforms(&state, &data, &config, s, t_now);

            let glass_params = GlassDrawParams {
                canvas_w_px: cw as f32,
                canvas_h_px: ch as f32,
                dpi_scale: s,
                tall_factor: m.tall_factor,
                time_sec: t_now,
                rect_left_px: layout.island.x * s,
                rect_top_px: layout.island.y * s,
                rect_w_px: layout.island.w * s,
                rect_h_px: layout.island.h * s,
                radius_top_px: layout.radius_top * s,
                radius_bot_px: layout.radius_bot * s,
                shoulder_px: layout.shoulder * s,
                refraction_mix: state.refraction_mix,
                is_glass: state.theme.is_glass(),
                is_light: state.theme.is_light(),
                shadow_opacity: pal.shadow_opacity,
                surface_top: pal.surface_top,
                surface_bot: pal.surface_bottom,
                rim_color: pal.rim,
                ripples: state.ripple_uniforms(),
                orbs: orb_uniforms,
            };

            let wave_color = config.wave_color();
            let _ = renderer.render_frame(&glass_params, |factory, d2d, painter| {
                draw_island_ui(factory, d2d, painter, &state, &data, &config, &ui, wave_color, t_now);
            });
        }

        let wait_ms = if fast_motion {
            12
        } else if hidden_for_fullscreen {
            500
        } else if ambient_orb {
            55
        } else if wants_backdrop {
            if renderer.has_live_backdrop() { 33 } else { 150 }
        } else {
            250
        };
        unsafe {
            let _ = MsgWaitForMultipleObjects(None, false, wait_ms, QS_ALLINPUT);
        }
    }

    if let Some(sw) = settings_win.take() {
        sw.close();
    }
    unregister_global_hotkeys(host.hwnd());
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn apply_action(
    act: UiAction,
    state: &mut IslandState,
    ui: &mut UiViewState,
    config: &mut GlintConfig,
    config_path: &std::path::Path,
    shelf_path: &std::path::Path,
    host: &mut WindowHost,
    audio: &mut AudioBackend,
    controls: &mut SystemControls,
    clipboard: &mut ClipboardHistory,
    localsend: &mut LocalSendDiscovery,
    data: &mut AppSnapshot,
    settings_win: &mut Option<SettingsWindow>,
    agents_bg: &Arc<Mutex<Option<AgentSnapshot>>>,
    usage_bg: &Arc<Mutex<Option<UsageSnapshot>>>,
) {
    match act {
        UiAction::None => {}
        UiAction::ExpandFromPill { u, v } => {
            if config.click_ripples_enabled {
                state.trigger_click_ripple(u, v);
            }
            state.set_expanded(true);
            refresh_controls_snapshot(audio, controls, data);
        }
        UiAction::SwitchPage(page) => {
            state.switch_page(page, false);
            if page == PageKind::Usage {
                spawn_bg_scan(Arc::clone(agents_bg), Arc::clone(usage_bg), config.clone(), true);
            }
        }
        UiAction::OpenAgentsFromOrb => {
            state.set_expanded(true);
            state.switch_page(PageKind::Agents, false);
        }
        UiAction::CycleTheme => {
            config.theme = state.cycle_theme();
            let _ = config.save(config_path);
        }
        UiAction::OpenSettings => {
            if settings_win.is_none() {
                *settings_win = SettingsWindow::open(host.hwnd(), config).ok();
            }
        }
        UiAction::RefreshAll => {
            spawn_bg_scan(Arc::clone(agents_bg), Arc::clone(usage_bg), config.clone(), true);
            refresh_controls_snapshot(audio, controls, data);
        }
        UiAction::Collapse => {
            state.set_expanded(false);
        }
        UiAction::RippleOnly { u, v } => {
            if config.click_ripples_enabled {
                state.trigger_click_ripple(u, v);
            }
        }

        // Control Center
        UiAction::ToggleDarkMode => {
            controls.toggle_dark_mode();
            refresh_controls_snapshot(audio, controls, data);
        }
        UiAction::ToggleKeepAwake => {
            controls.toggle_keep_awake_for(config.keep_awake_minutes);
            refresh_controls_snapshot(audio, controls, data);
        }
        UiAction::ToggleMicMute => {
            audio.toggle_mic_mute();
            refresh_controls_snapshot(audio, controls, data);
        }
        UiAction::ToggleAirplane => {
            controls.toggle_airplane();
        }
        UiAction::ToggleHotspot => {
            controls.toggle_hotspot();
        }
        UiAction::CycleProjection => {
            controls.cycle_projection();
            refresh_controls_snapshot(audio, controls, data);
        }
        UiAction::CycleScreenTimeout => {
            controls.cycle_screen_timeout();
            refresh_controls_snapshot(audio, controls, data);
        }
        UiAction::SetPowerPlan(plan) => {
            controls.set_power_plan(plan);
            refresh_controls_snapshot(audio, controls, data);
        }
        UiAction::CyclePowerPlan => {
            controls.cycle_power_plan();
            refresh_controls_snapshot(audio, controls, data);
        }
        UiAction::OpenWifiSettings => SystemControls::open_uri("ms-settings:network-wifi"),
        UiAction::OpenBluetoothSettings => SystemControls::open_uri("ms-settings:bluetooth"),
        UiAction::OpenAudioOutputSettings => SystemControls::open_uri("ms-settings:sound"),
        UiAction::ToggleMute => {
            audio.toggle_mute();
            refresh_controls_snapshot(audio, controls, data);
        }
        UiAction::SetVolume(pct) => {
            audio.set_volume(pct);
            data.controls.volume_percent = pct;
            data.controls.volume_muted = false;
        }
        UiAction::SetBrightness(pct) => {
            controls.set_brightness(pct);
            data.controls.brightness_percent = pct;
        }

        // Hardware Monitor
        UiAction::SelectMonitorDetail(kind) => {
            ui.monitor_detail = kind;
            if kind == Some(MonitorDetailKind::Cpu) {
                ui.process_sort = ProcessSort::Cpu;
            } else if kind == Some(MonitorDetailKind::Memory) {
                ui.process_sort = ProcessSort::Memory;
            }
        }
        UiAction::SelectGpu(idx) => {
            ui.selected_gpu_idx = idx;
        }
        UiAction::SetProcessSort(sort) => {
            ui.process_sort = sort;
            ui.proc_scroll = 0;
        }
        UiAction::SelectProcess(pid) => {
            if ui.selected_proc_pid == Some(pid) {
                ui.selected_proc_pid = None;
                ui.confirm_kill_pid = None;
            } else {
                ui.selected_proc_pid = Some(pid);
                ui.confirm_kill_pid = None;
            }
        }
        UiAction::OpenProcessFolder(pid) => {
            let list = match ui.process_sort {
                ProcessSort::Cpu => &data.monitor.top_cpu_procs,
                ProcessSort::Memory => &data.monitor.top_mem_procs,
            };
            if let Some(p) = list.iter().find(|p| p.pid == pid) {
                HardwareMonitor::open_process_location(&p.exe_path);
            }
        }
        UiAction::KillProcess(pid) => {
            if ui.confirm_kill_pid == Some(pid) {
                let _ = HardwareMonitor::kill_process(pid);
                ui.selected_proc_pid = None;
                ui.confirm_kill_pid = None;
            } else {
                ui.confirm_kill_pid = Some(pid);
            }
        }

        // Usage
        UiAction::CycleUsagePeriod => {
            ui.usage_period = ui.usage_period.next();
        }
        UiAction::SelectUsageDetail(idx) => {
            ui.usage_detail_idx = idx;
        }

        // Transfer Hub
        UiAction::SetClipTab(fav_only) => {
            ui.clip_favorites_only = fav_only;
            ui.clip_detail_idx = None;
            ui.clip_scroll = 0;
        }
        UiAction::SelectClipDetail(idx) => {
            ui.clip_detail_idx = idx;
        }
        UiAction::ToggleHubSearch => {
            ui.hub_searching = !ui.hub_searching;
            if !ui.hub_searching {
                ui.hub_query.clear();
            }
            ui.clip_detail_idx = None;
            ui.clip_scroll = 0;
        }
        UiAction::PasteClip(idx) => {
            if let Some(id) = data.hub.clips.get(idx).map(|c| c.id) {
                let ok = if config.clipboard_auto_paste {
                    clipboard.paste_back(idx)
                } else {
                    clipboard.copy_back(idx)
                };
                if ok {
                    ui.copied_clip_id = Some(id);
                    ui.copied_toast_sec = 1.6;
                    ui.show_toast(if config.clipboard_auto_paste { "已粘贴" } else { "已复制" });
                }
            }
        }
        UiAction::CopyClip(idx) => {
            if let Some(id) = data.hub.clips.get(idx).map(|c| c.id) {
                if clipboard.copy_back(idx) {
                    ui.copied_clip_id = Some(id);
                    ui.copied_toast_sec = 1.6;
                    ui.show_toast("已复制");
                }
            }
        }
        UiAction::PinClip(idx) => {
            if clipboard.toggle_pin(idx) {
                data.hub.clips = clipboard.items().to_vec();
                clipboard.save_to_disk(shelf_path, &data.hub.files);
            }
        }
        UiAction::DeleteClip(idx) => {
            if clipboard.remove(idx) {
                data.hub.clips = clipboard.items().to_vec();
                ui.clip_detail_idx = None;
                clipboard.save_to_disk(shelf_path, &data.hub.files);
            }
        }
        UiAction::ClearClips => {
            clipboard.clear();
            data.hub.clips = clipboard.items().to_vec();
            ui.clip_detail_idx = None;
            clipboard.save_to_disk(shelf_path, &data.hub.files);
        }
        UiAction::ToggleLocalSend => {
            let next = !localsend.is_active();
            localsend.set_active(next);
            data.hub.localsend_active = localsend.is_active();
            data.hub.localsend_peers = localsend.peers();
        }
        UiAction::OpenStagedFile(idx) => {
            if let Some(f) = data.hub.files.get(idx) {
                LocalSendDiscovery::open_file(&f.path);
            }
        }
        UiAction::RemoveStagedFile(idx) => {
            if idx < data.hub.files.len() {
                data.hub.files.remove(idx);
                clipboard.save_to_disk(shelf_path, &data.hub.files);
            }
        }
        UiAction::SendFileToPeer(idx) => {
            if let Some(f) = data.hub.files.get(idx) {
                if localsend.send_file_to_first_peer(f.path.clone()) {
                    ui.show_toast(format!("正在发送 {}", f.name));
                } else {
                    ui.show_toast("未发现局域网 LocalSend 设备");
                }
            }
        }

        // Agent Workbench
        UiAction::SetAgentFilter(f) => {
            ui.agent_filter = f;
            ui.agent_recent_page = 0;
        }
        UiAction::ToggleAgentProvider(p) => {
            if ui.agent_provider_filter == Some(p) {
                ui.agent_provider_filter = None;
            } else {
                ui.agent_provider_filter = Some(p);
            }
            ui.agent_recent_page = 0;
        }
        UiAction::MarkAllAgentsRead => {
            let newest = data
                .agents
                .sessions
                .iter()
                .map(|s| s.updated_epoch_sec)
                .max()
                .unwrap_or(0);
            ui.agents_read_before_epoch = newest;
            ui.show_toast("已全部标记为已读");
        }
        UiAction::AgentPrevPage => {
            ui.agent_recent_page = ui.agent_recent_page.saturating_sub(1);
        }
        UiAction::AgentNextPage => {
            ui.agent_recent_page = ui.agent_recent_page.saturating_add(1);
        }
        UiAction::ActivateAgentWindow(idx) => {
            if let Some(s) = data.agents.sessions.get(idx) {
                if activate_agent_window(s.provider, &s.directory) {
                    state.set_expanded(false);
                } else {
                    let cmd = if !s.resume_command.is_empty() {
                        s.resume_command.clone()
                    } else {
                        format!("{} · {}", s.provider.name(), s.title)
                    };
                    write_clipboard_text(&cmd);
                    ui.show_toast("未找到窗口，已复制恢复命令");
                }
            }
        }
        UiAction::CopyAgentResume(idx) => {
            if let Some(s) = data.agents.sessions.get(idx) {
                let cmd = if !s.resume_command.is_empty() {
                    s.resume_command.clone()
                } else {
                    format!("{} · {}", s.provider.name(), s.title)
                };
                write_clipboard_text(&cmd);
                ui.show_toast("已复制恢复命令");
            }
        }

        // Music (shared between Control Center embedded card & Music page)
        UiAction::MediaPrev => AudioBackend::media_prev(),
        UiAction::MediaPlayPause => AudioBackend::media_play_pause(),
        UiAction::MediaNext => AudioBackend::media_next(),
        UiAction::MediaRepeat => {
            ui.music_repeat = !ui.music_repeat;
        }
        UiAction::MediaLike => {
            ui.music_liked = !ui.music_liked;
        }
    }
}
