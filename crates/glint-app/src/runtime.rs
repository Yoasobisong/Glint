//! One UI thread, independent windows per display, one set of shared device backends.
//! Automatic display/profile overrides are views, never snapshots restored over settings.
use super::*;
use glint_core::profiles::DisplayResolution;
use glint_platform::dpi::DisplayInfo;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

fn compact_offer_pending(state:&IslandState,data:&AppSnapshot,cfg:&GlintConfig)->bool {
    !state.expanded && !state.line_mode && cfg.compact_show_transfer && data.hub.incoming_offer.is_some()
}
fn content_hover(state:&mut IslandState,data:&AppSnapshot,cfg:&GlintConfig,over:bool) {
    // Keep incoming-offer buttons usable even with zero-delay hover expansion.
    let auto=state.hover_to_expand;
    if compact_offer_pending(state,data,cfg){state.hover_to_expand=false;}
    state.set_hovered(over);state.hover_to_expand=auto;
}
fn pointer_content_over(state:&IslandState,data:&AppSnapshot,cfg:&GlintConfig,ui:&UiViewState,x:f32,y:f32,inside:bool)->bool {
    if !inside||ui.move_armed||ui.hover_reentry{return false;}
    // Orbs receive clicks, but never start hover expansion. Give their live hit area
    // priority over the island/grips during entrance and collapse animations too.
    // Once opened by a click, hovering the orb keeps the existing panel open.
    if glint_ui::orb_at_point(state,data,cfg,ui,x,y).is_some(){return state.expanded;}
    collapsed_resize_edge(state,cfg,x,y)==ResizeEdge::NONE
}
fn begin_orb_press(state:&IslandState,data:&AppSnapshot,cfg:&GlintConfig,ui:&mut UiViewState,x:f32,y:f32)->bool {
    let Some(key)=glint_ui::orb_at_point(state,data,cfg,ui,x,y)else{return false;};
    ui.pointer_held=true;ui.pressed_action=Some(UiAction::BounceAgentOrb);ui.agent_dock.press(Some(key));true
}

fn demo_orb(id: &str, provider: glint_core::AgentProvider, phase: glint_core::AgentPhase) -> glint_core::AgentSession {
    glint_core::AgentSession {
        key: format!("demo:{id}"),
        id: format!("demo-{id}"),
        provider,
        phase,
        title: phase.label().into(),
        ..Default::default()
    }
}
fn demo_dock_sessions(mode: u8, elapsed_sec: f32) -> Vec<glint_core::AgentSession> {
    use glint_core::{AgentPhase as P, AgentProvider as A};
    let group = match mode {
        1 => ((elapsed_sec / 3.2).floor() as usize) % 3,
        2 => 0,
        3 => 1,
        4 => 2,
        _ => return Vec::new(),
    };
    match group {
        0 => vec![
            demo_orb("thinking", A::Codex, P::Thinking),
            demo_orb("tool", A::Claude, P::Tool),
            demo_orb("replying", A::Antigravity, P::Replying),
        ],
        1 => vec![
            demo_orb("approval", A::Codex, P::Approval),
            demo_orb("waiting", A::Claude, P::WaitingInput),
        ],
        _ => vec![
            demo_orb("done", A::Codex, P::Done),
            demo_orb("failed", A::Claude, P::Failed),
            demo_orb("interrupted", A::Dsh, P::Interrupted),
        ],
    }
}

struct Services {
    controller:WindowHost,
    tray:TrayIcon,
    source:GlintConfig,
    config_path:std::path::PathBuf,
    shelf_path:std::path::PathBuf,
    audio:AudioBackend,
    controls:SystemControls,
    monitor:HardwareMonitor,
    clipboard:ClipboardHistory,
    localsend:LocalSendDiscovery,
    quick_search:glint_platform::QuickSearchHost,
    themes:glint_platform::settings_files::ThemeFolder,
    data:AppSnapshot,
    settings:Option<SettingsWindow>,
    settings_profile:Option<u64>,
    settings_tracks_current:bool,
    popup:Option<ControlPopupWindow>,
    last_popup_refresh:Instant,
    agents_bg:Arc<Mutex<AgentRefreshState>>,
    usage_bg:Arc<Mutex<UsageRefreshState>>,
    agent_dock:glint_core::agent_tasks::AgentDockLedger,
    agent_demo_mode:u8,
    agent_demo_started:Instant,
    last_agent_clock:u64,
    agent_projection_dirty:bool,
    hotkey_problems:Vec<(HotkeyKind,String)>,
    recording:bool,
    reload:bool,
    settings_changed:bool,
    shared_dirty:bool,
    user_hidden:bool,
    running:bool,
    revision:u64,
    system_motion:bool,
}
struct Panel {
    display:DisplayInfo,
    resolution:DisplayResolution,
    host:WindowHost,
    renderer:RenderContext,
    config:GlintConfig,
    state:IslandState,
    ui:UiViewState,
    dirty:bool,
    animating:bool,
    was_expanded:bool,
    hidden:bool,
    behavior:u8,
    line_override:bool,
    auto_avoiding:bool,
    avoid_held:bool,
    drag_hold:bool,
    keyboard_open:bool,
    applied_revision:u64,
    last_tick:Instant,
    last_policy:Instant,
    last_orb_frame:Instant,
    last_monitor_frame:Instant,
    last_music_frame:Instant,
    last_compact_music_text:Option<String>,
    last_wave_frame:Instant,
    last_usage_frame:Instant,
    monitor_linger:glint_core::monitor_linger::MonitorLinger,
    startup:glint_core::startup::Startup,
    process_location:Option<glint_platform::monitor::location::LocationTask>,
}

impl Services {
    fn next_profile(&mut self) {
        let mut source=self.source.clone();
        if source.activate_next_profile()&&source.save(&self.config_path).is_ok(){self.reload=true;}
    }
    fn new()->windows::core::Result<Self> {
        let config_path=GlintConfig::default_path();let mut source=GlintConfig::load_or_default(&config_path);
        let mut themes=glint_platform::settings_files::ThemeFolder::default();themes.refresh(&mut source,true);
        // A stable, invisible owner for the tray, hotkeys and Settings notifications.
        // It has no renderer or capture and is not one of the user's monitor islands.
        let controller=WindowHost::create(64.0,32.0,0.0)?;controller.set_visible(false);
        let mut tray=TrayIcon::new(controller.hwnd(),&source.language);tray.set_visible(source.show_tray_icon);
        let hotkey_problems=glint_platform::hotkey::register_configured_hotkeys(controller.hwnd(),&source);
        let mut clipboard=ClipboardHistory::default();let shelf_path=GlintConfig::shelf_path();
        let files=clipboard.load_from_disk(&shelf_path);
        let mut localsend=LocalSendDiscovery::default();
        localsend.configure(&source.localsend_name,&source.localsend_folder);
        if source.localsend_auto_start{localsend.set_active(true);}
        let mut quick_search=glint_platform::QuickSearchHost::new(source.basic.quick_search_include_hdd);
        quick_search.sync_config(source.basic.quick_search_include_hdd,source.basic.quick_search_show_hidden,source.basic.quick_search_limit as usize);
        let mut audio=AudioBackend::new();let mut controls=SystemControls::with_device_prefs(&source.device_prefs);
        let mut monitor=HardwareMonitor::new();
        if source.page_is_visible(PageKind::Monitor) {
            monitor.request(glint_ui::views::monitor::warm_request(&source));
        }
        let mut data=AppSnapshot{clock_hhmm:local_clock_hhmm(),clock_hhmmss:local_clock_hhmmss(),
            clock_date:glint_platform::hotkey::local_clock_date(&source.language),..Default::default()};
        data.hub.clips=clipboard.items().to_vec();data.hub.categories=clipboard.categories().to_vec();
        data.hub.clipboard_paused=clipboard.is_paused();data.hub.files=files;
        data.hub.localsend_active=localsend.is_active();data.hub.localsend_searching=localsend.is_searching();
        data.hub.localsend_alias=localsend.alias();data.hub.localsend_port=localsend.port();
        data.hub.localsend_error=localsend.error();data.hub.localsend_peers=localsend.peers();
        refresh_controls_snapshot(&mut audio,&mut controls,&mut data);
        data.agents.reading=true; data.agents.dock=Some(vec![]);
        data.usage.syncing = true;
        data.usage.sync_cycle_start = Some(Instant::now());
        data.usage.sync_interval_sec = source.usage_settings.refresh_seconds.clamp(30, 86_400);
        let agents_bg=Arc::new(Mutex::new(AgentRefreshState::default()));let usage_bg=Arc::new(Mutex::new(UsageRefreshState::default()));
        spawn_bg_scan(Arc::clone(&agents_bg),Arc::clone(&usage_bg),source.clone(),true);
        Ok(Self{controller,tray,source,config_path,shelf_path,audio,controls,monitor,clipboard,localsend,quick_search,themes,data,
            settings:None,settings_profile:None,settings_tracks_current:true,popup:None,last_popup_refresh:Instant::now(),agents_bg,usage_bg,agent_dock:Default::default(),agent_demo_mode:0,agent_demo_started:Instant::now(),last_agent_clock:0,agent_projection_dirty:true,hotkey_problems,recording:false,
            reload:false,settings_changed:false,shared_dirty:true,user_hidden:false,running:true,revision:1,system_motion:glint_platform::motion::system_motion_enabled()})
    }
    fn bind_new_settings(&mut self,profile:Option<u64>) {
        self.settings_profile=profile;self.settings_tracks_current=profile==self.source.basic.current_profile;
        if let Some(window)=self.settings.as_ref(){window.set_event_owner(self.controller.hwnd());window.set_hotkey_problems(&self.hotkey_problems);window.set_theme_errors(&self.themes.errors);window.update_music_sources(&self.data.audio.media.sources);}
    }
    fn open_settings(&mut self,panel:Option<&Panel>) {
        if let Some(window)=self.settings.as_ref(){if panel.is_some_and(|p|p.state.current_page==PageKind::Agents){window.show_page(9);}window.activate();return;}
        let cfg=panel.map(|p|p.config.clone()).unwrap_or_else(||self.source.clone());
        let owner=panel.map_or(self.controller.hwnd(),|p|p.host.hwnd());
        self.settings=SettingsWindow::open_with_controls(owner,&cfg,&self.data.controls).ok();
        if panel.is_some_and(|p|p.state.current_page==PageKind::Agents){if let Some(window)=self.settings.as_ref(){window.show_page(9);}}
        self.bind_new_settings(cfg.runtime_scope.as_ref().and_then(|s|s.profile_id).or(cfg.basic.current_profile));
    }
    fn reload_source(&mut self) {
        let previous=self.source.basic.current_profile;
        let requested=if self.settings_changed{self.settings.as_ref().and_then(|w|w.editing_profile())}else{None};
        self.source=GlintConfig::load_or_default(&self.config_path);self.themes.refresh(&mut self.source,false);
        if let Some(profile)=requested{self.settings_profile=Some(profile);self.settings_tracks_current=Some(profile)==self.source.basic.current_profile;}
        else if self.settings_tracks_current&&previous!=self.source.basic.current_profile{self.settings_profile=self.source.basic.current_profile;}
        if self.settings_profile.is_some_and(|id|!self.source.basic.profiles.iter().any(|p|p.id==id)){self.settings_profile=self.source.basic.current_profile;self.settings_tracks_current=true;}
        self.controls.set_device_prefs(&self.source.device_prefs);self.tray.set_locale(&self.source.language);self.tray.set_visible(self.source.show_tray_icon);
        if !self.recording{self.hotkey_problems=glint_platform::hotkey::register_configured_hotkeys(self.controller.hwnd(),&self.source);}
        if let Some(window)=self.settings.as_ref(){let cfg=self.source.for_display(DisplayResolution{shown:true,profile_id:self.settings_profile,holding_rule:None});
            window.reload_config(&cfg);window.set_hotkey_problems(&self.hotkey_problems);window.set_theme_errors(&self.themes.errors);}
        self.localsend.configure(&self.source.localsend_name,&self.source.localsend_folder);
        self.quick_search.sync_config(self.source.basic.quick_search_include_hdd,self.source.basic.quick_search_show_hidden,self.source.basic.quick_search_limit as usize);
        if self.source.localsend_auto_start&&!self.localsend.is_active(){self.localsend.set_active(true);}
        self.data.hub.localsend_active=self.localsend.is_active();
        self.data.hub.localsend_alias=self.localsend.alias();
        self.data.hub.localsend_port=self.localsend.port();
        self.data.hub.localsend_error=self.localsend.error();
        self.data.usage.sync_interval_sec = self.source.usage_settings.refresh_seconds.clamp(30, 86_400);
        self.data.usage.sync_cycle_start = Some(Instant::now());
        self.reload=false;self.settings_changed=false;self.shared_dirty=true;self.agent_projection_dirty=true;self.revision=self.revision.wrapping_add(1);
        spawn_bg_scan(Arc::clone(&self.agents_bg),Arc::clone(&self.usage_bg),self.source.clone(),true);
    }
}

