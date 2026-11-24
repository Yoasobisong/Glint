use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::island::PageKind;
use crate::models::ProcessSort;
use crate::theme::{Color4, ThemeKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompactStyle {
    Capsule,
    Notch,
    Line,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MonitorPaletteKind {
    Ocean,
    Forest,
    Amber,
    Theme,
}

impl MonitorPaletteKind {
    pub fn label(self) -> &'static str {
        match self {
            MonitorPaletteKind::Ocean => "海洋",
            MonitorPaletteKind::Forest => "森林",
            MonitorPaletteKind::Amber => "琥珀",
            MonitorPaletteKind::Theme => "跟随主题",
        }
    }

    pub fn colors(self) -> (Color4, Color4, Color4, Color4) {
        // (cpu, gpu, mem/eff, net_up/disk)
        match self {
            MonitorPaletteKind::Ocean => (
                Color4::from_hex(0x5B9BFF, 1.0),
                Color4::from_hex(0xB294FF, 1.0),
                Color4::from_hex(0x45D1BD, 1.0),
                Color4::from_hex(0x45D1BD, 1.0),
            ),
            MonitorPaletteKind::Forest => (
                Color4::from_hex(0x4ADE80, 1.0),
                Color4::from_hex(0x34D399, 1.0),
                Color4::from_hex(0xA3E635, 1.0),
                Color4::from_hex(0x2DD4BF, 1.0),
            ),
            MonitorPaletteKind::Amber => (
                Color4::from_hex(0xF59E0B, 1.0),
                Color4::from_hex(0xFB923C, 1.0),
                Color4::from_hex(0xFBBF24, 1.0),
                Color4::from_hex(0xF472B6, 1.0),
            ),
            MonitorPaletteKind::Theme => (
                Color4::from_hex(0x38A3FF, 1.0),
                Color4::from_hex(0x9B7BFF, 1.0),
                Color4::from_hex(0x5CE1E6, 1.0),
                Color4::from_hex(0x3CD39A, 1.0),
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipLayoutKind {
    Blocks,
    List,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GlintConfig {
    // 1. General & Appearance
    pub theme: ThemeKind,
    /// Enable GPU-to-GPU desktop refraction on the expanded island as well (default: on).
    pub expanded_refraction: bool,
    /// Music expanded page is retained in settings, disabled by default.
    pub music_page_enabled: bool,
    /// BrimDeck-style hover over pill to expand, leave to auto-collapse.
    pub hover_to_expand: bool,
    /// Legacy boolean kept in sync with `compact_style == CompactStyle::Notch`.
    pub notch_mode: bool,
    /// Collapsed visual style: Capsule / Notch (concave shoulders) / Line indicator.
    pub compact_style: CompactStyle,
    /// Collapsed pill width in DIP (240..460, default 346).
    pub collapsed_width_dip: f32,
    /// Customizable LocalSend-style audio wave accent color (0xRRGGBB).
    pub wave_color_hex: u32,
    /// Customizable collapsed clock tint (0xRRGGBB).
    pub clock_color_hex: u32,
    /// Top margin from monitor top edge in DIP (ignored when `notch_mode == true`).
    pub top_margin_dip: f32,
    /// Automatically hide when a foreground app is fullscreen on the same monitor.
    pub hide_in_fullscreen: bool,
    /// Enable click-only water ripples (page switches never trigger ripples).
    pub click_ripples_enabled: bool,
    /// Show collapsed audio plasma wave when system sound plays.
    pub audio_wave_enabled: bool,
    /// Global UI scale percentage (85..125, default 100).
    pub panel_scale_pct: u32,

    // 2. Collapsed Pill Content Toggles
    pub compact_show_quota: bool,
    pub compact_show_cpu: bool,
    pub compact_show_gpu: bool,
    pub compact_show_mem: bool,
    pub compact_show_net: bool,
    pub compact_show_battery: bool,
    pub compact_show_clock: bool,
    pub compact_clock_seconds: bool,

    // 3. Control Center Preferences
    pub keep_awake_minutes: u32, // 0 = forever, 30, 60, 120

    // 4. Hardware Monitor Preferences
    pub monitor_palette: MonitorPaletteKind,
    pub monitor_show_processes: bool,
    pub monitor_default_sort_mem: bool,

    // 5. Transfer Hub (Shelf) Preferences
    pub clipboard_record: bool,
    pub clipboard_auto_paste: bool,
    pub clipboard_layout: ClipLayoutKind,
    pub clipboard_max_items: usize,
    pub localsend_auto_start: bool,

    // 6. AI Usage & Agent Preferences
    pub usage_show_deepseek: bool,
    pub usage_show_antigravity: bool,
    pub usage_show_claude: bool,
    pub usage_show_codex: bool,
    pub usage_show_cursor: bool,
    pub deepseek_api_key: String,
    pub agent_show_orbs: bool,
    pub agent_expanded_vertical_orbs: bool,
    pub agent_watch_claude: bool,
    pub agent_watch_codex: bool,
    pub agent_watch_antigravity: bool,

    // 7. Default start page
    pub default_page_idx: u8,
}

impl Default for GlintConfig {
    fn default() -> Self {
        Self {
            theme: ThemeKind::Glass,
            expanded_refraction: true,
            music_page_enabled: false,
            hover_to_expand: true,
            notch_mode: false,
            compact_style: CompactStyle::Capsule,
            collapsed_width_dip: 346.0,
            wave_color_hex: 0x38A3FF,
            clock_color_hex: 0xEAA4C8,
            top_margin_dip: 6.0,
            hide_in_fullscreen: true,
            click_ripples_enabled: true,
            audio_wave_enabled: true,
            panel_scale_pct: 100,

            compact_show_quota: true,
            compact_show_cpu: true,
            compact_show_gpu: true,
            compact_show_mem: true,
            compact_show_net: true,
            compact_show_battery: true,
            compact_show_clock: true,
            compact_clock_seconds: true,

            keep_awake_minutes: 0,

            monitor_palette: MonitorPaletteKind::Ocean,
            monitor_show_processes: true,
            monitor_default_sort_mem: false,

            clipboard_record: true,
            clipboard_auto_paste: true,
            clipboard_layout: ClipLayoutKind::Blocks,
            clipboard_max_items: 40,
            localsend_auto_start: false,

            usage_show_deepseek: true,
            usage_show_antigravity: true,
            usage_show_claude: true,
            usage_show_codex: true,
            usage_show_cursor: true,
            deepseek_api_key: String::new(),
            agent_show_orbs: true,
            agent_expanded_vertical_orbs: true,
            agent_watch_claude: true,
            agent_watch_codex: true,
            agent_watch_antigravity: true,

            default_page_idx: 0,
        }
    }
}

impl GlintConfig {
    pub fn wave_color(&self) -> Color4 {
        Color4::from_hex(self.wave_color_hex, 1.0)
    }

    pub fn clock_color(&self) -> Color4 {
        Color4::from_hex(self.clock_color_hex, 1.0)
    }

    pub fn is_notch(&self) -> bool {
        self.notch_mode || self.compact_style == CompactStyle::Notch
    }

    pub fn effective_top_margin(&self) -> f32 {
        if self.is_notch() || self.compact_style == CompactStyle::Line {
            0.0
        } else {
            self.top_margin_dip
        }
    }

    pub fn default_process_sort(&self) -> ProcessSort {
        if self.monitor_default_sort_mem {
            ProcessSort::Memory
        } else {
            ProcessSort::Cpu
        }
    }

    pub fn default_page(&self) -> PageKind {
        match self.default_page_idx {
            1 => PageKind::Monitor,
            2 => PageKind::Hub,
            3 => PageKind::Usage,
            4 => PageKind::Agents,
            5 => PageKind::Assistant,
            _ => PageKind::Controls,
        }
    }

    pub fn data_dir() -> PathBuf {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            PathBuf::from(local).join("Glint")
        } else {
            PathBuf::from(".")
        }
    }

    pub fn default_path() -> PathBuf {
        Self::data_dir().join("config.json")
    }

    pub fn shelf_path() -> PathBuf {
        Self::data_dir().join("shelf.json")
    }

    pub fn load_or_default(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut cfg: Self = serde_json::from_str(&raw).unwrap_or_default();
        if cfg.notch_mode && cfg.compact_style == CompactStyle::Capsule {
            cfg.compact_style = CompactStyle::Notch;
        }
        cfg.collapsed_width_dip = cfg.collapsed_width_dip.clamp(220.0, 460.0);
        cfg.clipboard_max_items = cfg.clipboard_max_items.clamp(12, 100);
        cfg
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        let payload = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        fs::write(&tmp, payload)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_disables_music_page_and_enables_expanded_refraction() {
        let cfg = GlintConfig::default();
        assert_eq!(cfg.theme, ThemeKind::Glass);
        assert!(cfg.expanded_refraction);
        assert!(cfg.hover_to_expand);
        assert!(!cfg.music_page_enabled);
        assert!(cfg.clipboard_auto_paste);
        assert!(cfg.agent_expanded_vertical_orbs);
    }
}
