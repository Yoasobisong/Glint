//! 1:1 Rust port of BrimDeck's AI Usage core models, provider catalog, quota rings,
//! off-peak schedule, model usage filter, and OpenRouter/manual pricing engine.

use std::collections::{BTreeMap, HashSet};
use serde::{Deserialize, Serialize};
use crate::theme::Color4;

pub const MINIMUM_USAGE_REFRESH_SEC: u32 = 30;
pub const MAXIMUM_USAGE_REFRESH_SEC: u32 = 86_400;
pub const DEFAULT_USAGE_REFRESH_SEC: u32 = 60;
pub const MAXIMUM_SHOWN_APPS: usize = 7;
pub const MAXIMUM_OFF_PEAK_PERIODS: usize = 6;
pub const MAXIMUM_BALANCE_TARGET: f64 = 1_000_000_000.0;
pub const WARNING_PERCENT: f64 = 70.0;
pub const CRITICAL_PERCENT: f64 = 90.0;
pub const MINIMUM_COLUMN_WIDTH_DIP: f32 = 150.0;
pub const MANUAL_DEFAULT_COLOR: &str = "#CC9EED";
pub const WARNING_DEFAULT_COLOR: &str = "#E5C890";
pub const CRITICAL_DEFAULT_COLOR: &str = "#E78284";

pub const USAGE_PALETTE_HEX: [u32; 12] = [
    0xE5A385, 0xF0B37E, 0xE5C890, 0x98DBB0, 0x7FD1C4, 0x9CB9FF,
    0xB9A8FF, 0xE7A0D0, 0xE78284, 0xD4D5DF, 0x8E8E93, 0xF5F5F7,
];

/// Exact 1:1 provider identifiers from BrimDeck `ProviderId`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UsageProviderId {
    Claude,
    Codex,
    Antigravity,
    Cursor,
    GrokBot,
    ZCode,
    Dsh,
    Kimi,
    OpenCode,
    CodeAgent,
    CommandCode,
    WorkBuddy,
    WorkBuddyAi,
    MiMo,
    MiMoLinked,
    GlmChina,
    GlmGlobal,
    MiMoApi,
    MiMoTokenPlan,
    DeepSeek,
    KimiApi,
    KimiPlatform,
    OpenCodeGo,
    CommandCodeApi,
    OpenRouter,
    NewApi,
    Sub2Api,
    Custom,
    Pi,
}

impl UsageProviderId {
    pub const BUILT_INS: [Self; 4] = [Self::Claude, Self::Codex, Self::Antigravity, Self::Cursor];

    pub const AUTOMATIC_SOURCES: [Self; 15] = [
        Self::Claude,
        Self::Codex,
        Self::Antigravity,
        Self::Cursor,
        Self::GrokBot,
        Self::ZCode,
        Self::Dsh,
        Self::Kimi,
        Self::OpenCode,
        Self::CodeAgent,
        Self::CommandCode,
        Self::WorkBuddy,
        Self::WorkBuddyAi,
        Self::MiMo,
        Self::MiMoLinked,
    ];

    /// Exact order shown in BrimDeck's "配额来源" dropdown (automatic group, then manual group).
    pub const QUOTA_SOURCES: [Self; 28] = [
        // 自动读取 (14)
        Self::Claude,
        Self::Codex,
        Self::Antigravity,
        Self::Cursor,
        Self::GrokBot,
        Self::ZCode,
        Self::Dsh,
        Self::Kimi,
        Self::OpenCode,
        Self::CodeAgent,
        Self::CommandCode,
        Self::WorkBuddy,
        Self::WorkBuddyAi,
        Self::MiMoLinked,
        // 手动填写 (14)
        Self::GlmChina,
        Self::GlmGlobal,
        Self::MiMo,
        Self::MiMoApi,
        Self::MiMoTokenPlan,
        Self::DeepSeek,
        Self::KimiApi,
        Self::KimiPlatform,
        Self::OpenCodeGo,
        Self::CommandCodeApi,
        Self::OpenRouter,
        Self::NewApi,
        Self::Sub2Api,
        Self::Custom,
    ];

    /// Exact order shown in BrimDeck's "统计应用" dropdown.
    pub const USAGE_SOURCES: [Self; 14] = [
        Self::Claude,
        Self::Codex,
        Self::Antigravity,
        Self::Cursor,
        Self::ZCode,
        Self::Dsh,
        Self::Kimi,
        Self::OpenCode,
        Self::Pi,
        Self::CodeAgent,
        Self::CommandCode,
        Self::WorkBuddy,
        Self::WorkBuddyAi,
        Self::MiMo,
    ];

    pub fn is_built_in(self) -> bool {
        Self::AUTOMATIC_SOURCES.contains(&self)
    }

    pub fn is_automatic_group(self) -> bool {
        self.is_built_in() && self != Self::MiMo
    }

    pub fn is_usage_source(self) -> bool {
        Self::USAGE_SOURCES.contains(&self)
    }

    pub fn has_online_switch(self) -> bool {
        matches!(self, Self::Claude | Self::GrokBot)
    }

    pub fn has_account_balance(self) -> bool {
        matches!(
            self,
            Self::Dsh
                | Self::DeepSeek
                | Self::KimiPlatform
                | Self::MiMoApi
                | Self::MiMoLinked
                | Self::OpenRouter
                | Self::NewApi
                | Self::Sub2Api
        )
    }

    pub fn needs_site(self) -> bool {
        matches!(self, Self::NewApi | Self::Sub2Api | Self::Custom)
    }

    pub fn needs_manual_key(self) -> bool {
        !self.is_built_in() && self != Self::Pi
    }