impl Panel {
    fn new(display:&DisplayInfo,resolution:DisplayResolution,source:&GlintConfig,revision:u64)->windows::core::Result<Self> {
        let config=source.for_display(resolution);
        let mut host=WindowHost::create(IslandState::MAX_CANVAS_WIDTH,IslandState::MAX_CANVAS_HEIGHT,config.effective_top_margin())?;
        host.set_display(Some(display.id.clone()));
        let (w,h)=host.pixel_size();let mut renderer=RenderContext::new(host.hwnd(),w,h,host.render_dpi())?;
        let mut state=IslandState::new(config.theme,config.expanded_refraction,config.music_page_enabled);
        state.switch_page(config.preferred_open_page(config.default_page()),false);
        apply_window_settings(&config,&mut host,&mut renderer,&mut state,0)?;
        let ui=UiViewState{process_sort:config.default_process_sort(),..Default::default()};
        Ok(Self{display:display.clone(),resolution,host,renderer,config,state,ui,dirty:true,animating:true,was_expanded:false,hidden:false,
            behavior:0,line_override:false,auto_avoiding:false,avoid_held:false,drag_hold:false,keyboard_open:false,applied_revision:revision,last_tick:Instant::now(),
            last_policy:Instant::now()-Duration::from_secs(1),last_orb_frame:Instant::now(),last_monitor_frame:Instant::now(),last_music_frame:Instant::now(),last_compact_music_text:None,last_wave_frame:Instant::now(),last_usage_frame:Instant::now(),
            monitor_linger:glint_core::monitor_linger::MonitorLinger::default(),startup:Default::default(),process_location:None})
    }
    fn sync(&mut self,display:&DisplayInfo,resolution:DisplayResolution,source:&GlintConfig,geometry_changed:bool,revision:u64) {
        if !geometry_changed && resolution==self.resolution && revision==self.applied_revision {return;}
        self.applied_revision=revision;
        let new=source.for_display(resolution);
        let changed=serde_json::to_value(&new).ok()!=serde_json::to_value(&self.config).ok();
        self.display=display.clone();self.resolution=resolution;
        if changed||geometry_changed {
            let profile_changed=self.config.runtime_scope.as_ref().and_then(|s|s.profile_id)!=resolution.profile_id;
            // External settings win over a stale in-flight pointer gesture.
            self.ui.collapsed_drag=None;self.ui.move_armed=false;self.ui.resizing_panel=None;
            self.ui.dragging_slider=None;self.ui.pointer_held=false;self.ui.pressed_action=None;
            self.ui.music_gesture_start=None;self.ui.music_seek_seconds=None;
            self.ui.music_seek_identity=None;
            self.state.set_drag_suspended(false);self.host.release_pointer_capture();
            if self.config.monitor_options.gpu_key!=new.monitor_options.gpu_key{self.ui.selected_gpu_key=None;self.ui.selected_gpu_override=false;}
            self.config=new;
            if profile_changed {self.monitor_linger.clear();self.state.set_expanded(false);self.keyboard_open=false;self.ui.resizing_panel=None;self.ui.dragging_slider=None;self.ui.pointer_held=false;self.host.release_pointer_capture();}
            if geometry_changed{self.host.refresh_monitor_placement();}
            if let Err(error)=apply_window_settings(&self.config,&mut self.host,&mut self.renderer,&mut self.state,self.behavior){log_line(&format!("Apply display settings failed: {error}"));}
            self.ui.process_sort=self.config.default_process_sort();self.dirty=true;
        } else { // The source snapshot advances even if this display's visible values did not.
            self.config.runtime_scope=new.runtime_scope;
        }
    }
    fn save(&mut self,app:&mut Services) {
        self.config.normalize_limits();match self.config.save(&app.config_path){Ok(())=>app.reload=true,Err(_)=>self.ui.show_toast("修改暂未保存，已保留当前画面")};self.dirty=true;
    }
    fn open_control_popup(&mut self, tag: PopupKindTag, app: &mut Services) {
        if app.popup.as_ref().is_some_and(|p| p.kind_tag() == tag) {
            app.popup = None;
            return;
        }
        app.popup = None;
        let (ox, oy) = self.host.screen_origin();
        let s = self.host.ui_scale();
        let dpi = self.host.render_dpi() as f32;
        let vis = self.host.visible_screen_rect();
        let console_rect = windows::Win32::Foundation::RECT {
            left: vis.left,
            top: vis.top,
            right: vis.right,
            bottom: vis.bottom,
        };
        let m = self.host.monitor();
        let work_rect = windows::Win32::Foundation::RECT {
            left: m.work_left,
            top: m.work_top,
            right: m.work_right,
            bottom: m.work_bottom,
        };
        let is_light = self.state.theme.is_light();
        let is_glass = self.state.theme.is_glass();
        let tile_to_screen = |tile: Option<glint_ui::RectDip>| -> windows::Win32::Foundation::RECT {
            tile.map(|r| windows::Win32::Foundation::RECT {
                left: ox + (r.x * s).round() as i32,
                top: oy + (r.y * s).round() as i32,
                right: ox + ((r.x + r.w) * s).round() as i32,
                bottom: oy + ((r.y + r.h) * s).round() as i32,
            })
            .unwrap_or(console_rect)
        };
        let (kind, source_rect) = match tag {
            PopupKindTag::Sound => {
                let details = app.audio.list_audio_details();
                let tile = control_tile_rect(&self.state, &self.config, glint_core::ControlTileKind::Music);
                (ControlPopupKind::SoundPanel(details), tile_to_screen(tile))
            }
            PopupKindTag::ScreenTimeout => {
                let cur = app.controls.screen_timeout_seconds();
                let tile = control_tile_rect(
                    &self.state,
                    &self.config,
                    glint_core::ControlTileKind::ScreenTimeout,
                );
                (
                    ControlPopupKind::ScreenTimeoutMenu { current_seconds: cur },
                    tile_to_screen(tile),
                )
            }
        };
        app.popup = ControlPopupWindow::open_second_layer(
            kind,
            console_rect,
            source_rect,
            work_rect,
            dpi,
            is_light,
            is_glass,
            self.state.animations_enabled,
            &self.config.ui_font,
        )
        .ok();
        app.last_popup_refresh = Instant::now();
    }

