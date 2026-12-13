#![windows_subsystem = "windows"]

mod runtime;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use glint_core::{
    AgentSnapshot, AppSnapshot, GlintConfig, IslandState, PageKind, ProcessSort,
    StagedFile, UsageSnapshot, HotkeyKind, CompactStyle, ScreenEdge,
};
use glint_platform::{
    AudioBackend, ClipboardHistory, ControlPopupAction, ControlPopupKind, ControlPopupWindow,
    DragWatcher, HardwareMonitor, LocalSendDiscovery, PlatformEvent, PopupKindTag, SettingsWindow,
    SingleInstanceGuard, SystemControls, TrayAction, TrayIcon, WindowHost, activate_agent_window,
    build_clip_items, build_file_items, enable_per_monitor_dpi, local_clock_hhmm,
    local_clock_hhmmss, open_url_in_browser, trim_working_set, unregister_global_hotkeys,
    write_clipboard_text,
};
use glint_platform::agents::scan_local_agents_with_config;
use glint_render::{GlassDrawParams, RenderContext};
use glint_ui::{
    CollapsedDrag, CollapsedDragKind, HubDragSource, HubDropTarget, PanelResize, ResizeEdge,
    SliderKind, UiAction, UiViewState, begin_hub_drag, begin_slider_drag, collapsed_resize_edge,
    compute_layout, control_tile_rect,
    double_click_hub_file, draw_island_ui, handle_wheel, hit_hub_drop_target,
    hit_test_click_with_mods, hit_test_drag, hub_tray_target_width,
    panel_resize_edge,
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
    let args:Vec<_>=std::env::args().collect();
    if args.get(1).map(String::as_str)==Some("--frame-access") {
        std::process::exit(args.get(2).map_or(2,|sid|glint_platform::monitor::frames::run_access_helper(sid)));
    }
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

#[derive(Default)]
struct UsageRefreshState {
    snapshot: Option<UsageSnapshot>,
    syncing: bool,
    first_read_ended: bool,
    pending: Option<GlintConfig>,
}

impl UsageRefreshState {
    // One worker owns the quota refresh. Repeated requests coalesce to the latest configuration.
    fn request(&mut self, cfg: GlintConfig) -> bool {
        if self.syncing { self.pending = Some(cfg); false }
        else { self.syncing = true; true }
    }
    fn finish(&mut self, value: Option<UsageSnapshot>) -> Option<GlintConfig> {
        // Publish in worker order even when another refresh is queued; a slow provider must not starve all readings.
        if let Some(value) = value { self.snapshot = Some(value); }
        self.first_read_ended = true;
        if let Some(next) = self.pending.take() { return Some(next); }
        self.syncing = false;
        None
    }
}

#[derive(Default)]
struct AgentRefreshState {
    snapshot: Option<AgentSnapshot>, syncing: bool, pending: Option<GlintConfig>, desired: [bool; 4],
}
impl AgentRefreshState {
    fn request(&mut self, cfg: GlintConfig) -> bool {
        self.desired = glint_core::AgentProvider::ALL.map(|p| cfg.watches_agent(p));
        if self.syncing { self.pending = Some(cfg); false } else { self.syncing = true; true }
    }
    fn finish(&mut self, cfg: &GlintConfig, value: Option<AgentSnapshot>) -> Option<GlintConfig> {
        if glint_core::AgentProvider::ALL.map(|p| cfg.watches_agent(p)) == self.desired {
            if let Some(value) = value { self.snapshot = Some(value); }
        }
        if let Some(next) = self.pending.take() { return Some(next); }
        self.syncing = false; None
    }
}

fn spawn_bg_scan(
    agents_slot: Arc<Mutex<AgentRefreshState>>,
    usage_slot: Arc<Mutex<UsageRefreshState>>,
    cfg: GlintConfig,
    scan_usage: bool,
) {
    // Signal synchronously, before agent discovery or a slow network/pricing read.
    if scan_usage {
        let start = usage_slot.lock().map(|mut g| g.request(cfg.clone())).unwrap_or(false);
        if start {
            let slot = Arc::clone(&usage_slot);
            let mut current = cfg.clone();
            std::thread::spawn(move || loop {
                let value = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let pricing = glint_platform::usage::pricing::load_pricing_table();
                    glint_platform::usage::refresh_usage_snapshot(&current, &pricing)
                })).ok();
                if value.is_none() { log_line("AI usage refresh failed unexpectedly; previous readings retained."); }
                let next = slot.lock().ok().and_then(|mut g| g.finish(value));
                if let Some(cfg) = next { current = cfg; } else { break; }
            });
        }
    }
    let start = agents_slot.lock().map(|mut g| g.request(cfg.clone())).unwrap_or(false);
    if start {
        std::thread::spawn(move || {
            let mut current = cfg;
            loop {
                let value = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scan_local_agents_with_config(&current))).ok();
                if value.is_none() { log_line("Agent read failed unexpectedly; previous tasks retained."); }
                let next = agents_slot.lock().ok().and_then(|mut g| g.finish(&current, value));
                if let Some(cfg) = next { current = cfg; } else { break; }
            }
        });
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

