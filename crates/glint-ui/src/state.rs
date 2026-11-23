use glint_core::{MonitorDetailKind, PageKind, ProcessSort};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliderKind {
    Volume,
    Brightness,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiAction {
    None,
    ExpandFromPill { u: f32, v: f32 },
    SwitchPage(PageKind),
    OpenAgentsFromOrb,
    CycleTheme,
    OpenSettings,
    RefreshAll,
    Collapse,
    RippleOnly { u: f32, v: f32 },

    // Control Center actions
    ToggleDarkMode,
    ToggleKeepAwake,
    CyclePowerPlan,
    OpenWifiSettings,
    OpenBluetoothSettings,
    ToggleMute,
    SetVolume(u8),
    SetBrightness(u8),

    // Hardware Monitor actions
    SelectMonitorDetail(Option<MonitorDetailKind>),
    SetProcessSort(ProcessSort),
    SelectProcess(u32),
    KillProcess(u32),

    // Transfer Hub actions
    CopyClip(usize),
    ClearClips,
    ToggleLocalSend,
    ClearStagedFiles,

    // Music actions
    MediaPrev,
    MediaPlayPause,
    MediaNext,
}

#[derive(Debug, Clone)]
pub struct UiViewState {
    pub monitor_detail: Option<MonitorDetailKind>,
    pub process_sort: ProcessSort,
    pub selected_proc_pid: Option<u32>,
    pub confirm_kill_pid: Option<u32>,
    pub dragging_slider: Option<SliderKind>,
    pub copied_clip_id: Option<u64>,
    pub copied_toast_sec: f32,
    pub hovered_pt: Option<(f32, f32)>,
}

impl Default for UiViewState {
    fn default() -> Self {
        Self {
            monitor_detail: None,
            process_sort: ProcessSort::Cpu,
            selected_proc_pid: None,
            confirm_kill_pid: None,
            dragging_slider: None,
            copied_clip_id: None,
            copied_toast_sec: 0.0,
            hovered_pt: None,
        }
    }
}

impl UiViewState {
    pub fn tick(&mut self, dt_sec: f32) -> bool {
        if self.copied_toast_sec > 0.0 {
            self.copied_toast_sec = (self.copied_toast_sec - dt_sec).max(0.0);
            if self.copied_toast_sec <= 0.0 {
                self.copied_clip_id = None;
                return false;
            }
            return true;
        }
        false
    }

    pub fn escape(&mut self) -> bool {
        if self.confirm_kill_pid.is_some() {
            self.confirm_kill_pid = None;
            return true;
        }
        if self.monitor_detail.is_some() {
            self.monitor_detail = None;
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