    fn action(&mut self,act:UiAction,app:&mut Services) {
        if let UiAction::OpenProcessFolder(pid)=act {
            if self.process_location.is_none(){
                let result=self.ui.selected_proc_entry.as_ref()
                    .filter(|p|p.pid==pid&&self.ui.selected_proc_created==Some(p.created_at))
                    .ok_or_else(||"所选进程已变化，请重新选择".to_string())
                    .and_then(|p|HardwareMonitor::open_process_location(&p.exe_path));
                match result {Ok(task)=>self.process_location=Some(task),Err(e)=>self.ui.show_toast(e)}
            }
            self.dirty=true;return;
        }
        if act==UiAction::OpenSettings {app.popup=None;app.open_settings(Some(self));self.dirty=true;return;}
        if act==UiAction::OpenMediaSources {
            if let Some(id)=glint_platform::audio::show_music_sources(self.host.hwnd(),&app.data.audio.media.sources,&self.config.music.preferred_source,self.config.language=="en-US"){
                app.audio.select_music_source(&id);self.config.music.preferred_source=id;self.save(app);
            }
            self.dirty=true;return;
        }
        if act==UiAction::OpenAudioOutputSettings {self.open_control_popup(PopupKindTag::Sound,app);self.dirty=true;return;}
        if act==UiAction::CycleScreenTimeout {self.open_control_popup(PopupKindTag::ScreenTimeout,app);self.dirty=true;return;}
        if matches!(act,UiAction::Collapse|UiAction::SwitchPage(_)) {app.popup=None;self.ui.confirm_kill_pid=None;self.ui.music_gesture_start=None;self.ui.music_seek_seconds=None;self.ui.music_seek_identity=None;}
        let before=serde_json::to_value(&self.config).ok();let had_settings=app.settings.is_some();
        apply_action(act,&mut self.state,&mut self.ui,&mut self.config,&app.config_path,&app.shelf_path,&mut self.host,
            &mut app.audio,&mut app.controls,&mut app.clipboard,&mut app.localsend,&mut app.data,&mut app.settings,&app.agents_bg,&app.usage_bg);
        if before!=serde_json::to_value(&self.config).ok(){app.reload=true;}
        if !had_settings&&app.settings.is_some(){app.bind_new_settings(self.resolution.profile_id);}
        self.dirty=true;app.shared_dirty=true;app.agent_projection_dirty=true;
    }
    fn hotkey(&mut self,kind:HotkeyKind,key:Option<u16>,app:&mut Services) {
        if app.recording{return;}
        if self.ui.collapsed_drag.is_some(){self.finish_collapsed_drag(true,app);}
        if self.ui.move_armed{self.end_move_mode();}
        let mut changed=false;
        match kind {
            HotkeyKind::Hide=>{app.user_hidden=!app.user_hidden;if app.user_hidden{self.state.set_expanded(false);}app.shared_dirty=true;},
            HotkeyKind::Expand=>{app.user_hidden=false;self.keyboard_open=!self.state.expanded;self.state.prepare_expansion_at(None,false);
                self.state.switch_page(self.config.preferred_open_page(self.state.current_page),false);self.state.set_expanded(!self.state.expanded);},
            HotkeyKind::CycleStyle=>{let next=match self.config.compact_style{CompactStyle::Notch=>CompactStyle::Capsule,CompactStyle::Capsule=>CompactStyle::Line,CompactStyle::Line=>CompactStyle::Notch};self.config.select_compact_style(next);changed=true;},
            HotkeyKind::LineStyle=>{self.config.select_compact_style(if self.config.compact_style==CompactStyle::Line{self.config.basic.shape_style}else{CompactStyle::Line});changed=true;},
            HotkeyKind::Move=>{if !self.state.expanded && let Some(key)=key {let across=matches!(self.config.collapsed_pref().edge,ScreenEdge::Left|ScreenEdge::Right);
                self.config.offset_x_dip+=if across{match key{0x26=>-24.0,0x28=>24.0,_=>0.0}}else{match key{0x25=>-24.0,0x27=>24.0,_=>0.0}};
                if self.config.compact_style==CompactStyle::Capsule{self.config.top_margin_dip+=match key{0x26=>-24.0,0x28=>24.0,_=>0.0};}changed=true;}},
            HotkeyKind::Resize=>{if let Some(key)=key{if self.state.expanded&&!self.config.lock_size {let (mut w,mut h)=self.config.page_size_pref(self.state.current_page);
                    match key{0x25=>w-=24.0,0x27=>w+=24.0,0x26=>h-=24.0,0x28=>h+=24.0,_=>{}}self.config.set_page_size(self.state.current_page,w,h);changed=true;}
                else if !self.state.expanded&&matches!(key,0x25|0x27){self.config.compact_auto_width=false;self.config.collapsed_width_dip+=if key==0x27{24.0}else{-24.0};changed=true;}}},
            HotkeyKind::ClickThrough=>{self.config.click_through=!self.config.click_through;changed=true;},
            HotkeyKind::OpenSettings=>{if let Some(window)=app.settings.take(){window.close();}else{app.open_settings(Some(self));}},
            HotkeyKind::Refresh=>spawn_bg_scan(Arc::clone(&app.agents_bg),Arc::clone(&app.usage_bg),app.source.clone(),true),
            HotkeyKind::NextProfile=>app.next_profile(),
            HotkeyKind::QuickSearch=>{if app.source.basic.quick_search_enabled { app.quick_search.toggle(); }},
            HotkeyKind::Avoid=>{},
            _=>{if let Some(index)=kind.page_index()&&let Some(page)=self.config.ordered_visible_pages().get(index).copied(){app.user_hidden=false;
                self.keyboard_open=!(self.state.expanded&&self.state.current_page==page);self.state.prepare_expansion_at(None,false);
                if !self.keyboard_open{self.state.set_expanded(false);}else{self.state.switch_page(page,false);self.state.set_expanded(true);}}},
        }
        if changed{self.save(app);}
        if self.keyboard_open&&(self.config.click_through_keyboard||self.state.current_page==PageKind::Hub){self.host.request_keyboard_focus();}self.dirty=true;
    }
    fn event(&mut self,event:PlatformEvent,app:&mut Services) {
        match event {
            PlatformEvent::Quit=>app.running=false,
            PlatformEvent::MouseMove{x_dip,y_dip}=>{
                self.ui.hovered_pt=Some((x_dip,y_dip));
                if self.ui.music_seek_seconds.is_some(){let g=glint_ui::views::music::geometry(compute_layout(&self.state,0).body,&self.config);
                    self.ui.music_seek_seconds=Some(((x_dip-g.seek.x)/g.seek.w).clamp(0.0,1.0) as f64*app.data.audio.media.duration_sec);self.dirty=true;}
                else if self.ui.collapsed_drag.is_some(){if let Some((x,y))=self.host.pointer_screen(){
                    let pref=self.ui.collapsed_drag.as_mut().unwrap().pref_at(x,y);self.preview_collapsed_geometry(&pref);}}
                else if let Some(resize)=self.ui.resizing_panel{if let Some((x,y))=self.host.pointer_screen(){let (w,h)=resize.size_at(x,y);self.state.set_page_size(resize.page,w,h,true);}self.dirty=true;}
                else if self.ui.dragging_slider.is_some(){if let Some(act)=hit_test_drag(&self.state,&self.config,&mut self.ui,x_dip,y_dip){self.action(act,app);}}
                else if let Some(drag)=self.ui.hub_drag.as_mut(){
                    drag.cur_x=x_dip;drag.cur_y=y_dip;
                    if !drag.active && ((x_dip-drag.start_x).hypot(y_dip-drag.start_y) >= 6.0) {
                        drag.active=true;
                        self.ui.pressed_action=None;
                    }
                    self.dirty=true;
                }
                else{let inside=glint_ui::hit_test_point_with_ui(&self.state,&app.data,&self.config,&self.ui,x_dip,y_dip);
                    if !inside{self.ui.hover_reentry=false;}
                    let over=pointer_content_over(&self.state,&app.data,&self.config,&self.ui,x_dip,y_dip,inside);if over{self.keyboard_open=false;}
                    if app.popup.is_none()&&self.state.hovered!=over&&(over||!self.ui.pointer_held){if over&&!self.state.expanded{self.prepare_hover(x_dip,y_dip);}content_hover(&mut self.state,&app.data,&self.config,over);}
                    self.dirty=true;}
            },
            PlatformEvent::MouseLeave=>{self.ui.hovered_pt=None;
                let over=self.host.cursor_dip().is_some_and(|(x,y)|{
                    let inside=glint_ui::hit_test_point_with_ui(&self.state,&app.data,&self.config,&self.ui,x,y);
                    pointer_content_over(&self.state,&app.data,&self.config,&self.ui,x,y,inside)
                });
                // Never collapse the island while a 2nd-layer iOS popup sheet (Sound / ScreenTimeout) is open!
                if !self.ui.pointer_held&&!over&&app.popup.is_none(){self.state.set_hovered(false);self.dirty=true;}},
            PlatformEvent::PointerCaptureLost=>{self.finish_collapsed_drag(true,app);
                self.ui.music_seek_identity=None;
                if finish_panel_resize(&mut self.state,&mut self.ui,&mut self.config,&app.config_path,true){app.reload=true;}
                self.ui.pointer_held=false;self.ui.music_gesture_start=None;self.ui.music_seek_seconds=None;self.ui.dragging_slider=None;self.ui.hub_drag=None;self.ui.pressed_action=None;self.dirty=true;},
            PlatformEvent::LeftDown{x_dip,y_dip}=>{
                if begin_orb_press(&self.state,&app.data,&self.config,&mut self.ui,x_dip,y_dip){self.dirty=true;return;}
                // Clicking the dimmed island while a 2nd-layer popup is open cleanly dismisses the popup.
                if app.popup.take().is_some() {
                    self.ui.pointer_held=false;
                    self.ui.pressed_action=None;
                    self.dirty=true;
                    return;
                }
                self.ui.pointer_held=true;self.ui.music_gesture_start=None;self.ui.music_seek_seconds=None;self.ui.music_seek_identity=None;
                let orb=glint_ui::orb_at_point(&self.state,&app.data,&self.config,&self.ui,x_dip,y_dip);
                self.ui.agent_dock.press(orb.clone());
                let compact_edge=if orb.is_some(){ResizeEdge::NONE}else{collapsed_resize_edge(&self.state,&self.config,x_dip,y_dip)};
                let panel_edge=if orb.is_some(){ResizeEdge::NONE}else{panel_resize_edge(&self.state,&self.config,x_dip,y_dip)};
                if self.ui.move_armed {self.start_collapsed_drag(CollapsedDragKind::Move);}
                else if compact_edge!=ResizeEdge::NONE {self.start_collapsed_drag(CollapsedDragKind::Resize(compact_edge));}
                else if panel_edge!=ResizeEdge::NONE{let (w,h)=self.state.page_size(self.state.current_page);
                    if let Some((x,y))=self.host.pointer_screen(){self.ui.resizing_panel=Some(PanelResize{page:self.state.current_page,
                        edge:panel_edge,dock:self.state.edge,pixels_per_dip:self.host.ui_scale(),start_x:x,start_y:y,original_width:w,original_height:h});}
                    self.ui.pressed_action=None;self.dirty=true;}
                else if let Some(drag)=begin_slider_drag(&self.state,&app.data,&self.config,x_dip,y_dip) {
                    // Relative vertical drag ONLY: pressing on Volume/Brightness never jumps the value!
                    self.ui.dragging_slider=Some(drag);
                    self.ui.pressed_action=None;
                    self.dirty=true;
                }
                else{
                    let ctrl=WindowHost::is_ctrl_down();
                    let (act,_)=hit_test_click_with_mods(&self.state,&app.data,&self.config,&self.ui,x_dip,y_dip,ctrl);
                    if !ctrl {
                        self.ui.hub_drag=begin_hub_drag(&self.state,&app.data,&self.ui,x_dip,y_dip);
                    }
                    if act!=UiAction::FocusHubSearch && act!=UiAction::ClearHubSearch && self.ui.hub_searching {
                        self.ui.hub_searching=false;
                        self.host.end_keyboard_focus();
                    }
                    if act!=UiAction::BeginAddHubCategory && self.ui.hub_adding_cat {
                        self.ui.hub_adding_cat=false;
                        self.ui.hub_new_cat_name.clear();
                        self.host.end_keyboard_focus();
                    }
                    self.ui.pressed_action=Some(act);
                    if let UiAction::MediaSeek(seconds)=act{self.ui.music_seek_seconds=Some(seconds);let a=&app.data.audio;self.ui.music_seek_identity=Some((a.media.source_id.clone(),a.title.clone(),a.artist.clone()));}
                    else if matches!(act,UiAction::None|UiAction::RippleOnly{..})&&self.state.expanded&&self.state.current_page==PageKind::Music&&compute_layout(&self.state,0).body.contains(x_dip,y_dip){self.ui.music_gesture_start=self.host.pointer_screen();}
                }
            },
            PlatformEvent::LeftDoubleClick{x_dip,y_dip}=>{
                if begin_orb_press(&self.state,&app.data,&self.config,&mut self.ui,x_dip,y_dip){self.dirty=true;return;}
                self.ui.music_gesture_start=None;self.ui.music_seek_seconds=None;self.ui.music_seek_identity=None;
                self.finish_collapsed_drag(true,app);self.ui.pointer_held=false;self.ui.hub_drag=None;self.ui.pressed_action=None;
                if let Some(file_idx)=double_click_hub_file(&self.state,&app.data,&self.ui,x_dip,y_dip) {
                    if let Some(f)=app.data.hub.files.get(file_idx) {
                        LocalSendDiscovery::reveal_in_explorer(&f.path);
                    }
                    self.dirty=true;
                } else if collapsed_resize_edge(&self.state,&self.config,x_dip,y_dip)!=ResizeEdge::NONE {
                    self.state.set_hovered(false);self.state.set_expanded(false);self.keyboard_open=false;
                    if self.config.double_click_grip==1{self.ui.move_armed=true;self.ui.move_away_sec=0.0;self.host.request_keyboard_focus();}
                    else{if self.config.compact_style==CompactStyle::Line{self.config.collapsed_width_dip=56.0;}
                        else{if self.config.compact_auto_width{self.config.collapsed_width_dip=self.state.collapsed_width_dip;}self.config.compact_auto_width=!self.config.compact_auto_width;}
                        self.save(app);}
                    self.dirty=true;
                }
            },
            PlatformEvent::LeftClick{x_dip,y_dip}=>{self.ui.pointer_held=false;let pressed=self.ui.pressed_action.take();
                if pressed==Some(UiAction::BounceAgentOrb){self.ui.agent_dock.press(None);self.dirty=true;return;}
                self.ui.music_seek_identity=None;
                if let Some(seconds)=self.ui.music_seek_seconds.take(){self.action(UiAction::MediaSeek(seconds),app);}
                else if let Some((sx,sy))=self.ui.music_gesture_start.take(){if let Some((x,y))=self.host.pointer_screen(){let act=glint_ui::views::music::drag_action((x-sx)/self.host.ui_scale(),(y-sy)/self.host.ui_scale(),&self.config);self.action(act,app);}}
                else if self.finish_collapsed_drag(true,app) {}
                else if finish_panel_resize(&mut self.state,&mut self.ui,&mut self.config,&app.config_path,true){app.reload=true;self.dirty=true;}
                else if let Some(drag)=self.ui.dragging_slider.take(){
                    if !drag.moved && drag.kind==SliderKind::Volume && drag.started_in_icon {
                        self.action(UiAction::ToggleMute,app);
                    }
                    self.dirty=true;
                }
                else if let Some(drag)=self.ui.hub_drag.take() && drag.active {
                    self.ui.hub_drag=Some(drag.clone());
                    let target=hit_hub_drop_target(&self.state,&app.data,&self.ui,x_dip,y_dip);
                    self.ui.hub_drag=None;
                    if let Some(t)=target {
                        match t {
                            HubDropTarget::Category(cat_id)=>{
                                if app.clipboard.assign_category_by_ids(&drag.clip_ids,&cat_id) {
                                    app.data.hub.clips=app.clipboard.items().to_vec();
                                    app.clipboard.save_to_disk(&app.shelf_path,&app.data.hub.files);
                                    self.ui.hub_selected_clips.clear();
                                    let label=if cat_id=="fav"{"已加入常用，一直保留".to_string()}else{
                                        let name=app.data.hub.categories.iter().find(|c|c.id==cat_id).map(|c|c.name.as_str()).unwrap_or("分类");
                                        format!("已归入“{name}”")
                                    };
                                    self.ui.show_toast(label);
                                    app.shared_dirty=true;
                                }
                            }
                            HubDropTarget::FileTray=>{
                                let save_dir=app.localsend.save_dir();
                                let mut saved=0usize;
                                for &id in &drag.clip_ids {
                                    if let Some(p)=app.clipboard.save_clip_to_file(id,&save_dir) {
                                        let next_id=app.data.hub.files.iter().map(|f|f.id).max().unwrap_or(0)+1;
                                        let sf=StagedFile::from_path(next_id,p,app.data.clock_date.clone(),Some("来自剪贴板".into()));
                                        app.data.hub.files.retain(|f|f.path!=sf.path);
                                        app.data.hub.files.insert(0,sf);
                                        saved+=1;
                                    }
                                }
                                if saved>0 {
                                    app.data.hub.files.truncate(60);
                                    app.clipboard.save_to_disk(&app.shelf_path,&app.data.hub.files);
                                    self.ui.hub_selected_clips.clear();
                                    self.ui.show_toast(format!("{saved} 条内容存成文件，放进了文件栏"));
                                    app.shared_dirty=true;
                                }
                            }
                            HubDropTarget::Peer(peer_idx)=>{
                                if let Some(peer)=app.data.hub.localsend_peers.get(peer_idx).cloned() {
                                    let items=match drag.source {
                                        HubDragSource::Clip=>{
                                            let payloads=app.clipboard.export_for_localsend(&drag.clip_ids);
                                            build_clip_items(&payloads)
                                        }
                                        HubDragSource::File=>{
                                            drag.file_idx.and_then(|i|app.data.hub.files.get(i))
                                                .map(|f|build_file_items(&[f.path.clone()]))
                                                .unwrap_or_default()
                                        }
                                    };
                                    match app.localsend.send_items_to_peer(&peer.fingerprint,items) {
                                        Ok(())=>{
                                            self.ui.hub_selected_clips.clear();
                                            app.data.hub.active_transfer=app.localsend.active_transfer();
                                            self.ui.show_toast(format!("发给 {}，等待对方接受",peer.alias));
                                            app.shared_dirty=true;
                                        }
                                        Err(msg)=>self.ui.show_toast(msg),
                                    }
                                }
                            }
                        }
                    }
                    self.dirty=true;
                }
                else{
                    let ctrl=WindowHost::is_ctrl_down();
                    let (act,_)=hit_test_click_with_mods(&self.state,&app.data,&self.config,&self.ui,x_dip,y_dip,ctrl);
                    if act!=UiAction::None&&pressed.is_some_and(|p|p.matches_release(act)){self.action(act,app);}
                }
            },
            PlatformEvent::RightClick{..}|PlatformEvent::TrayRightClick=>{
                if self.ui.move_armed||self.ui.collapsed_drag.is_some(){self.finish_collapsed_drag(false,app);self.end_move_mode();self.host.release_pointer_capture();return;}
                if let Some(action)=app.tray.show_context_menu(self.state.expanded,self.state.theme,self.state.expanded_refraction,self.state.music_page_enabled,self.state.demo_audio_active){match action {
                    TrayAction::ToggleExpand=>{app.user_hidden=false;self.keyboard_open=!self.state.expanded;self.state.set_expanded(!self.state.expanded);},
                    TrayAction::SetTheme(t)=>{self.config.choose_builtin_theme(t);self.save(app);},
                    TrayAction::ToggleExpandedRefraction=>{self.config.expanded_refraction=!self.config.expanded_refraction;self.save(app);},
                    TrayAction::ToggleMusicPage=>{self.config.sync_music_choice(!self.config.music_page_enabled);self.save(app);},
                    TrayAction::ToggleDemoWave=>self.state.demo_audio_active=!self.state.demo_audio_active,
                    TrayAction::OpenSettings=>app.open_settings(Some(self)),TrayAction::Quit=>app.running=false,
                }self.dirty=true;}
            },
            PlatformEvent::TrayLeftClick=>{app.user_hidden=false;self.keyboard_open=!self.state.expanded;self.state.set_expanded(!self.state.expanded);self.dirty=true;},
            PlatformEvent::MouseHorizontalWheel{delta_units}=>{if !self.ui.pointer_held&&self.state.expanded&&self.state.current_page==PageKind::Music {
                if let Some(right)=self.ui.music_swipe.push(delta_units,Instant::now()) {self.action(glint_ui::views::music::gesture(if right{self.config.music.swipe_right}else{self.config.music.swipe_left}),app);}
            }},
            PlatformEvent::MouseWheel{delta_steps}=>{if self.ui.pointer_held||self.ui.move_armed{return;}
                if self.config.wheel_action==2&&self.state.expanded{
                    if glint_ui::scroll_content(&self.state,&app.data,&self.config,&mut self.ui,delta_steps){self.dirty=true;}
                    else if self.ui.hovered_pt.is_some_and(|(x,y)|compute_layout(&self.state,0).island.contains(x,y)){
                        let next=(app.data.controls.volume_percent as i32-delta_steps*4).clamp(0,100) as u8;app.audio.set_volume(next);app.data.controls.volume_percent=next;app.data.controls.volume_muted=false;app.shared_dirty=true;}}
                else if self.config.wheel_action==1{handle_wheel(&mut self.state,&app.data,&self.config,&mut self.ui,delta_steps);self.dirty=true;}},
            PlatformEvent::DroppedFiles(paths)=>{self.finish_collapsed_drag(false,app);self.end_move_mode();
                for path in paths{
                    let next_id=app.data.hub.files.iter().map(|f|f.id).max().unwrap_or(0)+1;
                    let sf=StagedFile::from_path(next_id,path,app.data.clock_date.clone(),None);
                    app.data.hub.files.retain(|f|f.path!=sf.path);
                    app.data.hub.files.insert(0,sf);
                }
                app.data.hub.files.truncate(60);app.clipboard.save_to_disk(&app.shelf_path,&app.data.hub.files);
                self.state.set_expanded(true);self.state.set_hovered(true);self.state.switch_page(PageKind::Hub,false);app.shared_dirty=true;},
            PlatformEvent::DropImportFailed(message)=>{
                self.state.set_expanded(true);self.state.set_hovered(true);self.state.switch_page(PageKind::Hub,false);
                self.ui.show_toast(&message);self.dirty=true;
            },
            PlatformEvent::Hotkey(id)=>if let Some((kind,key))=glint_platform::hotkey::configured_hotkey_id(id){self.hotkey(kind,key,app);},
            PlatformEvent::EscapePressed=>{if app.popup.take().is_some(){self.dirty=true;return;}
                self.ui.music_gesture_start=None;self.ui.music_seek_seconds=None;self.ui.music_seek_identity=None;
                if self.ui.collapsed_drag.is_some()||self.ui.move_armed{self.finish_collapsed_drag(false,app);self.end_move_mode();self.ui.pointer_held=false;self.host.release_pointer_capture();}
                else if finish_panel_resize(&mut self.state,&mut self.ui,&mut self.config,&app.config_path,false)||self.ui.pointer_held {
                    self.ui.pointer_held=false;self.ui.dragging_slider=None;self.ui.hub_drag=None;self.ui.pressed_action=None;self.host.release_pointer_capture();}
                else if !self.ui.escape(){self.keyboard_open=false;self.state.set_expanded(false);}self.dirty=true;},
            PlatformEvent::EnterPressed=>{
                if self.state.expanded&&self.state.current_page==PageKind::Hub&&self.ui.hub_adding_cat {
                    let name=std::mem::take(&mut self.ui.hub_new_cat_name);
                    self.ui.hub_adding_cat=false;
                    self.host.end_keyboard_focus();
                    if app.clipboard.add_category(&name).is_some() {
                        app.data.hub.categories=app.clipboard.categories().to_vec();
                        app.clipboard.save_to_disk(&app.shelf_path,&app.data.hub.files);
                        self.ui.show_toast("分类建好了，把条目拖到分类名上即可归类");
                        app.shared_dirty=true;
                    }
                    self.dirty=true;
                }
            },
            PlatformEvent::BackspacePressed=>{
                if self.state.expanded&&self.state.current_page==PageKind::Hub {
                    if self.ui.hub_adding_cat {self.ui.hub_new_cat_name.pop();self.dirty=true;}
                    else if self.ui.hub_searching {self.ui.hub_query.pop();self.dirty=true;}
                }
            },
            PlatformEvent::CharInput(ch)=>{
                if self.state.expanded&&self.state.current_page==PageKind::Hub {
                    if self.ui.hub_adding_cat {
                        if self.ui.hub_new_cat_name.chars().count()<10 {self.ui.hub_new_cat_name.push(ch);self.dirty=true;}
                    } else if self.ui.hub_searching {
                        if self.ui.hub_query.chars().count()<32 {self.ui.hub_query.push(ch);self.ui.clip_scroll=0;self.ui.file_scroll=0;self.dirty=true;}
                    } else if self.keyboard_open {
                        if ('1'..='9').contains(&ch) {
                            let idx_pos=(ch as u8 - b'1') as usize;
                            let shown=glint_ui::views::hub::shown_clip_indices(&app.data.hub,&self.ui);
                            if let Some(&orig_idx)=shown.get(idx_pos) {
                                self.action(UiAction::PasteClip(orig_idx),app);
                            }
                        } else if !ch.is_control() {
                            self.ui.hub_searching=true;
                            self.ui.hub_query.push(ch);
                            self.dirty=true;
                        }
                    }
                }
            },
            PlatformEvent::OutsideClick=>{let mut cursor=POINT::default();
                let inside_popup=unsafe{GetCursorPos(&mut cursor)}.is_ok()&&app.popup.as_ref().is_some_and(|p|p.contains_screen_point(cursor.x,cursor.y));
                if inside_popup{return;}
                let had_popup=app.popup.take().is_some();
                if had_popup {
                    // If the user clicked on the dimmed island or just dismissed the 2nd-layer sheet,
                    // keep the island open when the cursor is inside it; collapse if outside both.
                    let inside_island=self.host.cursor_dip().is_some_and(|(x,y)|glint_ui::hit_test_point_with_ui(&self.state,&app.data,&self.config,&self.ui,x,y));
                    self.dirty=true;
                    if inside_island {
                        return;
                    }
                }
                self.keyboard_open=false;if self.ui.move_armed&&!self.ui.pointer_held{self.end_move_mode();}
                if self.state.expanded&&!self.ui.pointer_held{self.state.set_expanded(false);self.dirty=true;}},
            PlatformEvent::DragChanged(dragging)=>{self.state.set_drag_suspended(dragging);if !dragging{self.renderer.invalidate_backdrop();}self.dirty=true;},
            PlatformEvent::WindowOrderChanged=>if app.popup.is_none(){self.host.maintain_z_order(true);},
            PlatformEvent::RaiseRequested=>self.host.force_raise_once(),
            PlatformEvent::ReopenRequested=>{app.user_hidden=false;app.open_settings(Some(self));app.shared_dirty=true;},
            PlatformEvent::SettingsChanged=>{app.reload=true;app.settings_changed=true;},
            PlatformEvent::SettingsClosed=>{app.settings=None;app.settings_profile=None;if app.agent_demo_mode!=0{app.agent_demo_mode=0;app.agent_projection_dirty=true;app.shared_dirty=true;}if app.source.resource_mode<2{trim_working_set();}},
            PlatformEvent::AgentOrbDemo(mode)=>{app.agent_demo_mode=mode;app.agent_demo_started=Instant::now();app.agent_projection_dirty=true;app.shared_dirty=true;},
            PlatformEvent::RebuildQuickSearch=>{app.quick_search.trigger_rebuild();self.ui.show_toast("已在后台开始重建全盘文件索引");self.dirty=true;},
            PlatformEvent::DpiOrDisplayChanged=>{self.host.refresh_monitor_placement();let _=apply_window_settings(&self.config,&mut self.host,&mut self.renderer,&mut self.state,self.behavior);self.dirty=true;},
            PlatformEvent::HotkeysRecording(recording)=>{app.recording=recording;if recording{unregister_global_hotkeys(app.controller.hwnd());}else{app.reload=true;}},
        }
    }
    fn prepare_hover(&mut self,x:f32,y:f32){
        self.state.switch_page(self.config.preferred_open_page(self.state.current_page),false);
        self.state.prepare_expansion_at(Some((x,y)),self.config.expand_pos_mode==1);
    }