fn finish_panel_resize(
    state: &mut IslandState,
    ui: &mut UiViewState,
    config: &mut GlintConfig,
    path: &std::path::Path,
    commit: bool,
) -> bool {
    let Some(resize) = ui.resizing_panel.take() else {
        return false;
    };
    ui.pressed_action = None;
    if commit {
        let (width, height) = state.page_size(resize.page);
        if (width - resize.original_width).abs() >= 0.5
            || (height - resize.original_height).abs() >= 0.5
        {
            config.set_page_size(resize.page, width, height);
            if config.save(path).is_err() {
                ui.show_toast("大小已调整，但暂未保存");
            }
        }
    } else {
        state.set_page_size(
            resize.page,
            resize.original_width,
            resize.original_height,
            true,
        );
    }
    true
}

fn apply_window_settings(config:&GlintConfig,host:&mut WindowHost,renderer:&mut RenderContext,state:&mut IslandState,behavior:u8)->windows::core::Result<()> {
    host.set_layout_prefs(config.panel_scale_pct,config.offset_x_dip);
    let mut pref=config.collapsed_pref();
    if behavior==1&&!state.expanded&&config.compact_style!=CompactStyle::Line {
        pref=config.basic.collapsed.iter().find(|p|p.style==CompactStyle::Line).cloned().unwrap_or_else(||glint_core::CollapsedPref::for_style(CompactStyle::Line));
        pref.edge=config.collapsed_pref().edge;pref.offset=config.offset_x_dip;
    }
    let mon=host.monitor();let scale=host.ui_scale();
    state.set_edge_frame(pref.edge,mon.monitor_width() as f32/scale,(mon.monitor_bottom-mon.monitor_top) as f32/scale);
    state.theme=config.active_theme.as_ref().map_or(config.theme,|t|t.kind());state.expanded_refraction=config.expanded_refraction;state.hover_to_expand=config.hover_to_expand;
    state.set_visible_pages(&config.ordered_visible_pages());
    state.set_page_sizes(&PageKind::ALL.into_iter().map(|page|{let (w,h)=config.page_size_pref(page);(page,w,h)}).collect::<Vec<_>>());
    state.apply_motion_prefs(config.animations_enabled&&glint_platform::motion::system_motion_enabled(),config.anim_duration_ms,config.expand_delay_ms,config.collapse_delay_ms,pref.height);
    state.apply_compact_style(pref.style,pref.width);
    state.capsule_snap=false;
    host.set_edge(pref.edge);host.set_taskbar_relative(pref.anchor==glint_core::EdgeAnchor::Taskbar);
    host.set_top_margin(pref.top);
    host.set_window_policy(config.always_on_top||state.expanded||behavior==1,config.force_topmost,config.window_capture);
    host.set_click_through(config.click_through&&!(state.expanded&&config.click_through_panel));
    // Live DXGI glass refraction must exclude Glint's own HWND from capture,
    // otherwise Desktop Duplication captures Glint's UI and refracts itself.
    host.set_allow_screen_capture(config.allow_screen_capture && !state.theme.is_glass());
    host.set_canvas_size(state.canvas_width_dip,state.canvas_height_dip);
    let (w,h)=host.pixel_size();renderer.resize(w,h,host.render_dpi())?;
    renderer.set_ui_font(&config.ui_font,&config.language)?;
    renderer.invalidate_backdrop();Ok(())
}