    pub fn top_up_url(self) -> Option<&'static str> {
        match self {
            Self::DeepSeek | Self::Dsh => Some("https://platform.deepseek.com/top_up"),
            _ => None,
        }
    }

    pub fn default_usage_source(self) -> Self {
        if self.is_usage_source() {
            self
        } else if self == Self::MiMoLinked {
            Self::MiMo
        } else {
            Self::Claude
        }
    }

    pub fn name(self, english: bool) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
            Self::Cursor => "Cursor",
            Self::GrokBot => "Grok Bot",
            Self::ZCode => "ZCode",
            Self::Dsh => "DeepSeek Harness",
            Self::Kimi => "Kimi Code",
            Self::KimiApi => "Kimi Code API",
            Self::KimiPlatform => if english { "Kimi Open Platform" } else { "Kimi 开放平台" },
            Self::OpenCode => "OpenCode",
            Self::OpenCodeGo => "OpenCode Go",
            Self::CodeAgent => "CodeAgent",
            Self::CommandCode => "Command Code",
            Self::CommandCodeApi => "Command Code API",
            Self::WorkBuddy => "WorkBuddy",
            Self::WorkBuddyAi => "WorkBuddy AI",
            Self::MiMo => if english { "Xiaomi MiMo Desktop subscription" } else { "Xiaomi MiMo 桌面订阅" },
            Self::MiMoApi => "Xiaomi MiMo API",
            Self::MiMoLinked => "Xiaomi MiMo",
            Self::MiMoTokenPlan => "Xiaomi MiMo Token Plan",
            Self::GlmChina => if english { "Zhipu GLM" } else { "智谱 GLM" },
            Self::GlmGlobal => "Z.ai GLM",
            Self::DeepSeek => "DeepSeek",
            Self::OpenRouter => "OpenRouter",
            Self::NewApi => "New API",
            Self::Sub2Api => "Sub2API",
            Self::Custom => if english { "Custom" } else { "自定义" },
            Self::Pi => "Pi",
        }
    }

    pub fn usage_name(self, english: bool) -> &'static str {
        if self == Self::MiMo {
            "Xiaomi MiMo"
        } else {
            self.name(english)
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
            Self::Cursor => "cursor",
            Self::GrokBot => "grokbot",
            Self::ZCode => "zcode",
            Self::Dsh => "dsh",
            Self::Kimi => "kimi",
            Self::KimiApi => "kimi-api",
            Self::KimiPlatform => "kimi-platform",
            Self::OpenCode => "opencode",
            Self::OpenCodeGo => "opencode-go",
            Self::CodeAgent => "codeagent",
            Self::CommandCode => "commandcode",
            Self::CommandCodeApi => "commandcode-api",
            Self::WorkBuddy => "workbuddy",
            Self::WorkBuddyAi => "workbuddyai",
            Self::MiMo => "mimo",
            Self::MiMoApi => "mimo-api",
            Self::MiMoLinked => "mimo-linked",
            Self::MiMoTokenPlan => "mimo-token-plan",
            Self::GlmChina => "glm-cn",
            Self::GlmGlobal => "glm-global",
            Self::DeepSeek => "deepseek",
            Self::OpenRouter => "openrouter",
            Self::NewApi => "newapi",
            Self::Sub2Api => "sub2api",
            Self::Custom => "custom",
            Self::Pi => "pi",
        }
    }

    pub fn from_brimdeck_id(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            "antigravity" => Some(Self::Antigravity),
            "cursor" => Some(Self::Cursor),
            "grokbot" | "grok-bot" => Some(Self::GrokBot),
            "zcode" => Some(Self::ZCode),
            "dsh" => Some(Self::Dsh),
            "kimi" => Some(Self::Kimi),
            "kimiapi" | "kimi-api" => Some(Self::KimiApi),
            "kimiplatform" | "kimi-platform" => Some(Self::KimiPlatform),
            "opencode" => Some(Self::OpenCode),
            "opencodego" | "opencode-go" => Some(Self::OpenCodeGo),
            "codeagent" => Some(Self::CodeAgent),
            "commandcode" => Some(Self::CommandCode),
            "commandcodeapi" | "commandcode-api" => Some(Self::CommandCodeApi),
            "workbuddy" => Some(Self::WorkBuddy),
            "workbuddyai" | "workbuddy-ai" => Some(Self::WorkBuddyAi),
            "mimo" => Some(Self::MiMo),
            "mimoapi" | "mimo-api" => Some(Self::MiMoApi),
            "mimolinked" | "mimo-linked" => Some(Self::MiMoLinked),
            "mimotokenplan" | "mimo-token-plan" => Some(Self::MiMoTokenPlan),
            "glmchina" | "glm-cn" => Some(Self::GlmChina),
            "glmglobal" | "glm-global" => Some(Self::GlmGlobal),
            "deepseek" => Some(Self::DeepSeek),
            "openrouter" => Some(Self::OpenRouter),
            "newapi" | "new-api" => Some(Self::NewApi),
            "sub2api" | "sub2-api" => Some(Self::Sub2Api),
            "custom" => Some(Self::Custom),
            "pi" => Some(Self::Pi),
            _ => None,
        }
    }

    pub fn default_theme_hex(self) -> &'static str {
        match self {
            Self::Claude => "#E5A385",
            Self::Codex | Self::WorkBuddy | Self::WorkBuddyAi => "#98DBB0",
            Self::Antigravity => "#9CB9FF",
            Self::ZCode => "#3A538D",
            Self::Dsh => "#6081DA",
            Self::Kimi => "#68CDEB",
            Self::OpenCode => "#8E8E93",
            Self::CodeAgent => "#22D3C5",
            Self::CommandCode => "#7A60E3",
            Self::MiMo | Self::MiMoLinked => "#FF6900",
            Self::GlmChina
            | Self::GlmGlobal
            | Self::MiMoApi
            | Self::MiMoTokenPlan
            | Self::DeepSeek
            | Self::KimiApi
            | Self::KimiPlatform
            | Self::OpenCodeGo
            | Self::CommandCodeApi
            | Self::OpenRouter
            | Self::NewApi
            | Self::Sub2Api
            | Self::Custom => MANUAL_DEFAULT_COLOR,
            _ => "#D4D5DF",
        }
    }

    pub fn default_theme_u32(self) -> u32 {
        parse_rgb_hex(self.default_theme_hex()).unwrap_or(0xD4D5DF)
    }

    pub fn key_hint(self, english: bool) -> &'static str {
        match self {
            Self::GlmChina | Self::GlmGlobal => if english { "GLM plan key, stored encrypted on this PC" } else { "GLM 套餐密钥，加密保存在本机" },
            Self::DeepSeek => if english { "DeepSeek API key, stored encrypted on this PC" } else { "DeepSeek API 密钥，加密保存在本机" },
            Self::KimiApi => if english { "Kimi Code API key (sk-kimi-…), stored encrypted on this PC" } else { "Kimi Code API 密钥（sk-kimi-…），加密保存在本机" },
            Self::KimiPlatform => if english { "Kimi Open Platform API key, stored encrypted on this PC" } else { "Kimi 开放平台 API 密钥，加密保存在本机" },
            Self::OpenCodeGo => if english { "OpenCode Console API key (oc_sk_…), stored encrypted on this PC" } else { "OpenCode Console API 密钥（oc_sk_…），加密保存在本机" },
            Self::CommandCodeApi => if english { "Command Code API key, stored encrypted on this PC" } else { "Command Code API 密钥，加密保存在本机" },
            Self::MiMoApi => if english { "Xiaomi MiMo Open Platform key (sk-…), stored encrypted" } else { "小米 MiMo 开放平台按量计费 API 密钥（sk-…），加密保存" },
            Self::MiMoTokenPlan => if english { "Xiaomi MiMo Token Plan key (tp-…), stored encrypted" } else { "小米 MiMo Token Plan 密钥（tp-…），加密保存在本机" },
            Self::OpenRouter => if english { "OpenRouter API key (sk-or-v1-…), stored encrypted" } else { "OpenRouter API 密钥（sk-or-v1-…），加密保存在本机" },
            Self::Custom => if english { "Optional, stored encrypted on this PC" } else { "可选，加密保存在本机" },
            _ => if english { "Enter API key; stored encrypted on this PC" } else { "填写 API 密钥，加密保存在本机" },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum QuotaRingStyle {
    Nested = 0,
    #[default]
    Single = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AppQuotaAppearance {
    #[default]
    Rings = 0,
    Figures = 1,
    Hidden = 2,
}

/// One daily off-peak period in minutes after local midnight `[0, 1439]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffPeakPeriod {
    pub start: u16,
    pub end: u16,
}

impl Default for OffPeakPeriod {
    fn default() -> Self {
        Self { start: 0, end: 8 * 60 }
    }
}

impl OffPeakPeriod {
    pub const DAY_MINUTES: u16 = 24 * 60;

    pub fn normalized(self) -> Self {
        Self {
            start: self.start.min(Self::DAY_MINUTES - 1),
            end: self.end.min(Self::DAY_MINUTES - 1),
        }
    }

    pub fn contains_minute(self, minute_of_day: u16) -> bool {
        if self.start < self.end {
            minute_of_day >= self.start && minute_of_day < self.end
        } else {
            self.start == self.end || minute_of_day >= self.start || minute_of_day < self.end
        }
    }

    pub fn format_minutes(minutes: u16) -> String {
        format!("{:02}:{:02}", (minutes / 60) % 24, minutes % 60)
    }

    pub fn format_span(self, english: bool) -> String {
        let next = if self.end <= self.start {
            if english { "next day " } else { "次日 " }
        } else {
            ""
        };
        format!(
            "{} – {}{}",
            Self::format_minutes(self.start),
            next,
            Self::format_minutes(self.end)
        )
    }

    /// Accepts "8:30", "08:30", "0830", "8" (and fullwidth `：`).
    pub fn try_parse(text: &str) -> Option<u16> {
        let clean = text.trim().replace('：', ":");
        if clean.is_empty() {
            return None;
        }
        let (h_str, m_str) = if let Some((h, m)) = clean.split_once(':') {
            (h, m)
        } else if clean.len() == 4 && clean.chars().all(|c| c.is_ascii_digit()) {
            (&clean[..2], &clean[2..])
        } else if clean.len() <= 2 && clean.chars().all(|c| c.is_ascii_digit()) {
            (clean.as_str(), "0")
        } else {
            return None;
        };
        let hour: u16 = h_str.parse().ok()?;
        let minute: u16 = m_str.parse().ok()?;
        if hour > 23 || minute > 59 {
            return None;
        }
        Some(hour * 60 + minute)
    }
}

/// 1:1 port of BrimDeck `AppEntry`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageAppEntry {
    pub instance_id: u64,
    pub quota_source: UsageProviderId,
    pub usage_source: UsageProviderId,
    pub site: String,
    pub script: String,
    pub secret_revision: u64,
    pub quota_online: bool,
    pub allow_http: bool,
    pub balance_target: Option<f64>,
    pub display_name: String,
    pub enabled: bool,
    pub theme_color: String,
    pub off_peak: Vec<OffPeakPeriod>,
    pub off_peak_color: String,
    pub single_ring_quota: String,
    pub ring_quotas: Vec<String>,
    pub quota_appearance: AppQuotaAppearance,
    pub ring_remaining: Option<bool>,
    pub ring_letters: Option<bool>,
    pub quota_targets: BTreeMap<String, f64>,
}

impl Default for UsageAppEntry {
    fn default() -> Self {
        Self::new(1, UsageProviderId::Codex)
    }
}

impl UsageAppEntry {
    pub fn new(instance_id: u64, quota_source: UsageProviderId) -> Self {
        Self {
            instance_id,
            quota_source,
            usage_source: quota_source.default_usage_source(),
            site: String::new(),
            script: String::new(),
            secret_revision: 0,
            quota_online: true,
            allow_http: false,
            balance_target: Some(100.0),
            display_name: String::new(),
            enabled: true,
            theme_color: String::new(),
            off_peak: Vec::new(),
            off_peak_color: String::new(),
            single_ring_quota: String::new(),
            ring_quotas: Vec::new(),
            quota_appearance: AppQuotaAppearance::Rings,
            ring_remaining: None,
            ring_letters: None,
            quota_targets: BTreeMap::new(),
        }
    }