    fn start_collapsed_drag(&mut self,kind:CollapsedDragKind) {
        let Some(start)=self.host.pointer_screen()else{return;};let m=self.host.monitor();
        self.ui.collapsed_drag=Some(CollapsedDrag{kind,original:self.config.collapsed_pref(),start,surface:self.host.visible_screen_rect(),
            screen:glint_core::runtime_policy::RectI{left:m.monitor_left,top:m.monitor_top,right:m.monitor_right,bottom:m.monitor_bottom},
            work:glint_core::runtime_policy::RectI{left:m.work_left,top:m.work_top,right:m.work_right,bottom:m.work_bottom},
            system_scale:m.scale,content_scale:self.host.ui_scale(),visible_length:self.state.collapsed_width_dip,changed:false});
        self.ui.pressed_action=None;self.state.set_hovered(false);self.state.set_drag_suspended(true);self.dirty=true;
        self.host.request_keyboard_focus();
    }
    fn preview_collapsed_geometry(&mut self,p:&glint_core::CollapsedPref) {
        // Only geometry belongs to this gesture. Do not restore a whole settings snapshot
        // or turn individual monitor readings on via the aggregate content switch.
        self.config.collapsed_width_dip=p.width;self.config.collapsed_height_dip=p.height;
        self.config.compact_auto_width=p.auto_width;self.config.offset_x_dip=p.offset;self.config.top_margin_dip=p.top;
        self.config.dock_taskbar_edge=p.anchor==glint_core::EdgeAnchor::Taskbar;
        if let Some(slot)=self.config.basic.collapsed.iter_mut().find(|v|v.style==p.style){slot.edge=p.edge;}
        let mon=self.host.monitor();let scale=self.host.ui_scale();
        self.state.set_edge_frame(p.edge,mon.monitor_width() as f32/scale,(mon.monitor_bottom-mon.monitor_top) as f32/scale);
        self.state.apply_motion_prefs(self.state.animations_enabled,self.config.anim_duration_ms,self.config.expand_delay_ms,self.config.collapse_delay_ms,p.height);
        let width=if p.auto_width{self.ui.collapsed_drag.as_ref().map_or(p.width,|d|d.visible_length)}else{p.width};
        self.state.apply_compact_style(p.style,width);self.state.capsule_snap=false;
        self.state.settle_geometry();self.host.set_layout_prefs(self.config.panel_scale_pct,p.offset);
        self.host.set_edge(p.edge);self.host.set_taskbar_relative(p.anchor==glint_core::EdgeAnchor::Taskbar);self.host.set_top_margin(p.top);
        if self.host.set_canvas_size(self.state.canvas_width_dip,self.state.canvas_height_dip){let (w,h)=self.host.pixel_size();let _=self.renderer.resize(w,h,self.host.render_dpi());}
        self.dirty=true;
    }
    fn finish_collapsed_drag(&mut self,commit:bool,app:&mut Services)->bool {
        let Some(drag)=self.ui.collapsed_drag.take()else{return false;};
        if drag.changed&&drag.original.style==self.config.compact_style {
            if commit{self.save(app);}else{self.preview_collapsed_geometry(&drag.original);}
        }
        if matches!(drag.kind,CollapsedDragKind::Move)&&drag.changed{self.end_move_mode();}
        if drag.changed{self.ui.hover_reentry=true;}
        self.state.set_drag_suspended(false);
        if self.ui.move_armed{self.host.request_keyboard_focus();}else{self.host.end_keyboard_focus();}
        self.renderer.invalidate_backdrop();self.dirty=true;true
    }
    fn end_move_mode(&mut self) {
        if self.ui.move_armed{self.ui.move_armed=false;self.ui.move_away_sec=0.0;self.ui.hover_reentry=true;
            self.host.end_keyboard_focus();self.state.set_hovered(false);self.dirty=true;}
    }
    fn update_pointer_cursor(&self,data:&AppSnapshot) {
        use glint_platform::window::PointerCursor;
        let cursor=if self.ui.move_armed{PointerCursor::Move}else {
            let edge=self.ui.resizing_panel.map(|d|d.edge).or_else(||self.ui.collapsed_drag.as_ref().and_then(|d|match d.kind{CollapsedDragKind::Resize(e)=>Some(e),_=>None}))
                .unwrap_or_else(||self.ui.hovered_pt.map_or(ResizeEdge::NONE,|(x,y)|{
                    if glint_ui::orb_at_point(&self.state,data,&self.config,&self.ui,x,y).is_some(){return ResizeEdge::NONE;}
                    let e=panel_resize_edge(&self.state,&self.config,x,y);if e!=ResizeEdge::NONE{e}else{collapsed_resize_edge(&self.state,&self.config,x,y)}}));
            let (x,y)=edge.direction(self.state.edge);
            if x==0.0&&y==0.0{
                let chart=self.state.expanded&&self.state.current_page==PageKind::Monitor&&self.ui.hovered_pt.is_some_and(|(x,y)|
                    glint_ui::views::monitor::chart_hover_bounds(compute_layout(&self.state,0).body,&data.monitor,&self.config,&self.ui).is_some_and(|r|r.contains(x,y)));
                if chart{PointerCursor::Cross}else{PointerCursor::Arrow}
            }else if x==0.0{PointerCursor::Vertical}else if y==0.0{PointerCursor::Horizontal}
            else if x*y>0.0{PointerCursor::DiagonalDown}else{PointerCursor::DiagonalUp}
        };self.host.set_pointer_cursor(cursor);
    }

