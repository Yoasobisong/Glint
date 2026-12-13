//! System-monitor rules shared by the settings, sampler and both island appearances.
//! Adapted from BrimDeck.Core/{MonitorLayout,SystemMonitor,Power,ExpandedMonitor}.
use crate::{Color4, GlintConfig, MonitorDetailKind, MonitorPaletteKind, ThemePalette};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Default)]
pub enum ReadingState {
    #[default]
    Waiting,
    Ready,
    Unavailable(String),
}
impl ReadingState {
    pub fn ready(&self) -> bool {
        matches!(self, Self::Ready)
    }
    pub fn reason(&self) -> &str {
        match self {
            Self::Ready => "",
            Self::Waiting => "正在等待下一次读数",
            Self::Unavailable(s) => s,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CoreTier {
    Performance,
    Efficiency,
    #[default]
    Unknown,
}
#[derive(Debug, Clone, Default)]
pub struct CpuCoreSample {
    pub id: usize,
    pub processor_group: u16,
    pub logical_number: u8,
    pub group: usize,
    pub tier: CoreTier,
    pub number: usize,
    pub thread: Option<usize>,
    pub usage_percent: Option<f32>,
    pub frequency_mhz: Option<f32>,
    pub max_frequency_mhz: Option<f32>,
}
impl CpuCoreSample {
    pub fn label(&self) -> String {
        self.label_for("zh-CN")
    }
    pub fn label_for(&self, locale: &str) -> String {
        let name = crate::locale::label(
            match self.tier {
                CoreTier::Performance => "性能核",
                CoreTier::Efficiency => "能效核",
                CoreTier::Unknown => "逻辑处理器",
            },
            locale,
        );
        format!(
            "{name} {}{}",
            self.number,
            self.thread
                .map(|t| format!(" · {} {t}", crate::locale::label("线程", locale)))
                .unwrap_or_default()
        )
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GpuKind {
    Discrete,
    Integrated,
    #[default]
    Unknown,
}
impl GpuKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Discrete => "独显",
            Self::Integrated => "核显",
            Self::Unknown => "GPU",
        }
    }
}
#[derive(Debug, Clone, Default)]
pub struct GpuEngineSample {
    pub name: String,
    pub percent: f32,
}

/// Timestamped values, not sixty equally-spaced invented readings. Missing samples break
/// the line. A two-second update still displays the last sixty *seconds*.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HistoryPoint {
    pub at: f64,
    pub value: Option<f32>,
}
#[derive(Debug, Clone, Default)]
pub struct MonitorHistory {
    pub points: Vec<HistoryPoint>,
}
impl MonitorHistory {
    pub const SPAN: f64 = 60.0;
    pub fn push(&mut self, at: f64, value: Option<f32>) {
        if !at.is_finite() {
            return;
        }
        if self.points.last().is_some_and(|p| p.at >= at) {
            return;
        }
        self.points.retain(|p| p.at >= at - Self::SPAN);
        self.points.push(HistoryPoint {
            at,
            value: value.filter(|v| v.is_finite()),
        });
        // Protect against an accidentally unthrottled source.
        if self.points.len() > 310 {
            self.points.drain(..self.points.len() - 310);
        }
    }
    pub fn clear(&mut self) {
        self.points.clear();
    }
    pub fn max(&self) -> f32 {
        self.points
            .iter()
            .filter_map(|p| p.value)
            .fold(0.0, f32::max)
    }
    pub fn mean(&self) -> Option<f32> {
        let mut n = 0;
        let sum = self
            .points
            .iter()
            .filter_map(|p| p.value)
            .inspect(|_| n += 1)
            .sum::<f32>();
        (n > 0).then(|| sum / n as f32)
    }
    pub fn nearest(&self, at: f64) -> Option<HistoryPoint> {
        self.points
            .iter()
            .min_by(|a, b| (a.at - at).abs().total_cmp(&(b.at - at).abs()))
            .copied()
    }
}

#[derive(Debug, Clone, Default)]
pub struct PowerPart {
    pub key: String,
    pub name: String,
    pub watts: f32,
    pub source: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PowerSource {
    SystemMeter,
    Battery,
    #[default]
    Components,
}
#[derive(Debug, Clone, Default)]
pub struct PowerSample {
    pub state: ReadingState,
    pub watts: f32,
    pub source: PowerSource,
    pub estimated: bool,
    pub parts: Vec<PowerPart>,
    pub history: MonitorHistory,
    pub cpu_history: MonitorHistory,
    pub gpu_history: MonitorHistory,
}
#[derive(Debug, Clone, Default)]
pub struct MachineBattery {
    pub percent: f32,
    pub charging: bool,
    pub on_ac: bool,
    pub remaining_minutes: Option<u32>,
    pub discharge_watts: Option<f32>,
}
#[derive(Debug, Clone, Default)]
pub struct FrameSample {
    pub state: ReadingState,
    pub fps: f32,
    pub pid: u32,
    pub app: String,
    pub refresh_hz: Option<f32>,
    pub history: MonitorHistory,
    pub icon_bgra: Option<std::sync::Arc<Vec<u8>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MonitorRole {
    Cpu,
    Efficiency,
    Memory,
    Gpu,
    Download,
    Upload,
    Storage,
    Power,
    Battery,
    Frames,
}
impl MonitorRole {
    pub const ALL: [Self; 10] = [
        Self::Cpu,
        Self::Efficiency,
        Self::Memory,
        Self::Gpu,
        Self::Download,
        Self::Upload,
        Self::Storage,
        Self::Power,
        Self::Battery,
        Self::Frames,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU / 性能核",
            Self::Efficiency => "能效核",
            Self::Memory => "内存",
            Self::Gpu => "GPU",
            Self::Download => "下载",
            Self::Upload => "上传",
            Self::Storage => "硬盘",
            Self::Power => "功耗",
            Self::Battery => "本机电池",
            Self::Frames => "帧率",
        }
    }
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|r| *r == self).unwrap()
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MonitorCustomColors {
    pub base: MonitorPaletteKind,
    pub colors: BTreeMap<MonitorRole, u32>,
}
impl Default for MonitorCustomColors {
    fn default() -> Self {
        Self {
            base: MonitorPaletteKind::Theme,
            colors: BTreeMap::new(),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CoreDisplay {
    #[default]
    Auto,
    Columns,
    Matrix,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MonitorProcessView {
    #[default]
    Auto,
    Compact,
    Detailed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum GpuUsageSource {
    #[default]
    Driver,
    Windows,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TrafficPeriod {
    #[default]
    Today,
    Day,
    Week,
    Month,
}
impl TrafficPeriod {
    pub const ALL: [Self; 4] = [Self::Today, Self::Day, Self::Week, Self::Month];
    pub fn label(self) -> &'static str {
        match self {
            Self::Today => "当天",
            Self::Day => "近 24 小时",
            Self::Week => "近 7 天",
            Self::Month => "近 30 天",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CompactSmoothing {
    Off,
    #[default]
    Ten,
    #[serde(alias = "Fifteen")]
    Thirty,
}
impl CompactSmoothing {
    pub fn interval_ms(self) -> u64 {
        match self {
            Self::Off => 0,
            Self::Ten => 100,
            Self::Thirty => 33,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MonitorOptions {
    pub cpu: bool,
    pub gpu: bool,
    pub memory: bool,
    pub download: bool,
    pub upload: bool,
    pub storage: bool,
    pub power: bool,
    pub frames: bool,
    pub temperatures: bool,
    pub interval_seconds: u8,
    pub traffic_period: TrafficPeriod,
    pub core_display: CoreDisplay,
    pub process_view: MonitorProcessView,
    pub gpu_source: GpuUsageSource,
    pub gpu_key: Option<String>,
    pub gpu_name: Option<String>,
    pub custom: MonitorCustomColors,
    pub smoothing: CompactSmoothing,
    pub compact_readings: Vec<crate::CompactMonitorReading>,
    pub warning_color: Option<u32>,
    pub critical_color: Option<u32>,
}
impl Default for MonitorOptions {
    fn default() -> Self {
        Self {
            cpu: true,
            gpu: true,
            memory: true,
            download: true,
            upload: true,
            storage: true,
            power: true,
            frames: false,
            temperatures: false,
            interval_seconds: 1,
            traffic_period: TrafficPeriod::Today,
            core_display: CoreDisplay::Auto,
            process_view: MonitorProcessView::Auto,
            gpu_source: GpuUsageSource::Driver,
            gpu_key: None,
            gpu_name: None,
            custom: MonitorCustomColors::default(),
            smoothing: CompactSmoothing::Ten,
            compact_readings: crate::CompactMonitorItem::ALL
                .into_iter()
                .map(crate::CompactMonitorReading::new)
                .collect(),
            warning_color: None,
            critical_color: None,
        }
    }
}
impl MonitorOptions {
    pub fn shown(&self) -> Vec<MonitorDetailKind> {
        MonitorDetailKind::ALL
            .into_iter()
            .filter(|k| match k {
                MonitorDetailKind::Cpu => self.cpu,
                MonitorDetailKind::Gpu => self.gpu,
                MonitorDetailKind::Memory => self.memory,
                MonitorDetailKind::Network => self.download || self.upload,
                MonitorDetailKind::Disk => self.storage,
                MonitorDetailKind::Power => self.power,
                MonitorDetailKind::Frames => self.frames,
            })
            .collect()
    }
    pub fn normalize(&mut self) {
        self.interval_seconds = self.interval_seconds.clamp(1, 2);
        crate::normalize_compact_readings(&mut self.compact_readings);
        if self.custom.base == MonitorPaletteKind::Custom {
            self.custom.base = MonitorPaletteKind::Theme;
        }
        self.custom.colors.retain(|_, c| *c <= 0xFFFFFF);
        self.warning_color = self.warning_color.filter(|v| *v <= 0xFFFFFF);
        self.critical_color = self.critical_color.filter(|v| *v <= 0xFFFFFF);
        self.gpu_key = self.gpu_key.take().filter(|k| !k.trim().is_empty());
        if self.gpu_key.is_none() {
            self.gpu_name = None;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MonitorDemand(pub u16);
impl MonitorDemand {
    pub const CPU: u16 = 1;
    pub const GPU: u16 = 2;
    pub const MEMORY: u16 = 4;
    pub const NETWORK: u16 = 8;
    pub const DISKS: u16 = 16;
    pub const POWER: u16 = 32;
    pub const FRAMES: u16 = 64;
    pub const PROCESSES: u16 = 128;
    pub const TEMPERATURES: u16 = 256;
    pub const BATTERY: u16 = 512;
    pub fn has(self, flag: u16) -> bool {
        self.0 & flag != 0
    }
    pub fn empty(self) -> bool {
        self.0 == 0
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorRequest {
    pub demand: MonitorDemand,
    pub interval_ms: u64,
    pub gpu_source: GpuUsageSource,
    pub traffic_period: TrafficPeriod,
    pub hold_processes: bool,
    pub traffic_periods: u8,
}
impl Default for MonitorRequest {
    fn default() -> Self {
        Self {
            demand: MonitorDemand::default(),
            interval_ms: 1000,
            gpu_source: GpuUsageSource::Driver,
            traffic_period: TrafficPeriod::Today,
            hold_processes: false,
            traffic_periods: 0,
        }
    }
}
impl GlintConfig {
    pub fn monitor_request(
        &self,
        expanded: bool,
        process_list_visible: bool,
        collapsed: bool,
    ) -> MonitorRequest {
        let mut d = 0;
        if expanded {
            for k in self.monitor_options.shown() {
                d |= match k {
                    MonitorDetailKind::Cpu => MonitorDemand::CPU,
                    MonitorDetailKind::Gpu => MonitorDemand::GPU,
                    MonitorDetailKind::Memory => MonitorDemand::MEMORY,
                    MonitorDetailKind::Network => MonitorDemand::NETWORK,
                    MonitorDetailKind::Disk => MonitorDemand::DISKS,
                    MonitorDetailKind::Power => MonitorDemand::POWER,
                    MonitorDetailKind::Frames => MonitorDemand::FRAMES,
                };
            }
            if process_list_visible && self.monitor_show_processes {
                d |= MonitorDemand::PROCESSES;
            }
            if self.monitor_options.temperatures
                && d & (MonitorDemand::CPU | MonitorDemand::GPU | MonitorDemand::DISKS) != 0
            {
                d |= MonitorDemand::TEMPERATURES;
            }
        }
        let mut compact_traffic = false;
        if collapsed {
            for r in self.compact_monitor_readings().iter().filter(|r| r.visible) {
                d |= r.item.demand();
                compact_traffic |= r.item.traffic();
                if r.item.has_figures()
                    && (!r.item.ring() || r.show_value)
                    && r.figures.contains(&crate::CompactFigure::Temperature)
                {
                    d |= MonitorDemand::TEMPERATURES;
                }
            }
        }
        MonitorRequest {
            demand: MonitorDemand(d),
            interval_ms: self.monitor_options.interval_seconds as u64 * 1000,
            gpu_source: self.monitor_options.gpu_source,
            traffic_period: self.monitor_options.traffic_period,
            hold_processes: false,
            traffic_periods: if (expanded && d & MonitorDemand::NETWORK != 0) || compact_traffic {
                1 << self.monitor_options.traffic_period as u8
            } else {
                0
            },
        }
    }
    pub fn set_monitor_color(&mut self, role: MonitorRole, color: Option<u32>) {
        if color.is_some_and(|c| c > 0xFFFFFF) {
            return;
        }
        if self.monitor_palette != MonitorPaletteKind::Custom {
            self.monitor_options.custom = MonitorCustomColors {
                base: self.monitor_palette,
                colors: BTreeMap::new(),
            };
        }
        if let Some(color) = color {
            self.monitor_options
                .custom
                .colors
                .insert(role, color & 0xFFFFFF);
        } else {
            self.monitor_options.custom.colors.remove(&role);
        }
        self.monitor_palette = if self.monitor_options.custom.colors.is_empty() {
            self.monitor_options.custom.base
        } else {
            MonitorPaletteKind::Custom
        };
    }
}

#[derive(Debug, Clone, Copy)]
pub struct MonitorColors {
    pub roles: [Color4; 10],
    pub warning: Color4,
    pub critical: Color4,
    pub load: Option<[Color4; 3]>,
    pub custom_roles: u16,
}
impl MonitorColors {
    pub fn new(cfg: &GlintConfig, p: &ThemePalette, light: bool) -> Self {
        let kind = if cfg.monitor_palette == MonitorPaletteKind::Custom {
            cfg.monitor_options.custom.base
        } else {
            cfg.monitor_palette
        };
        let (a, b, c) = match (kind, light) {
            (MonitorPaletteKind::Graphite, false) => (0xF3F4F6, 0x9AA1AD, 0xC9B98F),
            (MonitorPaletteKind::Graphite, true) => (0x1F2937, 0x6B7280, 0x8A6D2F),
            (MonitorPaletteKind::Warm, false) => (0xFF8468, 0xFFC857, 0xFF8FC4),
            (MonitorPaletteKind::Warm, true) => (0xDC4A2B, 0xB9770A, 0xB83280),
            (MonitorPaletteKind::Load, false) => (0x4ADE80, 0x2DD4BF, 0x4ADE80),
            (MonitorPaletteKind::Load, true) => (0x15803D, 0x0F766E, 0x15803D),
            // Old Glint configurations keep their scheme until the user picks a new preset.
            (MonitorPaletteKind::Forest, _) => (0x34D399, 0x2DD4BF, 0xA3E635),
            (MonitorPaletteKind::Amber, _) => (0xF59E0B, 0xFBBF24, 0xF472B6),
            (_, false) => (0x5B9BFF, 0x45D1BD, 0xB294FF),
            (_, true) => (0x1F5FE0, 0x0B8F7E, 0x7A4FD6),
        };
        let (mut a, mut b, mut c) = (
            Color4::from_hex(a, 1.0),
            Color4::from_hex(b, 1.0),
            Color4::from_hex(c, 1.0),
        );
        if kind == MonitorPaletteKind::Theme {
            a = p.accent.with_alpha(1.0);
            let doc = cfg
                .active_theme
                .clone()
                .unwrap_or_else(|| cfg.current_theme_document())
                .resolved();
            let others = [
                ("cyan", 0x5CE1E6),
                ("pink", 0xFF8FB1),
                ("lime", 0xE4FF6A),
                ("amber", 0xFF9F43),
            ]
            .map(|(key, fallback)| {
                doc.colors
                    .get(key)
                    .and_then(|s| crate::parse_theme_color(s))
                    .unwrap_or(Color4::from_hex(fallback, 1.0))
            });
            let apart = |x: Color4, y: Color4| {
                ((x.r - y.r).powi(2) + (x.g - y.g).powi(2) + (x.b - y.b).powi(2)).sqrt() * 255.0
            };
            b = others
                .into_iter()
                .find(|v| apart(*v, a) >= 64.0)
                .unwrap_or(others[0])
                .with_alpha(1.0);
            c = others
                .into_iter()
                .find(|v| apart(*v, a) >= 64.0 && apart(*v, b) >= 64.0)
                .unwrap_or(others[1])
                .with_alpha(1.0);
        }
        let mut roles = [a, b, b, c, a, b, b, a, a, c];
        if cfg.monitor_palette == MonitorPaletteKind::Custom {
            for (role, hex) in &cfg.monitor_options.custom.colors {
                roles[role.index()] = Color4::from_hex(*hex, 1.0);
            }
        }
        let custom_roles = if cfg.monitor_palette == MonitorPaletteKind::Custom {
            cfg.monitor_options
                .custom
                .colors
                .keys()
                .fold(0, |bits, r| bits | (1 << r.index()))
        } else {
            0
        };
        Self {
            roles,
            custom_roles,
            warning: cfg
                .monitor_options
                .warning_color
                .map(|c| Color4::from_hex(c, 1.0))
                .unwrap_or(p.warning),
            critical: cfg
                .monitor_options
                .critical_color
                .map(|c| Color4::from_hex(c, 1.0))
                .unwrap_or(p.critical),
            load: (kind == MonitorPaletteKind::Load).then(|| {
                [
                    a,
                    Color4::from_hex(if light { 0xB45309 } else { 0xFACC15 }, 1.0),
                    Color4::from_hex(if light { 0xDC2626 } else { 0xF87171 }, 1.0),
                ]
            }),
        }
    }
    pub fn role(self, r: MonitorRole) -> Color4 {
        self.roles[r.index()]
    }
    pub fn role_share(self, percent: f32, r: MonitorRole) -> Color4 {
        if self.custom_roles & (1 << r.index()) != 0 {
            self.role(r)
        } else {
            self.share(percent, self.role(r))
        }
    }
    pub fn kind(self, k: MonitorDetailKind) -> Color4 {
        self.role(match k {
            MonitorDetailKind::Cpu => MonitorRole::Cpu,
            MonitorDetailKind::Gpu => MonitorRole::Gpu,
            MonitorDetailKind::Memory => MonitorRole::Memory,
            MonitorDetailKind::Network => MonitorRole::Download,
            MonitorDetailKind::Disk => MonitorRole::Storage,
            MonitorDetailKind::Power => MonitorRole::Power,
            MonitorDetailKind::Frames => MonitorRole::Frames,
        })
    }
    pub fn share(self, percent: f32, normal: Color4) -> Color4 {
        let Some([low, mid, high]) = self.load else {
            return normal;
        };
        let s = if percent.is_finite() {
            (percent / 100.0).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let s = (s * 20.0).round() / 20.0;
        let (x, y, t) = if s <= 0.3 {
            (low, low, 0.0)
        } else if s < 0.6 {
            (low, mid, (s - 0.3) / 0.3)
        } else if s < 0.9 {
            (mid, high, (s - 0.6) / 0.3)
        } else {
            (high, high, 0.0)
        };
        Color4::new(
            x.r + (y.r - x.r) * t,
            x.g + (y.g - x.g) * t,
            x.b + (y.b - x.b) * t,
            1.0,
        )
    }
}
pub fn reading_level(percent: f32) -> u8 {
    if percent >= 92.0 {
        2
    } else if percent >= 80.0 {
        1
    } else {
        0
    }
}
pub fn select_monitor_gpu<'a>(
    gpus: &'a [crate::GpuAdapterSample],
    key: Option<&str>,
) -> Option<&'a crate::GpuAdapterSample> {
    select_monitor_gpu_with_previous(gpus, key, None)
}
/// BrimDeck GpuChoice.Auto: readable hardware first, biggest discrete GPU,
/// then the previously shown adapter rather than chasing integrated-GPU load.
/// An explicit disconnected choice never silently shows a different card.
pub fn select_monitor_gpu_with_previous<'a>(
    gpus: &'a [crate::GpuAdapterSample],
    key: Option<&str>,
    previous: Option<&str>,
) -> Option<&'a crate::GpuAdapterSample> {
    if let Some(key) = key { return gpus.iter().find(|g| g.key == key); }
    let mut discrete: Option<&crate::GpuAdapterSample> = None;
    let mut before = None;
    let mut busiest: Option<&crate::GpuAdapterSample> = None;
    for gpu in gpus.iter().filter(|g| g.state.ready()) {
        if gpu.kind == GpuKind::Discrete && discrete.is_none_or(|g| gpu.vram_total_gb > g.vram_total_gb) {
            discrete = Some(gpu);
        }
        if previous == Some(gpu.key.as_str()) { before = Some(gpu); }
        if busiest.is_none_or(|g| gpu.util_percent > g.util_percent) { busiest = Some(gpu); }
    }
    discrete.or(before).or(busiest).or_else(|| gpus.first())
}
pub fn plausible_temperature(v: f32) -> bool {
    v.is_finite() && (1.0..=125.0).contains(&v)
}
pub fn plausible_watts(v: f32) -> bool {
    v.is_finite() && (0.0..=2000.0).contains(&v)
}
pub fn rate_parts(bytes: f64) -> (String, &'static str) {
    if !bytes.is_finite() || bytes < 0.0 {
        return ("—".into(), "KB/s");
    }
    if bytes >= 999_500_000.0 {
        (format!("{:.1}", bytes / 1e9), "GB/s")
    } else if bytes >= 999_500.0 {
        (format!("{:.1}", bytes / 1e6), "MB/s")
    } else {
        (format!("{:.0}", bytes / 1000.0), "KB/s")
    }
}
pub fn format_rate(bytes: f64) -> String {
    let (n, u) = rate_parts(bytes);
    format!("{n} {u}")
}
pub fn format_traffic(bytes: f64) -> String {
    let (number, unit) = total_parts(bytes);
    format!("{number} {unit}")
}
/// BrimDeck MonitorFormat.Total: decimal units and three significant digits.
pub fn total_parts(bytes: f64) -> (String, &'static str) {
    if !bytes.is_finite() || bytes < 0.0 { return ("—".into(), "B"); }
    let short = |v: f64| if v < 9.995 { format!("{v:.2}") }
        else if v < 99.95 { format!("{v:.1}") } else { format!("{v:.0}") };
    if bytes >= 999_500_000_000.0 { (short(bytes / 1e12), "TB") }
    else if bytes >= 999_500_000.0 { (short(bytes / 1e9), "GB") }
    else if bytes >= 999_500.0 { (short(bytes / 1e6), "MB") }
    else if bytes >= 999.5 { (short(bytes / 1000.0), "KB") }
    else { (format!("{bytes:.0}"), "B") }
}
pub fn memory_total(gb: f32) -> String {
    if !gb.is_finite() || gb < 0.0 { return "—".into(); }
    if (gb - gb.round()).abs() < 0.05 { format!("{gb:.0}") } else { format!("{gb:.1}") }
}
pub fn format_process_share(percent: f32) -> String {
    if !percent.is_finite() { return "—".into(); }
    let value = percent.clamp(0.0, 100.0);
    if value < 9.95 { format!("{value:.1}") } else { format!("{value:.0}") }
}
pub fn format_process_memory(mib: f32) -> String {
    if !mib.is_finite() || mib < 0.0 { return "—".into(); }
    if mib >= 999.5 { format!("{:.1}G", mib / 1024.0) } else { format!("{mib:.0}M") }
}
pub fn rate_level(bytes: f64) -> u8 {
    if bytes >= 50_000_000.0 { 2 } else if bytes >= 10_000_000.0 { 1 } else { 0 }
}
pub fn format_memory(gb: f32) -> String {
    if gb >= 1.0 {
        format!("{gb:.1} GB")
    } else {
        format!("{:.0} MB", gb * 1024.0)
    }
}

/// BrimDeck's used/cache/free partition. Cache is capped at the remaining physical
/// memory; it is reclaimable, not additional in-use memory or commit.
pub fn physical_memory_parts(total: f32, used: f32, cached: Option<f32>) -> Option<[f32; 3]> {
    if !total.is_finite() || total <= 0.0 || !used.is_finite() {
        return None;
    }
    let used = used.clamp(0.0, total);
    let cached = cached
        .filter(|v| v.is_finite())
        .unwrap_or(0.0)
        .clamp(0.0, total - used);
    Some([used, cached, (total - used - cached).max(0.0)])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_and_fixed_order_follow_reference() {
        let c = GlintConfig::default();
        assert_eq!(c.monitor_palette, MonitorPaletteKind::Theme);
        assert_eq!(
            c.monitor_options.shown(),
            vec![
                MonitorDetailKind::Cpu,
                MonitorDetailKind::Gpu,
                MonitorDetailKind::Memory,
                MonitorDetailKind::Network,
                MonitorDetailKind::Disk,
                MonitorDetailKind::Power
            ]
        );
        assert!(!c.monitor_options.temperatures);
        assert_eq!(c.monitor_options.interval_seconds, 1);
    }
    #[test]
    fn history_has_real_sixty_second_window_and_missing_gaps() {
        let mut h = MonitorHistory::default();
        for i in 0..61 {
            h.push(i as f64 * 2.0, Some(i as f32));
        }
        assert_eq!(h.points.len(), 31);
        assert_eq!(h.points[0].at, 60.0);
        h.push(122.0, None);
        assert_eq!(h.points.last().unwrap().value, None);
        h.push(122.0, Some(99.0));
        assert_eq!(h.points.len(), 31);
    }
    #[test]
    fn units_and_thresholds_are_not_binary_network_or_old_percentages() {
        assert_eq!(format_rate(1_000_000.0), "1.0 MB/s");
        assert_eq!(format_rate(500_000.0), "500 KB/s");
        assert_eq!(
            (
                reading_level(79.9),
                reading_level(80.0),
                reading_level(91.9),
                reading_level(92.0)
            ),
            (0, 1, 1, 2)
        );
    }
    #[test]
    fn custom_color_retains_base_and_reverts_cleanly() {
        let mut c = GlintConfig::default();
        c.monitor_palette = MonitorPaletteKind::Warm;
        c.set_monitor_color(MonitorRole::Cpu, Some(0x123456));
        assert_eq!(c.monitor_options.custom.base, MonitorPaletteKind::Warm);
        assert_eq!(c.monitor_palette, MonitorPaletteKind::Custom);
        c.set_monitor_color(MonitorRole::Cpu, None);
        assert_eq!(c.monitor_palette, MonitorPaletteKind::Warm);
    }
    #[test]
    fn demand_excludes_hidden_processes_and_disabled_readers() {
        let mut c = GlintConfig::default();
        c.monitor_options = MonitorOptions {
            cpu: false,
            gpu: false,
            memory: false,
            download: false,
            upload: false,
            storage: false,
            power: false,
            ..Default::default()
        };
        assert!(c.monitor_request(true, false, false).demand.empty());
        c.monitor_options.temperatures = true;
        assert!(c.monitor_request(true, false, false).demand.empty());
        c.monitor_options.cpu = true;
        assert_eq!(
            c.monitor_request(true, false, false).demand.0,
            MonitorDemand::CPU | MonitorDemand::TEMPERATURES
        );
    }
    #[test]
    fn light_palettes_and_theme_roles_are_distinct() {
        let mut c = GlintConfig::default();
        c.monitor_palette = MonitorPaletteKind::Ocean;
        assert_eq!(
            MonitorColors::new(&c, &crate::ThemeKind::Light.palette(), true).role(MonitorRole::Cpu),
            Color4::from_hex(0x1F5FE0, 1.0)
        );
        c.monitor_palette = MonitorPaletteKind::Theme;
        let p = MonitorColors::new(&c, &crate::ThemeKind::Dark.palette(), false);
        assert_ne!(p.role(MonitorRole::Cpu), p.role(MonitorRole::Efficiency));
    }
    #[test]
    fn cache_is_capped_before_computing_the_free_segment() {
        assert_eq!(
            physical_memory_parts(32.0, 15.0, Some(5.0)),
            Some([15.0, 5.0, 12.0])
        );
        assert_eq!(
            physical_memory_parts(32.0, 30.0, Some(10.0)),
            Some([30.0, 2.0, 0.0])
        );
        assert_eq!(
            physical_memory_parts(32.0, 0.0, None),
            Some([0.0, 0.0, 32.0])
        );
        assert_eq!(physical_memory_parts(0.0, 0.0, None), None);
        assert_eq!(physical_memory_parts(f32::NAN, 0.0, None), None);
    }
    #[test]
    fn windows_and_driver_usage_have_separate_history_and_status() {
        let mut g = crate::GpuAdapterSample {
            driver_percent: Some(80.0),
            windows_percent: Some(30.0),
            source: "NVIDIA 驱动".into(),
            ..Default::default()
        };
        g.track.push(1.0, Some(80.0));
        g.windows_track.push(1.0, Some(30.0));
        assert_eq!(g.usage(GpuUsageSource::Windows), Some(30.0));
        assert_eq!(g.usage(GpuUsageSource::Driver), Some(80.0));
        assert_eq!(g.track_for(GpuUsageSource::Windows).max(), 30.0);
        assert_eq!(g.track_for(GpuUsageSource::Driver).max(), 80.0);
        assert_eq!(g.source_for(GpuUsageSource::Windows), "Windows · 最忙引擎");
        g.windows_percent = None;
        assert_eq!(g.usage(GpuUsageSource::Windows), None);
    }
    #[test]
    fn automatic_gpu_prefers_vram_capacity_and_fixed_identity_survives_reorder() {
        let card = |key: &str, vram, kind| crate::GpuAdapterSample {
            key: key.into(),
            vram_total_gb: vram,
            state: ReadingState::Ready,
            kind,
            ..Default::default()
        };
        let mut g = vec![
            card("integrated", 0.0, GpuKind::Integrated),
            card("small", 4.0, GpuKind::Discrete),
            card("large", 12.0, GpuKind::Discrete),
        ];
        assert_eq!(select_monitor_gpu(&g, None).unwrap().key, "large");
        g.reverse();
        assert_eq!(select_monitor_gpu(&g, Some("small")).unwrap().key, "small");
        assert!(select_monitor_gpu(&g, Some("removed")).is_none());
    }
    #[test]
    fn automatic_gpu_never_picks_an_unreadable_duplicate_with_the_same_vram() {
        let real = crate::GpuAdapterSample { key: "pci-real".into(), kind: GpuKind::Discrete,
            state: ReadingState::Ready, vram_total_gb: 7.7, windows_percent: Some(3.0), ..Default::default() };
        let phantom = crate::GpuAdapterSample { key: "mirrored".into(), kind: GpuKind::Discrete,
            vram_total_gb: 7.7, state: ReadingState::Unavailable("No engine counters".into()), ..Default::default() };
        for gpus in [vec![real.clone(), phantom.clone()], vec![phantom, real]] {
            assert_eq!(select_monitor_gpu(&gpus, None).unwrap().key, "pci-real");
        }
    }
    #[test]
    fn integrated_auto_selection_does_not_chase_load_and_discrete_returns_when_readable() {
        let mut gpus = vec![crate::GpuAdapterSample {key:"first".into(),kind:GpuKind::Integrated,state:ReadingState::Ready,util_percent:2.0,..Default::default()},
            crate::GpuAdapterSample {key:"second".into(),kind:GpuKind::Integrated,state:ReadingState::Ready,util_percent:80.0,..Default::default()},
            crate::GpuAdapterSample {key:"discrete".into(),kind:GpuKind::Discrete,vram_total_gb:16.0,..Default::default()}];
        assert_eq!(select_monitor_gpu_with_previous(&gpus,None,Some("first")).unwrap().key,"first");
        gpus[2].state=ReadingState::Ready;
        assert_eq!(select_monitor_gpu_with_previous(&gpus,None,Some("first")).unwrap().key,"discrete");
    }
    #[test]
    fn reference_numeric_units_round_before_crossing_the_unit_boundary() {
        assert_eq!(rate_parts(999_499.0), ("999".into(), "KB/s"));
        assert_eq!(rate_parts(999_500.0), ("1.0".into(), "MB/s"));
        assert_eq!(rate_parts(999_500_000.0), ("1.0".into(), "GB/s"));
        assert_eq!(total_parts(512.0), ("512".into(), "B"));
        assert_eq!(total_parts(21_000_000.0), ("21.0".into(), "MB"));
        assert_eq!(total_parts(1_240_000_000.0), ("1.24".into(), "GB"));
        assert_eq!(total_parts(999_500_000_000.0), ("1.00".into(), "TB"));
        assert_eq!(memory_total(31.78), "31.8");
        assert_eq!(memory_total(32.0), "32");
        assert_eq!(format_process_share(9.94), "9.9");
        assert_eq!(format_process_share(12.7), "13");
        assert_eq!(format_process_memory(512.0), "512M");
        assert_eq!(format_process_memory(4198.4), "4.1G");
        assert_eq!((rate_level(9_999_999.0),rate_level(10_000_000.0),rate_level(50_000_000.0)), (0,1,2));
    }
    #[test]
    fn traffic_record_demand_is_per_display_and_never_needed_by_compact_speed() {
        let mut c = GlintConfig::default();
        c.compact_show_net = true;
        c.monitor_options.traffic_period = TrafficPeriod::Week;
        assert_eq!(c.monitor_request(false, false, true).traffic_periods, 0);
        assert_eq!(
            c.monitor_request(true, false, false).traffic_periods,
            1 << 2
        );
    }
    #[test]
    fn custom_role_color_overrides_only_that_roles_load_tint() {
        let mut c = GlintConfig::default();
        c.monitor_palette = MonitorPaletteKind::Load;
        c.set_monitor_color(MonitorRole::Cpu, Some(0x123456));
        let p = MonitorColors::new(&c, &crate::ThemeKind::Dark.palette(), false);
        assert_eq!(
            p.role_share(70.0, MonitorRole::Cpu),
            Color4::from_hex(0x123456, 1.0)
        );
        assert_ne!(
            p.role_share(70.0, MonitorRole::Memory),
            p.role(MonitorRole::Memory)
        );
    }
    #[test]
    fn twelve_compact_items_request_only_their_readers_and_traffic_period() {
        use crate::CompactMonitorItem as I;
        let mut c = GlintConfig::default();
        c.edit_compact_monitor_reading(I::Charge, |r| r.visible = true);
        assert_eq!(
            c.monitor_request(false, false, true).demand.0,
            MonitorDemand::BATTERY
        );
        c.edit_compact_monitor_reading(I::UploadTotal, |r| r.visible = true);
        c.monitor_options.traffic_period = TrafficPeriod::Month;
        let r = c.monitor_request(false, false, true);
        assert_eq!(r.demand.0, MonitorDemand::BATTERY | MonitorDemand::NETWORK);
        assert_eq!(r.traffic_periods, 8);
        assert!(c.monitor_request(false, false, false).demand.empty());
        c.edit_compact_monitor_reading(I::Gpu, |r| {
            r.visible = true;
            r.figures = vec![crate::CompactFigure::Temperature];
            r.show_value = false;
        });
        assert!(
            !c.monitor_request(false, false, true)
                .demand
                .has(MonitorDemand::TEMPERATURES)
        );
        c.edit_compact_monitor_reading(I::Gpu, |r| r.show_value = true);
        assert!(
            c.monitor_request(false, false, true)
                .demand
                .has(MonitorDemand::TEMPERATURES)
        );
    }
    #[test]
    fn smoothing_and_temperature_bounds_match_the_reference() {
        assert_eq!(CompactSmoothing::Thirty.interval_ms(), 33);
        assert_eq!(CompactSmoothing::Ten.interval_ms(), 100);
        assert_eq!(
            serde_json::from_str::<CompactSmoothing>("\"Fifteen\"").unwrap(),
            CompactSmoothing::Thirty
        );
        assert!(!plausible_temperature(0.0));
        assert!(!plausible_temperature(126.0));
        assert!(plausible_temperature(125.0));
    }
    #[test]
    fn alpha_color_input_is_rejected_instead_of_silently_losing_alpha() {
        let mut c = GlintConfig::default();
        let before = c.monitor_palette;
        c.set_monitor_color(MonitorRole::Cpu, Some(0x80123456));
        assert_eq!(c.monitor_palette, before);
        assert!(c.monitor_options.custom.colors.is_empty());
    }
}