    pub fn name(&self, english: bool) -> String {
        if self.display_name.trim().is_empty() {
            self.quota_source.name(english).to_string()
        } else {
            self.display_name.clone()
        }
    }

    pub fn resolved_theme_rgb(&self) -> u32 {
        parse_rgb_hex(&self.theme_color).unwrap_or_else(|| self.quota_source.default_theme_u32())
    }

    pub fn resolved_theme_color(&self) -> Color4 {
        Color4::from_hex(self.resolved_theme_rgb(), 1.0)
    }

    pub fn resolved_off_peak_color(&self) -> Color4 {
        let hex = parse_rgb_hex(&self.off_peak_color).unwrap_or_else(|| self.resolved_theme_rgb());
        Color4::from_hex(hex, 1.0)
    }

    pub fn is_off_peak(&self, minute_of_day: u16) -> bool {
        self.off_peak.iter().any(|p| p.contains_minute(minute_of_day))
    }

    /// Minutes until the next off-peak/peak transition from `minute_of_day` (None if no periods or full-day).
    pub fn minutes_to_next_off_peak_change(&self, minute_of_day: u16) -> Option<u16> {
        if self.off_peak.is_empty() {
            return None;
        }
        let now_on = self.is_off_peak(minute_of_day);
        let mut boundaries: Vec<u16> = self
            .off_peak
            .iter()
            .flat_map(|p| [p.start, p.end])
            .collect();
        boundaries.sort_unstable();
        boundaries.dedup();
        let mut best: Option<u16> = None;
        for b in boundaries {
            if self.is_off_peak(b) != now_on {
                let delta = if b > minute_of_day {
                    b - minute_of_day
                } else {
                    OffPeakPeriod::DAY_MINUTES - minute_of_day + b
                };
                if best.is_none_or(|cur| delta < cur) {
                    best = Some(delta);
                }
            }
        }
        best
    }

    pub fn active_quota_color(&self, minute_of_day: u16) -> Color4 {
        if self.is_off_peak(minute_of_day) {
            self.resolved_off_peak_color()
        } else {
            self.resolved_theme_color()
        }
    }

    pub fn reads_local_quota(&self) -> bool {
        self.quota_source.has_online_switch() && !self.quota_online
    }

    pub fn configuration_key(&self) -> String {
        let mut key = format!(
            "{}:{}:{}:{}",
            self.quota_source.key(),
            self.site,
            self.secret_revision,
            if self.script.is_empty() { 0 } else { fnv1a_64(self.script.as_bytes()) }
        );
        if self.reads_local_quota() {
            key.push_str(":local");
        }
        if self.allow_http {
            key.push_str(":http");
        }
        key
    }

    pub fn normalize(&mut self) {
        if !self.usage_source.is_usage_source() {
            self.usage_source = UsageProviderId::Claude;
        }
        self.site = normalize_site(&self.site, self.quota_source != UsageProviderId::Custom);
        self.display_name = self
            .display_name
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(64)
            .collect();
        self.theme_color = normalize_rgb_hex(&self.theme_color);
        self.off_peak_color = normalize_rgb_hex(&self.off_peak_color);
        self.balance_target = self
            .balance_target
            .filter(|v| v.is_finite() && *v > 0.0 && *v <= MAXIMUM_BALANCE_TARGET)
            .map(|v| (v * 100.0).round() / 100.0);
        self.off_peak.truncate(MAXIMUM_OFF_PEAK_PERIODS);
        for p in &mut self.off_peak {
            *p = p.normalized();
        }
        self.single_ring_quota = self.single_ring_quota.trim().chars().take(500).collect();
        self.ring_quotas = normalize_ring_slots(&self.ring_quotas);
        let mut clean_targets = BTreeMap::new();
        for (k, v) in self.quota_targets.iter().take(32) {
            if !k.is_empty() && k.len() <= 500 && v.is_finite() && *v > 0.0 && *v <= MAXIMUM_BALANCE_TARGET {
                clean_targets.insert(k.clone(), (v * 100.0).round() / 100.0);
            }
        }
        self.quota_targets = clean_targets;
    }
}

/// Top-level BrimDeck AI Usage settings stored under `GlintConfig.usage_settings`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageSettings {
    pub refresh_seconds: u32,
    pub quota_alerts: bool,
    pub include_wsl: bool,
    pub ring_style: QuotaRingStyle,
    pub ring_remaining: bool,
    pub ring_letters: bool,
    pub apps: Vec<UsageAppEntry>,
    pub migrated_from_legacy: bool,
}

impl Default for UsageSettings {
    fn default() -> Self {
        Self {
            refresh_seconds: DEFAULT_USAGE_REFRESH_SEC,
            quota_alerts: true,
            include_wsl: false,
            ring_style: QuotaRingStyle::Single,
            ring_remaining: false,
            ring_letters: false,
            apps: Self::default_apps(),
            migrated_from_legacy: true,
        }
    }
}

impl UsageSettings {
    pub fn default_apps() -> Vec<UsageAppEntry> {
        vec![
            UsageAppEntry::new(1, UsageProviderId::Claude),
            UsageAppEntry::new(2, UsageProviderId::Codex),
            UsageAppEntry::new(3, UsageProviderId::Antigravity),
            UsageAppEntry::new(4, UsageProviderId::Cursor),
        ]
    }

    pub fn enabled_apps(&self) -> Vec<&UsageAppEntry> {
        self.apps
            .iter()
            .filter(|a| a.enabled)
            .take(MAXIMUM_SHOWN_APPS)
            .collect()
    }

    pub fn shown_apps_full(&self) -> bool {
        self.apps.iter().filter(|a| a.enabled).count() >= MAXIMUM_SHOWN_APPS
    }

    pub fn statistics_providers(&self) -> Vec<UsageProviderId> {
        let mut out = Vec::new();
        for app in self.enabled_apps() {
            if !out.contains(&app.usage_source) {
                out.push(app.usage_source);
            }
        }
        out
    }

    pub fn next_instance_id(&self) -> u64 {
        self.apps
            .iter()
            .map(|a| a.instance_id)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
            .max(1)
    }

    pub fn entry(&self, instance_id: u64) -> Option<&UsageAppEntry> {
        self.apps.iter().find(|a| a.instance_id == instance_id)
    }

    pub fn entry_mut(&mut self, instance_id: u64) -> Option<&mut UsageAppEntry> {
        self.apps.iter_mut().find(|a| a.instance_id == instance_id)
    }

    pub fn add_default_app(&mut self) -> u64 {
        let id = self.next_instance_id();
        let mut entry = UsageAppEntry::new(id, UsageProviderId::Codex);
        entry.enabled = !self.shown_apps_full();
        self.apps.push(entry);
        id
    }

    pub fn normalize(&mut self) {
        self.refresh_seconds = self
            .refresh_seconds
            .clamp(MINIMUM_USAGE_REFRESH_SEC, MAXIMUM_USAGE_REFRESH_SEC);
        let mut seen = HashSet::new();
        let mut next_id = self.apps.iter().map(|a| a.instance_id).max().unwrap_or(0) + 1;
        for app in &mut self.apps {
            if app.instance_id == 0 || !seen.insert(app.instance_id) {
                app.instance_id = next_id;
                next_id += 1;
                seen.insert(app.instance_id);
            }
            app.normalize();
        }
    }
}

// ---------------------------------------------------------------------------
// Live Metrics, Snapshots, Dashboard Columns & Quota Rings (1:1 BrimDeck.Core)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UsageMetricKind {
    #[default]
    Percent,
    Balance,
    Spend,
    Count,
    Text,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageMetric {
    pub id: String,
    pub kind: UsageMetricKind,
    pub label: String,
    pub window_minutes: Option<i32>,
    pub percent: Option<f64>,
    pub amount: Option<f64>,
    pub total: Option<f64>,
    pub used: Option<f64>,
    pub currency: String,
    pub unit: String,
    pub unlimited: bool,
    pub reset_at_epoch: Option<i64>,
    pub expires_at_epoch: Option<i64>,
    pub at_least: bool,
    pub total_is_target: bool,
    pub value: String,
    pub suffix: String,
    pub note: String,
    pub reset_text: String,
}

impl Default for UsageMetric {
    fn default() -> Self {
        Self {
            id: String::new(),
            kind: UsageMetricKind::Percent,
            label: String::new(),
            window_minutes: None,
            percent: None,
            amount: None,
            total: None,
            used: None,
            currency: String::new(),
            unit: String::new(),
            unlimited: false,
            reset_at_epoch: None,
            expires_at_epoch: None,
            at_least: false,
            total_is_target: false,
            value: String::new(),
            suffix: String::new(),
            note: String::new(),
            reset_text: String::new(),
        }
    }
}