    fn advance(&mut self,app:&mut Services,now:Instant,start:Instant)->u32 {
        let dt=now.duration_since(self.last_tick).as_secs_f32();self.last_tick=now;
        if !self.ui.pointer_held || self.ui.pressed_action!=Some(UiAction::BounceAgentOrb) {
            self.ui.agent_dock.press(None);
        }
        let visible=self.config.agent_show_orbs&&(!self.state.expanded||self.config.agent_expanded_vertical_orbs);
        if self.ui.agent_dock.sync_iter(app.data.agents.dock_sessions(),visible,self.state.animations_enabled){self.dirty=true;}
        if let Some((source,title,artist))=&self.ui.music_seek_identity {
            let a=&app.data.audio;
            if !a.has_session||!a.media.can_seek||&a.media.source_id!=source||&a.title!=title||&a.artist!=artist {
                self.ui.music_seek_seconds=None;self.ui.music_seek_identity=None;self.ui.pressed_action=None;self.ui.pointer_held=false;self.host.release_pointer_capture();self.dirty=true;
            }
        }
        if let Some(result)=self.process_location.as_ref().map(|task|task.try_recv()) {
            match result {
                Ok(result)=>{self.process_location=None;if let Err(e)=result{self.ui.show_toast(e);}self.dirty=true;},
                Err(std::sync::mpsc::TryRecvError::Disconnected)=>{self.process_location=None;self.ui.show_toast("文件定位未完成，请重试");self.dirty=true;},
                Err(std::sync::mpsc::TryRecvError::Empty)=>{},
            }
        }
        if !self.animating && app.popup.is_none() {
            self.host.maintain_z_order(false);
        }
        if !self.animating && now.duration_since(self.last_policy)>=Duration::from_millis(200) {
            self.last_policy=now;
            let pref=self.config.collapsed_pref();let (length,depth)=glint_ui::compact_config_extent(&app.data,&self.config);
            let original=self.host.collapsed_rule_rect(pref.edge,pref.anchor==glint_core::EdgeAnchor::Taskbar,length,
                if matches!(pref.edge,ScreenEdge::Left|ScreenEdge::Right){depth}else{pref.height},pref.top,pref.offset);
            let observation=glint_platform::screen_policy::observe(&self.config,self.host.monitor(),original);
            if self.behavior!=observation.behavior{self.behavior=observation.behavior;self.dirty=true;}
            let avoids=self.config.auto_avoid&&self.config.basic.avoid_apps.iter().any(|a|a.matches(&observation.foreground.name,&observation.foreground.path));
            let mut cursor=POINT::default();let padding=(24.0*self.host.ui_scale()).round() as i32;
            let near=unsafe{GetCursorPos(&mut cursor)}.is_ok()&&cursor.x>=original.left-padding&&cursor.x<=original.right+padding&&cursor.y>=original.top-padding&&cursor.y<=original.bottom+padding;
            self.auto_avoiding=avoids&&near&&(!self.state.expanded||self.avoid_held);
        }
        let held=self.auto_avoiding&&!app.recording&&glint_platform::hotkey::hotkey_is_down(self.config.hotkey(HotkeyKind::Avoid));
        if held!=self.avoid_held{self.avoid_held=held;self.state.prepare_expansion_at(None,false);self.state.set_expanded(held);self.keyboard_open=false;self.dirty=true;}
        if self.ui.move_armed&&self.ui.collapsed_drag.is_none() {
            let near=self.host.cursor_dip().is_some_and(|(x,y)|{let r=compute_layout(&self.state,0).island;
                glint_ui::RectDip::new(r.x-24.0,r.y-24.0,r.w+48.0,r.h+48.0).contains(x,y)});
            if near{self.ui.move_away_sec=0.0;}else{self.ui.move_away_sec+=dt;if self.ui.move_away_sec>=3.0{self.end_move_mode();}}
        }
        let own_pointer_active=self.ui.pointer_held||self.ui.dragging_slider.is_some()||self.ui.resizing_panel.is_some()
            ||self.ui.collapsed_drag.is_some()||self.ui.move_armed;
        let hold=own_pointer_active||self.avoid_held||app.popup.is_some()||(self.keyboard_open&&!self.state.hovered)||self.startup.active();
        let pass_through=self.config.click_through&&!(self.state.expanded&&self.config.click_through_panel);
        let cursor_pos=self.host.cursor_dip();
        let cursor_inside=if !self.hidden {
            cursor_pos.is_some_and(|(x,y)|glint_ui::hit_test_point_with_ui(&self.state,&app.data,&self.config,&self.ui,x,y)&&self.host.cursor_reaches_surface())
        } else {
            false
        };
        let os_dragging=DragWatcher::is_dragging();
        let foreign_drag=os_dragging||(WindowHost::any_mouse_button_down()&&!own_pointer_active);
        if foreign_drag {
            self.drag_hold=true;
        } else if self.drag_hold && !cursor_inside {
            self.drag_hold=false;
        }
        // Dynamically toggle WS_EX_TRANSPARENT so transparent regions NEVER block cross-process
        // clicks or title-bar drags on other windows.
        self.host.sync_pointer_passthrough(
            cursor_inside || own_pointer_active,
            self.hidden || pass_through || os_dragging,
        );
        let mut hover_changed=false;
        if !self.hidden&&!hold&&!pass_through&&!self.drag_hold && let Some((x,y))=cursor_pos {
            if !cursor_inside{self.ui.hover_reentry=false;}
            self.ui.hovered_pt=cursor_inside.then_some((x,y));
            let over=pointer_content_over(&self.state,&app.data,&self.config,&self.ui,x,y,cursor_inside);
            if self.state.hovered!=over{hover_changed=true;if over&&!self.state.expanded{self.prepare_hover(x,y);}content_hover(&mut self.state,&app.data,&self.config,over);
                if over{self.keyboard_open=false;}self.dirty=true;}
        } else if self.drag_hold && self.state.hovered && !self.state.expanded {
            hover_changed=true;
            self.state.set_hovered(false);
            self.ui.hovered_pt=None;
            self.dirty=true;
        }
        let offer_hold=compact_offer_pending(&self.state,&app.data,&self.config);
        let hover_pending=self.state.step_hover_auto(if hover_changed{dt.min(0.016)}else{dt},hold||offer_hold);
        if self.was_expanded!=self.state.expanded {
            self.was_expanded=self.state.expanded;
            self.host.set_window_policy(self.config.always_on_top||self.state.expanded||self.behavior==1,self.config.force_topmost,self.config.window_capture);
            if self.state.expanded{self.host.raise_once();app.controls.trigger_async_refresh();app.shared_dirty=true;}
            else{app.popup=None;self.keyboard_open=false;self.host.end_keyboard_focus();}
            self.host.set_click_through(self.config.click_through&&!(self.state.expanded&&self.config.click_through_panel));self.dirty=true;
        }
        self.host.set_outside_click_watch(self.state.expanded||self.ui.move_armed);
        self.update_pointer_cursor(&app.data);
        let line_override=self.behavior==1&&!self.state.expanded;
        if line_override!=self.line_override{self.line_override=line_override;let _=apply_window_settings(&self.config,&mut self.host,&mut self.renderer,&mut self.state,self.behavior);self.dirty=true;}
        let hidden=!self.resolution.shown||app.user_hidden||(!self.state.expanded&&(self.behavior==2||self.auto_avoiding));
        if hidden!=self.hidden{self.hidden=hidden;self.host.set_visible(!hidden);
            if !hidden{self.host.raise_once();self.renderer.invalidate_backdrop();}else{self.state.set_hovered(false);self.renderer.release_backdrop();}self.dirty=true;}
        if self.ui.device_notice.sync(&app.data,&self.config,!hidden&&!self.state.expanded&&!self.state.line_mode
            &&self.ui.collapsed_drag.is_none()&&!self.ui.move_armed,dt){self.dirty=true;}
        // Lyrics and the three-second track notice can change on the presentation
        // clock without a new media snapshot. Retain only the last visible string.
        let music_text=glint_core::music::compact_text(&app.data.audio,&self.config);
        if self.last_compact_music_text.as_deref()!=music_text {
            self.last_compact_music_text=music_text.map(str::to_owned);self.dirty=true;
        }
        let (mut length,depth)=glint_ui::compact_content_extent_with_ui(&self.state,&app.data,&self.config,&self.ui);
        if let Some(drag)=self.ui.collapsed_drag.as_ref(){length=if self.config.compact_auto_width{drag.visible_length}else{self.config.collapsed_width_dip};}
        if self.state.set_compact_width(length)|self.state.set_compact_depth(depth){self.dirty=true;}
        self.ui.hub_key_mode=self.keyboard_open&&self.state.expanded&&self.state.current_page==PageKind::Hub;
        if self.ui.sync_power_plan(app.data.controls.power_plan,self.state.animations_enabled)
            | self.ui.set_popup_open(app.popup.is_some(),self.state.animations_enabled)
            | self.ui.sync_hub_tray(hub_tray_target_width(&self.state,&app.data),self.state.animations_enabled)
        {
            self.dirty=true;
        }
        self.ui.monitor_expanded=self.state.expanded&&self.state.current_page==PageKind::Monitor;
        self.ui.sync_monitor(&app.data.monitor,&self.config,self.state.animations_enabled&&(!self.state.expanded||self.ui.monitor_expanded));
        let smooth_ms=self.config.monitor_options.smoothing.interval_ms().max(1);
        if now.duration_since(self.last_monitor_frame)>=Duration::from_millis(smooth_ms){
            let dt=now.duration_since(self.last_monitor_frame).as_secs_f32();self.last_monitor_frame=now;
            if self.ui.step_monitor(dt)&&(!self.state.expanded||self.ui.monitor_expanded){self.dirty=true;}
        }
        // In-place refresh spin & live countdown ring must not count as window motion or block background polling.
        let usage_visible = !self.hidden && self.state.expanded && self.state.current_page == PageKind::Usage;
        let usage_spinning = usage_visible && self.state.animations_enabled && app.data.usage.syncing;
        let usage_countdown = usage_visible && !app.data.usage.syncing && !self.ui.usage_model_details_open;
        if usage_spinning && now.duration_since(self.last_usage_frame) >= Duration::from_millis(16) {
            self.last_usage_frame = now;
            self.dirty = true;
        } else if usage_countdown && now.duration_since(self.last_usage_frame) >= Duration::from_millis(250) {
            self.last_usage_frame = now;
            self.dirty = true;
        }
        let was_animating=self.animating;
        // Smooth only music surfaces that visibly move; do not classify this as window motion.
        let audio=&app.data.audio;
        let compact_visible=!self.state.expanded&&!self.ui.device_notice.active()&&self.config.compact_show_music;
        let scrolling=compact_visible&&self.state.animations_enabled&&glint_ui::compact_music_overflows(&app.data,&self.config);
        let title_scrolling=if self.state.expanded&&self.state.current_page==PageKind::Music&&self.state.animations_enabled&&audio.has_session {
            let g=glint_ui::views::music::geometry(compute_layout(&self.state,0).body,&self.config);
            let width=|s:&str|s.chars().map(|c|g.title_size*if c.is_ascii(){0.56}else{1.0}).sum::<f32>();
            width(&audio.title)+(if g.merge_title{width(&audio.artist)+g.title_size}else{0.0})>g.text.w
        }else{false};
        let progressing=audio.has_session&&audio.playing&&audio.media.duration_sec>0.0&&
            ((self.state.expanded&&self.state.current_page==PageKind::Music)||(!self.state.expanded&&self.state.line_mode&&self.config.music.indicator_progress));
        if !self.hidden&&(scrolling||title_scrolling||progressing)&&now.duration_since(self.last_music_frame)>=Duration::from_millis(33){self.last_music_frame=now;self.dirty=true;}
        let startup=self.startup.tick(dt,self.state.animations_enabled,self.state.expanded,hidden,self.config.anim_duration_ms as f32/1000.0);
        self.renderer.set_visual_opacity(startup.opacity);
        let wave_was_visible=!hidden&&glint_ui::music_wave_visible(&self.state,&app.data,&self.config,&self.ui);
        let panel_motion=self.state.tick_panel(dt)|self.ui.tick_with_motion(dt,self.state.animations_enabled)|hover_pending|startup.moving;
        let dock_motion=self.ui.agent_dock.step(dt,self.state.animations_enabled);
        let fast_motion=panel_motion||dock_motion;
        // Bubble births and press feedback need smooth frames, not a freeze of
        // shared device/agent polling or window-policy work for their whole flight.
        self.animating=panel_motion;
        let wave_visible=!hidden&&glint_ui::music_wave_visible(&self.state,&app.data,&self.config,&self.ui);
        if wave_was_visible&&!wave_visible || wave_visible&&now.duration_since(self.last_wave_frame)>=Duration::from_millis(33){self.last_wave_frame=now;self.dirty=true;}
        let ambient=!hidden&&glint_ui::fluid_motion_visible(&self.state,&app.data,&self.config,&self.ui);
        if fast_motion||was_animating{self.dirty=true;}
        else if ambient&&now.duration_since(self.last_orb_frame)>=Duration::from_millis(33){self.last_orb_frame=now;self.dirty=true;}
        let placed_layout=glint_ui::compute_layout_with_ui(&self.state,&app.data,&self.config,&self.ui);
        let layout=glint_ui::startup_layout(placed_layout,self.state.edge,startup);
        // Capsule keeps its floating top margin in both collapsed and expanded states — never snaps into a Notch.
        let distance=self.host.base_placement_distance();
        self.host.set_placement_distance(distance);
        if let Some((x,y))=self.host.update_hit_region_ex(
            (placed_layout.island.x,placed_layout.island.y,placed_layout.island.w,placed_layout.island.h),
            layout.hit_bounds.x,layout.hit_bounds.y,layout.hit_bounds.w,layout.hit_bounds.h,layout.radius_bot,
            false,
        ){self.renderer.set_visual_offset(x,y);}
        if startup.moving {self.host.set_input_regions(&[]);}else{self.host.set_input_regions(&glint_ui::input_regions_with_ui(&self.state,&app.data,&self.config,&self.ui));}
        let wants_backdrop=!hidden&&self.state.wants_live_refraction();let (x,y)=self.host.screen_origin();
        if self.renderer.refresh_backdrop(x,y,wants_backdrop){self.dirty=true;}
        if self.dirty&&!hidden {
            self.dirty=false;let s=self.host.ui_scale();let (w,h)=self.host.pixel_size();let pal=self.config.panel_palette();let m=self.state.metrics();
            let t=if self.state.animations_enabled{start.elapsed().as_secs_f32()}else{0.0};
            let dock_glass = glint_ui::compute_dock_glass_state(
                &self.state,
                &app.data,
                &self.config,
                &self.ui,
                layout.island,
                s,
            );
            let island_r = dock_glass.island_rect;
            // Snap resting island edges onto whole physical device pixels (matching BrimDeck
            // SnappedAnimations), while keeping subpixel smoothness during live liquid stretch/recoil.
            let (left_px, top_px, right_px, bot_px) = if dock_glass.island_deforming {
                (
                    island_r.x * s,
                    island_r.y * s,
                    (island_r.x + island_r.w) * s,
                    (island_r.y + island_r.h) * s,
                )
            } else {
                (
                    (island_r.x * s).round(),
                    (island_r.y * s).round(),
                    ((island_r.x + island_r.w) * s).round(),
                    ((island_r.y + island_r.h) * s).round(),
                )
            };
            let mut effects = glint_render::GlassEffects::from_palette(
                pal,
                self.state.edge,
                self.state.theme.is_glass(),
            );
            effects.orb_liquid = dock_glass.orb_liquid;
            effects.transfer = dock_glass.transfer;
            if effects.transfer[0] > 2.5 && effects.transfer[0] < 3.5 && self.state.animations_enabled {
                // Smooth diagonal emerald-pearl completion sheen sweep matching brimdeck-liquid-glass-v6.html
                let phase = (t % 2.4) / 0.85;
                effects.transfer[3] = if phase < 1.0 { phase } else { 0.0 };
            }
            let glass=GlassDrawParams{canvas_w_px:w as f32,canvas_h_px:h as f32,dpi_scale:s,tall_factor:m.tall_factor,time_sec:t,
                rect_left_px:left_px,rect_top_px:top_px,rect_w_px:(right_px-left_px).max(2.0),rect_h_px:(bot_px-top_px).max(2.0),
                radius_top_px:layout.radius_top*s,radius_bot_px:layout.radius_bot*s,shoulder_px:layout.shoulder*s,refraction_mix:self.state.refraction_mix,
                is_glass:self.state.theme.is_glass(),is_light:self.state.theme.is_light(),shadow_opacity:0.0,
                surface_top:pal.surface_top,surface_bot:pal.surface_bottom,rim_color:pal.rim,ripples:self.state.ripple_uniforms(),
                orbs:dock_glass.orbs,effects};
            let config=&self.config;let state=&self.state;let ui=&self.ui;let data=&app.data;
            let sync_interval = if fast_motion { 0 } else { 1 };
            let (ui_result,present_result)=self.renderer.render_frame_paced(&glass,sync_interval,|factory,d2d,painter| {
                if startup.content<=0.001{return;}
                let clipped=startup.content<0.999&&painter.push_round_clip_opacity(layout.island.x,layout.island.y,layout.island.w,layout.island.h,layout.radius_bot,startup.content);
                draw_island_ui(factory,d2d,painter,state,data,config,ui,config.wave_color(),t);
                if clipped{painter.pop_round_clip();}
            });
            if let Err(error)=ui_result.and(present_result){
                log_line(&format!("Render display {} failed: {error}",self.display.id));}
        }
        let fluid_wait=Duration::from_millis(33).saturating_sub(now.duration_since(self.last_orb_frame))
            .as_millis().max(1) as u32;
        if hidden {
            150
        } else if fast_motion {
            0
        } else if self.ui.device_notice.active() && self.state.animations_enabled {
            16
        } else if usage_spinning {
            16
        } else if wave_visible {
            if ambient {33.min(fluid_wait)} else {33}
        } else if ambient && self.state.expanded {
            16.min(fluid_wait)
        } else if self.auto_avoiding || self.state.expanded || self.state.hovered || own_pointer_active {
            16
        } else {
            // BrimDeck adaptive cursor cadence: 16ms near the pill, up to 100ms when far away.
            let dist = self.host.pointer_distance_px();
            let mut wait = ((dist / 10.0).floor() as u32).clamp(16, 100);
            if ambient {
                wait = wait.min(fluid_wait);
            }
            if self.ui.monitor_is_moving(){wait=wait.min(smooth_ms as u32);}
            if wants_backdrop {
                wait = wait.min(if self.renderer.has_live_backdrop() { 33 } else { 100 });
            }
            wait
        }
    }
}

