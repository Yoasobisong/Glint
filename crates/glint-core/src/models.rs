use std::path::PathBuf;

use crate::theme::Color4;

/// Live media (WinRT SMTC) & system audio spectrum state.
#[derive(Debug, Clone, Default)]
pub struct AudioSnapshot {
    pub sound_active: bool,
    pub levels: [f32; 6],
    pub playing: bool,
    pub has_session: bool,
    pub title: String,
    pub artist: String,
    pub source_app: String,
    pub cover_w: u32,
    pub cover_h: u32,
    pub cover_bgra: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
}

impl AgentPhase {
    pub fn label(self) -> &'static str {
        match self {
            AgentPhase::Idle => "待命",
            AgentPhase::Thinking => "思考中",
            AgentPhase::Tool => "执行工具",
            AgentPhase::Replying => "回复中",
            AgentPhase::Approval => "等待确认",
            AgentPhase::Done => "已完成",
            AgentPhase::Failed => "出错",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(
            self,
            AgentPhase::Thinking | AgentPhase::Tool | AgentPhase::Replying | AgentPhase::Approval
        )
    }

    pub fn accent_override(self, provider: AgentProvider) -> Color4 {
        match self {
            AgentPhase::Approval => Color4::from_hex(0xF5B547, 1.0),
            AgentPhase::Failed => Color4::from_hex(0xE78284, 1.0),
            AgentPhase::Done => Color4::from_hex(0x98DBB0, 1.0),
            _ => provider.accent(),
        }
    }
}

#[derive(Debug, Clone)]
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
}

#[derive(Debug, Clone, Default)]
pub struct AgentSnapshot {
    pub sessions: Vec<AgentSession>,
}

impl AgentSnapshot {
    pub fn active_count(&self) -> usize {
        self.sessions.iter().filter(|s| s.phase.is_active()).count()
    }
}

#[derive(Debug, Clone)]
pub struct DeviceBattery {
    pub name: String,
    pub percent: u8,
    pub charging: bool,
    pub kind_label: String,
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

#[derive(Debug, Clone)]
pub struct ControlSnapshot {
    pub volume_percent: u8,
    pub volume_muted: bool,
    pub brightness_percent: u8,
    pub brightness_supported: bool,
    pub dark_mode_on: bool,
    pub keep_awake: bool,
    pub keep_awake_remaining_min: Option<u32>,
    pub airplane_on: bool,
    pub hotspot_on: bool,
    pub projection_label: String,
    pub screen_timeout_label: String,
    pub mic_muted: bool,
    pub mic_available: bool,
    pub wifi_label: String,
    pub wifi_connected: bool,
    pub bluetooth_on: bool,
    pub bt_connected_count: usize,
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
            dark_mode_on: true,
            keep_awake: false,
            keep_awake_remaining_min: None,
            airplane_on: false,
            hotspot_on: false,
            projection_label: "仅电脑".to_string(),
            screen_timeout_label: "从不".to_string(),
            mic_muted: false,
            mic_available: true,
            wifi_label: "WLAN".to_string(),
            wifi_connected: true,
            bluetooth_on: true,
            bt_connected_count: 0,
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
}

impl MonitorDetailKind {
    pub const ALL: [MonitorDetailKind; 5] = [
        MonitorDetailKind::Cpu,
        MonitorDetailKind::Gpu,
        MonitorDetailKind::Memory,
        MonitorDetailKind::Network,
        MonitorDetailKind::Disk,
    ];

    pub fn label(self) -> &'static str {
        match self {
            MonitorDetailKind::Cpu => "CPU",
            MonitorDetailKind::Gpu => "GPU",
            MonitorDetailKind::Memory => "内存",
            MonitorDetailKind::Network => "网络",
            MonitorDetailKind::Disk => "磁盘",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessSort {
    Cpu,
    Memory,
}

#[derive(Debug, Clone)]
pub struct ProcEntry {
    pub pid: u32,
    pub name: String,
    pub exe_path: String,
    pub cpu_percent: f32,
    pub mem_mb: f32,
    /// Optional 16x16 premultiplied BGRA Windows shell icon extracted from `exe_path`.
    pub icon_bgra: Option<std::sync::Arc<Vec<u8>>>,
}

#[derive(Debug, Clone)]
pub struct GpuAdapterSample {
    pub name: String,
    pub short_name: String,
    pub util_percent: f32,
    pub vram_used_gb: f32,
    pub vram_total_gb: f32,
    pub history: Vec<f32>,
}

#[derive(Debug, Clone)]
pub struct DiskVolume {
    pub mount: String,
    pub used_gb: f32,
    pub total_gb: f32,
}

impl DiskVolume {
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
    pub cpu_percent: f32,
    pub cpu_cores: Vec<f32>,
    pub cpu_history: Vec<f32>,
    pub mem_used_gb: f32,
    pub mem_total_gb: f32,
    pub mem_percent: f32,
    pub mem_history: Vec<f32>,
    pub gpus: Vec<GpuAdapterSample>,
    pub gpu_name: String,
    pub gpu_percent: f32,
    pub gpu_vram_used_gb: f32,
    pub gpu_vram_total_gb: f32,
    pub gpu_history: Vec<f32>,
    pub net_down_kbps: f32,
    pub net_up_kbps: f32,
    pub net_down_history: Vec<f32>,
    pub net_up_history: Vec<f32>,
    pub disks: Vec<DiskVolume>,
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
}

#[derive(Debug, Clone)]
pub struct ClipEntry {
    pub id: u64,
    pub preview: String,
    pub full_text: String,
    pub time_label: String,
    pub kind_label: String,
    pub pinned: bool,
    pub is_image: bool,
    pub image_w: u32,
    pub image_h: u32,
    pub image_bgra: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct StagedFile {
    pub name: String,
    pub path: PathBuf,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Default)]
pub struct HubSnapshot {
    pub clips: Vec<ClipEntry>,
    pub files: Vec<StagedFile>,
    pub localsend_active: bool,
    pub localsend_alias: String,
    pub localsend_port: u16,
    pub localsend_peers: Vec<String>,
    pub transfer_progress: Option<f32>,
    pub transfer_label: String,
}

/// Complete live telemetry & app state consumed by `glint-ui` each frame.
#[derive(Debug, Clone, Default)]
pub struct AppSnapshot {
    pub clock_hhmm: String,
    pub clock_hhmmss: String,
    pub audio: AudioSnapshot,
    pub agents: AgentSnapshot,
    pub controls: ControlSnapshot,
    pub monitor: MonitorSnapshot,
    pub usage: UsageSnapshot,
    pub hub: HubSnapshot,
}