impl UsageMetric {
    pub fn used_percent(&self) -> Option<f64> {
        match self.kind {
            UsageMetricKind::Percent | UsageMetricKind::Text => self.percent.filter(|v| v.is_finite()),
            UsageMetricKind::Balance => match (self.total, self.amount) {
                (Some(total), Some(amount)) if total > 0.0 => Some(((total - amount) / total) * 100.0),
                _ => None,
            },
            UsageMetricKind::Count => match (self.total, self.used) {
                (Some(total), Some(used)) if total > 0.0 => Some((used / total) * 100.0),
                _ => None,
            },
            UsageMetricKind::Spend => match (self.total, self.amount) {
                (Some(total), Some(spent)) if total > 0.0 => Some((spent / total) * 100.0),
                _ => None,
            },
        }
    }

    pub fn is_exhausted(&self) -> bool {
        self.kind == UsageMetricKind::Balance
            && self.total.is_none_or(|t| t <= 0.0)
            && self.amount.is_some_and(|a| a <= 0.0)
    }

    pub fn is_account_balance(&self) -> bool {
        self.kind == UsageMetricKind::Balance
            && self.label == "账户余额"
            && (self.total.is_none() || self.total_is_target)
    }

    pub fn is_raw_account_balance(&self) -> bool {
        self.kind == UsageMetricKind::Balance && self.label == "账户余额" && self.total.is_none()
    }

    pub fn takes_target(&self) -> bool {
        matches!(self.kind, UsageMetricKind::Balance | UsageMetricKind::Spend)
            && self.amount.is_some()
            && !self.is_account_balance()
    }

    pub fn value_text(&self) -> String {
        match self.kind {
            UsageMetricKind::Text => self.value.clone(),
            UsageMetricKind::Balance | UsageMetricKind::Spend => {
                let prefix = if self.at_least { "≥" } else { "" };
                format!("{prefix}{}", format_money(self.amount.unwrap_or(0.0), &self.currency))
            }
            UsageMetricKind::Percent | UsageMetricKind::Count => match self.used_percent() {
                Some(p) => format_percent_compact(p),
                None => "—".to_string(),
            },
        }
    }

    pub fn value_suffix(&self, english: bool) -> String {
        match self.kind {
            UsageMetricKind::Text => {
                if self.value.is_empty() {
                    String::new()
                } else {
                    self.suffix.clone()
                }
            }
            UsageMetricKind::Balance => if english { "left" } else { "可用" }.to_string(),
            _ => if english { "used" } else { "已用" }.to_string(),
        }
    }

    pub fn count_label(&self) -> String {
        if self.kind != UsageMetricKind::Count {
            return String::new();
        }
        let (Some(used), Some(total)) = (self.used, self.total) else {
            return String::new();
        };
        if total >= 100_000.0 {
            format!(
                "{} / {}",
                format_compact_number(used as u64),
                format_compact_number(total as u64)
            )
        } else {
            format!(
                "{} / {}",
                format_grouped_u64(used.max(0.0).round() as u64),
                format_grouped_u64(total.max(0.0).round() as u64)
            )
        }
    }