fn run_app() -> windows::core::Result<()> { runtime::run() }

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
    agents_bg: &Arc<Mutex<AgentRefreshState>>,
    usage_bg: &Arc<Mutex<UsageRefreshState>>,
) {
    match act {
        UiAction::None => {}
        UiAction::ExpandFromPill { u, v } => {
            if config.click_ripples_enabled {
                state.trigger_click_ripple(u, v);
            }
            state.switch_page(config.preferred_open_page(state.current_page), false);
            state.prepare_expansion_at(ui.hovered_pt,config.expand_pos_mode==1);
            state.set_expanded(true);
            controls.trigger_async_refresh();
        }
        UiAction::SwitchPage(page) => {
            state.switch_page(page, false);
            if page == PageKind::Usage {
                spawn_bg_scan(
                    Arc::clone(agents_bg),
                    Arc::clone(usage_bg),
                    config.clone(),
                    true,
                );
            }
        }
        UiAction::BounceAgentOrb => {
            // The dock is a status toy, not a navigation button. Press/release is
            // animated in AgentDockMotion; never change page, focus or expansion.
        }
        UiAction::CycleTheme => {
            config.choose_builtin_theme(state.cycle_theme());
            let _ = config.save(config_path);
        }
        UiAction::OpenSettings => {
            if settings_win.is_none() {
                *settings_win =
                    SettingsWindow::open_with_controls(host.hwnd(), config, &data.controls).ok();
                if let Some(window) = settings_win.as_ref() {
                    window.update_music_sources(&data.audio.media.sources);
                }
            }
        }
        UiAction::RefreshAll => {
            data.usage.syncing = true;
            spawn_bg_scan(
                Arc::clone(agents_bg),
                Arc::clone(usage_bg),
                config.clone(),
                true,
            );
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
            ui.sync_power_plan(data.controls.power_plan, state.animations_enabled);
        }
        UiAction::CyclePowerPlan => {
            controls.cycle_power_plan();
            refresh_controls_snapshot(audio, controls, data);
            ui.sync_power_plan(data.controls.power_plan, state.animations_enabled);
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
            refresh_controls_snapshot(audio, controls, data);
        }

        // Hardware Monitor
        UiAction::SelectMonitorDetail(kind) => {
            ui.select_monitor_detail(kind, state.animations_enabled);
        }
        UiAction::SelectGpu(idx) => {
            if let Some(g)=data.monitor.gpus.get(idx) {
                ui.selected_gpu_idx=idx;ui.selected_gpu_key=Some(g.key.clone());ui.selected_gpu_override=true;
                config.monitor_options.gpu_key=Some(g.key.clone());config.monitor_options.gpu_name=Some(g.name.clone());
                if config.save(config_path).is_err(){ui.show_toast("显卡选择暂未保存");}
            }
        }
        UiAction::SetProcessSort(sort) => {
            ui.process_sort = sort;
            ui.proc_scroll = 0;
            ui.confirm_kill_pid=None;
        }
        UiAction::SelectProcess(pid) => {
            if ui.selected_proc_pid == Some(pid) {
                ui.selected_proc_pid = None;
                ui.selected_proc_created=None;
                ui.selected_proc_entry=None;
                ui.confirm_kill_pid = None;
            } else {
                let list=match ui.process_sort{ProcessSort::Cpu=>&data.monitor.top_cpu_procs,ProcessSort::Memory=>&data.monitor.top_mem_procs};
                if let Some(p)=list.iter().find(|p|p.pid==pid){
                    ui.selected_proc_pid=Some(pid);ui.selected_proc_created=Some(p.created_at);ui.selected_proc_entry=Some(p.clone());
                }
                ui.confirm_kill_pid = None;
            }
        }
        // The owning Panel schedules Shell work off-thread and reports its result.
        UiAction::OpenProcessFolder(_) => {}
        UiAction::KillProcess(pid) => {
            let selected=ui.selected_proc_entry.clone().filter(|p|p.pid==pid&&ui.selected_proc_created==Some(p.created_at));
            let Some(selected)=selected else{ui.confirm_kill_pid=None;return;};
            if ui.confirm_kill_pid == Some(pid) {
                match HardwareMonitor::terminate_selected(&selected){
                    Ok(n)=>ui.show_toast(format!("已结束 {n} 个进程")),Err(e)=>ui.show_toast(e),
                }
                ui.selected_proc_pid = None;
                ui.selected_proc_created=None;ui.selected_proc_entry=None;
                ui.confirm_kill_pid = None;
            } else {
                ui.confirm_kill_pid = Some(pid);
            }
        }

        // Usage (1:1 BrimDeck UsagePanel + ModelDetails)
        UiAction::CycleUsagePeriod => {
            ui.usage_period = ui.usage_period.next();
        }
        UiAction::SelectUsageDetail(idx) => {
            ui.usage_detail_idx = idx;
        }
        UiAction::OpenUsageModelDetails { provider, days } => {
            ui.usage_model_details_open = true;
            ui.usage_model_apps = vec![provider];
            ui.usage_model_days = days;
            ui.usage_custom_days = None;
            ui.usage_model_scroll = 0;
        }
        UiAction::CloseUsageModelDetails => {
            ui.usage_model_details_open = false;
            ui.usage_model_scroll = 0;
        }
        UiAction::ToggleUsageModelApp(provider) => {
            let all = config.usage_settings.statistics_providers();
            if ui.usage_model_apps.is_empty() {
                ui.usage_model_apps = all;
            }
            if let Some(pos) = ui.usage_model_apps.iter().position(|&p| p == provider) {
                if ui.usage_model_apps.len() > 1 {
                    ui.usage_model_apps.remove(pos);
                }
            } else {
                ui.usage_model_apps.push(provider);
            }
            ui.usage_model_scroll = 0;
        }
        UiAction::SetUsageModelDays(days) => {
            ui.usage_model_days = days;
            ui.usage_custom_days = None;
            ui.usage_model_scroll = 0;
        }
        UiAction::CycleUsageCustomRange => {
            ui.usage_custom_days = match ui.usage_custom_days {
                None => Some((1, 1)),      // Yesterday
                Some((1, 1)) => Some((13, 0)), // Last 14 days
                Some((13, 0)) => Some((29, 0)), // Last 30 days
                _ => None,
            };
            ui.usage_model_scroll = 0;
        }
        UiAction::FlipUsageQuotaPage(instance_id) => {
            let next = ui.usage_quota_pages.get(&instance_id).copied().unwrap_or(0) + 1;
            let pages = config
                .usage_settings
                .entry(instance_id)
                .map(|entry| {
                    let q = glint_core::resolve_quota_snapshot(entry, &data.usage.providers_v2);
                    q.metrics.len().div_ceil(2).max(1)
                })
                .unwrap_or(1);
            ui.usage_quota_pages.insert(instance_id, next % pages);
        }
        UiAction::UsageAppPage(delta) => {
            let next = (ui.usage_app_page as i32 + delta).max(0) as usize;
            ui.usage_app_page = next;
        }
        UiAction::OpenUsageTopUp(provider) => {
            if let Some(url) = provider.top_up_url() {
                glint_platform::usage::secrets::open_external_url(url);
            }
        }

        // Transfer Hub (shelf-redesign-v1 + BrimDeck LocalSend v2)
        UiAction::SetClipTab(fav_only) => {
            ui.clip_favorites_only = fav_only;
            ui.hub_cat_filter = if fav_only { Some("fav".into()) } else { None };
            ui.clip_detail_idx = None;
            ui.clip_scroll = 0;
        }
        UiAction::SetHubKindFilter(kind) => {
            ui.hub_kind_filter = if ui.hub_kind_filter == kind { None } else { kind };
            ui.clip_detail_idx = None;
            ui.clip_scroll = 0;
        }
        UiAction::CycleHubKindFilter => {
            let mut order: Vec<Option<glint_core::ClipKind>> = vec![None];
            for k in glint_core::ClipKind::ORDER {
                if data.hub.clips.iter().any(|c| c.kind == k) {
                    order.push(Some(k));
                }
            }
            let pos = order
                .iter()
                .position(|k| *k == ui.hub_kind_filter)
                .unwrap_or(0);
            ui.hub_kind_filter = order[(pos + 1) % order.len()];
            ui.clip_scroll = 0;
        }
        UiAction::SetHubCategoryFilter(slot) => {
            let target = if slot == 0 {
                None
            } else if slot == 1 {
                Some("fav".to_string())
            } else {
                data.hub.categories.get(slot - 2).map(|c| c.id.clone())
            };
            ui.hub_cat_filter = if ui.hub_cat_filter == target {
                None
            } else {
                target
            };
            ui.clip_favorites_only = ui.hub_cat_filter.as_deref() == Some("fav");
            ui.clip_detail_idx = None;
            ui.clip_scroll = 0;
        }
        UiAction::BeginAddHubCategory => {
            ui.hub_adding_cat = true;
            ui.hub_new_cat_name.clear();
            ui.hub_searching = false;
            if !config.click_through || config.click_through_keyboard {
                host.request_keyboard_focus();
            }
        }
        UiAction::ToggleClipPause => {
            let next = !clipboard.is_paused();
            clipboard.set_paused(next);
            data.hub.clipboard_paused = next;
            ui.show_toast(if next { "已暂停记录剪贴板" } else { "已恢复记录剪贴板" });
        }
        UiAction::SelectClipDetail(idx) => {
            ui.clip_detail_idx = idx;
        }
        UiAction::ToggleHubSearch => {
            ui.hub_searching = !ui.hub_searching;
            if ui.hub_searching && (!config.click_through || config.click_through_keyboard) {
                host.request_keyboard_focus();
            }
            if !ui.hub_searching {
                ui.hub_query.clear();
            }
            ui.clip_detail_idx = None;
            ui.clip_scroll = 0;
        }
        UiAction::FocusHubSearch => {
            ui.hub_searching = true;
            ui.hub_adding_cat = false;
            if !config.click_through || config.click_through_keyboard {
                host.request_keyboard_focus();
            }
        }
        UiAction::ClearHubSearch => {
            ui.hub_query.clear();
            ui.hub_searching = false;
            ui.clip_scroll = 0;
            ui.file_scroll = 0;
        }
        UiAction::PasteClip(idx) => {
            ui.hub_selected_clips.clear();
            if let Some(id) = data.hub.clips.get(idx).map(|c| c.id) {
                let ok = if config.clipboard_auto_paste {
                    clipboard.paste_back(idx)
                } else {
                    clipboard.copy_back(idx)
                };
                if ok {
                    let msg = if config.clipboard_auto_paste { "已粘贴" } else { "已复制" };
                    ui.flash_clip(id, msg);
                }
            }
        }
        UiAction::PasteClipPlain(idx) => {
            if let Some(clip) = data.hub.clips.get(idx) {
                let id = clip.id;
                let text = clip.full_text.clone();
                if clipboard.paste_text_direct(&text, config.clipboard_auto_paste) {
                    ui.flash_clip(id, "已粘贴纯文本");
                }
            }
        }
        UiAction::PasteClipColorRgb(idx) => {
            if let Some(clip) = data.hub.clips.get(idx) {
                let id = clip.id;
                if let Some(txt) = glint_ui::views::hub::color_paste_text(clip, false) {
                    if clipboard.paste_text_direct(&txt, config.clipboard_auto_paste) {
                        ui.flash_clip(id, "已粘贴 RGB");
                    }
                }
            }
        }
        UiAction::PasteClipColorHsl(idx) => {
            if let Some(clip) = data.hub.clips.get(idx) {
                let id = clip.id;
                if let Some(txt) = glint_ui::views::hub::color_paste_text(clip, true) {
                    if clipboard.paste_text_direct(&txt, config.clipboard_auto_paste) {
                        ui.flash_clip(id, "已粘贴 HSL");
                    }
                }
            }
        }
        UiAction::OpenClipUrl(idx) => {
            if let Some(clip) = data.hub.clips.get(idx) {
                open_url_in_browser(&clip.full_text);
                ui.show_toast("已在浏览器打开链接");
            }
        }
        UiAction::SaveClipToFile(idx) => {
            if let Some(clip) = data.hub.clips.get(idx) {
                let id = clip.id;
                let save_dir = localsend.save_dir();
                if let Some(path) = clipboard.save_clip_to_file(id, &save_dir) {
                    let next_id = data.hub.files.iter().map(|f| f.id).max().unwrap_or(0) + 1;
                    let sf = StagedFile::from_path(
                        next_id,
                        path,
                        data.clock_date.clone(),
                        Some("来自剪贴板".into()),
                    );
                    data.hub.files.retain(|f| f.path != sf.path);
                    data.hub.files.insert(0, sf);
                    data.hub.files.truncate(60);
                    clipboard.save_to_disk(shelf_path, &data.hub.files);
                    ui.show_toast("已存为文件，放入文件栏");
                }
            }
        }
        UiAction::ToggleSelectClip(clip_id) => {
            if let Some(pos) = ui.hub_selected_clips.iter().position(|&x| x == clip_id) {
                ui.hub_selected_clips.remove(pos);
            } else {
                ui.hub_selected_clips.push(clip_id);
            }
        }
        UiAction::ClearClipSelection => {
            ui.hub_selected_clips.clear();
        }
        UiAction::MergePasteSelected => {
            let ids = std::mem::take(&mut ui.hub_selected_clips);
            if clipboard.paste_merged_by_ids(&ids, config.clipboard_auto_paste) {
                if let Some(&first) = ids.first() {
                    ui.flash_clip(first, "已合并粘贴");
                }
                ui.show_toast(format!("已合并粘贴 {} 条内容", ids.len()));
            }
        }
        UiAction::StartSequentialPaste => {
            let ids = std::mem::take(&mut ui.hub_selected_clips);
            if !ids.is_empty() {
                if let Some(idx) = clipboard.index_of_id(ids[0]) {
                    clipboard.copy_back(idx);
                }
                ui.hub_paste_queue = Some((ids, 0));
                ui.show_toast("依次粘贴已就绪");
            }
        }
        UiAction::StepSequentialPaste => {
            if let Some((ids, at)) = ui.hub_paste_queue.clone() {
                if let Some(&cur_id) = ids.get(at) {
                    if let Some(idx) = clipboard.index_of_id(cur_id) {
                        if config.clipboard_auto_paste {
                            clipboard.paste_back(idx);
                        } else {
                            clipboard.copy_back(idx);
                        }
                        ui.flash_clip(cur_id, "已粘贴");
                    }
                    let next_at = at + 1;
                    if next_at >= ids.len() {
                        ui.hub_paste_queue = None;
                        ui.show_toast("队列已全部粘贴完成");
                    } else {
                        ui.hub_paste_queue = Some((ids, next_at));
                    }
                }
            }
        }
        UiAction::StopSequentialPaste => {
            ui.hub_paste_queue = None;
        }
        UiAction::PinSelectedClips => {
            let ids = std::mem::take(&mut ui.hub_selected_clips);
            if clipboard.assign_category_by_ids(&ids, "fav") {
                data.hub.clips = clipboard.items().to_vec();
                clipboard.save_to_disk(shelf_path, &data.hub.files);
                ui.show_toast("已加入常用");
            }
        }
        UiAction::DeleteSelectedClips => {
            let ids = std::mem::take(&mut ui.hub_selected_clips);
            if clipboard.remove_by_ids(&ids) {
                data.hub.clips = clipboard.items().to_vec();
                clipboard.save_to_disk(shelf_path, &data.hub.files);
            }
        }
        UiAction::CopyClip(idx) => {
            if let Some(id) = data.hub.clips.get(idx).map(|c| c.id) {
                if clipboard.copy_back(idx) {
                    ui.flash_clip(id, "已复制");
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
            ui.hub_selected_clips.clear();
            ui.clip_detail_idx = None;
            clipboard.save_to_disk(shelf_path, &data.hub.files);
        }
        UiAction::ToggleLocalSend => {
            let next = !localsend.is_active();
            localsend.configure(&config.localsend_name, &config.localsend_folder);
            localsend.set_active(next);
            data.hub.localsend_active = localsend.is_active();
            data.hub.localsend_searching = localsend.is_searching();
            data.hub.localsend_alias = localsend.alias();
            data.hub.localsend_port = localsend.port();
            data.hub.localsend_error = localsend.error();
            data.hub.localsend_peers = localsend.peers();
            data.hub.active_transfer = localsend.active_transfer();
            data.hub.incoming_offer = localsend.incoming_offer();
            if !data.hub.localsend_error.is_empty() {
                ui.show_toast(data.hub.localsend_error.clone());
            }
        }
        UiAction::FindLocalSendPeers => {
            localsend.find_peers();
            data.hub.localsend_searching = localsend.is_searching();
            ui.show_toast("正在局域网广播查找设备…");
        }
        UiAction::AcceptLocalSendOffer => {
            localsend.accept_incoming();
            data.hub.incoming_offer = None;
            data.hub.active_transfer = localsend.active_transfer();
        }
        UiAction::RefuseLocalSendOffer => {
            localsend.refuse_incoming();
            data.hub.incoming_offer = None;
            data.hub.active_transfer = localsend.active_transfer();
        }
        UiAction::CancelLocalSendTransfer => {
            localsend.cancel_transfer();
            ui.show_toast("正在取消传输");
        }
        UiAction::ClickLocalSendPeer(peer_idx) => {
            if let Some(peer) = data.hub.localsend_peers.get(peer_idx).cloned() {
                if !ui.hub_selected_clips.is_empty() {
                    let ids = std::mem::take(&mut ui.hub_selected_clips);
                    let payloads = clipboard.export_for_localsend(&ids);
                    let items = build_clip_items(&payloads);
                    match localsend.send_items_to_peer(&peer.fingerprint, items) {
                        Ok(()) => {
                            data.hub.active_transfer = localsend.active_transfer();
                            ui.show_toast(format!("发给 {}，等待对方接受", peer.alias));
                        }
                        Err(msg) => ui.show_toast(msg),
                    }
                } else {
                    ui.show_toast("把条目或文件拖到设备上，或先 Ctrl 选中再点设备");
                }
            }
        }
        UiAction::OpenStagedFile(idx) => {
            if let Some(f) = data.hub.files.get(idx) {
                LocalSendDiscovery::open_file(&f.path);
            }
        }
        UiAction::RevealStagedFile(idx) => {
            if let Some(f) = data.hub.files.get(idx) {
                if !f.missing {
                    LocalSendDiscovery::reveal_in_explorer(&f.path);
                }
            }
        }
        UiAction::PasteStagedFile(idx) => {
            if let Some(f) = data.hub.files.get(idx) {
                if f.missing {
                    ui.show_toast("这个文件已经不在原来的位置了");
                } else if clipboard.paste_files_hdrop(&[f.path.clone()], config.clipboard_auto_paste) {
                    ui.flash_file(f.id, if config.clipboard_auto_paste { "已粘贴" } else { "已复制" });
                }
            }
        }
        UiAction::RemoveStagedFile(idx) => {
            if idx < data.hub.files.len() {
                data.hub.files.remove(idx);
                clipboard.save_to_disk(shelf_path, &data.hub.files);
            }
        }
        UiAction::ClearStagedFiles => {
            data.hub.files.clear();
            ui.file_scroll = 0;
            clipboard.save_to_disk(shelf_path, &data.hub.files);
        }
        UiAction::CleanMissingFiles => {
            data.hub.files.retain(|f| !f.missing);
            clipboard.save_to_disk(shelf_path, &data.hub.files);
            ui.show_toast("已清理失效文件");
        }
        UiAction::SendFileToPeer(idx) => {
            if let Some(f) = data.hub.files.get(idx) {
                if localsend.send_file_to_first_peer(f.path.clone()) {
                    data.hub.active_transfer = localsend.active_transfer();
                    ui.show_toast(format!("正在发送 {}", f.name));
                } else {
                    ui.show_toast("未发现局域网 LocalSend 设备");
                }
            }
        }

        // Shared per-ending inbox: old turns cannot acknowledge later ones.
        UiAction::SetAgentFilter(f) => {
            ui.agent_filter = f; ui.agent_recent_page = 0; ui.agent_scroll = 0.0;
            ui.agent_page_fade.snap(if state.animations_enabled {0.0} else {1.0}); ui.agent_page_fade.set(1.0,state.animations_enabled,0.18);
        }
        UiAction::ToggleAgentProvider(p) => {
            ui.agent_provider_filter = None;
            if !ui.agent_hidden_sources.remove(&p) { ui.agent_hidden_sources.insert(p); }
            ui.agent_recent_page = 0; ui.agent_scroll = 0.0;
        }
        UiAction::MarkAllAgentsRead => {
            for row in glint_core::agent_tasks::project(&data.agents,&Default::default()) { data.agents.inbox.mark_row(&row); }
            ui.show_toast("已全部标记为已读");
        }
        UiAction::AgentPrevPage => {
            ui.agent_recent_page = ui.agent_recent_page.saturating_sub(1);
            ui.agent_page_fade.snap(if state.animations_enabled {0.0} else {1.0}); ui.agent_page_fade.set(1.0,state.animations_enabled,0.18);
        }
        UiAction::AgentNextPage => {
            ui.agent_recent_page = ui.agent_recent_page.saturating_add(1);
            ui.agent_page_fade.snap(if state.animations_enabled {0.0} else {1.0}); ui.agent_page_fade.set(1.0,state.animations_enabled,0.18);
        }
        UiAction::ActivateAgentWindow(idx) => {
            let row = glint_core::agent_tasks::project(&data.agents, &Default::default()).into_iter().find(|r|r.navigation == idx);
            if let Some(row) = row {
                data.agents.inbox.mark_row(&row);
                let s = &row.session;
                if (s.provider==glint_core::AgentProvider::Codex&&glint_platform::controls::open_codex_thread(&s.id))||activate_agent_window(s.provider, &s.directory) { state.set_expanded(false); }
                else if let Some(cmd) = glint_core::agent_tasks::resume_command(s.provider, &s.id) {
                    write_clipboard_text(&cmd); ui.show_toast("未找到窗口，已复制恢复命令");
                } else { ui.show_toast("未找到对应窗口，请在原工具中打开会话"); }
            }
        }
        UiAction::CopyAgentResume(idx) => {
            if let Some(s) = data.agents.sessions.get(idx) {
                if let Some(cmd) = glint_core::agent_tasks::resume_command(s.provider, &s.id) {
                    write_clipboard_text(&cmd); ui.show_toast("已复制恢复命令");
                } else { ui.show_toast("此记录没有可恢复的会话编号"); }
            }
        }

        // Music (shared between Control Center embedded card & Music page — routed strictly to music SMTC session)
        UiAction::OpenMediaSources=>{}, // Display-specific popup is handled by Panel.
        UiAction::MediaSource(forward)=>{if let Some(id)=audio.cycle_music_source(forward){config.music.preferred_source=id;let _=config.save(config_path);}},
        UiAction::MediaSeek(seconds)=>audio.media_seek(seconds),
        UiAction::AdjustVolume(delta)=>{let (volume,_)=audio.get_volume();audio.set_volume((volume as i32+delta).clamp(0,100) as u8);},
        UiAction::MediaPrev => audio.media_prev(),
        UiAction::MediaPlayPause => audio.media_play_pause(),
        UiAction::MediaNext => audio.media_next(),
        UiAction::MediaRepeat => audio.media_cycle_mode(),
        UiAction::MediaLike => {}, // No synthetic "liked" state for players without that capability.
        UiAction::OpenMusicPlayer => audio.open_active_player(),
    }
}

#[cfg(test)]
mod usage_refresh_tests {
    use super::*;
    #[test]
    fn click_signals_immediately_and_only_one_worker_is_started() {
        let mut state=UsageRefreshState::default();
        assert!(state.request(GlintConfig::default()));
        assert!(state.syncing);
        assert!(!state.request(GlintConfig::default()));
    }
    #[test]
    fn repeated_clicks_coalesce_and_obsolete_result_cannot_override_latest() {
        let mut state=UsageRefreshState::default();
        state.request(GlintConfig::default());
        let mut second=GlintConfig::default();second.language="second".into();state.request(second);
        let mut latest=GlintConfig::default();latest.language="latest".into();state.request(latest);
        let next=state.finish(Some(UsageSnapshot::default())).unwrap();
        assert_eq!(next.language,"latest");assert!(state.syncing);assert!(state.snapshot.is_some());
        let result=UsageSnapshot{total_today_tokens:42,first_read_ended:true,..Default::default()};
        assert!(state.finish(Some(result)).is_none());assert!(!state.syncing);
        assert_eq!(state.snapshot.as_ref().unwrap().total_today_tokens,42);
    }
    #[test]
    fn failed_attempt_ends_spinner_without_clearing_previous_reading() {
        let mut state=UsageRefreshState::default();state.snapshot=Some(UsageSnapshot{total_today_tokens:42,..Default::default()});
        state.request(GlintConfig::default());state.finish(None);
        assert!(!state.syncing);assert!(state.first_read_ended);assert_eq!(state.snapshot.unwrap().total_today_tokens,42);
    }
}

#[cfg(test)]mod agent_refresh_tests {
 use super::*;
 #[test]fn scans_coalesce_and_do_not_publish_disabled_sources(){let mut s=AgentRefreshState::default();let cfg=GlintConfig::default();assert!(s.request(cfg.clone()));let mut next=cfg.clone();next.agent_watch_dsh=false;assert!(!s.request(next.clone()));assert!(s.finish(&cfg,Some(AgentSnapshot::default())).is_some());assert!(s.snapshot.is_none());assert!(s.syncing);assert!(s.finish(&next,Some(AgentSnapshot::default())).is_none());assert!(s.snapshot.is_some());assert!(!s.syncing);}
}
