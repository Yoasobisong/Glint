use std::path::PathBuf;

use crate::theme::Color4;

/// Live media (WinRT SMTC) & system audio spectrum state.
#[derive(Debug, Clone, Default)]
pub struct AudioSnapshot {
    pub media: crate::music::MediaState,
    pub sound_active: bool,
    pub levels: [f32; 6],
    pub playing: bool,
    pub has_session: bool,
    pub title: String,
    pub artist: String,
    pub source_app: String,
    pub cover_w: u32,
    pub cover_h: u32,
    pub cover_bgra: Option<std::sync::Arc<[u8]>>,
}

impl AudioSnapshot {
    pub fn same_presentation(&self,other:&Self)->bool {
        self.sound_active==other.sound_active && self.playing==other.playing
            && self.has_session==other.has_session && self.title==other.title
            && self.artist==other.artist && self.source_app==other.source_app
            && self.cover_w==other.cover_w && self.cover_h==other.cover_h
            && self.cover_bgra==other.cover_bgra && self.media.same_content(&other.media)
            && (self.media.track_age_sec<3.0)==(other.media.track_age_sec<3.0)
    }
}

#[cfg(test)] mod audio_resource_tests {
    use super::*;
    #[test] fn identical_sampling_does_not_invalidate_content_and_covers_are_shared(){
        let a=AudioSnapshot{cover_bgra:Some(vec![255;96*96*4].into()),..Default::default()};
        let mut b=a.clone();assert!(std::sync::Arc::ptr_eq(a.cover_bgra.as_ref().unwrap(),b.cover_bgra.as_ref().unwrap()));
        b.media.sampled_at=Some(std::time::Instant::now());b.media.position_sec=2.0;b.levels=[0.5;6];
        assert!(a.same_presentation(&b));
        b.title="changed".into();assert!(!a.same_presentation(&b));b.title=a.title.clone();
        b.media.track_age_sec=3.1;assert!(!a.same_presentation(&b));b.media.track_age_sec=0.0;
        b.media.can_seek=true;assert!(!a.same_presentation(&b));b.media.can_seek=false;
        b.media.lyrics.push(crate::music::LyricLine{time_ms:0,text:"line".into()});assert!(!a.same_presentation(&b));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum AgentProvider {
    Claude,
    Codex,
    Antigravity,
    Dsh,
}

