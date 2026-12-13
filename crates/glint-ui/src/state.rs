use glint_core::{
    AgentProvider, ClipKind, EasedValue, MonitorDetailKind, PageKind, PowerPlan, ProcessSort,
    UsagePeriod,
};
pub use crate::gestures::{PanelResize, CollapsedDrag};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HubDragSource {
    Clip,
    File,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HubDrag {
    pub source: HubDragSource,
    pub clip_ids: Vec<u64>,
    pub file_idx: Option<usize>,
    pub label: String,
    pub start_x: f32,
    pub start_y: f32,
    pub cur_x: f32,
    pub cur_y: f32,
    pub active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliderKind {
    Volume,
    Brightness,
}

/// Relative vertical drag state for Volume / Brightness capsules (prevents accidental tap-to-jump
/// ear-blasting while allowing silky iOS-style vertical slide adjustment from the current value).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SliderDrag {
    pub kind: SliderKind,
    pub start_y: f32,
    pub start_value: f32,
    pub track_h: f32,
    pub moved: bool,
    pub started_in_icon: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentFilter {
    All,
    Active,
    Ended,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiAction {
    None,
    ExpandFromPill { u: f32, v: f32 },
    SwitchPage(PageKind),
    BounceAgentOrb,
    CycleTheme,
    OpenSettings,
    RefreshAll,
    Collapse,
    RippleOnly { u: f32, v: f32 },

    // Control Center actions (BrimDeck 10x3 grid)
    ToggleDarkMode,
    ToggleKeepAwake,
    ToggleMicMute,
    ToggleAirplane,
    ToggleHotspot,
    CycleProjection,
    CycleScreenTimeout,
    SetPowerPlan(PowerPlan),
    CyclePowerPlan,
    OpenWifiSettings,
    OpenBluetoothSettings,
    OpenAudioOutputSettings,
    ToggleMute,
    SetVolume(u8),
    SetBrightness(u8),

    // Hardware Monitor actions
    SelectMonitorDetail(Option<MonitorDetailKind>),
    SelectGpu(usize),
    SetProcessSort(ProcessSort),
    SelectProcess(u32),
    OpenProcessFolder(u32),
    KillProcess(u32),

    // Usage actions
    CycleUsagePeriod,
    SelectUsageDetail(Option<usize>),
    OpenUsageModelDetails { provider: glint_core::UsageProviderId, days: u32 },
    CloseUsageModelDetails,
    ToggleUsageModelApp(glint_core::UsageProviderId),
    SetUsageModelDays(u32),
    CycleUsageCustomRange,
    FlipUsageQuotaPage(u64),
    UsageAppPage(i32),
    OpenUsageTopUp(glint_core::UsageProviderId),

    // Transfer Hub actions (shelf-redesign-v1 + BrimDeck LocalSend v2)
    SetClipTab(bool),
    SetHubKindFilter(Option<ClipKind>),
    CycleHubKindFilter,
    SetHubCategoryFilter(usize), // 0 = none, 1 = fav, 2+ = custom category idx+2
    BeginAddHubCategory,
    ToggleClipPause,
    SelectClipDetail(Option<usize>),
    ToggleHubSearch,
    FocusHubSearch,
    ClearHubSearch,
    PasteClip(usize),
    PasteClipPlain(usize),
    PasteClipColorRgb(usize),
    PasteClipColorHsl(usize),
    OpenClipUrl(usize),
    SaveClipToFile(usize),
    ToggleSelectClip(u64),
    ClearClipSelection,
    MergePasteSelected,
    StartSequentialPaste,
    StepSequentialPaste,
    StopSequentialPaste,
    PinSelectedClips,
    DeleteSelectedClips,
    CopyClip(usize),
    PinClip(usize),
    DeleteClip(usize),
    ClearClips,
    ToggleLocalSend,
    FindLocalSendPeers,
    AcceptLocalSendOffer,
    RefuseLocalSendOffer,
    CancelLocalSendTransfer,
    ClickLocalSendPeer(usize),
    OpenStagedFile(usize),
    RevealStagedFile(usize),
    PasteStagedFile(usize),
    RemoveStagedFile(usize),
    ClearStagedFiles,
    CleanMissingFiles,
    SendFileToPeer(usize),

    // Agent Workbench actions
    SetAgentFilter(AgentFilter),
    ToggleAgentProvider(AgentProvider),
    MarkAllAgentsRead,
    AgentPrevPage,
    AgentNextPage,
    ActivateAgentWindow(usize),
    CopyAgentResume(usize),

    // Music actions (shared by Control Center embedded Music card + Music page)
    OpenMediaSources,
    MediaSource(bool),
    MediaSeek(f64),
    AdjustVolume(i32),
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    MediaRepeat,
    MediaLike,
    OpenMusicPlayer,
}

impl UiAction {
    pub fn matches_release(self, release: Self) -> bool {
        match (self, release) {
            (Self::ExpandFromPill { .. }, Self::ExpandFromPill { .. })
            | (Self::RippleOnly { .. }, Self::RippleOnly { .. }) => true,
            _ => self == release,
        }
    }
}

#[derive(Debug, Clone)]
pub struct UiViewState {
    pub device_notice: crate::DeviceNoticeMotion,
    pub agent_dock: crate::agent_dock::AgentDockMotion,
    pub monitor_detail: Option<MonitorDetailKind>,
    pub monitor_leaving: Vec<(Option<MonitorDetailKind>, f32)>,
    pub monitor_crossfade: EasedValue,
    pub monitor_expanded: bool,
    pub selected_gpu_idx: usize,
    pub selected_gpu_key: Option<String>,
    pub selected_gpu_override: bool,
    pub monitor_disk_scroll: usize,
    pub monitor_eased: [EasedValue;4],
    pub monitor_known: [bool;4],
    pub monitor_gpu: String,
    pub monitor_gpu_source: glint_core::GpuUsageSource,
    pub monitor_core_ids:Vec<(u16,u8)>,
    pub monitor_core_eased:Vec<EasedValue>,
    pub monitor_core_known:Vec<bool>,
    pub process_sort: ProcessSort,
    pub proc_scroll: usize,
    pub selected_proc_pid: Option<u32>,
    pub selected_proc_created: Option<u64>,
    pub selected_proc_entry: Option<glint_core::ProcEntry>,
    pub confirm_kill_pid: Option<u32>,
    pub dragging_slider: Option<SliderDrag>,
    pub music_gesture_start: Option<(f32,f32)>,
    pub music_seek_seconds: Option<f64>,
    pub music_seek_identity:Option<(String,String,String)>,
    pub music_swipe:glint_core::music::MusicSwipe,
    pub pointer_held: bool,
    pub pressed_action: Option<UiAction>,
    pub resizing_panel: Option<PanelResize>,
    pub collapsed_drag: Option<CollapsedDrag>,
    pub move_armed: bool,
    pub move_away_sec: f32,
    pub hover_reentry: bool,
    pub device_scroll_dip: f32,
    pub power_pill: EasedValue,
    pub power_pill_synced: bool,
    pub popup_dim: EasedValue,
    pub usage_period: UsagePeriod,
    pub usage_detail_idx: Option<usize>,
    pub usage_model_details_open: bool,
    pub usage_model_apps: Vec<glint_core::UsageProviderId>,
    pub usage_model_days: u32,
    pub usage_custom_days: Option<(u32, u32)>,
    pub usage_model_scroll: usize,
    pub usage_app_page: usize,
    pub usage_quota_pages: std::collections::BTreeMap<u64, usize>,
    pub clip_scroll: usize,
    pub file_scroll: usize,
    pub clip_favorites_only: bool,
    pub hub_kind_filter: Option<ClipKind>,
    pub hub_cat_filter: Option<String>,
    pub hub_adding_cat: bool,
    pub hub_new_cat_name: String,
    pub hub_selected_clips: Vec<u64>,
    pub hub_paste_queue: Option<(Vec<u64>, usize)>,
    pub hub_drag: Option<HubDrag>,
    pub hub_tray_w: EasedValue,
    pub hub_tray_synced: bool,
    pub hub_key_mode: bool,
    pub hub_flash_file_id: Option<u64>,
    pub hub_flash_text: String,
    pub clip_detail_idx: Option<usize>,
    pub hub_searching: bool,
    pub hub_query: String,
    pub copied_clip_id: Option<u64>,
    pub copied_toast_sec: f32,
    pub agent_filter: AgentFilter,
    pub agent_provider_filter: Option<AgentProvider>,
    pub agent_recent_page: usize,
    pub agent_hidden_sources: std::collections::HashSet<AgentProvider>,
    pub agent_scroll: f32,
    pub agent_page_fade: EasedValue,
    pub agents_read_before_epoch: u64,
    pub music_repeat: bool,
    pub music_liked: bool,
    pub status_toast: Option<String>,
    pub status_toast_sec: f32,
    pub hovered_pt: Option<(f32, f32)>,
}

impl Default for UiViewState {
    fn default() -> Self {
        Self {
            device_notice: Default::default(),
            agent_dock: Default::default(),
            monitor_detail: None,
            monitor_leaving: Vec::new(),
            monitor_crossfade: EasedValue::new(1.0, EasedValue::DEFAULT_SEC * 0.6),
            monitor_expanded: false,
            selected_gpu_idx: 0,
            selected_gpu_key: None,
            selected_gpu_override: false,
            monitor_disk_scroll: 0,
            monitor_eased: [EasedValue::new(0.0,EasedValue::CHOOSE_SEC);4],
            monitor_known: [false;4],
            monitor_gpu: String::new(),
            monitor_gpu_source: glint_core::GpuUsageSource::Driver,
            monitor_core_ids:Vec::new(),monitor_core_eased:Vec::new(),monitor_core_known:Vec::new(),
            process_sort: ProcessSort::Cpu,
            proc_scroll: 0,
            selected_proc_pid: None,
            selected_proc_created: None,
            selected_proc_entry: None,
            confirm_kill_pid: None,
            dragging_slider: None,
            music_gesture_start:None,music_seek_seconds:None,music_seek_identity:None,
            music_swipe:Default::default(),
            pointer_held: false,
            pressed_action: None,
            resizing_panel: None,
            collapsed_drag: None,
            move_armed: false,
            move_away_sec: 0.0,
            hover_reentry: false,
            device_scroll_dip: 0.0,
            power_pill: EasedValue::new(1.0, EasedValue::CHOOSE_SEC),
            power_pill_synced: false,
            popup_dim: EasedValue::new(0.0, 0.22),
            usage_period: UsagePeriod::Week,
            usage_detail_idx: None,
            usage_model_details_open: false,
            usage_model_apps: Vec::new(),
            usage_model_days: 7,
            usage_custom_days: None,
            usage_model_scroll: 0,
            usage_app_page: 0,
            usage_quota_pages: std::collections::BTreeMap::new(),
            clip_scroll: 0,
            file_scroll: 0,
            clip_favorites_only: false,
            hub_kind_filter: None,
            hub_cat_filter: None,
            hub_adding_cat: false,
            hub_new_cat_name: String::new(),
            hub_selected_clips: Vec::new(),
            hub_paste_queue: None,
            hub_drag: None,
            hub_tray_w: EasedValue::new(223.0, 0.28),
            hub_tray_synced: false,
            hub_key_mode: false,
            hub_flash_file_id: None,
            hub_flash_text: String::new(),
            clip_detail_idx: None,
            hub_searching: false,
            hub_query: String::new(),
            copied_clip_id: None,
            copied_toast_sec: 0.0,
            agent_filter: AgentFilter::All,
            agent_provider_filter: None,
            agent_recent_page: 0,
            agent_hidden_sources: Default::default(),
            agent_scroll: 0.0,
            agent_page_fade: EasedValue::new(1.0,0.18),
            agents_read_before_epoch: 0,
            music_repeat: false,
            music_liked: false,
            status_toast: None,
            status_toast_sec: 0.0,
            hovered_pt: None,
        }
    }
}

impl UiViewState {
    pub fn select_monitor_detail(&mut self, detail: Option<MonitorDetailKind>, motion: bool) {
        if self.monitor_detail == detail { return; }
        if motion {
            let progress = self.monitor_crossfade.value().clamp(0.0, 1.0);
            for (_, weight) in &mut self.monitor_leaving { *weight *= 1.0 - progress; }
            self.monitor_leaving.retain(|(_, weight)| *weight > 0.001);
            if let Some((_, weight)) = self.monitor_leaving.iter_mut().find(|(kind, _)| *kind == self.monitor_detail) {
                *weight += progress;
            } else if progress > 0.001 { self.monitor_leaving.push((self.monitor_detail, progress)); }
        } else { self.monitor_leaving.clear(); }
        self.monitor_detail = detail;
        self.monitor_crossfade.snap(if motion { 0.0 } else { 1.0 });
        if motion { self.monitor_crossfade.set(1.0, true, EasedValue::DEFAULT_SEC * 0.6); }
        self.confirm_kill_pid = None;
        if matches!(detail, Some(MonitorDetailKind::Cpu | MonitorDetailKind::Memory)) {
            self.process_sort = if detail == Some(MonitorDetailKind::Cpu) { ProcessSort::Cpu } else { ProcessSort::Memory };
            self.proc_scroll = 0;
        }
    }
    pub fn sync_monitor(&mut self,s:&glint_core::MonitorSnapshot,cfg:&glint_core::GlintConfig,motion:bool) {
        let gpu=crate::views::monitor::active_gpu(s,cfg,self);
        let key=gpu.map(|g|g.key.clone()).unwrap_or_default();
        if self.monitor_gpu!=key||self.monitor_gpu_source!=cfg.monitor_options.gpu_source {
            self.monitor_known[1]=false;self.monitor_gpu=key;self.monitor_gpu_source=cfg.monitor_options.gpu_source;
        }
        let values=[s.cpu_state.ready().then_some(s.cpu_percent),gpu.and_then(|g|g.usage(cfg.monitor_options.gpu_source)),
            s.mem_state.ready().then_some(s.mem_percent),s.net_state.ready().then_some(s.net_down_kbps)];
        let enabled=cfg.compact_monitor_flags().map(|on| on && !self.monitor_expanded);
        for (i,v) in values.into_iter().enumerate(){
            if let Some(v)=v {if !self.monitor_known[i]||!motion||!enabled[i]||i==3||cfg.monitor_options.smoothing==glint_core::CompactSmoothing::Off{self.monitor_eased[i].snap(v);}
                else{self.monitor_eased[i].set(v,true,EasedValue::CHOOSE_SEC);}
                self.monitor_known[i]=true;
            }else{self.monitor_known[i]=false;self.monitor_eased[i].snap(0.0);}
        }
        let ids:Vec<_>=s.cpu_topology.iter().map(|c|(c.processor_group,c.logical_number)).collect();
        if ids!=self.monitor_core_ids {self.monitor_core_eased=vec![EasedValue::new(0.0,EasedValue::CHOOSE_SEC);ids.len()];
            self.monitor_core_known=vec![false;ids.len()];self.monitor_core_ids=ids;}
        let core_visible = if self.monitor_expanded {
            cfg.monitor_options.cpu && cfg.page_size_pref(PageKind::Monitor).1 >= 200.0 &&
                (self.monitor_detail == Some(MonitorDetailKind::Cpu) || cfg.monitor_options.shown() == [MonitorDetailKind::Cpu])
        } else { cfg.monitor_options.compact_readings.iter().any(|r|r.item==glint_core::CompactMonitorItem::Columns&&r.visible) };
        let core_motion=motion&&cfg.monitor_options.smoothing!=glint_core::CompactSmoothing::Off&&core_visible;
        for (i,core) in s.cpu_topology.iter().enumerate(){
            if let Some(v)=core.usage_percent.filter(|v|v.is_finite()){
                if !self.monitor_core_known[i]||!core_motion{self.monitor_core_eased[i].snap(v);}
                else{self.monitor_core_eased[i].set(v,true,if self.monitor_expanded { EasedValue::DEFAULT_SEC } else { EasedValue::CHOOSE_SEC });}
                self.monitor_core_known[i]=true;
            }else{self.monitor_core_known[i]=false;self.monitor_core_eased[i].snap(0.0);}
        }
    }
    pub fn monitor_value(&self,i:usize,raw:Option<f32>)->Option<f32>{raw.map(|v|if self.monitor_known[i]{self.monitor_eased[i].value()}else{v})}
    pub fn monitor_core_value(&self,i:usize,raw:Option<f32>)->Option<f32>{raw.map(|v|if self.monitor_core_known.get(i)==Some(&true){self.monitor_core_eased[i].value()}else{v})}
    pub fn monitor_is_moving(&self)->bool{self.monitor_eased.iter().chain(&self.monitor_core_eased).any(EasedValue::is_moving)}
    pub fn step_monitor(&mut self,dt:f32)->bool{
        let was=self.monitor_is_moving();let mut remaining=if dt.is_finite(){dt.clamp(0.0,0.5)}else{0.0};
        // EasedValue limits one animation frame to 50 ms; a 10 fps monitor tick
        // integrates two frames rather than accidentally doubling the duration.
        while remaining>0.0 {let step=remaining.min(0.05);remaining-=step;
            for v in self.monitor_eased.iter_mut().chain(&mut self.monitor_core_eased){v.step(step);}}
        was
    }
    pub fn show_toast(&mut self, msg: impl Into<String>) {
        self.status_toast = Some(msg.into());
        self.status_toast_sec = 1.6;
    }

    pub fn power_plan_slot(plan: PowerPlan) -> f32 {
        match plan {
            PowerPlan::Saver => 0.0,
            PowerPlan::Balanced => 1.0,
            PowerPlan::Performance => 2.0,
            PowerPlan::Ultimate => 3.0,
        }
    }

    /// Syncs the sliding PowerMode capsule thumb to `plan` using BrimDeck's `Soft.Choose` (315ms Hermite glide).
    pub fn sync_power_plan(&mut self, plan: PowerPlan, motion: bool) -> bool {
        let slot = Self::power_plan_slot(plan);
        if !self.power_pill_synced {
            self.power_pill_synced = true;
            self.power_pill.snap(slot);
            return false;
        }
        self.power_pill.set(slot, motion, EasedValue::CHOOSE_SEC)
    }

    /// Current live interpolated slot `[0.0..=3.0]` of the PowerMode capsule thumb.
    pub fn power_pill_slot(&self, fallback: PowerPlan) -> f32 {
        if self.power_pill_synced {
            self.power_pill.value().clamp(0.0, 3.0)
        } else {
            Self::power_plan_slot(fallback)
        }
    }

    /// Smoothly dims the underlying Control Center when a 2nd-layer iOS popup sheet is open.
    pub fn set_popup_open(&mut self, open: bool, motion: bool) -> bool {
        let target = if open { 1.0 } else { 0.0 };
        self.popup_dim.set(target, motion, 0.22)
    }

    /// Smoothly animates the right-side file tray between expanded width and 38px collapsed rail (`0.28s`).
    pub fn sync_hub_tray(&mut self, target_w: f32, motion: bool) -> bool {
        if !self.hub_tray_synced {
            self.hub_tray_synced = true;
            self.hub_tray_w.snap(target_w);
            return false;
        }
        self.hub_tray_w.set(target_w, motion, 0.28)
    }

    pub fn flash_clip(&mut self, clip_id: u64, text: impl Into<String>) {
        self.copied_clip_id = Some(clip_id);
        self.hub_flash_file_id = None;
        self.hub_flash_text = text.into();
        self.copied_toast_sec = 1.25;
    }

    pub fn flash_file(&mut self, file_id: u64, text: impl Into<String>) {
        self.hub_flash_file_id = Some(file_id);
        self.copied_clip_id = None;
        self.hub_flash_text = text.into();
        self.copied_toast_sec = 1.25;
    }

    pub fn tick(&mut self, dt_sec: f32) -> bool {
        let mut active = self.agent_page_fade.step(dt_sec);
        if self.copied_toast_sec > 0.0 {
            self.copied_toast_sec = (self.copied_toast_sec - dt_sec).max(0.0);
            if self.copied_toast_sec <= 0.0 {
                self.copied_clip_id = None;
                self.hub_flash_file_id = None;
                self.hub_flash_text.clear();
            } else {
                active = true;
            }
        }
        if self.status_toast_sec > 0.0 {
            self.status_toast_sec = (self.status_toast_sec - dt_sec).max(0.0);
            if self.status_toast_sec <= 0.0 {
                self.status_toast = None;
            } else {
                active = true;
            }
        }
        if self.power_pill.step(dt_sec) {
            active = true;
        }
        if self.popup_dim.step(dt_sec) {
            active = true;
        }
        if self.hub_tray_w.step(dt_sec) {
            active = true;
        }
        let was_crossfading = self.monitor_crossfade.is_moving();
        self.monitor_crossfade.step(dt_sec);
        if was_crossfading {
            active = true;
            if !self.monitor_crossfade.is_moving() { self.monitor_leaving.clear(); }
        }
        active
    }
    pub fn tick_with_motion(&mut self, dt: f32, motion: bool) -> bool {
        if !motion {
            if self.power_pill.is_moving() {
                self.power_pill.snap(self.power_pill.target());
            }
            if self.popup_dim.is_moving() {
                self.popup_dim.snap(self.popup_dim.target());
            }
            self.monitor_crossfade.snap(1.0);
            self.agent_page_fade.snap(1.0);
            self.monitor_leaving.clear();
        }
        let before = (self.copied_clip_id, self.status_toast.is_some());
        let active = self.tick(dt);
        if motion {
            active
        } else {
            before != (self.copied_clip_id, self.status_toast.is_some())
        }
    }

    pub fn escape(&mut self) -> bool {
        if self.hub_adding_cat {
            self.hub_adding_cat = false;
            self.hub_new_cat_name.clear();
            return true;
        }
        if self.clip_detail_idx.is_some() {
            self.clip_detail_idx = None;
            return true;
        }
        if self.hub_searching || !self.hub_query.is_empty() {
            self.hub_searching = false;
            self.hub_query.clear();
            return true;
        }
        if self.hub_paste_queue.is_some() {
            self.hub_paste_queue = None;
            return true;
        }
        if !self.hub_selected_clips.is_empty() {
            self.hub_selected_clips.clear();
            return true;
        }
        if self.confirm_kill_pid.is_some() {
            self.confirm_kill_pid = None;
            return true;
        }
        if self.monitor_detail.is_some() {
            self.select_monitor_detail(None, true);
            return true;
        }
        if self.usage_detail_idx.is_some() {
            self.usage_detail_idx = None;
            return true;
        }
        false
    }
}

#[derive(Debug, Clone, Copy)]
pub struct RectDip {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectDip {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn monitor_crossfade_preserves_midflight_layers_and_the_selected_detail() {
        let mut ui = UiViewState { proc_scroll: 7, confirm_kill_pid: Some(42), ..Default::default() };
        ui.select_monitor_detail(Some(MonitorDetailKind::Cpu), true);
        assert_eq!(ui.monitor_leaving, vec![(None, 1.0)]);
        assert_eq!(ui.proc_scroll, 0);
        assert!(ui.confirm_kill_pid.is_none());
        for _ in 0..6 { ui.tick(0.016); }
        let progress = ui.monitor_crossfade.value();
        assert!(progress > 0.0 && progress < 1.0);
        ui.select_monitor_detail(Some(MonitorDetailKind::Memory), true);
        assert_eq!(ui.process_sort, ProcessSort::Memory);
        assert!(ui.monitor_leaving.iter().any(|(kind, weight)| *kind == Some(MonitorDetailKind::Cpu) && (*weight - progress).abs() < 0.001));
        assert!((ui.monitor_leaving.iter().map(|(_, weight)| weight).sum::<f32>() - 1.0).abs() < 0.001);
        for _ in 0..16 { ui.tick(0.016); }
        assert!(ui.monitor_leaving.is_empty());
        assert_eq!(ui.monitor_crossfade.value(), 1.0);
        assert_eq!(ui.monitor_detail, Some(MonitorDetailKind::Memory));
    }
    #[test]
    fn monitor_motion_off_settles_immediately_and_escape_keeps_the_page_open() {
        let mut ui = UiViewState::default();
        ui.select_monitor_detail(Some(MonitorDetailKind::Cpu), false);
        assert!(ui.monitor_leaving.is_empty());
        assert!(ui.escape());
        assert!(ui.monitor_detail.is_none());
        ui.tick_with_motion(0.016, false);
        assert!(ui.monitor_leaving.is_empty());
        assert_eq!(ui.monitor_crossfade.value(), 1.0);
    }
    #[test]
    fn expanded_cpu_core_motion_is_not_tied_to_the_collapsed_core_switch() {
        let mut cfg = glint_core::GlintConfig::default();
        cfg.edit_compact_monitor_reading(glint_core::CompactMonitorItem::Columns, |r| r.visible = false);
        let mut s = glint_core::MonitorSnapshot { cpu_state: glint_core::ReadingState::Ready,
            cpu_topology: vec![glint_core::CpuCoreSample { usage_percent: Some(0.0), ..Default::default() }], ..Default::default() };
        let mut ui = UiViewState { monitor_expanded: true, monitor_detail: Some(MonitorDetailKind::Cpu), ..Default::default() };
        ui.sync_monitor(&s, &cfg, true);
        s.cpu_topology[0].usage_percent = Some(90.0);
        ui.sync_monitor(&s, &cfg, true);
        ui.step_monitor(0.1);
        assert!(ui.monitor_core_value(0, Some(90.0)).unwrap() < 90.0);
        ui.monitor_expanded = false;
        ui.sync_monitor(&s, &cfg, true);
        assert_eq!(ui.monitor_core_value(0, Some(90.0)), Some(90.0));
        assert!(!ui.monitor_core_eased[0].is_moving());
    }
    #[test] fn smoothing_keeps_zero_unknown_and_gpu_switches_distinct(){
        use glint_core::{GpuAdapterSample,GpuUsageSource,ReadingState,MonitorSnapshot};
        let mut s=MonitorSnapshot{cpu_state:ReadingState::Ready,..Default::default()};
        s.gpus=vec![GpuAdapterSample{key:"one".into(),driver_percent:Some(70.0),windows_percent:Some(30.0),..Default::default()},
            GpuAdapterSample{key:"two".into(),driver_percent:Some(5.0),windows_percent:Some(2.0),..Default::default()}];
        let mut cfg=glint_core::GlintConfig::default();cfg.compact_show_cpu=true;cfg.compact_show_gpu=true;
        let mut ui=UiViewState::default();ui.sync_monitor(&s,&cfg,true);
        assert_eq!(ui.monitor_value(0,Some(0.0)),Some(0.0));assert_eq!(ui.monitor_value(1,Some(70.0)),Some(70.0));
        s.cpu_percent=90.0;ui.sync_monitor(&s,&cfg,true);ui.step_monitor(0.1);assert!(ui.monitor_value(0,Some(90.0)).unwrap()<90.0);
        s.cpu_state=ReadingState::Unavailable("not available".into());ui.sync_monitor(&s,&cfg,true);assert_eq!(ui.monitor_value(0,None),None);
        s.cpu_state=ReadingState::Ready;s.cpu_percent=0.0;ui.sync_monitor(&s,&cfg,true);assert_eq!(ui.monitor_value(0,Some(0.0)),Some(0.0));
        cfg.monitor_options.gpu_source=GpuUsageSource::Windows;ui.sync_monitor(&s,&cfg,true);assert_eq!(ui.monitor_value(1,Some(30.0)),Some(30.0));
        ui.selected_gpu_key=Some("two".into());ui.sync_monitor(&s,&cfg,true);assert_eq!(ui.monitor_value(1,Some(2.0)),Some(2.0));
    }

    #[test]
    fn resizing_uses_centered_width_and_page_minimums() {
        let drag = PanelResize {
            page: PageKind::Controls,
            edge: crate::gestures::ResizeEdge::BOTTOM_RIGHT,
            dock: glint_core::ScreenEdge::Top,
            pixels_per_dip: 1.0,
            start_x: 900.0,
            start_y: 300.0,
            original_width: 800.0,
            original_height: 300.0,
        };
        assert_eq!(drag.size_at(910.0, 310.0), (820.0, 310.0));
        assert_eq!(drag.size_at(-20.0, -20.0), (780.0, 290.0));
        assert_eq!(drag.size_at(5000.0, 5000.0), (1200.0, 400.0));
    }
    #[test] fn ten_fps_has_the_same_real_duration_as_thirty_and_hidden_dials_do_not_animate(){
        let mut cfg=glint_core::GlintConfig::default();cfg.compact_show_cpu=true;
        let mut s=glint_core::MonitorSnapshot{cpu_state:glint_core::ReadingState::Ready,..Default::default()};
        let mut ui=UiViewState::default();ui.sync_monitor(&s,&cfg,true);s.cpu_percent=90.0;ui.sync_monitor(&s,&cfg,true);
        for _ in 0..4{ui.step_monitor(0.1);}assert_eq!(ui.monitor_value(0,Some(90.0)),Some(90.0));assert!(!ui.monitor_is_moving());
        cfg.compact_show_cpu=false;s.cpu_percent=10.0;ui.sync_monitor(&s,&cfg,true);assert!(!ui.monitor_is_moving());
        assert_eq!(ui.monitor_value(0,Some(10.0)),Some(10.0));
    }
    #[test] fn core_smoothing_tracks_real_identity_and_handles_missing_values(){
        let mut cfg=glint_core::GlintConfig::default();cfg.edit_compact_monitor_reading(glint_core::CompactMonitorItem::Columns,|r|r.visible=true);
        let mut s=glint_core::MonitorSnapshot{cpu_state:glint_core::ReadingState::Ready,cpu_topology:vec![glint_core::CpuCoreSample{logical_number:1,usage_percent:Some(0.0),..Default::default()}],..Default::default()};
        let mut ui=UiViewState::default();ui.sync_monitor(&s,&cfg,true);s.cpu_topology[0].usage_percent=Some(90.0);ui.sync_monitor(&s,&cfg,true);
        assert_eq!(ui.monitor_core_value(0,Some(90.0)),Some(0.0));ui.step_monitor(0.1);assert!(ui.monitor_core_value(0,Some(90.0)).unwrap()<90.0);
        s.cpu_topology[0].logical_number=2;ui.sync_monitor(&s,&cfg,true);assert_eq!(ui.monitor_core_value(0,Some(90.0)),Some(90.0));
        s.cpu_topology[0].usage_percent=None;ui.sync_monitor(&s,&cfg,true);assert_eq!(ui.monitor_core_value(0,None),None);
    }

    #[test]
    fn dragging_off_one_button_never_activates_another() {
        assert!(!UiAction::ToggleMute.matches_release(UiAction::ToggleMicMute));
        assert!(UiAction::ToggleMute.matches_release(UiAction::ToggleMute));
        assert!(
            UiAction::RippleOnly { u: 0.1, v: 0.2 }
                .matches_release(UiAction::RippleOnly { u: 0.11, v: 0.21 })
        );
    }
}
