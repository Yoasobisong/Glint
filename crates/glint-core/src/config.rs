use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::control_grid::{ControlTileChoice, ControlTileKind};
use crate::island::PageKind;
use crate::models::{DeviceBattery, ProcessSort};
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
    Graphite,
    Warm,
    Custom,
    Load,
    Forest,
    Amber,
    Theme,
}

impl MonitorPaletteKind {
    pub fn label(self) -> &'static str {
        match self {
            MonitorPaletteKind::Ocean => "海洋",
            MonitorPaletteKind::Graphite => "石墨",
            MonitorPaletteKind::Warm => "暖色",
            MonitorPaletteKind::Custom => "自定义",
            MonitorPaletteKind::Load => "按占用",
            MonitorPaletteKind::Forest => "森林",
            MonitorPaletteKind::Amber => "琥珀",
            MonitorPaletteKind::Theme => "跟随主题",
        }
    }

    pub fn colors(self) -> (Color4, Color4, Color4, Color4) {
        match self {
            MonitorPaletteKind::Graphite => (Color4::from_hex(0xF3F4F6,1.0),Color4::from_hex(0xC9B98F,1.0),Color4::from_hex(0x9AA1AD,1.0),Color4::from_hex(0x9AA1AD,1.0)),
            MonitorPaletteKind::Warm => (Color4::from_hex(0xFF8468,1.0),Color4::from_hex(0xFF8FC4,1.0),Color4::from_hex(0xFFC857,1.0),Color4::from_hex(0xFFC857,1.0)),
            MonitorPaletteKind::Load => (Color4::from_hex(0x4ADE80,1.0),Color4::from_hex(0x4ADE80,1.0),Color4::from_hex(0x2DD4BF,1.0),Color4::from_hex(0x2DD4BF,1.0)),
            MonitorPaletteKind::Custom => MonitorPaletteKind::Theme.colors(),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageChoice {
    pub kind: PageKind,
    pub visible: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PageSizePref {
    pub kind: PageKind,
    pub width_dip: f32,
    pub height_dip: f32,
}

impl PageChoice {
    /// Matches Screenshot 4 (`展开外观`): Controls, Monitor, Hub, Usage, Music (OFF), Agents, Assistant.
    pub fn default_list() -> Vec<Self> {
        vec![
            Self {
                kind: PageKind::Controls,
                visible: true,
            },
            Self {
                kind: PageKind::Monitor,
                visible: true,
            },
            Self {
                kind: PageKind::Hub,
                visible: true,
            },
            Self {
                kind: PageKind::Usage,
                visible: true,
            },
            Self {
                kind: PageKind::Music,
                visible: false,
            },
            Self {
                kind: PageKind::Agents,
                visible: true,
            },
            Self {
                kind: PageKind::Assistant,
                visible: true,
            },
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicePref {
    pub name: String,
    pub color_hex: u32,
    pub charge_hex: u32,
    pub warn_hex: u32,
    pub low_hex: u32,
    pub show_collapsed: bool,
    pub show_expanded: bool,
    pub read_enabled: bool,
}

impl DevicePref {
    pub fn new_default(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            color_hex: 0x30D158,
            charge_hex: 0x6DE38B,
            warn_hex: 0xE2C275,
            low_hex: 0xFF3B30,
            show_collapsed: true,
            show_expanded: true,
            read_enabled: true,
        }
    }
}

const fn zero_u32() -> u32 {
    0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GlintConfig {
    pub basic: crate::basic_settings::BasicSettings,
    #[serde(skip)] pub active_theme:Option<crate::PanelThemeDocument>,
    #[serde(skip)] pub runtime_scope:Option<crate::profiles::RuntimeScope>,
    /// Schema version (4 = daylight and file-theme cache metadata).
    #[serde(default = "zero_u32")]
    pub config_version: u32,

    // 1. General (`常规`)
    pub theme: ThemeKind,
    pub show_tray_icon: bool,
    pub resource_mode: u8, // 0 = 省资源, 1 = 平衡, 2 = 流畅
    pub ui_theme_mode: u8, // 0 = 跟随系统, 1 = 浅色, 2 = 深色
    pub panel_scale_pct: u32,
    pub background_opacity_pct: u8,
    pub ui_font: String,
    pub font_apply_settings: bool,
    pub expanded_refraction: bool,
    pub music_page_enabled: bool,
    pub hover_to_expand: bool,
    pub expand_delay_ms: u32,
    pub collapse_delay_ms: u32,
    pub animations_enabled: bool,
    pub anim_duration_ms: u32,
    pub always_on_top: bool,
    pub force_topmost: bool,
    pub window_capture: bool,
    pub language: String,
    pub click_through_panel: bool,
    pub click_through_keyboard: bool,
    pub on_maximized: u8,     // 0 = 保持原有样式, 1 = 显示为指示条, 2 = 隐藏
    pub on_borderless_fs: u8, // 0..2
    pub on_exclusive_fs: u8,  // 0..2
    pub on_overlap: u8,       // 0..2
    pub check_behind_windows: bool,
    pub auto_avoid: bool,
    pub hide_in_fullscreen: bool,
    pub click_through: bool,
    pub allow_screen_capture: bool,
    pub click_ripples_enabled: bool,

    // 2. Collapsed Appearance (`收起外观`)
    pub double_click_grip: u8, // 0 = 切换自适应宽度, 1 = 移动位置, 2 = 不显示把手
    pub notch_mode: bool,
    pub compact_style: CompactStyle,
    pub compact_show_quota: bool,
    pub compact_show_music: bool,
    pub compact_show_cpu: bool,
    pub compact_show_gpu: bool,
    pub compact_show_mem: bool,
    pub compact_show_net: bool,
    pub compact_show_transfer: bool,
    pub compact_show_battery: bool,
    pub audio_wave_enabled: bool,
    pub compact_show_clock: bool,
    pub compact_clock_seconds: bool,
    pub dock_taskbar_edge: bool,
    pub compact_auto_width: bool,
    pub collapsed_width_dip: f32,
    pub collapsed_height_dip: f32,
    pub top_margin_dip: f32,
    pub offset_x_dip: f32,
    pub wave_color_hex: u32,
    pub clock_color_hex: u32,

    // 3. Expanded Appearance (`展开外观`)
    pub page_choices: Vec<PageChoice>,
    pub page_sizes: Vec<PageSizePref>,
    pub open_page_mode: u8, // 0 = 上次停留的页面, 1.. = 指定页面
    pub lock_size: bool,
    pub wheel_action: u8,    // 0 = 不做任何事, 1 = 切换页面, 2 = 调整音量
    pub expand_pos_mode: u8, // 0 = 正中间, 1 = 跟随鼠标
    pub default_page_idx: u8,

    // 4. Control Center (`控制台 › 磁贴布局` & `显示与设备`)
    pub control_tiles: Vec<ControlTileChoice>,
    pub keep_awake_minutes: u32, // 30, 60, 120, 0 (始终)
    pub device_show_figures: bool,
    pub device_connect_notice: bool,
    pub device_warn_pct: u8,
    pub device_low_pct: u8,
    pub device_prefs: Vec<DevicePref>,

    // 5. Music (`音乐 › 样式 / 播放器 / 快捷操作`)
    pub wave_mode: u8, // 0 = 流动, 1 = 频谱
    pub wave_bars_collapsed: u8,
    pub wave_bars_expanded: u8,
    pub wave_always_show: bool,
    pub music: crate::music::MusicSettings,
    pub music_compact_text: u8, // 0 = 无, 1 = 歌名, 2 = 歌词
    pub music_pure_show_title: bool,
    pub music_pause_hide: u8, // 0 = 不隐藏, 1 = 文字, 2 = 封面, 3 = 全部
    pub music_show_cover: bool,
    pub music_layout_split: bool,
    pub lyrics_offset_ms: i32,
    pub drag_left_act: u8,
    pub drag_right_act: u8,
    pub drag_up_act: u8,
    pub drag_down_act: u8,

    // 6. Hardware Monitor (`系统监控`)
    pub monitor_palette: MonitorPaletteKind,
    pub monitor_show_processes: bool,
    pub monitor_default_sort_mem: bool,
    pub monitor_options: crate::monitor::MonitorOptions,

    // 7. Transfer Hub (`中转站` — without Clipboard Sync)
    pub clipboard_record: bool,
    pub clipboard_auto_paste: bool,
    pub clipboard_layout: ClipLayoutKind,
    pub clipboard_max_items: usize,
    pub localsend_auto_start: bool,
    pub localsend_name: String,
    pub localsend_folder: String,

    // 8. AI Usage & Agents (`AI 用量`)
    pub usage_settings: crate::usage_spec::UsageSettings,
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
    pub agent_watch_dsh: bool,
    pub agent_dock_auto_hide: bool,
    pub agent_colors: [Option<u32>; 4],
    pub assistant_orb_color: Option<u32>,
}

impl Default for GlintConfig {
    fn default() -> Self {
        Self {
            basic: crate::basic_settings::BasicSettings::default(),
            active_theme:None,
            runtime_scope:None,
            config_version: 4,
            theme: ThemeKind::Dark,
            show_tray_icon: true,
            resource_mode: 1,
            ui_theme_mode: 0,
            panel_scale_pct: 100,
            background_opacity_pct: 0,
            ui_font: String::new(),
            font_apply_settings: false,
            expanded_refraction: true,
            music_page_enabled: false,
            hover_to_expand: true,
            expand_delay_ms: 0,
            collapse_delay_ms: 0,
            animations_enabled: true,
            anim_duration_ms: 360,
            always_on_top: true,
            force_topmost: false,
            window_capture: false,
            language: "zh-CN".to_string(),
            click_through_panel: false,
            click_through_keyboard: false,
            on_maximized: 1,
            on_borderless_fs: 2,
            on_exclusive_fs: 2,
            on_overlap: 0,
            check_behind_windows: true,
            auto_avoid: false,
            hide_in_fullscreen: true,
            click_through: false,
            allow_screen_capture: true,
            click_ripples_enabled: true,

            double_click_grip: 1,
            notch_mode: true,
            compact_style: CompactStyle::Notch,
            compact_show_quota: true,
            compact_show_music: true,
            compact_show_cpu: false,
            compact_show_gpu: false,
            compact_show_mem: false,
            compact_show_net: false,
            compact_show_transfer: true,
            compact_show_battery: false,
            audio_wave_enabled: false,
            compact_show_clock: false,
            compact_clock_seconds: false,
            dock_taskbar_edge: false,
            compact_auto_width: true,
            collapsed_width_dip: 238.0,
            collapsed_height_dip: 32.0,
            top_margin_dip: 0.0,
            offset_x_dip: 0.0,
            wave_color_hex: 0x38A3FF,
            clock_color_hex: 0xF1F1F4,

            page_choices: PageChoice::default_list(),
            page_sizes: Vec::new(),
            open_page_mode: 0,
            lock_size: false,
            wheel_action: 1,
            expand_pos_mode: 0,
            default_page_idx: 0,

            control_tiles: ControlTileChoice::default_list(),
            keep_awake_minutes: 30,
            device_show_figures: false,
            device_connect_notice: true,
            device_warn_pct: 25,
            device_low_pct: 15,
            device_prefs: Vec::new(),

            wave_mode: 0,
            wave_bars_collapsed: 7,
            wave_bars_expanded: 7,
            wave_always_show: false,
            music: crate::music::MusicSettings::default(),
            music_compact_text: 0,
            music_pure_show_title: true,
            music_pause_hide: 0,
            music_show_cover: true,
            music_layout_split: true,
            lyrics_offset_ms: 300,
            drag_left_act: 1,
            drag_right_act: 2,
            drag_up_act: 0,
            drag_down_act: 0,

            monitor_palette: MonitorPaletteKind::Theme,
            monitor_show_processes: true,
            monitor_default_sort_mem: false,
            monitor_options: crate::monitor::MonitorOptions::default(),

            clipboard_record: true,
            clipboard_auto_paste: true,
            clipboard_layout: ClipLayoutKind::List,
            clipboard_max_items: 40,
            localsend_auto_start: false,
            localsend_name: String::new(),
            localsend_folder: String::new(),

            usage_settings: crate::usage_spec::UsageSettings::default(),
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
            agent_watch_dsh: true,
            agent_dock_auto_hide: true,
            agent_colors: [None; 4],
            assistant_orb_color: None,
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
        if self.is_notch() {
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
            6 => PageKind::Music,
            _ => PageKind::Controls,
        }
    }

    pub fn ordered_visible_pages(&self) -> Vec<PageKind> {
        let mut out: Vec<PageKind> = self
            .page_choices
            .iter()
            .filter(|c| {
                if c.kind == PageKind::Music {
                    self.music_page_enabled
                } else {
                    c.visible
                }
            })
            .map(|c| c.kind)
            .collect();
        if out.is_empty() {
            out.push(PageKind::Controls);
        }
        out
    }

    pub fn page_is_visible(&self, kind: PageKind) -> bool {
        if kind == PageKind::Music {
            self.music_page_enabled
        } else {
            self.page_choices
                .iter()
                .any(|c| c.kind == kind && c.visible)
        }
    }

    /// A settings switch cannot leave the navigation with no reachable page.
    pub fn set_page_visible(&mut self, kind: PageKind, visible: bool) -> bool {
        if !visible && self.page_is_visible(kind) && self.ordered_visible_pages().len() == 1 {
            return false;
        }
        if kind == PageKind::Music {
            self.sync_music_choice(visible);
        } else if let Some(choice) = self.page_choices.iter_mut().find(|c| c.kind == kind) {
            choice.visible = visible;
        }
        true
    }

    pub fn preferred_open_page(&self, current: PageKind) -> PageKind {
        let pages = self.ordered_visible_pages();
        let preferred = if self.open_page_mode == 0 {
            current
        } else {
            self.default_page()
        };
        if pages.contains(&preferred) {
            preferred
        } else {
            pages[0]
        }
    }

    pub fn set_page_size(&mut self, kind: PageKind, width: f32, height: f32) {
        let (width_dip, height_dip) = kind.fit_expanded_size(width, height);
        let width_dip=width_dip.max(self.page_minimum(kind).0);
        let pref = PageSizePref {
            kind,
            width_dip,
            height_dip,
        };
        if let Some(old) = self.page_sizes.iter_mut().find(|p| p.kind == kind) {
            *old = pref;
        } else {
            self.page_sizes.push(pref);
        }
    }

    pub fn battery_color(&self, name: &str, percent: u8, charging: bool) -> u32 {
        let pref = self.device_pref(name);
        if charging {
            pref.charge_hex
        } else if percent <= self.device_low_pct {
            pref.low_hex
        } else if percent <= self.device_warn_pct {
            pref.warn_hex
        } else {
            pref.color_hex
        }
    }

    /// One shared ordering/filter for the island, device plate and settings preview.
    pub fn visible_batteries<'a>(
        &self,
        batteries: &'a [DeviceBattery],
        collapsed: bool,
    ) -> Vec<&'a DeviceBattery> {
        let mut visible: Vec<_> = batteries
            .iter()
            .filter(|battery| {
                let pref = self.device_pref(&battery.name);
                pref.read_enabled
                    && if collapsed {
                        pref.show_collapsed
                    } else {
                        pref.show_expanded
                    }
            })
            .collect();
        visible.sort_by_key(|battery| {
            self.device_prefs
                .iter()
                .position(|p| p.name.eq_ignore_ascii_case(&battery.name))
                .unwrap_or(usize::MAX)
        });
        visible
    }

    pub fn normalize_limits(&mut self) {
        self.monitor_options.normalize();
        self.music.normalize();
        self.music_compact_text=self.music_compact_text.min(2);self.music_pause_hide=self.music_pause_hide.min(3);
        self.lyrics_offset_ms=self.lyrics_offset_ms.clamp(-2000,2000);
        self.drag_left_act=self.drag_left_act.min(7);self.drag_right_act=self.drag_right_act.min(7);
        self.drag_up_act=self.drag_up_act.min(7);self.drag_down_act=self.drag_down_act.min(7);
        self.panel_scale_pct = crate::basic_settings::PANEL_SCALE.fit(if self.panel_scale_pct == 0 {100.0} else {self.panel_scale_pct as f32}).round() as u32;
        self.background_opacity_pct = crate::basic_settings::TRANSPARENCY.fit(self.background_opacity_pct as f32) as u8;
        self.expand_delay_ms = self.expand_delay_ms.min(2000);
        self.collapse_delay_ms = self.collapse_delay_ms.min(2000);
        self.anim_duration_ms = self.anim_duration_ms.clamp(100, 1000);
        self.resource_mode = self.resource_mode.min(2);
        self.ui_theme_mode = self.ui_theme_mode.min(2);
        self.on_maximized = self.on_maximized.min(2);
        self.on_borderless_fs = self.on_borderless_fs.min(2);
        self.on_exclusive_fs = self.on_exclusive_fs.min(2);
        self.on_overlap = self.on_overlap.min(2);
        self.double_click_grip = self.double_click_grip.min(2);
        self.wheel_action = self.wheel_action.min(2);
        self.expand_pos_mode = self.expand_pos_mode.min(1);
        if !matches!(self.language.as_str(),"zh-CN"|"en-US") { self.language="zh-CN".into(); }
        for pref in &mut self.basic.collapsed { pref.normalize(); }
        if self.basic.clock_gradient.len()!=3 || self.basic.clock_gradient.iter().any(|c|*c>0xFFFFFF) {
            self.basic.clock_gradient=self.clock_gradient_presets()[0].1.clone();
        }
        self.basic.hotkeys.retain(|h|h.validate().is_ok());
        let mut seen=std::collections::HashSet::new();
        self.basic.hotkeys.retain(|h|seen.insert(h.kind));
        let pref = self.collapsed_pref();
        self.collapsed_width_dip = pref.width;
        self.collapsed_height_dip = pref.height;
        self.top_margin_dip = pref.top;
        self.offset_x_dip = pref.offset;
        self.save_active_collapsed();
        self.device_low_pct = self.device_low_pct.clamp(5, 30);
        self.device_warn_pct = self.device_warn_pct.clamp(self.device_low_pct + 5, 50);
        self.clipboard_max_items = self.clipboard_max_items.clamp(12, 100);
        let sizes = std::mem::take(&mut self.page_sizes);
        for size in sizes {
            self.set_page_size(size.kind, size.width_dip, size.height_dip);
        }
        self.normalize_lists();
        self.usage_settings.normalize();
        self.normalize_profiles();
    }

    pub fn sync_music_choice(&mut self, enabled: bool) {
        self.music_page_enabled = enabled;
        for c in &mut self.page_choices {
            if c.kind == PageKind::Music {
                c.visible = enabled;
            }
        }
    }

    pub fn normalize_lists(&mut self) {
        let mut tiles = Vec::with_capacity(14);
        for c in &self.control_tiles {
            if !tiles.iter().any(|x: &ControlTileChoice| x.kind == c.kind) {
                tiles.push(*c);
            }
        }
        for kind in ControlTileKind::ALL {
            if !tiles.iter().any(|x| x.kind == kind) {
                tiles.push(ControlTileChoice {
                    kind,
                    visible: true,
                });
            }
        }
        self.control_tiles = tiles;

        let mut pages = Vec::with_capacity(7);
        for c in &self.page_choices {
            if !pages.iter().any(|x: &PageChoice| x.kind == c.kind) {
                pages.push(*c);
            }
        }
        for def in PageChoice::default_list() {
            if !pages.iter().any(|x| x.kind == def.kind) {
                pages.push(def);
            }
        }
        for p in &mut pages {
            if p.kind == PageKind::Music {
                p.visible = self.music_page_enabled;
            }
        }
        if !pages.iter().any(|p| p.visible) {
            pages[0].visible = true;
        }
        self.page_choices = pages;
    }

    pub fn device_pref(&self, name: &str) -> DevicePref {
        self.device_prefs
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .cloned()
            .unwrap_or_else(|| DevicePref::new_default(name))
    }

    pub fn upsert_device_pref(&mut self, pref: DevicePref) {
        if let Some(existing) = self
            .device_prefs
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(&pref.name))
        {
            *existing = pref;
        } else {
            self.device_prefs.push(pref);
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
            let mut cfg=Self::default();cfg.normalize_limits();return cfg;
        };
        let mut cfg = Self::parse_and_migrate(&raw, out_migrated());
        let migrated = cfg.1;
        let cfg = &mut cfg.0;
        if migrated {
            let _ = cfg.save(path);
        }
        cfg.clone()
    }

    fn parse_and_migrate(raw: &str, _tag: ()) -> (Self, bool) {
        let json: serde_json::Value = serde_json::from_str(raw).unwrap_or_default();
        let mut cfg: Self = serde_json::from_value(json.clone()).unwrap_or_default();
        // A missing legacy flag must not turn an explicitly saved capsule into a notch.
        if json.get("notch_mode").is_none() && json.get("compact_style").is_some() {
            cfg.notch_mode = cfg.compact_style == CompactStyle::Notch;
        }
        if cfg.config_version == 2 && json.get("notch_mode").is_none() && json.get("compact_style").is_none() {
            cfg.compact_style = CompactStyle::Capsule;
            cfg.notch_mode = false;
        }
        let mut migrated = false;
        if cfg.config_version < 2 {
            cfg.config_version = 2;
            cfg.music_page_enabled = false;
            cfg.expand_delay_ms = 0;
            cfg.collapse_delay_ms = 60;
            cfg.anim_duration_ms = 260;
            cfg.animations_enabled = true;
            if cfg.keep_awake_minutes == 0 {
                cfg.keep_awake_minutes = 30;
            }
            if cfg.collapsed_width_dip < 330.0 {
                cfg.collapsed_width_dip = 356.0;
            }
            migrated = true;
        }
        if cfg.notch_mode && cfg.compact_style == CompactStyle::Capsule {
            cfg.compact_style = CompactStyle::Notch;
        }
        if cfg.config_version < 3 {
            // Preserve existing installations' selections and page sizes; only new/reset values
            // take BrimDeck's defaults. Do not silently reset the user's preview layout.
            if cfg.compact_style == CompactStyle::Line {
                cfg.collapsed_width_dip = 56.0;
                cfg.collapsed_height_dip = 4.0;
                cfg.top_margin_dip = 4.0;
            }
            if cfg.page_sizes.is_empty() {
                for (kind,w,h) in [(PageKind::Controls,800.0,300.0),(PageKind::Monitor,780.0,336.0),
                    (PageKind::Hub,780.0,316.0),(PageKind::Usage,760.0,290.0),(PageKind::Agents,760.0,290.0),
                    (PageKind::Assistant,680.0,260.0),(PageKind::Music,560.0,224.0)] { cfg.set_page_size(kind,w,h); }
            }
            if cfg.basic.hotkeys.is_empty() {
                cfg.basic.hotkeys = vec![crate::HotkeyBinding {kind:crate::HotkeyKind::Expand,modifiers:1,key:0x47},
                    crate::HotkeyBinding {kind:crate::HotkeyKind::Page6,modifiers:1,key:0x41}];
            }
            cfg.config_version = 3;
            migrated = true;
        }
        if cfg.config_version<4 {
            // Version 3 carried unexposed 07:00/19:00 placeholders. They were not a
            // user's time choice; only that exact pair is migrated to the reference.
            if cfg.basic.theme_daylight.is_empty()&&(cfg.basic.theme_day_start,cfg.basic.theme_night_start)==(420,1140) {
                cfg.basic.theme_day_start=390;cfg.basic.theme_night_start=1110;
            }
            cfg.config_version=4;migrated=true;
        }
        if json.get("usage_settings").is_none() {
            for app in &mut cfg.usage_settings.apps {
                match app.quota_source {
                    crate::UsageProviderId::Claude => app.enabled = cfg.usage_show_claude,
                    crate::UsageProviderId::Codex => app.enabled = cfg.usage_show_codex,
                    crate::UsageProviderId::Antigravity => app.enabled = cfg.usage_show_antigravity,
                    crate::UsageProviderId::Cursor => app.enabled = cfg.usage_show_cursor,
                    _ => {}
                }
            }
        }
        cfg.normalize_limits();
        (cfg, migrated)
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        static LOCK:std::sync::Mutex<()>=std::sync::Mutex::new(());
        let _lock=LOCK.lock().unwrap_or_else(|p|p.into_inner());
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        let mut saved = if self.runtime_scope.is_some() {let latest=fs::read_to_string(path).ok().map(|raw|Self::parse_and_migrate(&raw,()).0).unwrap_or_else(||self.source_config());self.merge_runtime_edit(&latest)}else{self.clone()};
        saved.normalize_limits();
        saved.update_current_profile();
        let payload = serde_json::to_string_pretty(&saved)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        fs::write(&tmp, payload)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }
}

const fn out_migrated() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_disables_music_page_and_enables_expanded_refraction() {
        let cfg = GlintConfig::default();
        assert_eq!(cfg.config_version, 4);
        assert_eq!(cfg.theme, ThemeKind::Dark);
        assert!(cfg.expanded_refraction);
        assert!(cfg.hover_to_expand);
        assert_eq!(cfg.expand_delay_ms, 0);
        assert!(!cfg.music_page_enabled);
        assert!(!cfg.ordered_visible_pages().contains(&PageKind::Music));
        assert_eq!(cfg.control_tiles.len(), 14);
    }

    #[test]
    fn legacy_v0_config_migrates_music_off_and_zero_expand_delay() {
        let legacy = r#"{"theme":"Dark","music_page_enabled":true,"collapsed_width_dip":304.0}"#;
        let (cfg, migrated) = GlintConfig::parse_and_migrate(legacy, ());
        assert!(migrated);
        assert_eq!(cfg.config_version, 4);
        assert!(!cfg.music_page_enabled);
        assert_eq!(cfg.expand_delay_ms, 0);
        assert!(!cfg.ordered_visible_pages().contains(&PageKind::Music));
    }
    #[test] fn monitor_settings_migrate_without_resetting_existing_sizes_or_partial_compact_choices(){
        let legacy=r#"{"config_version":4,"compact_show_cpu":true,"compact_show_gpu":false,"compact_show_mem":false,"compact_show_net":true,"monitor_palette":"Forest","page_sizes":[{"kind":"Monitor","width_dip":700.0,"height_dip":240.0}]}"#;
        let (mut c,_)=GlintConfig::parse_and_migrate(legacy,());
        assert_eq!(c.monitor_palette,MonitorPaletteKind::Forest);assert_eq!(c.page_size_pref(PageKind::Monitor),(700.0,240.0));
        assert_eq!(c.collapsed_pref().monitor_readings,Some([true,false,false,true]));
        c.monitor_options.interval_seconds=2;c.monitor_options.gpu_key=Some("stable-key".into());c.set_monitor_color(crate::MonitorRole::Gpu,Some(0x123456));
        let (saved,_)=GlintConfig::parse_and_migrate(&serde_json::to_string(&c).unwrap(),());
        assert_eq!(saved.monitor_options.interval_seconds,2);assert_eq!(saved.monitor_options.gpu_key.as_deref(),Some("stable-key"));
        assert_eq!(saved.monitor_options.custom.colors[&crate::MonitorRole::Gpu],0x123456);
    }

    #[test]
    fn page_switches_keep_one_visible_and_music_in_sync() {
        let mut cfg = GlintConfig::default();
        assert!(cfg.set_page_visible(PageKind::Music, true));
        assert!(cfg.ordered_visible_pages().contains(&PageKind::Music));
        assert!(
            cfg.page_choices
                .iter()
                .find(|p| p.kind == PageKind::Music)
                .unwrap()
                .visible
        );
        for page in PageKind::ALL {
            if page != PageKind::Controls {
                cfg.set_page_visible(page, false);
            }
        }
        assert!(!cfg.set_page_visible(PageKind::Controls, false));
        assert_eq!(cfg.ordered_visible_pages(), vec![PageKind::Controls]);
    }

    #[test]
    fn remembered_and_preferred_pages_fall_back_when_hidden() {
        let mut cfg = GlintConfig::default();
        assert_eq!(cfg.preferred_open_page(PageKind::Hub), PageKind::Hub);
        cfg.set_page_visible(PageKind::Hub, false);
        assert_eq!(cfg.preferred_open_page(PageKind::Hub), PageKind::Controls);
        cfg.open_page_mode = 1;
        cfg.default_page_idx = 4;
        assert_eq!(cfg.preferred_open_page(PageKind::Monitor), PageKind::Agents);
    }

    #[test]
    fn device_colors_and_thresholds_are_shared_by_both_appearances() {
        let mut cfg = GlintConfig::default();
        let pref = DevicePref::new_default("Demo Headphones");
        assert_eq!(cfg.battery_color(&pref.name, 66, false), pref.color_hex);
        assert_eq!(cfg.battery_color(&pref.name, 25, false), pref.warn_hex);
        assert_eq!(cfg.battery_color(&pref.name, 15, false), pref.low_hex);
        assert_eq!(cfg.battery_color(&pref.name, 1, true), pref.charge_hex);
        cfg.device_low_pct = 30;
        cfg.device_warn_pct = 15;
        cfg.normalize_limits();
        assert_eq!(cfg.device_warn_pct, 35);
    }

    #[test]
    fn page_sizes_round_trip_and_normalize_without_duplicates() {
        let mut cfg = GlintConfig::default();
        cfg.set_page_size(PageKind::Controls, 820.0, 340.0);
        cfg.set_page_size(PageKind::Controls, 1.0, f32::NAN);
        assert_eq!(cfg.page_sizes.len(), 1);
        assert_eq!(cfg.page_sizes[0].width_dip, 780.0);
        assert_eq!(cfg.page_sizes[0].height_dip, 300.0);
        let json = serde_json::to_string(&cfg).unwrap();
        let (restored, _) = GlintConfig::parse_and_migrate(&json, ());
        assert_eq!(restored.page_sizes, cfg.page_sizes);
    }

    #[test]
    fn battery_order_and_visibility_are_independent_for_each_surface() {
        let mut cfg = GlintConfig::default();
        let a = DevicePref::new_default("Mouse");
        let mut b = DevicePref::new_default("Headphones");
        b.show_collapsed = false;
        let mut c = DevicePref::new_default("Keyboard");
        c.read_enabled = false;
        cfg.device_prefs = vec![b, a, c];
        let batteries: Vec<_> = ["Mouse", "Keyboard", "HEADPHONES", "New device"]
            .into_iter()
            .map(|name| DeviceBattery {
                name: name.into(),
                percent: 66,
                charging: false,
                kind_label: String::new(),
            })
            .collect();
        let names = |collapsed| {
            cfg.visible_batteries(&batteries, collapsed)
                .into_iter()
                .map(|b| b.name.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(true), ["Mouse", "New device"]);
        assert_eq!(names(false), ["HEADPHONES", "Mouse", "New device"]);
    }

    #[test]
    fn invalid_numeric_settings_are_fitted_to_safe_layout_limits() {
        let mut cfg = GlintConfig::default();
        cfg.panel_scale_pct = 1;
        cfg.collapsed_height_dip = f32::INFINITY;
        cfg.offset_x_dip = f32::NAN;
        cfg.page_sizes.push(PageSizePref {
            kind: PageKind::Controls,
            width_dip: 9000.0,
            height_dip: -1.0,
        });
        cfg.normalize_limits();
        assert_eq!(cfg.panel_scale_pct, 80);
        assert_eq!(cfg.collapsed_height_dip, 32.0);
        assert_eq!(cfg.offset_x_dip, 0.0);
        assert_eq!(
            (cfg.page_sizes[0].width_dip, cfg.page_sizes[0].height_dip),
            (1200.0, 290.0)
        );
    }
    #[test]
    fn old_output_speed_preference_is_ignored_and_not_written_back() {
        let mut value=serde_json::to_value(GlintConfig::default()).unwrap();
        value["agent_dock_speed"]=serde_json::json!("PerAgent");
        let cfg:GlintConfig=serde_json::from_value(value).unwrap();
        assert!(serde_json::to_value(cfg).unwrap().get("agent_dock_speed").is_none());
    }
}