    pub fn quota_group(&self) -> &str {
        self.label
            .split_once('·')
            .map(|(head, _)| head.trim())
            .unwrap_or("")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TokenEntry {
    pub key: String,
    pub timestamp_sec: i64,
    pub model: String,
    pub price_model: Option<String>,
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub cache_write_hour: u64,
    pub output: u64,
    pub reported_cost_usd: Option<f64>,
}

impl TokenEntry {
    pub fn total(&self) -> u64 {
        self.input
            .saturating_add(self.cache_read)
            .saturating_add(self.cache_write)
            .saturating_add(self.cache_write_hour)
            .saturating_add(self.output)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderSnapshot {
    pub id: UsageProviderId,
    pub configurations: Vec<String>,
    pub scope: String,
    pub details: BTreeMap<String, String>,
    pub is_stale: bool,
    pub last_seen_at_epoch: Option<i64>,
    pub metrics: Vec<UsageMetric>,
    pub plan: String,
    pub status: String,
    pub status_label: String,
    pub source: String,
    pub usage_note: String,
    pub quota_time_epoch: Option<i64>,
    pub live_quota: bool,
    pub usage_available: bool,
    pub usage_complete: bool,
    pub entries: Vec<TokenEntry>,
}

impl Default for ProviderSnapshot {
    fn default() -> Self {
        Self::new(UsageProviderId::Claude)
    }
}

impl ProviderSnapshot {
    pub fn new(id: UsageProviderId) -> Self {
        Self {
            id,
            configurations: Vec::new(),
            scope: String::new(),
            details: BTreeMap::new(),
            is_stale: false,
            last_seen_at_epoch: None,
            metrics: Vec::new(),
            plan: String::new(),
            status: "等待更新".to_string(),
            status_label: "等待更新".to_string(),
            source: String::new(),
            usage_note: String::new(),
            quota_time_epoch: None,
            live_quota: false,
            usage_available: false,
            usage_complete: true,
            entries: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DashboardColumn {
    pub entry: UsageAppEntry,
    pub quota: ProviderSnapshot,
    pub usage: ProviderSnapshot,
}

pub fn dashboard_columns(
    settings: &UsageSettings,
    snapshots: &[ProviderSnapshot],
) -> Vec<DashboardColumn> {
    settings
        .enabled_apps()
        .into_iter()
        .map(|entry| DashboardColumn {
            entry: entry.clone(),
            quota: resolve_quota_snapshot(entry, snapshots),
            usage: find_main_snapshot(snapshots, entry.usage_source),
        })
        .collect()
}

pub fn dashboard_statistics(
    settings: &UsageSettings,
    snapshots: &[ProviderSnapshot],
) -> Vec<ProviderSnapshot> {
    settings
        .statistics_providers()
        .into_iter()
        .map(|id| find_main_snapshot(snapshots, id))
        .collect()
}

pub fn find_main_snapshot(snapshots: &[ProviderSnapshot], id: UsageProviderId) -> ProviderSnapshot {
    snapshots
        .iter()
        .find(|s| s.id == id && !s.configurations.iter().any(|c| c == "local"))
        .cloned()
        .unwrap_or_else(|| ProviderSnapshot::new(id))
}

pub fn resolve_quota_snapshot(
    entry: &UsageAppEntry,
    snapshots: &[ProviderSnapshot],
) -> ProviderSnapshot {
    let base = if entry.reads_local_quota() {
        snapshots
            .iter()
            .find(|s| s.id == entry.quota_source && s.configurations.iter().any(|c| c == "local"))
            .cloned()
            .unwrap_or_else(|| ProviderSnapshot::new(entry.quota_source))
    } else if entry.quota_source.is_built_in() {
        find_main_snapshot(snapshots, entry.quota_source)
    } else {
        let key = entry.configuration_key();
        snapshots
            .iter()
            .find(|s| s.id == entry.quota_source && s.configurations.iter().any(|c| c == &key))
            .cloned()
            .unwrap_or_else(|| ProviderSnapshot::new(entry.quota_source))
    };
    apply_balance_targets(entry, base)
}

fn apply_balance_targets(entry: &UsageAppEntry, mut snap: ProviderSnapshot) -> ProviderSnapshot {
    let account_target = entry
        .balance_target
        .filter(|_| entry.quota_source.has_account_balance());
    for metric in &mut snap.metrics {
        if metric.is_raw_account_balance() {
            if let Some(target) = account_target {
                metric.total = Some(target);
                metric.total_is_target = true;
            }
        } else if metric.takes_target() {
            if let Some(&target) = entry.quota_targets.get(&metric.id) {
                metric.total = Some(target);
                metric.total_is_target = true;
            }
        }
    }
    snap
}

// ---------------------------------------------------------------------------
// QuotaRing (1:1 port of BrimDeck.Core/QuotaRing.cs)
// ---------------------------------------------------------------------------

pub const MAX_NESTED_RINGS: usize = 3;

#[derive(Debug, Clone)]
pub struct QuotaRing {
    /// Each slot: `Some(percent 0..100)`, `None` (draw empty track), `Some(NaN)` (omitted slot).
    pub shares: Vec<Option<f64>>,
    pub detail: String,
}

pub fn normalize_ring_slots(quotas: &[String]) -> Vec<String> {
    let mut slots = Vec::new();
    for q in quotas.iter().take(MAX_NESTED_RINGS) {
        let id = q.trim();
        if id.len() > 500 || (!id.is_empty() && slots.iter().any(|s: &String| s == id)) {
            slots.push(String::new());
        } else {
            slots.push(id.to_string());
        }
    }
    while slots.last().is_some_and(|s| s.is_empty()) {
        slots.pop();
    }
    slots
}

pub fn ordered_ring_choices(snapshot: &ProviderSnapshot) -> Vec<UsageMetric> {
    let mut list: Vec<UsageMetric> = Vec::new();
    let mut seen = HashSet::new();
    for m in &snapshot.metrics {
        let eligible = m.used_percent().is_some()
            || (matches!(m.kind, UsageMetricKind::Balance | UsageMetricKind::Spend) && m.amount.is_some());
        if eligible && !m.id.is_empty() && seen.insert(m.id.clone()) {
            list.push(m.clone());
        }
    }
    let mut groups: Vec<String> = Vec::new();
    for m in &list {
        let g = m.quota_group().to_string();
        if !groups.contains(&g) {
            groups.push(g);
        }
    }
    list.sort_by_key(|m| {
        let acct_rank = if m.is_account_balance() { 0usize } else { 1usize };
        let grp_rank = groups
            .iter()
            .position(|g| g == m.quota_group())
            .unwrap_or(usize::MAX);
        let win_rank = m.window_minutes.filter(|w| *w > 0).unwrap_or(i32::MAX);
        (acct_rank, grp_rank, win_rank)
    });
    list
}

pub fn automatic_ring_ids(snapshot: &ProviderSnapshot) -> Vec<String> {
    ordered_ring_choices(snapshot)
        .into_iter()
        .take(MAX_NESTED_RINGS)
        .map(|m| m.id)
        .collect()
}

pub fn ring_used_percent(metric: &UsageMetric, entry: Option<&UsageAppEntry>) -> Option<f64> {
    if metric.takes_target() {
        if let (Some(amount), Some(e)) = (metric.amount, entry) {
            if let Some(&target) = e.quota_targets.get(&metric.id) {
                if target > 0.0 {
                    let ratio = if metric.kind == UsageMetricKind::Balance {
                        (target - amount) / target * 100.0
                    } else {
                        amount / target * 100.0
                    };
                    return Some(ratio.clamp(0.0, 100.0));
                }
            }
        }
    }
    metric.used_percent().map(|u| u.clamp(0.0, 100.0))
}

pub fn compute_quota_ring(
    snapshot: &ProviderSnapshot,
    entry: Option<&UsageAppEntry>,
    style: QuotaRingStyle,
    remaining: bool,
) -> QuotaRing {
    let choices = ordered_ring_choices(snapshot);
    let shown = |m: &UsageMetric| -> Option<f64> {
        ring_used_percent(m, entry).map(|u| if remaining { 100.0 - u } else { u })
    };
    let find = |id: &str| choices.iter().find(|m| m.id == id);

    let detail = if snapshot.metrics.is_empty() {
        snapshot.status_label.clone()
    } else {
        snapshot
            .metrics
            .iter()
            .filter_map(|m| {
                if let Some(s) = shown(m) {
                    Some(format!("{} {:.0}%", m.label, s))
                } else if m.amount.is_some() {
                    Some(format!("{} {}", m.label, m.value_text()))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("；")
    };

    let finish = |metrics: Vec<Option<&UsageMetric>>| -> QuotaRing {
        let shares: Vec<Option<f64>> = metrics
            .into_iter()
            .take(MAX_NESTED_RINGS)
            .map(|m| m.and_then(&shown))
            .collect();
        if shares.iter().any(|s| s.is_some_and(|v| !v.is_nan())) {
            QuotaRing { shares, detail: detail.clone() }
        } else if !snapshot.metrics.is_empty() {
            QuotaRing { shares: Vec::new(), detail: detail.clone() }
        } else {
            QuotaRing { shares: vec![Some(0.0)], detail: detail.clone() }
        }
    };

    if style == QuotaRingStyle::Single {
        if let Some(id) = entry.map(|e| e.single_ring_quota.as_str()).filter(|s| !s.is_empty()) {
            if let Some(chosen) = find(id) {
                return finish(vec![Some(chosen)]);
            }
        }
        if let Some(acct) = choices.iter().find(|m| m.is_account_balance()) {
            return finish(vec![Some(acct)]);
        }
        let max_metric = choices
            .iter()
            .filter(|m| ring_used_percent(m, entry).is_some())
            .max_by(|a, b| {
                ring_used_percent(a, entry)
                    .unwrap_or(-1.0)
                    .total_cmp(&ring_used_percent(b, entry).unwrap_or(-1.0))
            });
        return finish(vec![max_metric]);
    }

    if let Some(picked) = entry.map(|e| &e.ring_quotas).filter(|p| !p.is_empty()) {
        if picked.iter().any(|id| !id.is_empty() && find(id).is_some()) {
            let shares = picked
                .iter()
                .take(MAX_NESTED_RINGS)
                .map(|id| {
                    if id.is_empty() {
                        Some(f64::NAN)
                    } else {
                        find(id).and_then(&shown)
                    }
                })
                .collect();
            return QuotaRing { shares, detail };
        }
    }

    finish(choices.iter().map(Some).collect())
}

pub fn figure_choices(snapshot: &ProviderSnapshot, entry: Option<&UsageAppEntry>) -> Vec<UsageMetric> {
    let choices = ordered_ring_choices(snapshot);
    if let Some(picked) = entry.map(|e| &e.ring_quotas).filter(|p| !p.is_empty()) {
        let chosen: Vec<UsageMetric> = picked
            .iter()
            .take(MAX_NESTED_RINGS)
            .filter(|id| !id.is_empty())
            .filter_map(|id| choices.iter().find(|m| &m.id == id).cloned())
            .collect();
        if !chosen.is_empty() {
            return chosen;
        }
    }
    if let Some(single) = entry.map(|e| e.single_ring_quota.as_str()).filter(|s| !s.is_empty()) {
        if let Some(one) = choices.iter().find(|m| m.id == single) {
            return vec![one.clone()];
        }
    }
    if let Some(acct) = choices.iter().find(|m| m.is_account_balance()) {
        return vec![acct.clone()];
    }
    choices
        .iter()
        .filter(|m| ring_used_percent(m, entry).is_some())
        .max_by(|a, b| {
            ring_used_percent(a, entry)
                .unwrap_or(-1.0)
                .total_cmp(&ring_used_percent(b, entry).unwrap_or(-1.0))
        })
        .cloned()
        .into_iter()
        .collect()
}

// ---------------------------------------------------------------------------
// Model Details Filtering (1:1 port of BrimDeck.Core/ModelUsage.cs)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsageDateRange {
    pub start_epoch: i64,
    pub end_epoch: i64,
    pub days: Option<u32>,
}

impl UsageDateRange {
    /// Local calendar-day range `[start_of(today - (days-1)), end_of(today)]` approximated via `local_midnight_epoch`.
    pub fn recent(days: u32, local_midnight_epoch: i64) -> Self {
        let d = days.max(1) as i64;
        Self {
            start_epoch: local_midnight_epoch - (d - 1) * 86_400,
            end_epoch: local_midnight_epoch + 86_400 - 1,
            days: Some(days),
        }
    }

    pub fn custom(start_epoch: i64, end_epoch: i64) -> Self {
        let (s, e) = if start_epoch <= end_epoch {
            (start_epoch, end_epoch)
        } else {
            (end_epoch, start_epoch)
        };
        Self {
            start_epoch: s,
            end_epoch: e,
            days: None,
        }
    }

    pub fn contains(&self, timestamp_sec: i64) -> bool {
        timestamp_sec >= self.start_epoch && timestamp_sec <= self.end_epoch
    }
}

#[derive(Debug, Clone)]
pub struct ModelUsageDetailRow {
    pub provider: UsageProviderId,
    pub model: String,
    pub input: u64,
    pub cache_write: u64,
    pub cache_read: u64,
    pub output: u64,
    pub total: u64,
    pub cost: CostSummary,
}

#[derive(Debug, Clone, Default)]
pub struct ModelUsageDetailResult {
    pub rows: Vec<ModelUsageDetailRow>,
    pub total_input: u64,
    pub total_cache_write: u64,
    pub total_cache_read: u64,
    pub total_output: u64,
    pub total_tokens: u64,
    pub total_cost: CostSummary,
    pub incomplete_providers: Vec<UsageProviderId>,
}

pub fn filter_model_usage(
    snapshots: &[ProviderSnapshot],
    selected: &[UsageProviderId],
    range: UsageDateRange,
    pricing: &PricingTable,
) -> ModelUsageDetailResult {
    let mut grouped: BTreeMap<(UsageProviderId, String), Vec<&TokenEntry>> = BTreeMap::new();
    let mut incomplete = Vec::new();
    for snap in snapshots {
        if !selected.contains(&snap.id) {
            continue;
        }
        if !snap.usage_available || !snap.usage_complete {
            if !incomplete.contains(&snap.id) {
                incomplete.push(snap.id);
            }
        }
        for entry in &snap.entries {
            if range.contains(entry.timestamp_sec) {
                grouped
                    .entry((snap.id, entry.model.clone()))
                    .or_default()
                    .push(entry);
            }
        }
    }
    let mut rows: Vec<ModelUsageDetailRow> = grouped
        .into_iter()
        .map(|((provider, model), list)| {
            let input = list.iter().map(|e| e.input).sum();
            let cache_write = list.iter().map(|e| e.cache_write + e.cache_write_hour).sum();
            let cache_read = list.iter().map(|e| e.cache_read).sum();
            let output = list.iter().map(|e| e.output).sum();
            let total = list.iter().map(|e| e.total()).sum();
            let cost = pricing.summarize_refs(&list);
            ModelUsageDetailRow {
                provider,
                model,
                input,
                cache_write,
                cache_read,
                output,
                total,
                cost,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        b.total
            .cmp(&a.total)
            .then_with(|| a.provider.cmp(&b.provider))
            .then_with(|| a.model.cmp(&b.model))
    });
    let mut out = ModelUsageDetailResult {
        total_input: rows.iter().map(|r| r.input).sum(),
        total_cache_write: rows.iter().map(|r| r.cache_write).sum(),
        total_cache_read: rows.iter().map(|r| r.cache_read).sum(),
        total_output: rows.iter().map(|r| r.output).sum(),
        total_tokens: rows.iter().map(|r| r.total).sum(),
        total_cost: CostSummary {
            amount_usd: rows.iter().map(|r| r.cost.amount_usd).sum(),
            reported: rows.iter().map(|r| r.cost.reported).sum(),
            estimated: rows.iter().map(|r| r.cost.estimated).sum(),
            unpriced: rows.iter().map(|r| r.cost.unpriced).sum(),
        },
        rows,
        incomplete_providers: incomplete,
    };
    out.total_cost.amount_usd = out.total_cost.amount_usd.max(0.0);
    out
}

// ---------------------------------------------------------------------------
// Pricing Engine (1:1 BrimDeck.Core/Pricing.cs concepts)
// ---------------------------------------------------------------------------

/// Prices in USD per token (exact same unit as OpenRouter & BrimDeck `TokenPrices`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TokenPrices {
    pub input: f64,
    pub output: f64,
    pub cache_read: Option<f64>,
    pub cache_write: Option<f64>,
    pub cache_write_hour: Option<f64>,
}

impl TokenPrices {
    pub fn per_million(
        input_m: f64,
        output_m: f64,
        cache_read_m: Option<f64>,
        cache_write_m: Option<f64>,
        cache_write_hour_m: Option<f64>,
    ) -> Self {
        Self {
            input: input_m / 1_000_000.0,
            output: output_m / 1_000_000.0,
            cache_read: cache_read_m.map(|v| v / 1_000_000.0),
            cache_write: cache_write_m.map(|v| v / 1_000_000.0),
            cache_write_hour: cache_write_hour_m.map(|v| v / 1_000_000.0),
        }
    }

    pub fn is_valid(&self) -> bool {
        self.input.is_finite()
            && self.input >= 0.0
            && self.output.is_finite()
            && self.output >= 0.0
            && self.cache_read.is_none_or(|v| v.is_finite() && v >= 0.0)
            && self.cache_write.is_none_or(|v| v.is_finite() && v >= 0.0)
            && self.cache_write_hour.is_none_or(|v| v.is_finite() && v >= 0.0)
    }

    pub fn price_entry(&self, entry: &TokenEntry) -> f64 {
        let cr = self.cache_read.unwrap_or(0.0);
        let cw = self.cache_write.unwrap_or(self.input);
        let cwh = self.cache_write_hour.unwrap_or(cw);
        entry.input as f64 * self.input
            + entry.output as f64 * self.output
            + entry.cache_read as f64 * cr
            + entry.cache_write as f64 * cw
            + entry.cache_write_hour as f64 * cwh
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelPrice {
    pub model: String,
    pub prices: TokenPrices,
    #[serde(default)]
    pub manual: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CostSummary {
    pub amount_usd: f64,
    pub reported: usize,
    pub estimated: usize,
    pub unpriced: usize,
}

impl CostSummary {
    pub fn has_value(&self) -> bool {
        self.reported + self.estimated > 0
    }

    pub fn format_amount(&self) -> String {
        if !self.has_value() && self.unpriced > 0 {
            "—".to_string()
        } else {
            format_money(self.amount_usd, "USD")
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PricingTable {
    pub remote: BTreeMap<String, ModelPrice>,
    pub manual: BTreeMap<String, ModelPrice>,
    pub updated_at_epoch: Option<i64>,
    pub last_error: Option<String>,
}

impl PricingTable {
    pub fn with_builtin_defaults() -> Self {
        let mut t = Self::default();
        let builtins: [(&str, f64, f64, Option<f64>, Option<f64>); 16] = [
            ("anthropic/claude-opus-4-6", 5.0, 25.0, Some(0.5), Some(6.25)),
            ("anthropic/claude-opus-4-5", 5.0, 25.0, Some(0.5), Some(6.25)),
            ("anthropic/claude-opus-4-1", 15.0, 75.0, Some(1.5), Some(18.75)),
            ("anthropic/claude-sonnet-4-6", 3.0, 15.0, Some(0.3), Some(3.75)),
            ("anthropic/claude-sonnet-4-5", 3.0, 15.0, Some(0.3), Some(3.75)),
            ("anthropic/claude-haiku-4-5", 1.0, 5.0, Some(0.1), Some(1.25)),
            ("openai/gpt-5.4", 2.5, 15.0, Some(0.25), None),
            ("openai/gpt-5.3-codex", 1.75, 14.0, Some(0.175), None),
            ("openai/gpt-5.2-codex", 1.75, 14.0, Some(0.175), None),
            ("openai/gpt-5", 1.25, 10.0, Some(0.125), None),
            ("openai/gpt-4.1", 2.0, 8.0, Some(0.5), None),
            ("google/gemini-3-pro-preview", 2.0, 12.0, Some(0.2), None),
            ("google/gemini-3-flash-preview", 0.5, 3.0, Some(0.05), None),
            ("google/gemini-2.5-pro", 1.25, 10.0, Some(0.125), None),
            ("google/gemini-2.5-flash", 0.30, 2.5, Some(0.03), None),
            ("deepseek/deepseek-chat", 0.27, 1.10, Some(0.07), None),
        ];
        for (id, inp, out, cr, cw) in builtins {
            t.remote.insert(
                normalize_model_id(id),
                ModelPrice {
                    model: id.to_string(),
                    prices: TokenPrices::per_million(inp, out, cr, cw, None),
                    manual: false,
                },
            );
        }
        t
    }

    pub fn merged_models(&self) -> Vec<ModelPrice> {
        let mut map = self.remote.clone();
        for (k, v) in &self.manual {
            map.insert(k.clone(), v.clone());
        }
        let mut list: Vec<ModelPrice> = map.into_values().collect();
        list.sort_by(|a, b| a.model.to_ascii_lowercase().cmp(&b.model.to_ascii_lowercase()));
        list
    }

    pub fn model_count(&self) -> usize {
        let mut keys: HashSet<&String> = self.remote.keys().collect();
        keys.extend(self.manual.keys());
        keys.len()
    }

    pub fn set_manual(&mut self, model_id: &str, prices: TokenPrices) -> Result<(), String> {
        let clean = model_id.trim();
        if clean.is_empty() || clean.len() > 200 {
            return Err("模型 ID 不能为空且不能超过 200 字符。".to_string());
        }
        if !prices.is_valid() {
            return Err("单价必须为零或正数。".to_string());
        }
        let key = normalize_model_id(clean);
        self.manual.insert(
            key,
            ModelPrice {
                model: clean.to_string(),
                prices,
                manual: true,
            },
        );
        Ok(())
    }

    pub fn remove_manual(&mut self, model_id: &str) -> bool {
        self.manual.remove(&normalize_model_id(model_id)).is_some()
    }

    pub fn match_model(&self, model: &str) -> Option<&ModelPrice> {
        let raw = normalize_model_id(model);
        if raw.is_empty() {
            return None;
        }
        if let Some(m) = self.manual.get(&raw).or_else(|| self.remote.get(&raw)) {
            return Some(m);
        }
        // Strip vendor prefix or try matching suffix after '/'
        let bare = raw.rsplit_once('/').map(|(_, b)| b).unwrap_or(&raw);
        let stripped = strip_date_suffix(bare);
        // Prefer manual over remote
        for map in [&self.manual, &self.remote] {
            if let Some(m) = map.get(bare).or_else(|| map.get(stripped)) {
                return Some(m);
            }
            // Match `vendor/<bare>` or `vendor/<stripped>`
            for (k, v) in map {
                let kb = k.rsplit_once('/').map(|(_, b)| b).unwrap_or(k);
                if kb == bare || kb == stripped || kb.replace('.', "-") == stripped.replace('.', "-") {
                    return Some(v);
                }
            }
        }
        None
    }

    pub fn summarize_refs(&self, entries: &[&TokenEntry]) -> CostSummary {
        let mut out = CostSummary::default();
        for e in entries {
            if let Some(rep) = e.reported_cost_usd.filter(|v| v.is_finite() && *v >= 0.0) {
                out.amount_usd += rep;
                out.reported += 1;
            } else {
                let lookup_name = e.price_model.as_deref().unwrap_or(&e.model);
                let mut matched=self.match_model(lookup_name).or_else(||self.match_model(&e.model));
                // Explicit pricing IDs carry Antigravity's reasoning-level qualifiers.
                // Strip only these known qualifiers, never model tiers/versions (mini,
                // flash-lite, a new version, etc.). Exact manual/catalog entries win.
                if matched.is_none()&&e.price_model.is_some() {
                    let mut base=lookup_name.trim();
                    while let Some((head,tail))=base.rsplit_once('-') {
                        if !["low","medium","high","xhigh","thinking","control"].contains(&tail.to_ascii_lowercase().as_str()){break;}
                        base=head;
                        matched=self.match_model(base);
                        if matched.is_some(){break;}
                    }
                }
                if let Some(mp) = matched {
                    out.amount_usd += mp.prices.price_entry(e);
                    out.estimated += 1;
                } else {
                    out.unpriced += 1;
                }
            }
        }
        out
    }

    pub fn summarize(&self, entries: &[TokenEntry]) -> CostSummary {
        let refs: Vec<&TokenEntry> = entries.iter().collect();
        self.summarize_refs(&refs)
    }

    /// Parses OpenRouter `/api/v1/models` JSON response into `ModelPrice` entries.
    pub fn parse_openrouter_catalog(json: &serde_json::Value) -> Vec<ModelPrice> {
        let mut out = Vec::new();
        let Some(data) = json.get("data").and_then(|v| v.as_array()) else {
            return out;
        };
        for item in data {
            let Some(id) = item.get("id").and_then(|v| v.as_str()).map(str::trim) else {
                continue;
            };
            if id.is_empty() || id.len() > 200 {
                continue;
            }
            let Some(p) = item.get("pricing") else {
                continue;
            };
            let parse_num = |k: &str| -> Option<f64> {
                let v = p.get(k)?;
                let n = v.as_f64().or_else(|| v.as_str()?.parse::<f64>().ok())?;
                (n.is_finite() && n >= 0.0).then_some(n)
            };
            let Some(input) = parse_num("prompt") else {
                continue;
            };
            let Some(output) = parse_num("completion") else {
                continue;
            };
            let cache_read = parse_num("input_cache_read");
            let cache_write = parse_num("input_cache_write");
            let prices = TokenPrices {
                input,
                output,
                cache_read,
                cache_write,
                cache_write_hour: None,
            };
            if prices.is_valid() {
                out.push(ModelPrice {
                    model: id.to_string(),
                    prices,
                    manual: false,
                });
            }
        }
        out
    }
}

pub fn normalize_model_id(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}

fn strip_date_suffix(s: &str) -> &str {
    // Strips trailing `-20250929` or `-2025-09-29`
    if s.len() > 9 {
        let bytes = s.as_bytes();
        if bytes[s.len() - 9] == b'-' && bytes[s.len() - 8..].iter().all(|b| b.is_ascii_digit()) {
            return &s[..s.len() - 9];
        }
    }
    if s.len() > 11 {
        let tail = &s[s.len() - 11..];
        let b = tail.as_bytes();
        if b[0] == b'-' && b[5] == b'-' && b[8] == b'-'
            && b[1..5].iter().all(|c| c.is_ascii_digit())
            && b[6..8].iter().all(|c| c.is_ascii_digit())
            && b[9..11].iter().all(|c| c.is_ascii_digit())
        {
            return &s[..s.len() - 11];
        }
    }
    s
}

// ---------------------------------------------------------------------------
// URL / Color / Text Formatting Helpers (1:1 BrimDeck UI conventions)
// ---------------------------------------------------------------------------

pub fn parse_rgb_hex(s: &str) -> Option<u32> {
    let clean = s.trim().trim_start_matches('#');
    if clean.len() != 6 || !clean.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(clean, 16).ok()
}

pub fn normalize_rgb_hex(s: &str) -> String {
    parse_rgb_hex(s)
        .map(|v| format!("#{v:06X}"))
        .unwrap_or_default()
}

pub fn format_rgb_hex(v: u32) -> String {
    format!("#{:06X}", v & 0xFFFFFF)
}

pub fn normalize_site(raw: &str, strip_v1: bool) -> String {
    let mut site = raw.trim().trim_end_matches('/').to_string();
    if !strip_v1 {
        return site;
    }
    const FRONTEND_PAGES: [&str; 6] = ["console", "dashboard", "panel", "login", "pricing", "keys"];
    if let Some(scheme_idx) = site.find("://") {
        let after_scheme = scheme_idx + 3;
        if let Some(path_rel) = site[after_scheme..].find('/') {
            let auth_end = after_scheme + path_rel;
            let authority = &site[..auth_end];
            let segments: Vec<&str> = site[auth_end..]
                .split('/')
                .filter(|s| !s.is_empty())
                .collect();
            if let Some(pos) = segments
                .iter()
                .position(|seg| FRONTEND_PAGES.iter().any(|p| p.eq_ignore_ascii_case(seg)))
            {
                let mut rebuilt = authority.to_string();
                for seg in &segments[..pos] {
                    rebuilt.push('/');
                    rebuilt.push_str(seg);
                }
                site = rebuilt;
            }
        }
    }
    if site.len() >= 3 && site[site.len() - 3..].eq_ignore_ascii_case("/v1") {
        site.truncate(site.len() - 3);
        site = site.trim_end_matches('/').to_string();
    }
    site
}

pub fn is_loopback_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    let rest = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))
        .unwrap_or("");
    let host_port = rest.split('/').next().unwrap_or("");
    let host = if host_port.starts_with('[') {
        host_port.split(']').next().unwrap_or("").trim_start_matches('[')
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    host == "localhost" || host == "127.0.0.1" || host == "::1"
}

pub fn needs_https(url: &str, allow_http: bool) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    !allow_http && lower.starts_with("http://") && !is_loopback_url(&lower)
}

pub fn format_money(amount: f64, currency: &str) -> String {
    let sign = if amount < 0.0 { "−" } else { "" };
    let sym = match currency {
        "USD" => "$",
        "CNY" => "¥",
        "" => "",
        other => {
            return format!("{sign}{other} {}", format_fixed2_grouped(amount.abs()));
        }
    };
    format!("{sign}{sym}{}", format_fixed2_grouped(amount.abs()))
}

pub fn format_fixed2_grouped(value: f64) -> String {
    let formatted = format!("{:.2}", value);
    let Some((int_part, frac)) = formatted.split_once('.') else {
        return formatted;
    };
    format!("{}.{}", group_digits(int_part), frac)
}

pub fn format_grouped_u64(value: u64) -> String {
    group_digits(&value.to_string())
}

fn group_digits(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

pub fn format_percent_compact(p: f64) -> String {
    let clamped = p.clamp(0.0, 999.9);
    let rounded = (clamped * 10.0).round() / 10.0;
    if (rounded.fract()).abs() < 0.05 {
        format!("{:.0}%", rounded)
    } else {
        format!("{:.1}%", rounded)
    }
}

/// Exact BrimDeck `UI.Number`: `0`, `12.3K`, `26.4M`, `163.89M`, `1.2B`.
pub fn format_compact_number(n: u64) -> String {
    if n >= 1_000_000_000 {
        trim_decimal(n as f64 / 1_000_000_000.0, 2, "B")
    } else if n >= 1_000_000 {
        trim_decimal(n as f64 / 1_000_000.0, 2, "M")
    } else if n >= 1_000 {
        trim_decimal(n as f64 / 1_000.0, 1, "K")
    } else {
        n.to_string()
    }
}

fn trim_decimal(val: f64, places: usize, suffix: &str) -> String {
    let s = format!("{:.*}", places, val);
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    format!("{trimmed}{suffix}")
}

/// Exact BrimDeck `UI.ShortReset`: `2 时 13 分后` / `3 天 5 时后` / `in 2h 13m`.
pub fn format_short_reset(target_epoch: i64, now_epoch: i64, english: bool) -> String {
    let diff = target_epoch - now_epoch;
    if diff <= 0 {
        return if english { "soon".into() } else { "即将重置".into() };
    }
    let total_min = (diff + 59) / 60;
    let days = total_min / (24 * 60);
    let hours = (total_min % (24 * 60)) / 60;
    let mins = total_min % 60;
    if english {
        if days > 0 {
            if hours > 0 { format!("in {days}d {hours}h") } else { format!("in {days}d") }
        } else if hours > 0 {
            if mins > 0 { format!("in {hours}h {mins}m") } else { format!("in {hours}h") }
        } else {
            format!("in {}m", mins.max(1))
        }
    } else if days > 0 {
        if hours > 0 { format!("{days} 天 {hours} 时后") } else { format!("{days} 天后") }
    } else if hours > 0 {
        if mins > 0 { format!("{hours} 时 {mins} 分后") } else { format!("{hours} 时后") }
    } else {
        format!("{} 分后", mins.max(1))
    }
}

pub fn format_minutes_duration(minutes: u16, english: bool) -> String {
    let h = minutes / 60;
    let m = minutes % 60;
    if english {
        if h > 0 && m > 0 { format!("in {h}h {m}m") }
        else if h > 0 { format!("in {h}h") }
        else { format!("in {}m", m.max(1)) }
    } else if h > 0 && m > 0 {
        format!("{h} 时 {m} 分后")
    } else if h > 0 {
        format!("{h} 时后")
    } else {
        format!("{} 分后", m.max(1))
    }
}

pub fn format_last_seen(seen_epoch: i64, now_epoch: i64, english: bool) -> String {
    let diff = (now_epoch - seen_epoch).max(0);
    let mins = diff / 60;
    let hours = mins / 60;
    let days = hours / 24;
    if english {
        if days > 0 { format!("{days}d ago") }
        else if hours > 0 { format!("{hours}h ago") }
        else if mins > 0 { format!("{mins}m ago") }
        else { "just now".into() }
    } else if days > 0 {
        format!("{days} 天前")
    } else if hours > 0 {
        format!("{hours} 小时前")
    } else if mins > 0 {
        format!("{mins} 分钟前")
    } else {
        "刚刚".into()
    }
}

pub fn format_quota_label(metric: &UsageMetric, english: bool) -> String {
    if metric.kind == UsageMetricKind::Text {
        return metric.label.clone();
    }
    let label = metric.label.replace(" · ", " ");
    if !english {
        return label;
    }
    label
        .replace("5 小时额度", "5-hour")
        .replace("5 小时", "5-hour")
        .replace("每周额度", "Weekly")
        .replace("每周", "Weekly")
        .replace("每日额度", "Daily")
        .replace("每日", "Daily")
        .replace("每月额度", "Monthly")
        .replace("每月", "Monthly")
        .replace("账户余额", "Account balance")
        .replace("赠送余额", "Granted balance")
        .replace("充值余额", "Top-up balance")
        .replace("密钥余额", "Key balance")
        .replace("预算余额", "Budget balance")
        .replace("今日扣费", "Today's spend")
        .replace("本月扣费", "Month's spend")
        .replace("累计消费", "Total spend")
        .replace("密钥累计", "Key total")
        .replace("工具调用", "Tool calls")
        .replace("套餐额度", "Plan quota")
}

pub fn display_plan(plan: &str) -> String {
    let trimmed = plan.trim();
    if trimmed.eq_ignore_ascii_case("google ai pro") {
        "Pro".to_string()
    } else if trimmed.eq_ignore_ascii_case("google ai ultra") {
        "Ultra".to_string()
    } else if matches!(
        trimmed.to_ascii_lowercase().as_str(),
        "free" | "pro" | "plus" | "max" | "team" | "ultra" | "enterprise" | "business"
    ) {
        let mut chars = trimmed.chars();
        match chars.next() {
            Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str().to_ascii_lowercase()),
            None => String::new(),
        }
    } else {
        trimmed.to_string()
    }
}

pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325u64, |h, &b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_normalization_matches_brimdeck_rules() {
        assert_eq!(normalize_site("https://api.example.com/v1/", true), "https://api.example.com");
        assert_eq!(normalize_site("https://relay.example.com/console/token", true), "https://relay.example.com");
        assert_eq!(normalize_site("https://relay.example.com/sub/dashboard/keys", true), "https://relay.example.com/sub");
        assert_eq!(normalize_site("https://relay.example.com/v1/", false), "https://relay.example.com/v1");
        assert!(needs_https("http://192.168.1.5:3000", false));
        assert!(!needs_https("http://192.168.1.5:3000", true));
        assert!(!needs_https("http://localhost:3000", false));
        assert!(!needs_https("http://127.0.0.1:8080", false));
    }

    #[test]
    fn off_peak_period_wraps_midnight_and_computes_next_change() {
        let p = OffPeakPeriod { start: 23 * 60, end: 7 * 60 };
        assert!(p.contains_minute(23 * 60 + 30));
        assert!(p.contains_minute(2 * 60));
        assert!(!p.contains_minute(12 * 60));
        let mut entry = UsageAppEntry::new(1, UsageProviderId::DeepSeek);
        entry.off_peak = vec![p];
        assert_eq!(entry.minutes_to_next_off_peak_change(22 * 60), Some(60));
        assert_eq!(entry.minutes_to_next_off_peak_change(6 * 60), Some(60));
    }

    #[test]
    fn balance_target_converts_account_balance_into_used_share() {
        let mut entry = UsageAppEntry::new(1, UsageProviderId::DeepSeek);
        entry.balance_target = Some(100.0);
        let mut snap = ProviderSnapshot::new(UsageProviderId::DeepSeek);
        snap.configurations.push(entry.configuration_key());
        snap.metrics.push(UsageMetric {
            id: "total:CNY".into(),
            kind: UsageMetricKind::Balance,
            label: "账户余额".into(),
            amount: Some(20.0),
            currency: "CNY".into(),
            ..Default::default()
        });
        let resolved = resolve_quota_snapshot(&entry, &[snap]);
        assert!((resolved.metrics[0].used_percent().unwrap() - 80.0).abs() < 0.01);
        assert!(resolved.metrics[0].total_is_target);
    }

    #[test]
    fn quota_rings_honor_single_and_nested_orders() {
        let mut snap = ProviderSnapshot::new(UsageProviderId::Claude);
        snap.metrics = vec![
            UsageMetric { id: "week".into(), kind: UsageMetricKind::Percent, label: "每周".into(), window_minutes: Some(10080), percent: Some(58.0), ..Default::default() },
            UsageMetric { id: "5h".into(), kind: UsageMetricKind::Percent, label: "5 小时".into(), window_minutes: Some(300), percent: Some(34.0), ..Default::default() },
        ];
        let single = compute_quota_ring(&snap, None, QuotaRingStyle::Single, false);
        assert_eq!(single.shares, vec![Some(58.0)]);
        let nested = compute_quota_ring(&snap, None, QuotaRingStyle::Nested, false);
        assert_eq!(nested.shares, vec![Some(34.0), Some(58.0)]);
        let remaining = compute_quota_ring(&snap, None, QuotaRingStyle::Nested, true);
        assert_eq!(remaining.shares, vec![Some(66.0), Some(42.0)]);
    }

    #[test]
    fn pricing_table_manual_overrides_remote_and_summarizes() {
        let mut pricing = PricingTable::with_builtin_defaults();
        pricing
            .set_manual(
                "claude-sonnet-4-6",
                TokenPrices::per_million(10.0, 20.0, Some(1.0), Some(5.0), None),
            )
            .unwrap();
        let entry = TokenEntry {
            key: "k1".into(),
            timestamp_sec: 1000,
            model: "claude-sonnet-4-6".into(),
            price_model: None,
            input: 1_000_000,
            cache_read: 0,
            cache_write: 0,
            cache_write_hour: 0,
            output: 500_000,
            reported_cost_usd: None,
        };
        let sum = pricing.summarize(&[entry]);
        assert!((sum.amount_usd - 20.0).abs() < 0.001);
        assert_eq!(sum.estimated, 1);
    }
    #[test]
    fn explicit_reasoning_id_uses_catalog_price_without_guessing_model_versions() {
        let mut pricing=PricingTable::default();pricing.set_manual("claude-opus-5-5",TokenPrices::per_million(5.0,25.0,None,None,None)).unwrap();
        let entry=|id:&str|TokenEntry{key:id.into(),model:"Claude Opus 5.5 (High)".into(),price_model:Some(id.into()),timestamp_sec:0,input:1_000_000,output:0,cache_read:0,cache_write:0,cache_write_hour:0,reported_cost_usd:None};
        let sum=pricing.summarize(&[entry("claude-opus-5-5-high")]);assert_eq!(sum.estimated,1);assert_eq!(sum.amount_usd,5.0);
        for id in ["claude-opus-6-high","claude-opus-5-5-mini-high","claude-opus-5-5-flash-lite-high"]{assert_eq!(pricing.summarize(&[entry(id)]).unpriced,1);}
        pricing.set_manual("claude-opus-5-5-high",TokenPrices::per_million(8.0,40.0,None,None,None)).unwrap();
        assert_eq!(pricing.summarize(&[entry("claude-opus-5-5-high")]).amount_usd,8.0);
    }
}