impl AgentProvider {
    pub fn name(self) -> &'static str {
        match self {
            AgentProvider::Claude => "Claude",
            AgentProvider::Codex => "Codex",
            AgentProvider::Antigravity => "Antigravity",
            AgentProvider::Dsh => "DSH",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            AgentProvider::Claude => "C",
            AgentProvider::Codex => "X",
            AgentProvider::Antigravity => "A",
            AgentProvider::Dsh => "D",
        }
    }

    pub fn accent(self) -> Color4 {
        match self {
            AgentProvider::Claude => Color4::from_hex(0xE5A385, 1.0),
            AgentProvider::Codex => Color4::from_hex(0x98DBB0, 1.0),
            AgentProvider::Antigravity => Color4::from_hex(0x9CB9FF, 1.0),
            AgentProvider::Dsh => Color4::from_hex(0x6081DA, 1.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentPhase {
    Idle,
    Thinking,
    Tool,
    Replying,
    Approval,
    Done,
    Failed,
    WaitingInput,
    Interrupted,
}

impl AgentPhase {
    pub fn label(self) -> &'static str {
        match self {
            AgentPhase::Idle => "状态未确认",
            AgentPhase::Thinking => "思考中",
            AgentPhase::Tool => "执行工具",
            AgentPhase::Replying => "回复中",
            AgentPhase::Approval => "等待确认",
            AgentPhase::Done => "已完成",
            AgentPhase::Failed => "出错",
            AgentPhase::WaitingInput => "等待回答",
            AgentPhase::Interrupted => "已中断",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(
            self,
            AgentPhase::Thinking | AgentPhase::Tool | AgentPhase::Replying | AgentPhase::Approval | AgentPhase::WaitingInput
        )
    }

    pub fn accent_override(self, provider: AgentProvider) -> Color4 {
        match self {
            AgentPhase::Approval | AgentPhase::WaitingInput => Color4::from_hex(0xF5B547, 1.0),
            AgentPhase::Failed => Color4::from_hex(0xE78284, 1.0),
            AgentPhase::Done => Color4::from_hex(0x98DBB0, 1.0),
            _ => provider.accent(),
        }
    }
}
impl AgentPhase {
    pub fn is_ending(self) -> bool { matches!(self, Self::Done | Self::Failed | Self::Interrupted) }
    pub fn needs_attention(self) -> bool { matches!(self, Self::Approval | Self::WaitingInput) }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AgentSession {
    pub key: String,
    pub provider: AgentProvider,
    pub phase: AgentPhase,
    pub title: String,
    pub directory: String,
    pub model: String,
    pub effort: String,
    pub status_detail: String,
    pub resume_command: String,
    pub duration_sec: u64,
    pub age_sec: u64,
    pub updated_epoch_sec: u64,
    pub id: String,
    pub turn_id: Option<String>,
    pub parent_id: Option<String>,
    pub provisional_end: bool,
    pub runtime_only: bool,
    pub started_epoch_sec: Option<u64>,
    pub ended_epoch_sec: Option<u64>,
    pub steps: Vec<crate::agent_tasks::AgentStep>,
    pub output_tokens_per_sec: Option<f64>,
    pub output_rate_epoch_sec: Option<u64>,
    pub oldest_tool_epoch_sec: Option<u64>,
    pub reported_progress: Option<f32>,
    pub progress_epoch_sec: Option<u64>,
}
impl Default for AgentSession {
    fn default() -> Self { Self { key:String::new(), provider:AgentProvider::Codex, phase:AgentPhase::Idle,
        title:String::new(),directory:String::new(),model:String::new(),effort:String::new(),status_detail:String::new(),
        resume_command:String::new(),duration_sec:0,age_sec:0,updated_epoch_sec:0,id:String::new(),turn_id:None,parent_id:None,provisional_end:false,runtime_only:false,
        started_epoch_sec:None,ended_epoch_sec:None,steps:vec![],output_tokens_per_sec:None,output_rate_epoch_sec:None,
        oldest_tool_epoch_sec:None,reported_progress:None,progress_epoch_sec:None } }
}

#[derive(Debug, Clone, Default)]
pub struct AgentSnapshot {
    pub sessions: Vec<AgentSession>,
    pub reading: bool,
    pub available: Vec<AgentProvider>,
    pub observed_epoch_sec: u64,
    pub inbox: crate::agent_tasks::AgentInbox,
    pub dock: Option<Vec<AgentSession>>,
}

impl AgentSnapshot {
    pub fn dock_sessions(&self)->impl Iterator<Item=&AgentSession>+Clone {
        let managed=self.dock.is_some();
        self.dock.as_ref().unwrap_or(&self.sessions).iter().filter(move |s|managed||s.phase.is_active()).take(3)
    }
    pub fn dock_count(&self)->usize { self.dock_sessions().count() }

    pub fn active_count(&self) -> usize {
        self.sessions.iter().filter(|s| s.phase.is_active()).count()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Mouse,
    Keyboard,
    Headphones,
    Speaker,
    Laptop,
    Other,
}

#[derive(Debug, Clone)]
pub struct DeviceBattery {
    pub name: String,
    pub percent: u8,
    pub charging: bool,
    pub kind_label: String,
}

impl DeviceBattery {
    pub fn inferred_kind(&self) -> DeviceKind {
        let lower = self.name.to_ascii_lowercase();
        let kl = self.kind_label.to_ascii_lowercase();
        if self.name.contains("本机") || self.name.contains("笔记本") || kl.contains("本机")
        {
            DeviceKind::Laptop
        } else if kl.contains("鼠标")
            || lower.contains("mouse")
            || lower.contains("lightspeed")
            || lower.contains("superlight")
            || lower.contains("viper")
            || lower.contains("deathadder")
            || lower.contains("g pro")
            || lower.contains("pro 2")
            || lower.contains("basilisk")
            || lower.contains("mx master")
            || lower.contains("anywhere")
        {
            DeviceKind::Mouse
        } else if kl.contains("键盘")
            || lower.contains("keyboard")
            || lower.contains("keychron")
            || lower.contains("k75")
            || lower.contains("ck75")
            || lower.contains("mx keys")
            || lower.contains("nuphy")
            || lower.contains("aula")
        {
            DeviceKind::Keyboard
        } else if kl.contains("耳机")
            || lower.contains("wh-")
            || lower.contains("wf-")
            || lower.contains("airpods")
            || lower.contains("buds")
            || lower.contains("headset")
            || lower.contains("headphone")
            || lower.contains("cloud")
            || lower.contains("arctis")
            || lower.contains("blackshark")
        {
            DeviceKind::Headphones
        } else if kl.contains("音箱")
            || kl.contains("扬声器")
            || lower.contains("speaker")
            || lower.contains("bts")
            || lower.contains("soundbar")
            || lower.contains("jbl")
            || lower.contains("bose")
            || lower.contains("marshall")
            || lower.contains("homepod")
        {
            DeviceKind::Speaker
        } else {
            DeviceKind::Other
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerPlan {
    Saver,
    Balanced,
    Performance,
    Ultimate,
}

impl PowerPlan {
    pub fn label(self) -> &'static str {
        match self {
            PowerPlan::Saver => "节能",
            PowerPlan::Balanced => "平衡",
            PowerPlan::Performance => "性能",
            PowerPlan::Ultimate => "卓越",
        }
    }

    pub fn full_label(self) -> &'static str {
        match self {
            PowerPlan::Saver => "节能模式",
            PowerPlan::Balanced => "平衡模式",
            PowerPlan::Performance => "高性能",
            PowerPlan::Ultimate => "卓越性能",
        }
    }
}

pub const SCREEN_TIMEOUT_PRESETS: [u32; 14] = [
    60, 120, 180, 300, 600, 900, 1200, 1800, 3600, 7200, 10800, 14400, 18000, 0,
];

pub fn screen_timeout_label(seconds: u32) -> String {
    if seconds == 0 {
        "从不".to_string()
    } else if seconds % 3600 == 0 {
        format!("{} 小时", seconds / 3600)
    } else if seconds % 60 == 0 {
        format!("{} 分钟", seconds / 60)
    } else if seconds < 60 {
        format!("{seconds} 秒")
    } else {
        format!("{} 分 {} 秒", seconds / 60, seconds % 60)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioOutputShape {
    Speaker,
    Display,
    Headphones,
    BluetoothHeadphones,
    Earbuds,
}

impl AudioOutputShape {
    pub fn subtitle(self) -> &'static str {
        match self {
            AudioOutputShape::BluetoothHeadphones => "蓝牙耳机",
            AudioOutputShape::Headphones => "耳机",
            AudioOutputShape::Earbuds => "入耳式耳机",
            AudioOutputShape::Display => "显示器音频",
            AudioOutputShape::Speaker => "扬声器",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioOutputEndpoint {
    pub id: String,
    pub name: String,
    pub shape: AudioOutputShape,
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AudioSessionTarget {
    pub device_id: String,
    pub session_id: String,
}

#[derive(Debug, Clone)]
pub struct AppAudioGroup {
    pub key: String,
    pub name: String,
    pub output_name: String,
    pub volume: f32,
    pub muted: bool,
    pub mixed: bool,
    pub active: bool,
    pub targets: Vec<AudioSessionTarget>,
}

#[derive(Debug, Clone, Default)]
pub struct AudioDetailsSnapshot {
    pub available: bool,
    pub outputs: Vec<AudioOutputEndpoint>,
    pub apps: Vec<AppAudioGroup>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControlSwitchState {
    #[default]
    Unknown,
    Off,
    On,
    Unsupported,
}
impl ControlSwitchState {
    pub fn is_on(self) -> bool { self == Self::On }
    pub fn label(self) -> &'static str { match self {
        Self::Unknown => "未读取", Self::Off => "已关闭", Self::On => "已开启", Self::Unsupported => "不支持",
    } }
}
#[derive(Debug, Clone)]
pub struct ControlSnapshot {
    pub volume_percent: u8,
    pub volume_muted: bool,
    pub brightness_percent: u8,
    pub brightness_supported: bool,
    pub brightness_reading: bool,
    pub brightness_updating: bool,
    pub dark_mode_on: bool,
    pub keep_awake: bool,
    pub keep_awake_remaining_min: Option<u32>,
    pub airplane_on: bool,
    pub hotspot_on: bool,
    pub airplane_state: ControlSwitchState,
    pub hotspot_state: ControlSwitchState,
    pub projection_label: String,
    pub screen_timeout_label: String,
    pub screen_timeout_seconds: Option<u32>,
    pub mic_muted: bool,
    pub mic_available: bool,
    pub wifi_label: String,
    pub wifi_connected: bool,
    pub wifi_state: ControlSwitchState,
    pub bluetooth_on: bool,
    pub bluetooth_state: ControlSwitchState,
    pub bt_connected_count: usize,
    /// MAC-keyed connected Bluetooth devices; 255 means Windows has not reported charge.
    pub bluetooth_devices: Vec<(String, DeviceBattery)>,
    pub bluetooth_devices_ready: bool,
    /// Slot-keyed connected external 2.4G/HID++ wireless devices (e.g. Logitech Lightspeed/Bolt).
    pub wireless_devices: Vec<(String, DeviceBattery)>,
    pub wireless_devices_ready: bool,
    pub power_plan: PowerPlan,
    pub audio_output: String,
    pub batteries: Vec<DeviceBattery>,
}

impl Default for ControlSnapshot {
    fn default() -> Self {
        Self {
            volume_percent: 50,
            volume_muted: false,
            brightness_percent: 80,
            brightness_supported: false,
            brightness_reading: true,
            brightness_updating: false,
            dark_mode_on: true,
            keep_awake: false,
            keep_awake_remaining_min: None,
            airplane_on: false,
            hotspot_on: false,
            airplane_state: ControlSwitchState::Unknown,
            hotspot_state: ControlSwitchState::Unknown,
            projection_label: "仅电脑".to_string(),
            screen_timeout_label: "从不".to_string(),
            screen_timeout_seconds: None,
            mic_muted: false,
            mic_available: true,
            wifi_label: "WLAN".to_string(),
            wifi_connected: false,
            wifi_state: ControlSwitchState::Unknown,
            bluetooth_on: false,
            bluetooth_state: ControlSwitchState::Unknown,
            bt_connected_count: 0,
            bluetooth_devices: Vec::new(),
            bluetooth_devices_ready: false,
            wireless_devices: Vec::new(),
            wireless_devices_ready: false,
            power_plan: PowerPlan::Balanced,
            audio_output: "默认扬声器".to_string(),
            batteries: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorDetailKind {
    Cpu,
    Gpu,
    Memory,
    Network,
    Disk,
    Power,
    Frames,
}

impl MonitorDetailKind {
    pub const ALL: [MonitorDetailKind; 7] = [
        MonitorDetailKind::Cpu,
        MonitorDetailKind::Gpu,
        MonitorDetailKind::Memory,
        MonitorDetailKind::Network,
        MonitorDetailKind::Disk,
        MonitorDetailKind::Power,
        MonitorDetailKind::Frames,
    ];

    pub fn label(self) -> &'static str {
        match self {
            MonitorDetailKind::Cpu => "CPU",
            MonitorDetailKind::Gpu => "GPU",
            MonitorDetailKind::Memory => "内存",
            MonitorDetailKind::Network => "网络",
            MonitorDetailKind::Disk => "硬盘",
            MonitorDetailKind::Power => "电源",
            MonitorDetailKind::Frames => "帧率",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessSort {
    Cpu,
    Memory,
}

#[derive(Debug, Clone, Default)]
pub struct ProcEntry {
    pub pid: u32,
    pub name: String,
    pub exe_path: String,
    pub cpu_percent: f32,
    pub mem_mb: f32,
    /// Optional 16x16 premultiplied BGRA Windows shell icon extracted from `exe_path`.
    pub icon_bgra: Option<std::sync::Arc<Vec<u8>>>,
    /// Creation time guards against Windows reusing a PID between selection and confirmation.
    pub created_at: u64,
    pub members: Vec<(u32, u64)>,
    pub cpu_available: bool,
    pub memory_available: bool,
}

#[derive(Debug, Clone, Default)]
pub struct GpuAdapterSample {
    pub key: String,
    pub kind: crate::monitor::GpuKind,
    pub state: crate::monitor::ReadingState,
    pub source: String,
    pub name: String,
    pub short_name: String,
    pub util_percent: f32,
    pub driver_percent: Option<f32>,
    pub windows_percent: Option<f32>,
    pub vram_used_gb: f32,
    pub vram_total_gb: f32,
    pub history: Vec<f32>,
    pub track: crate::monitor::MonitorHistory,
    /// Task-Manager-style usage has its own history when another display uses the driver.
    pub windows_track: crate::monitor::MonitorHistory,
    pub vram_available: bool,
    pub shared_used_gb: Option<f32>,
    pub shared_total_gb: Option<f32>,
    pub temperature: Option<f32>,
    pub board_watts: Option<f32>,
    pub engines: Vec<crate::monitor::GpuEngineSample>,
}
impl GpuAdapterSample {
    pub fn usage(&self, source:crate::GpuUsageSource)->Option<f32>{
        if self.driver_percent.is_none()&&self.windows_percent.is_none(){return self.state.ready().then_some(self.util_percent);}
        match source{crate::GpuUsageSource::Driver=>self.driver_percent.or(self.windows_percent),crate::GpuUsageSource::Windows=>self.windows_percent}
    }
    pub fn track_for(&self, source:crate::GpuUsageSource)->&crate::monitor::MonitorHistory {
        match source {crate::GpuUsageSource::Driver=>&self.track,crate::GpuUsageSource::Windows=>&self.windows_track}
    }
    pub fn source_for(&self, source:crate::GpuUsageSource)->&str {
        if source==crate::GpuUsageSource::Windows || self.driver_percent.is_none() {"Windows · 最忙引擎"} else {&self.source}
    }
}

#[derive(Debug, Clone, Default)]
pub struct DiskVolume {
    pub mount: String,
    pub used_gb: f32,
    pub total_gb: f32,
    pub name: String,
    pub physical_id: Option<u32>,
    pub temperature: Option<f32>,
    pub temperature_warning: Option<f32>,
    pub temperature_critical: Option<f32>,
}

impl DiskVolume {
    pub fn temperature_level(&self) -> u8 {
        let mut warning = self.temperature_warning.filter(|v| crate::plausible_temperature(*v));
        let mut critical = self.temperature_critical.filter(|v| crate::plausible_temperature(*v));
        if warning.zip(critical).is_some_and(|(w, c)| c < w) { warning = None; critical = None; }
        let w = warning.unwrap_or_else(|| critical.map_or(60.0, |c| c - 5.0));
        let c = critical.unwrap_or_else(|| warning.map_or(70.0, |w| w + 10.0));
        self.temperature.filter(|t| crate::plausible_temperature(*t))
            .map_or(0, |t| if t >= c { 2 } else if t >= w { 1 } else { 0 })
    }
    pub fn used_fraction(&self) -> f32 {
        if self.total_gb <= 0.01 {
            0.0
        } else {
            (self.used_gb / self.total_gb).clamp(0.0, 1.0)
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MonitorSnapshot {
    pub revision: u64,
    pub sampled_at: f64,
    pub cpu_state: crate::monitor::ReadingState,
    pub cpu_name: String,
    pub cpu_topology: Vec<crate::monitor::CpuCoreSample>,
    pub cpu_frequency_mhz: Option<f32>,
    pub cpu_temperature: Option<f32>,
    pub cpu_temperature_source: String,
    pub cpu_track: crate::monitor::MonitorHistory,
    pub cpu_percent: f32,
    pub cpu_cores: Vec<f32>,
    pub cpu_history: Vec<f32>,
    pub mem_used_gb: f32,
    pub mem_total_gb: f32,
    pub mem_percent: f32,
    pub mem_history: Vec<f32>,
    pub mem_state: crate::monitor::ReadingState,
    pub mem_cached_gb: Option<f32>,
    pub mem_commit_used_gb: Option<f32>,
    pub mem_commit_limit_gb: Option<f32>,
    pub gpus: Vec<GpuAdapterSample>,
    /// Stable automatic selection shared by expanded details and compact readings.
    pub automatic_gpu_key: Option<String>,
    pub gpu_name: String,
    pub gpu_percent: f32,
    pub gpu_vram_used_gb: f32,
    pub gpu_vram_total_gb: f32,
    pub gpu_history: Vec<f32>,
    pub net_down_kbps: f32,
    pub net_up_kbps: f32,
    pub net_down_history: Vec<f32>,
    pub net_up_history: Vec<f32>,
    pub net_state: crate::monitor::ReadingState,
    /// Raw bytes/sec, both directions on a common chart axis.
    pub net_down_track: crate::monitor::MonitorHistory,
    pub net_up_track: crate::monitor::MonitorHistory,
    pub net_totals: Option<(f64, f64)>,
    /// Each display can choose its own traffic window without relabelling another's total.
    pub net_totals_by_period: [Option<(f64,f64)>;4],
    pub traffic_period: crate::monitor::TrafficPeriod,
    pub disk_state: crate::monitor::ReadingState,
    pub disks: Vec<DiskVolume>,
    pub power: crate::monitor::PowerSample,
    pub battery: Option<crate::monitor::MachineBattery>,
    pub frames: crate::monitor::FrameSample,
    pub process_state: crate::monitor::ReadingState,
    /// Time of the last real per-process CPU delta, not the icon/base publication.
    pub process_cpu_at: Option<f64>,
    pub top_cpu_procs: Vec<ProcEntry>,
    pub top_mem_procs: Vec<ProcEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsagePeriod {
    Today,
    Week,
    Month,
}

impl UsagePeriod {
    pub fn label(self) -> &'static str {
        match self {
            UsagePeriod::Today => "今日",
            UsagePeriod::Week => "近 7 日",
            UsagePeriod::Month => "近 30 日",
        }
    }

    pub fn next(self) -> Self {
        match self {
            UsagePeriod::Today => UsagePeriod::Week,
            UsagePeriod::Week => UsagePeriod::Month,
            UsagePeriod::Month => UsagePeriod::Today,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ModelUsageRow {
    pub model: String,
    pub tokens: u64,
    pub cost_usd: f64,
}

#[derive(Debug, Clone)]
pub struct ProviderUsage {
    pub name: String,
    pub plan_badge: String,
    pub color: Color4,
    pub today_tokens: u64,
    pub week_tokens: u64,
    pub month_tokens: u64,
    pub today_cost_usd: f64,
    pub week_cost_usd: f64,
    pub month_cost_usd: f64,
    pub sessions_7d: u32,
    pub quota_fraction: Option<f32>,
    pub status_label: String,
    /// Optional BrimDeck-rich primary metric override (e.g. "Gemini · 5 小时" / "账户余额")
    pub primary_label: String,
    pub primary_value: String,
    pub primary_sub: String,
    pub primary_frac: Option<f32>,
    /// Optional BrimDeck-rich secondary metric override (e.g. "Gemini · 每周" / "累计消费")
    pub secondary_label: String,
    pub secondary_value: String,
    pub secondary_sub: String,
    pub secondary_frac: Option<f32>,
    pub top_models: Vec<ModelUsageRow>,
}

#[derive(Debug, Clone, Default)]
pub struct UsageSnapshot {
    pub providers: Vec<ProviderUsage>,
    pub total_today_tokens: u64,
    pub total_week_tokens: u64,
    pub total_month_tokens: u64,
    pub total_week_cost_usd: f64,
    /// BrimDeck 1:1 rich per-provider snapshots (metrics, plans, status, token entries).
    pub providers_v2: Vec<crate::usage_spec::ProviderSnapshot>,
    pub first_read_ended: bool,
    pub syncing: bool,
    /// Monotonic timestamp when the current auto-refresh countdown cycle began.
    pub sync_cycle_start: Option<std::time::Instant>,
    /// Active auto-refresh cycle duration in seconds (30..=86400).
    pub sync_interval_sec: u32,
    pub pricing: crate::usage_spec::PricingTable,
}

impl UsageSnapshot {
    /// Live clockwise auto-refresh countdown progress in `[0.0, 1.0]`.
    /// Displays a full ring while actively syncing; otherwise fills smoothly from `0.0` to `1.0`
    /// over the configured refresh interval since the last refresh cycle completed.
    pub fn sync_ring_fraction(&self, now: std::time::Instant, fallback_interval_sec: u32) -> f32 {
        if self.syncing {
            return 1.0;
        }
        let interval = if self.sync_interval_sec > 0 {
            self.sync_interval_sec
        } else {
            fallback_interval_sec
        }
        .clamp(
            crate::usage_spec::MINIMUM_USAGE_REFRESH_SEC,
            crate::usage_spec::MAXIMUM_USAGE_REFRESH_SEC,
        ) as f32;
        let Some(started) = self.sync_cycle_start else {
            return 0.0;
        };
        (now.saturating_duration_since(started).as_secs_f32() / interval).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone)]
pub struct ClipEntry {
    pub id: u64,
    pub kind: crate::shelf::ClipKind,
    pub preview: String,
    pub full_text: String,
    pub time_label: String,
    pub kind_label: String,
    pub source_app: String,
    pub lines: usize,
    pub pinned: bool,
    pub categories: Vec<String>,
    pub color_rgb: Option<(u8, u8, u8)>,
    pub is_image: bool,
    pub image_w: u32,
    pub image_h: u32,
    pub image_bgra: Option<Vec<u8>>,
}

impl Default for ClipEntry {
    fn default() -> Self {
        Self {
            id: 0,
            kind: crate::shelf::ClipKind::Text,
            preview: String::new(),
            full_text: String::new(),
            time_label: String::new(),
            kind_label: "文本".to_string(),
            source_app: String::new(),
            lines: 1,
            pinned: false,
            categories: Vec::new(),
            color_rgb: None,
            is_image: false,
            image_w: 0,
            image_h: 0,
            image_bgra: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct StagedFile {
    pub id: u64,
    pub name: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub is_dir: bool,
    pub item_count: usize,
    pub date_label: String,
    pub fresh_label: Option<String>,
    pub missing: bool,
    pub accent_hex: u32,
}

impl StagedFile {
    pub fn from_path(id: u64, path: PathBuf, date_label: String, fresh_label: Option<String>) -> Self {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| path.display().to_string());
        let meta = std::fs::metadata(&path).ok();
        let missing = meta.is_none();
        let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
        let size_bytes = meta.as_ref().map_or(0, |m| if m.is_dir() { 0 } else { m.len() });
        let item_count = if is_dir {
            std::fs::read_dir(&path).map(|rd| rd.take(999).count()).unwrap_or(0)
        } else {
            0
        };
        let accent_hex = crate::shelf::file_accent_hex(&name, is_dir);
        Self {
            id,
            name,
            path,
            size_bytes,
            is_dir,
            item_count,
            date_label,
            fresh_label,
            missing,
            accent_hex,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalSendPeerInfo {
    pub fingerprint: String,
    pub alias: String,
    pub device_model: String,
    pub mobile: bool,
    pub ip: String,
    pub port: u16,
    pub https: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransferPhase {
    #[default]
    Idle,
    Waiting,
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, Default)]
pub struct ActiveTransferSnapshot {
    pub peer_fingerprint: String,
    pub peer_alias: String,
    pub incoming: bool,
    pub phase: TransferPhase,
    pub fraction: f32,
    pub label: String,
    pub outcome: String,
}

#[derive(Debug, Clone)]
pub struct IncomingTransferOffer {
    pub peer_fingerprint: String,
    pub peer_alias: String,
    pub mobile: bool,
    pub summary: String,
    pub is_text: bool,
    pub file_count: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Default)]
pub struct HubSnapshot {
    pub clips: Vec<ClipEntry>,
    pub files: Vec<StagedFile>,
    pub categories: Vec<crate::shelf::ShelfCategory>,
    pub clipboard_paused: bool,
    pub localsend_active: bool,
    pub localsend_searching: bool,
    pub localsend_alias: String,
    pub localsend_port: u16,
    pub localsend_error: String,
    pub localsend_peers: Vec<LocalSendPeerInfo>,
    pub active_transfer: Option<ActiveTransferSnapshot>,
    pub incoming_offer: Option<IncomingTransferOffer>,
    pub transfer_progress: Option<f32>,
    pub transfer_label: String,
}

/// Complete live telemetry & app state consumed by `glint-ui` each frame.
#[derive(Debug, Clone, Default)]
pub struct AppSnapshot {
    pub clock_hhmm: String,
    pub clock_hhmmss: String,
    pub clock_date: String,
    pub audio: AudioSnapshot,
    pub agents: AgentSnapshot,
    pub controls: ControlSnapshot,
    pub monitor: MonitorSnapshot,
    pub usage: UsageSnapshot,
    pub hub: HubSnapshot,
}

impl AudioSnapshot {
    pub fn cover_tint(&self)->Option<Color4> {
        let bytes=self.cover_bgra.as_ref()?;if bytes.len()<4{return None;}
        let step=(bytes.len()/4/256).max(1);let mut rgb=[0u64;3];let mut weight=0u64;
        for p in bytes.chunks_exact(4).step_by(step) {let a=p[3] as u64;weight+=a;rgb[0]+=p[2] as u64*a;rgb[1]+=p[1] as u64*a;rgb[2]+=p[0] as u64*a;}
        if weight==0{return None;}
        Some(Color4::new(rgb[0] as f32/weight as f32/255.0,rgb[1] as f32/weight as f32/255.0,rgb[2] as f32/weight as f32/255.0,1.0))
    }
}

#[cfg(test)]
mod monitor_model_tests {
    use super::*;
    #[test]
    fn disk_temperature_uses_device_thresholds_and_reference_fallback_distances() {
        for (warning, critical, values) in [
            (Some(65.0), Some(80.0), [(64.0, 0), (65.0, 1), (80.0, 2)]),
            (None, Some(80.0), [(74.0, 0), (75.0, 1), (80.0, 2)]),
            (Some(65.0), None, [(64.0, 0), (65.0, 1), (75.0, 2)]),
            (None, None, [(59.0, 0), (60.0, 1), (70.0, 2)]),
        ] {
            for (temperature, expected) in values {
                let disk = DiskVolume { temperature: Some(temperature), temperature_warning: warning,
                    temperature_critical: critical, ..Default::default() };
                assert_eq!(disk.temperature_level(), expected);
            }
        }
    }
    #[test]
    fn invalid_or_reversed_disk_thresholds_fall_back_without_false_alerts() {
        for (warning, critical) in [(Some(80.0), Some(65.0)), (Some(f32::NAN), Some(300.0))] {
            let disk = DiskVolume { temperature: Some(65.0), temperature_warning: warning,
                temperature_critical: critical, ..Default::default() };
            assert_eq!(disk.temperature_level(), 1);
        }
        for temperature in [None, Some(f32::NAN), Some(0.0), Some(126.0)] {
            assert_eq!(DiskVolume { temperature, ..Default::default() }.temperature_level(), 0);
        }
    }

    #[test]
    fn usage_sync_ring_advances_smoothly_and_fills_while_syncing() {
        let start = std::time::Instant::now();
        let mut snap = UsageSnapshot {
            syncing: false,
            sync_cycle_start: Some(start),
            sync_interval_sec: 60,
            ..Default::default()
        };
        assert_eq!(snap.sync_ring_fraction(start, 60), 0.0);
        let quarter = snap.sync_ring_fraction(start + std::time::Duration::from_secs(15), 60);
        assert!((quarter - 0.25).abs() < 0.001);
        let half = snap.sync_ring_fraction(start + std::time::Duration::from_secs(30), 60);
        assert!((half - 0.50).abs() < 0.001);
        let full = snap.sync_ring_fraction(start + std::time::Duration::from_secs(90), 60);
        assert_eq!(full, 1.0);
        snap.syncing = true;
        assert_eq!(snap.sync_ring_fraction(start, 60), 1.0);
    }
}