fn cursor_panel(panels:&[Panel])->Option<usize> {
    let mut point=POINT::default();if unsafe{GetCursorPos(&mut point)}.is_ok() && let Some(i)=panels.iter().position(|p|{
        let m=p.display.geometry;point.x>=m.monitor_left&&point.x<m.monitor_right&&point.y>=m.monitor_top&&point.y<m.monitor_bottom}){return Some(i);}
    panels.iter().position(|p|p.display.primary).or_else(||(!panels.is_empty()).then_some(0))
}

pub(super) fn run()->windows::core::Result<()> {
    let mut app=Services::new()?;
    let _drag=DragWatcher::install(app.controller.hwnd());
    let start=Instant::now();let mut displays=glint_platform::dpi::enumerate_displays();let mut panels:Vec<Panel>=Vec::new();
    let mut rule=None;let mut foreground=glint_platform::screen_policy::AppIdentity::default();
    let mut last_rules=Instant::now()-Duration::from_secs(1);let mut last_topology=Instant::now();
    let mut last_data=Instant::now()-Duration::from_secs(1);let mut last_audio=Instant::now();let mut last_scan=Instant::now();let mut last_usage_scan=Instant::now();
    let mut last_localsend=Instant::now();
    let mut last_popup_tick=Instant::now();
    let mut last_settings_refresh=Instant::now()-Duration::from_secs(1);
    let mut memory=glint_core::runtime_policy::IdleMemoryPlan::default();let mut startup_trimmed=false;
    let mut last_stamp=std::fs::metadata(&app.config_path).and_then(|m|m.modified()).ok();
    let mut controller_events=Vec::new();
    while app.running {
        controller_events.clear();if !app.controller.pump_events(&mut controller_events){break;}
        let mut topology_changed=false;let mut routed=Vec::new();let mut reopen=false;
        for event in controller_events.drain(..){match event {
            PlatformEvent::Quit=>app.running=false,
            PlatformEvent::SettingsChanged=>{app.reload=true;app.settings_changed=true;},
            PlatformEvent::SettingsClosed=>{app.settings=None;app.settings_profile=None;if app.agent_demo_mode!=0{app.agent_demo_mode=0;app.agent_projection_dirty=true;app.shared_dirty=true;}if app.source.resource_mode<2{trim_working_set();}},
            PlatformEvent::AgentOrbDemo(mode)=>{app.agent_demo_mode=mode;app.agent_demo_started=Instant::now();app.agent_projection_dirty=true;app.shared_dirty=true;},
            PlatformEvent::RebuildQuickSearch=>{app.quick_search.trigger_rebuild();},
            PlatformEvent::HotkeysRecording(recording)=>{app.recording=recording;if recording{unregister_global_hotkeys(app.controller.hwnd());}else{app.reload=true;}},
            PlatformEvent::DpiOrDisplayChanged=>topology_changed=true,
            PlatformEvent::DragChanged(dragging)=>for p in &mut panels{p.state.set_drag_suspended(dragging);if !dragging{p.renderer.invalidate_backdrop();}p.dirty=true;},
            PlatformEvent::RaiseRequested=>for p in &panels{p.host.force_raise_once();},
            PlatformEvent::ReopenRequested=>{app.user_hidden=false;reopen=true;app.shared_dirty=true;},
            PlatformEvent::Hotkey(_)|PlatformEvent::TrayLeftClick|PlatformEvent::TrayRightClick=>routed.push(event),
            _=>{},
        }}
        if !app.running{break;}
        let now=Instant::now();
        let any_animating = panels.iter().any(|p| p.animating);
        if !any_animating && now.duration_since(last_topology)>=Duration::from_secs(1){last_topology=now;
            let new=glint_platform::dpi::enumerate_displays();topology_changed|=new.len()!=displays.len()||new.iter().zip(&displays).any(|(a,b)|a.id!=b.id||a.geometry.monitor_left!=b.geometry.monitor_left||a.geometry.monitor_top!=b.geometry.monitor_top||a.geometry.work_top!=b.geometry.work_top||a.geometry.work_bottom!=b.geometry.work_bottom||a.geometry.work_left!=b.geometry.work_left||a.geometry.work_right!=b.geometry.work_right||a.geometry.dpi!=b.geometry.dpi||a.geometry.monitor_right!=b.geometry.monitor_right||a.geometry.monitor_bottom!=b.geometry.monitor_bottom);
            displays=new;
            let stamp=std::fs::metadata(&app.config_path).and_then(|m|m.modified()).ok();if stamp!=last_stamp{app.reload=true;last_stamp=stamp;}
            if app.themes.refresh(&mut app.source,false){app.shared_dirty=true;topology_changed=true;app.revision=app.revision.wrapping_add(1);
                if let Some(window)=app.settings.as_ref(){window.set_theme_errors(&app.themes.errors);let cfg=app.source.for_display(DisplayResolution{shown:true,profile_id:app.settings_profile,holding_rule:None});window.reload_config(&cfg);}}
        }
        if topology_changed{displays=glint_platform::dpi::enumerate_displays();if let Some(window)=app.settings.as_ref(){window.refresh_displays();}}
        if app.reload{app.reload_source();last_stamp=std::fs::metadata(&app.config_path).and_then(|m|m.modified()).ok();}
        if !any_animating && now.duration_since(last_rules)>=Duration::from_secs(1) {
            last_rules=now;if let Some(app_id)=glint_platform::screen_policy::foreground_identity(){foreground=app_id;}
            let running_apps=if app.source.basic.profile_rules.iter().any(|r|r.app.enabled&&r.while_running){glint_platform::screen_policy::running_apps()}else{Vec::new()};
            rule=app.source.basic.profile_rules.iter().position(|r|r.app.enabled&&if r.while_running{running_apps.iter().any(|a|r.app.matches(&a.name,&a.path))}else{r.app.matches(&foreground.name,&foreground.path)});
        }
        // Retain a hidden display's state, but release all resources when it disconnects.
        panels.retain(|p|displays.iter().any(|d|d.id==p.display.id));
        for display in &displays {
            let resolution=app.source.resolve_display(&display.id,display.primary,rule,app.settings.is_some());
            if let Some(p)=panels.iter_mut().find(|p|p.display.id==display.id){p.sync(display,resolution,&app.source,topology_changed,app.revision);}
            else if resolution.shown{match Panel::new(display,resolution,&app.source,app.revision){Ok(p)=>panels.push(p),Err(error)=>log_line(&format!("Could not create display {}: {error}",display.id))}}
        }
        if reopen{let i=cursor_panel(&panels);app.open_settings(i.and_then(|i|panels.get(i)));}
        for event in routed {if let Some(i)=cursor_panel(&panels){panels[i].event(event,&mut app);}
            else{match event{PlatformEvent::Hotkey(id)=>if !app.recording&&let Some((kind,_))=glint_platform::hotkey::configured_hotkey_id(id){match kind{
                HotkeyKind::OpenSettings=>{if let Some(window)=app.settings.take(){window.close();}else{app.open_settings(None);}},
                HotkeyKind::Hide=>app.user_hidden=!app.user_hidden,
                HotkeyKind::NextProfile=>app.next_profile(),
                HotkeyKind::QuickSearch=>{if app.source.basic.quick_search_enabled { app.quick_search.toggle(); }},
                HotkeyKind::Refresh=>spawn_bg_scan(Arc::clone(&app.agents_bg),Arc::clone(&app.usage_bg),app.source.clone(),true),_=>{}}},
                PlatformEvent::TrayLeftClick|PlatformEvent::TrayRightClick=>app.open_settings(None),_=>{}}}}
        for p in &mut panels {let mut events=Vec::new();if !p.host.pump_events(&mut events){app.running=false;break;}
            for event in events{p.event(event,&mut app);}}
        if !app.running{break;}
        if let Some(popup)=app.popup.as_mut() {
            let mut close_popup=false;
            let mut refresh_sound=false;
            for act in popup.poll_actions() {
                match act {
                    ControlPopupAction::Close => close_popup = true,
                    ControlPopupAction::SelectAudioOutput(id) => {
                        app.audio.set_default_output(&id);
                        refresh_controls_snapshot(&mut app.audio, &mut app.controls, &mut app.data);
                        refresh_sound = true;
                        app.shared_dirty = true;
                    }
                    ControlPopupAction::SetAppVolume { targets, volume } => {
                        app.audio.set_app_volume(&targets, volume);
                    }
                    ControlPopupAction::SetAppMute { targets, muted } => {
                        app.audio.set_app_mute(&targets, muted);
                    }
                    ControlPopupAction::SelectScreenTimeout(secs) => {
                        app.controls.set_screen_timeout_seconds(secs);
                        refresh_controls_snapshot(&mut app.audio, &mut app.controls, &mut app.data);
                        app.shared_dirty = true;
                    }
                }
            }
            if close_popup {
                app.popup = None;
            } else if let Some(popup) = app.popup.as_mut() {
                let active_theme = panels.iter().find(|p| p.state.expanded).map(|p| p.state.theme);
                let is_light = active_theme.is_some_and(|t| t.is_light());
                let is_glass = active_theme.is_some_and(|t| t.is_glass());
                if refresh_sound {
                    popup.update_sound_details(app.audio.list_audio_details(), is_light, is_glass);
                    app.last_popup_refresh = now;
                } else if !popup.is_dragging() && now.duration_since(app.last_popup_refresh) >= Duration::from_millis(1200) {
                    app.last_popup_refresh = now;
                    match popup.kind_tag() {
                        PopupKindTag::Sound => popup.update_sound_details(app.audio.list_audio_details(), is_light, is_glass),
                        PopupKindTag::ScreenTimeout => popup.update_screen_timeout(app.controls.screen_timeout_seconds(), is_light, is_glass),
                    }
                }
            }
        }
        if app.reload{app.reload_source();for p in &mut panels{let r=app.source.resolve_display(&p.display.id,p.display.primary,rule,app.settings.is_some());let display=p.display.clone();p.sync(&display,r,&app.source,false,app.revision);}}
        let mut request=glint_core::MonitorRequest{interval_ms:2000,gpu_source:glint_core::GpuUsageSource::Windows,
            traffic_period:app.source.monitor_options.traffic_period,..Default::default()};
        for p in &mut panels {
            if p.hidden||app.user_hidden||!p.resolution.shown {p.monitor_linger.clear();continue;}
            let monitor_enabled=p.config.page_is_visible(PageKind::Monitor);
            if !monitor_enabled{p.monitor_linger.clear();}
            let expanded=monitor_enabled&&p.state.expanded&&p.state.current_page==PageKind::Monitor;
            let compact=!p.state.expanded&&!p.state.line_mode&&app.data.hub.transfer_progress.is_none()&&
                p.config.collapsed_pref().parts.iter().any(|part|part.shown&&part.part==glint_core::CompactPart::Monitor);
            let layout=glint_ui::views::monitor::page_layout(compute_layout(&p.state,0).body,&p.config,&p.ui);
            let mut page=glint_ui::views::monitor::page_request(&p.state,&p.config,&p.ui);
            page.hold_processes=expanded&&layout.processes.is_some_and(|r|p.ui.hovered_pt.is_some_and(|(x,y)|r.contains(x,y)));
            let retained=p.monitor_linger.request(start.elapsed().as_millis() as u64,expanded.then_some(page),
                glint_ui::views::monitor::page_request(&p.state,&p.config,&p.ui),p.config.resource_mode);
            let mut r=p.config.monitor_request(false,false,compact);
            r.merge(retained);
            if start.elapsed()<Duration::from_secs(2)&&monitor_enabled{r.merge(glint_ui::views::monitor::warm_request(&p.config));}
            request.merge(r);
            if expanded{request.traffic_period=page.traffic_period;}
        }
        app.monitor.request(request);
        if let Some(error)=app.controls.take_error().or_else(||app.clipboard.take_save_error()) {
            for panel in &mut panels { panel.ui.show_toast(error.clone()); panel.dirty=true; }
        }
        if let Some(snapshot)=app.monitor.poll(){
            for p in &mut panels{if snapshot.process_state.ready(){let list=match p.ui.process_sort{ProcessSort::Cpu=>&snapshot.top_cpu_procs,ProcessSort::Memory=>&snapshot.top_mem_procs};
                if p.ui.selected_proc_pid.is_some_and(|pid|!list.iter().any(|e|e.pid==pid&&p.ui.selected_proc_created==Some(e.created_at))){
                    p.ui.selected_proc_pid=None;p.ui.selected_proc_created=None;p.ui.selected_proc_entry=None;p.ui.confirm_kill_pid=None;
                }}}
            app.data.monitor=snapshot;app.shared_dirty=true;
        }
        let wave_visible=panels.iter().any(|p|!p.hidden&&!p.state.expanded&&!p.state.line_mode&&!p.ui.device_notice.active()&&p.config.audio_wave_enabled&&p.state.animations_enabled)
            &&(app.data.audio.playing||app.data.audio.sound_active);
        let audio_interval=if wave_visible{66}else{250};
        if now.duration_since(last_audio)>=Duration::from_millis(audio_interval){let dt=now.duration_since(last_audio).as_secs_f32();last_audio=now;
            let music=panels.iter().find(|p|!p.hidden&&p.state.expanded&&p.state.current_page==PageKind::Music)
                .or_else(||panels.iter().find(|p|!p.hidden&&p.display.primary)).map(|p|&p.config.music).unwrap_or(&app.source.music);
            let need_lyrics=panels.iter().any(|p|!p.hidden&&((p.config.music_page_enabled&&p.config.music.show_lyrics)
                ||(p.config.compact_show_music&&p.config.music_compact_text==2)));
            app.audio.configure_music(music,need_lyrics);let audio=app.audio.sample(dt);
            let timeline_visible=panels.iter().any(|p|!p.hidden&&((p.state.expanded&&p.state.current_page==PageKind::Music)
                ||(p.state.line_mode&&p.config.music.indicator_progress)));
            app.shared_dirty|=!app.data.audio.same_presentation(&audio)
                ||timeline_visible&&app.data.audio.media.position_sec!=audio.media.position_sec;
            app.data.audio=audio;
            if let Some(settings)=app.settings.as_ref(){settings.update_music_sources(&app.data.audio.media.sources);}
            for p in &mut panels {p.state.set_live_audio(p.config.audio_wave_enabled&&p.state.animations_enabled&&!p.state.line_mode&&
                ((app.data.audio.has_session&&app.data.audio.playing)||app.data.audio.sound_active),app.data.audio.levels);}}
        if app.localsend.is_active() && now.duration_since(last_localsend)>=Duration::from_millis(160) {
            last_localsend=now;
            app.localsend.poll();
            let peers=app.localsend.peers();
            let active_tr=app.localsend.active_transfer();
            let offer=app.localsend.incoming_offer();
            let err=app.localsend.error();
            let (progress,label)=app.localsend.transfer_status();
            let mut changed = peers!=app.data.hub.localsend_peers
                || err!=app.data.hub.localsend_error
                || progress!=app.data.hub.transfer_progress
                || label!=app.data.hub.transfer_label
                || offer.as_ref().map(|o|(&o.peer_fingerprint,&o.peer_alias,&o.summary,o.total_bytes,o.file_count,o.is_text,o.mobile))
                    != app.data.hub.incoming_offer.as_ref().map(|o|(&o.peer_fingerprint,&o.peer_alias,&o.summary,o.total_bytes,o.file_count,o.is_text,o.mobile))
                || active_tr.as_ref().map(|t|(t.phase,(t.fraction*100.0) as i32)) != app.data.hub.active_transfer.as_ref().map(|t|(t.phase,(t.fraction*100.0) as i32));
            app.data.hub.localsend_peers=peers;
            app.data.hub.localsend_searching=app.localsend.is_searching();
            app.data.hub.localsend_error=err;
            app.data.hub.active_transfer=active_tr;
            app.data.hub.incoming_offer=offer;
            app.data.hub.transfer_progress=progress;
            app.data.hub.transfer_label=label;
            let got_files=app.localsend.take_received_files();
            if !got_files.is_empty() {
                for f in got_files {
                    app.data.hub.files.retain(|x|x.path!=f.path);
                    app.data.hub.files.insert(0,f);
                }
                app.data.hub.files.truncate(60);
                app.clipboard.save_to_disk(&app.shelf_path,&app.data.hub.files);
                changed=true;
            }
            let got_texts=app.localsend.take_received_texts();
            if !got_texts.is_empty() {
                for (text,from) in got_texts {
                    app.clipboard.accept_remote_text(&text,&from,&app.data.clock_hhmm,app.source.clipboard_max_items);
                }
                app.data.hub.clips=app.clipboard.items().to_vec();
                app.clipboard.save_to_disk(&app.shelf_path,&app.data.hub.files);
                changed=true;
            }
            if changed { app.shared_dirty=true; }
        }
        // Consume event-published Bluetooth changes without the one-second data
        // cadence or animation gate. No native enumeration occurs on this path.
        if app.controls.bluetooth_changed() {
            refresh_controls_snapshot(&mut app.audio,&mut app.controls,&mut app.data);
            app.shared_dirty=true;
        }
        if !any_animating && now.duration_since(last_data)>=Duration::from_secs(1) {
            last_data=now;app.data.clock_hhmm=local_clock_hhmm();app.data.clock_hhmmss=local_clock_hhmmss();app.data.clock_date=glint_platform::hotkey::local_clock_date(&app.source.language);
            if app.source.clipboard_record&&app.clipboard.poll_with_limit(&app.data.clock_hhmm,app.source.clipboard_max_items){app.data.hub.clips=app.clipboard.items().to_vec();app.clipboard.save_to_disk(&app.shelf_path,&app.data.hub.files);}
            for f in &mut app.data.hub.files { f.missing = !f.path.exists(); }
            refresh_controls_snapshot(&mut app.audio,&mut app.controls,&mut app.data);
            let motion=glint_platform::motion::system_motion_enabled();
            if motion!=app.system_motion{app.system_motion=motion;for p in &mut panels{p.state.apply_motion_prefs(p.config.animations_enabled&&motion,p.config.anim_duration_ms,p.config.expand_delay_ms,p.config.collapse_delay_ms,p.config.collapsed_height_dip);p.dirty=true;}}
            let minute=glint_core::theme_resolver::parse_time(&app.data.clock_hhmm).unwrap_or(0);
            for p in &mut panels{let doc=p.config.active_theme_document(app.data.controls.dark_mode_on,minute);p.state.theme=doc.kind();p.config.active_theme=Some(doc);}
            app.shared_dirty=true;
        }
        let usage_interval = Duration::from_secs(app.source.usage_settings.refresh_seconds.clamp(30, 86_400) as u64);
        let usage_busy = app.usage_bg.try_lock().map(|slot| slot.syncing).unwrap_or(true);
        let usage_due = !usage_busy && !app.data.usage.syncing && now.duration_since(last_usage_scan) >= usage_interval;
        let agent_interval=Duration::from_millis(if panels.iter().any(|p|p.state.expanded&&p.state.current_page==PageKind::Agents){1500}else{5000});
        if !any_animating && (now.duration_since(last_scan) >= agent_interval || usage_due) {
            if now.duration_since(last_scan) >= agent_interval { last_scan = now; }
            if usage_due { last_usage_scan = now; }
            spawn_bg_scan(Arc::clone(&app.agents_bg), Arc::clone(&app.usage_bg), app.source.clone(), usage_due);
        }
        if now.duration_since(last_settings_refresh)>=Duration::from_millis(250) {
            last_settings_refresh=now;
            if let Some(window)=app.settings.as_ref(){window.set_hotkey_problems(&app.hotkey_problems);window.update_devices(&app.data.controls);window.update_monitor(&app.data.monitor);window.update_usage(&app.data.usage);window.set_theme_errors(&app.themes.errors);}
        }
        if let Ok(mut slot)=app.agents_bg.try_lock()&&let Some(mut value)=slot.snapshot.take(){
            value.inbox=std::mem::take(&mut app.data.agents.inbox); app.data.agents=value;app.shared_dirty=true;app.agent_projection_dirty=true;
        }
        let agent_ms=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
        if app.agent_projection_dirty||agent_ms.saturating_sub(app.last_agent_clock)>=100 {
            app.last_agent_clock=agent_ms;
            let agent_now=agent_ms/1000;let clock_changed=app.data.agents.observed_epoch_sec!=agent_now;
            app.data.agents.observed_epoch_sec=agent_now;
            if app.agent_projection_dirty||clock_changed {
                let hidden=glint_core::AgentProvider::ALL.into_iter().filter(|p|!app.source.watches_agent(*p)).collect();
                app.agent_dock.refresh(&app.data.agents,agent_ms,&hidden);app.agent_projection_dirty=false;
            }
            let dock=if app.agent_demo_mode!=0 {
                demo_dock_sessions(app.agent_demo_mode, app.agent_demo_started.elapsed().as_secs_f32())
            } else {
                app.agent_dock.tick(agent_ms,app.source.agent_dock_auto_hide)
            };
            let changed=!app.data.agents.dock_sessions().eq(dock.iter());
            app.data.agents.dock=Some(dock);app.shared_dirty|=changed||clock_changed;
        }
        if let Ok(mut slot)=app.usage_bg.try_lock(){
            let sync_interval_sec = app.source.usage_settings.refresh_seconds.clamp(30, 86_400);
            if let Some(value)=slot.snapshot.take(){
                app.data.usage=value;
                app.data.usage.syncing = slot.syncing;
                app.data.usage.sync_cycle_start = Some(last_usage_scan);
                app.data.usage.sync_interval_sec = sync_interval_sec;
                app.shared_dirty=true;
            }
            if app.data.usage.syncing!=slot.syncing{
                if !slot.syncing {
                    last_usage_scan=now;
                    app.data.usage.sync_cycle_start = Some(now);
                }
                app.data.usage.syncing=slot.syncing;app.shared_dirty=true;
            }
            if app.data.usage.sync_interval_sec != sync_interval_sec {
                app.data.usage.sync_interval_sec = sync_interval_sec;
                app.shared_dirty = true;
            }
            if app.data.usage.sync_cycle_start.is_none() {
                app.data.usage.sync_cycle_start = Some(last_usage_scan);
            }
            if slot.first_read_ended&&!app.data.usage.first_read_ended{app.data.usage.first_read_ended=true;app.shared_dirty=true;}
        }
        if app.shared_dirty{for p in &mut panels{p.dirty=true;}app.shared_dirty=false;}
        let frame_now=Instant::now();
        let mut wait=200;
        if let Some(popup)=app.popup.as_mut() {
            let pdt=frame_now.duration_since(last_popup_tick).as_secs_f32().clamp(0.001,0.05);
            last_popup_tick=frame_now;
            if popup.tick(pdt) {
                wait=0;
            }
        } else {
            last_popup_tick=frame_now;
        }
        for p in &mut panels{wait=wait.min(p.advance(&mut app,frame_now,start));}
        if memory.step(start.elapsed().as_millis() as u64,app.settings.is_some()||panels.iter().any(|p|p.state.expanded||p.state.hovered),app.source.resource_mode){trim_working_set();}
        if !startup_trimmed&&start.elapsed()>=Duration::from_secs(3)&&!panels.iter().any(|p|p.animating){startup_trimmed=true;if app.source.resource_mode<2{trim_working_set();}}
        if wait == 0 {
            let before_flush = Instant::now();
            if unsafe { windows::Win32::Graphics::Dwm::DwmFlush() }.is_err()
                || before_flush.elapsed() < Duration::from_millis(2)
            {
                unsafe { let _ = MsgWaitForMultipleObjects(None, false, 4, QS_ALLINPUT); }
            }
        } else {
            unsafe{let _=MsgWaitForMultipleObjects(None,false,wait,QS_ALLINPUT);}
        }
    }
    if let Some(popup)=app.popup.take(){popup.close();}
    if let Some(window)=app.settings.take(){window.close();}
    app.clipboard.save_to_disk(&app.shelf_path,&app.data.hub.files);
    if !app.clipboard.flush_saves(Duration::from_secs(5)){log_line("Clipboard saving did not complete successfully before shutdown.");}
    unregister_global_hotkeys(app.controller.hwnd());
    log_line("=== Glint shutdown ===");Ok(())
}

#[cfg(test)]mod pointer_hover_tests {
    use super::*;

    fn fixture()->(IslandState,AppSnapshot,GlintConfig,UiViewState){
        let mut state=IslandState::new(glint_core::ThemeKind::Dark,false,false);
        state.hover_to_expand=true;state.expand_delay_ms=0;state.set_expanded(false);state.settle_geometry();
        let cfg=GlintConfig::default();let mut data=AppSnapshot::default();
        data.agents.sessions.push(glint_core::AgentSession{key:"test".into(),phase:glint_core::AgentPhase::Thinking,..Default::default()});
        (state,data,cfg,UiViewState::default())
    }
    fn maybe_live_orb(state:&IslandState,data:&AppSnapshot,cfg:&GlintConfig,ui:&UiViewState)->Option<(f32,f32,f32)>{
        glint_ui::input_regions_with_ui(state,data,cfg,ui).into_iter().find_map(|r|match r{
            glint_core::runtime_policy::InputRegion::Ellipse{x,y,rx,ry}
                if glint_ui::orb_at_point(state,data,cfg,ui,x,y).is_some()=>Some((x,y,rx.min(ry))),
            glint_core::runtime_policy::InputRegion::Circle{x,y,r}
                if glint_ui::orb_at_point(state,data,cfg,ui,x,y).is_some()=>Some((x,y,r)),
            _=>None,
        })
    }
    fn live_orb(state:&IslandState,data:&AppSnapshot,cfg:&GlintConfig,ui:&UiViewState)->(f32,f32,f32){
        maybe_live_orb(state,data,cfg,ui).expect("active orb input ellipse")
    }
    fn hover_at(state:&mut IslandState,data:&AppSnapshot,cfg:&GlintConfig,ui:&mut UiViewState,x:f32,y:f32){
        let inside=glint_ui::hit_test_point_with_ui(state,data,cfg,ui,x,y);
        // Preserve click coordinates even when this input region is not an expansion target.
        ui.hovered_pt=inside.then_some((x,y));
        let over=pointer_content_over(state,data,cfg,ui,x,y,inside);
        content_hover(state,data,cfg,over);
    }
    fn dwell(state:&mut IslandState,data:&AppSnapshot,cfg:&GlintConfig,frames:usize){
        for _ in 0..frames{let hold=compact_offer_pending(state,data,cfg);state.step_hover_auto(0.016,hold);}
    }

    #[test]fn collapsed_orb_hover_never_expands_with_zero_or_delayed_hover_on_any_edge(){
        for edge in [ScreenEdge::Top,ScreenEdge::Bottom,ScreenEdge::Left,ScreenEdge::Right]{
            for height in [36.0,52.0]{for delay in [0,300]{for motion in [false,true]{
                let (mut state,data,cfg,mut ui)=fixture();
                state.set_edge_frame(edge,1920.0,1080.0);
                state.apply_motion_prefs(motion,260,delay,60,height);state.set_compact_depth(height);state.settle_geometry();
                ui.agent_dock.sync(&data.agents.sessions,true,false);
                let page=state.current_page;let (x,y,r)=live_orb(&state,&data,&cfg,&ui);
                for (px,py) in [(x,y),(x-r*0.95,y),(x+r*0.95,y),(x,y-r*0.95),(x,y+r*0.95)]{
                    hover_at(&mut state,&data,&cfg,&mut ui,px,py);dwell(&mut state,&data,&cfg,120);
                    assert!(!state.expanded&&!state.hovered,"{edge:?}, {height}, {delay}, {motion}");
                    assert_eq!(state.current_page,page);assert_eq!(ui.hovered_pt,Some((px,py)));
                    assert_eq!(hit_test_click_with_mods(&state,&data,&cfg,&ui,px,py,false).0,UiAction::BounceAgentOrb);
                }
            }}}
        }
    }

    #[test]fn moving_from_pill_to_orb_cancels_pending_expansion_and_restarts_pill_dwell(){
        let (mut state,data,cfg,mut ui)=fixture();state.expand_delay_ms=300;
        let pill=compute_layout(&state,0).island;let (px,py)=(pill.x+pill.w*0.5,pill.y+pill.h*0.5);
        hover_at(&mut state,&data,&cfg,&mut ui,px,py);dwell(&mut state,&data,&cfg,15);
        assert!(state.hovered&&!state.expanded);
        let (x,y,_)=live_orb(&state,&data,&cfg,&ui);
        hover_at(&mut state,&data,&cfg,&mut ui,x,y);dwell(&mut state,&data,&cfg,120);
        assert!(!state.hovered&&!state.expanded);
        hover_at(&mut state,&data,&cfg,&mut ui,px,py);dwell(&mut state,&data,&cfg,6);assert!(!state.expanded);
        dwell(&mut state,&data,&cfg,14);assert!(state.expanded);
    }

    #[test]fn orb_hover_does_not_bypass_incoming_offer_hold_but_keeps_click_available(){
        let (mut state,mut data,cfg,mut ui)=fixture();
        data.hub.incoming_offer=Some(glint_core::IncomingTransferOffer{peer_fingerprint:"test".into(),peer_alias:"phone".into(),
            mobile:true,summary:"image".into(),is_text:false,file_count:1,total_bytes:20});
        let (x,y,_)=live_orb(&state,&data,&cfg,&ui);
        hover_at(&mut state,&data,&cfg,&mut ui,x,y);dwell(&mut state,&data,&cfg,120);
        assert!(!state.expanded&&!state.hovered&&state.hover_to_expand);
        assert_eq!(hit_test_click_with_mods(&state,&data,&cfg,&ui,x,y,false).0,UiAction::BounceAgentOrb);
    }

    #[test]fn ordinary_pill_hover_still_respects_the_users_hover_setting(){
        for enabled in [false,true]{for delay in [0,300]{
            let (mut state,data,cfg,mut ui)=fixture();state.hover_to_expand=enabled;state.expand_delay_ms=delay;
            let r=compute_layout(&state,0).island;
            hover_at(&mut state,&data,&cfg,&mut ui,r.x+r.w*0.5,r.y+r.h*0.5);dwell(&mut state,&data,&cfg,60);
            assert_eq!(state.expanded,enabled);assert_eq!(state.hover_to_expand,enabled);
        }}
    }

    #[test]fn hovering_an_already_open_orb_keeps_the_panel_open(){
        let (mut state,data,cfg,mut ui)=fixture();state.set_expanded(true);state.settle_geometry();
        let (x,y,_)=live_orb(&state,&data,&cfg,&ui);
        hover_at(&mut state,&data,&cfg,&mut ui,x,y);dwell(&mut state,&data,&cfg,120);
        assert!(state.expanded&&state.hovered);
        let over=pointer_content_over(&state,&data,&cfg,&ui,x,y,false);assert!(!over);
        content_hover(&mut state,&data,&cfg,over);dwell(&mut state,&data,&cfg,120);assert!(!state.expanded);
    }

    #[test]fn entering_and_retracting_orbs_do_not_trigger_expansion_over_the_pill_or_grips(){
        for edge in [ScreenEdge::Top,ScreenEdge::Bottom,ScreenEdge::Left,ScreenEdge::Right]{
            let (mut state,data,cfg,mut ui)=fixture();state.set_edge_frame(edge,1920.0,1080.0);state.settle_geometry();
            ui.agent_dock.sync(&data.agents.sessions,true,true);
            let mut checked=0;
            for _ in 0..28{
                ui.agent_dock.step(0.016,true);let Some((x,y,_))=maybe_live_orb(&state,&data,&cfg,&ui)else{continue;};checked+=1;
                hover_at(&mut state,&data,&cfg,&mut ui,x,y);dwell(&mut state,&data,&cfg,1);state.tick_panel(0.016);
                assert!(!state.expanded&&!state.hovered);
            }
            assert!(checked>=20);
            state.set_expanded(true);state.settle_geometry();state.set_expanded(false);
            for _ in 0..32{
                state.tick_panel(0.016);let (x,y,_)=live_orb(&state,&data,&cfg,&ui);
                hover_at(&mut state,&data,&cfg,&mut ui,x,y);dwell(&mut state,&data,&cfg,1);
                assert!(!state.expanded&&!state.hovered);
            }
        }
    }

    #[test]fn orb_click_hit_area_and_press_rebound_remain_available_without_hover_expansion(){
        let (mut state,data,cfg,mut ui)=fixture();ui.agent_dock.sync(&data.agents.sessions,true,false);
        let (x,y,before)=live_orb(&state,&data,&cfg,&ui);
        hover_at(&mut state,&data,&cfg,&mut ui,x,y);assert!(!state.expanded);
        assert_eq!(hit_test_click_with_mods(&state,&data,&cfg,&ui,x,y,false).0,UiAction::BounceAgentOrb);
        ui.agent_dock.press(glint_ui::orb_at_point(&state,&data,&cfg,&ui,x,y));
        ui.agent_dock.sync(&data.agents.sessions,true,true);ui.agent_dock.step(0.05,true);
        let (x,y,pressed)=live_orb(&state,&data,&cfg,&ui);assert!(pressed<before);
        hover_at(&mut state,&data,&cfg,&mut ui,x,y);assert!(!state.expanded);
        assert_eq!(hit_test_click_with_mods(&state,&data,&cfg,&ui,x,y,false).0,UiAction::BounceAgentOrb);
        ui.agent_dock.press(None);ui.agent_dock.sync(&data.agents.sessions,true,true);
        for _ in 0..16{ui.agent_dock.step(0.016,true);}
        assert!((live_orb(&state,&data,&cfg,&ui).2-before).abs()<0.001);
    }
    #[test]fn orb_press_only_changes_visual_feedback_not_navigation_focus_or_task_state(){
        for expanded in [false,true]{
            let (mut state,data,cfg,mut ui)=fixture();state.set_expanded(expanded);state.settle_geometry();
            ui.hub_searching=true;ui.hub_query="unchanged".into();
            let page=state.current_page;let hover=state.hovered;let key=data.agents.sessions[0].visual_key();
            let (x,y,_)=live_orb(&state,&data,&cfg,&ui);
            assert!(begin_orb_press(&state,&data,&cfg,&mut ui,x,y));
            assert!(ui.pointer_held&&ui.pressed_action==Some(UiAction::BounceAgentOrb));
            assert_eq!((state.expanded,state.current_page,state.hovered),(expanded,page,hover));
            assert!(ui.hub_searching&&ui.hub_query=="unchanged");assert_eq!(data.agents.sessions[0].visual_key(),key);
        }
    }
    #[test]fn pending_offer_prevents_zero_delay_hover_expansion_but_not_click_expansion(){
        let mut state=IslandState::new(glint_core::ThemeKind::Dark,false,false);
        state.hover_to_expand=true;state.expand_delay_ms=0;state.set_expanded(false);state.settle_geometry();
        let mut cfg=GlintConfig::default();cfg.compact_show_transfer=true;
        let mut data=AppSnapshot::default();data.hub.incoming_offer=Some(glint_core::IncomingTransferOffer{
            peer_fingerprint:"test".into(),peer_alias:"phone".into(),mobile:true,summary:"file.png".into(),
            is_text:false,file_count:1,total_bytes:100,
        });
        content_hover(&mut state,&data,&cfg,true);assert!(!state.expanded);assert!(state.hovered&&state.hover_to_expand);
        for _ in 0..60{let held=compact_offer_pending(&state,&data,&cfg);state.step_hover_auto(0.016,held);}
        assert!(!state.expanded);state.set_expanded(true);assert!(state.expanded);
        state.set_expanded(false);content_hover(&mut state,&data,&cfg,false);data.hub.incoming_offer=None;
        content_hover(&mut state,&data,&cfg,true);assert!(state.expanded);
    }
}
