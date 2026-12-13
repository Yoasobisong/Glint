//! BrimDeck's collapsed monitor table: order, figures and source choices are data,
//! not a second hard-coded layout. Legacy four-switch configurations remain readable.
use crate::{GlintConfig, MonitorDemand, MonitorRole};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CompactMonitorItem {
    Columns,
    Cpu,
    Memory,
    Gpu,
    Download,
    DownloadTotal,
    Upload,
    UploadTotal,
    Storage,
    Power,
    Charge,
    Frames,
}
impl CompactMonitorItem {
    pub const ALL: [Self; 12] = [
        Self::Columns,
        Self::Cpu,
        Self::Memory,
        Self::Gpu,
        Self::Download,
        Self::DownloadTotal,
        Self::Upload,
        Self::UploadTotal,
        Self::Storage,
        Self::Power,
        Self::Charge,
        Self::Frames,
    ];
    /// Remove whole, less informative readings first when a manually sized island is short.
    pub const LEAVE_ORDER: [Self; 12] = [
        Self::Frames,
        Self::Power,
        Self::Storage,
        Self::Charge,
        Self::UploadTotal,
        Self::DownloadTotal,
        Self::Upload,
        Self::Gpu,
        Self::Download,
        Self::Columns,
        Self::Memory,
        Self::Cpu,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Columns => "核心柱",
            Self::Cpu => "CPU",
            Self::Memory => "内存",
            Self::Gpu => "GPU",
            Self::Download => "下载",
            Self::DownloadTotal => "累计下载",
            Self::Upload => "上传",
            Self::UploadTotal => "累计上传",
            Self::Storage => "硬盘",
            Self::Power => "整机功耗",
            Self::Charge => "本机电池",
            Self::Frames => "帧率",
        }
    }
    pub fn ring(self) -> bool {
        matches!(self, Self::Cpu | Self::Gpu | Self::Memory)
    }
    pub fn has_figures(self) -> bool {
        matches!(self, Self::Cpu | Self::Gpu | Self::Storage)
    }
    pub fn traffic(self) -> bool {
        matches!(self, Self::DownloadTotal | Self::UploadTotal)
    }
    pub fn offered_figures(self) -> &'static [CompactFigure] {
        use CompactFigure::*;
        match self {
            Self::Gpu => &[Usage, Vram, Temperature],
            Self::Cpu | Self::Storage => &[Usage, Temperature],
            _ => &[],
        }
    }
    pub fn role(self) -> MonitorRole {
        match self {
            Self::Columns | Self::Cpu => MonitorRole::Cpu,
            Self::Memory => MonitorRole::Memory,
            Self::Gpu => MonitorRole::Gpu,
            Self::Download | Self::DownloadTotal => MonitorRole::Download,
            Self::Upload | Self::UploadTotal => MonitorRole::Upload,
            Self::Storage => MonitorRole::Storage,
            Self::Power => MonitorRole::Power,
            Self::Charge => MonitorRole::Battery,
            Self::Frames => MonitorRole::Frames,
        }
    }
    pub fn demand(self) -> u16 {
        match self {
            Self::Columns | Self::Cpu => MonitorDemand::CPU,
            Self::Gpu => MonitorDemand::GPU,
            Self::Memory => MonitorDemand::MEMORY,
            Self::Download | Self::Upload | Self::DownloadTotal | Self::UploadTotal => {
                MonitorDemand::NETWORK
            }
            Self::Storage => MonitorDemand::DISKS,
            Self::Power => MonitorDemand::POWER,
            Self::Charge => MonitorDemand::BATTERY,
            Self::Frames => MonitorDemand::FRAMES,
        }
    }
    pub fn legacy_index(self) -> Option<usize> {
        match self {
            Self::Cpu => Some(0),
            Self::Gpu => Some(1),
            Self::Memory => Some(2),
            Self::Download => Some(3),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompactFigure {
    Usage,
    #[serde(alias = "VRAM")]
    Vram,
    Temperature,
}
impl CompactFigure {
    pub fn label(self) -> &'static str {
        match self {
            Self::Usage => "占用",
            Self::Vram => "显存",
            Self::Temperature => "温度",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompactMonitorReading {
    pub item: CompactMonitorItem,
    pub visible: bool,
    pub show_value: bool,
    pub figures: Vec<CompactFigure>,
    pub figures_in_line: bool,
    /// Empty means the Windows volume. Explicit missing volumes are not substituted.
    pub drives: Vec<String>,
    pub show_program_icon: bool,
}
impl Default for CompactMonitorReading {
    fn default() -> Self {
        Self::new(CompactMonitorItem::Cpu)
    }
}
impl CompactMonitorReading {
    pub fn new(item: CompactMonitorItem) -> Self {
        Self {
            item,
            visible: false,
            show_value: true,
            figures: if item.has_figures() {
                vec![CompactFigure::Usage]
            } else {
                vec![]
            },
            figures_in_line: false,
            drives: vec![],
            show_program_icon: true,
        }
    }
    pub fn normalize(&mut self) {
        let kept: Vec<_> = self
            .item
            .offered_figures()
            .iter()
            .copied()
            .filter(|f| self.figures.contains(f))
            .collect();
        self.figures = if kept.is_empty() && self.item.has_figures() {
            vec![CompactFigure::Usage]
        } else {
            kept
        };
        if !self.item.has_figures() {
            self.figures_in_line = false;
        }
        if self.figures.contains(&CompactFigure::Vram) {
            self.figures_in_line = true;
        }
        if self.item == CompactMonitorItem::Storage {
            self.drives = self
                .drives
                .iter()
                .filter_map(|d| normalize_drive(d))
                .collect();
            self.drives.sort();
            self.drives.dedup();
        } else {
            self.drives.clear();
        }
    }
    pub fn stacked(&self) -> bool {
        self.figures.len() == 2 && !self.figures_in_line
    }
}

pub fn normalize_drive(drive: &str) -> Option<String> {
    let d = drive
        .trim()
        .trim_end_matches(['\\', '/'])
        .to_ascii_uppercase();
    let b = d.as_bytes();
    (b.len() == 2 && b[0].is_ascii_uppercase() && b[1] == b':').then_some(d)
}
pub fn system_drive() -> String {
    std::env::var("SystemDrive")
        .ok()
        .as_deref()
        .and_then(normalize_drive)
        .unwrap_or_else(|| "C:".into())
}
pub fn normalize_compact_readings(readings: &mut Vec<CompactMonitorReading>) {
    let mut seen = std::collections::HashSet::new();
    readings.retain(|r| seen.insert(r.item));
    for r in &mut *readings {
        r.normalize();
    }
    // Newly introduced traffic readings join directly after their rate, as in BrimDeck.
    for (rate, total) in [
        (
            CompactMonitorItem::Download,
            CompactMonitorItem::DownloadTotal,
        ),
        (CompactMonitorItem::Upload, CompactMonitorItem::UploadTotal),
    ] {
        if !readings.iter().any(|r| r.item == total) {
            if let Some(at) = readings.iter().position(|r| r.item == rate) {
                readings.insert(at + 1, CompactMonitorReading::new(total));
            }
        }
    }
    for item in CompactMonitorItem::ALL {
        if !readings.iter().any(|r| r.item == item) {
            readings.push(CompactMonitorReading::new(item));
        }
    }
}

impl GlintConfig {
    pub fn compact_monitor_flags(&self) -> [bool; 4] {
        [
            self.compact_show_cpu,
            self.compact_show_gpu,
            self.compact_show_mem,
            self.compact_show_net,
        ]
    }
    /// The legacy switches stay authoritative for their four items, including old callers.
    pub fn compact_monitor_readings(&self) -> Vec<CompactMonitorReading> {
        let mut table = self.monitor_options.compact_readings.clone();
        normalize_compact_readings(&mut table);
        let flags = self.compact_monitor_flags();
        for r in &mut table {
            if let Some(i) = r.item.legacy_index() {
                r.visible = flags[i];
            }
        }
        table
    }
    pub fn compact_monitor_enabled(&self) -> bool {
        self.compact_monitor_flags().into_iter().any(|v| v)
            || self
                .monitor_options
                .compact_readings
                .iter()
                .any(|r| r.item.legacy_index().is_none() && r.visible)
    }
    /// Internal load path, without saving back over another shape's choices.
    pub fn load_compact_monitor_readings(&mut self, mut table: Vec<CompactMonitorReading>) {
        normalize_compact_readings(&mut table);
        let mut flags = [false; 4];
        for r in &table {
            if let Some(i) = r.item.legacy_index() {
                flags[i] = r.visible;
            }
        }
        [
            self.compact_show_cpu,
            self.compact_show_gpu,
            self.compact_show_mem,
            self.compact_show_net,
        ] = flags;
        self.monitor_options.compact_readings = table;
    }
    pub fn set_compact_monitor_readings(&mut self, table: Vec<CompactMonitorReading>) {
        self.load_compact_monitor_readings(table);
        self.save_active_collapsed();
    }
    pub fn edit_compact_monitor_reading(
        &mut self,
        item: CompactMonitorItem,
        edit: impl FnOnce(&mut CompactMonitorReading),
    ) {
        let mut table = self.compact_monitor_readings();
        if let Some(r) = table.iter_mut().find(|r| r.item == item) {
            edit(r);
        }
        self.set_compact_monitor_readings(table);
    }
    /// Full/Brief alter figures and visibility, not colors, order, drive choices or traffic totals.
    pub fn compact_monitor_preset(&mut self, full: bool) {
        let mut table = self.compact_monitor_readings();
        for r in &mut table {
            if r.item.traffic() {
                continue;
            }
            r.visible = full || r.item.ring();
            if r.item.ring() {
                r.show_value = full;
            }
            if full && r.item.has_figures() {
                r.figures = vec![CompactFigure::Usage, CompactFigure::Temperature];
            }
            if full && r.item == CompactMonitorItem::Frames {
                r.show_program_icon = true;
            }
        }
        self.set_compact_monitor_readings(table);
    }
    pub fn compact_monitor_preset_index(&self) -> usize {
        let table = self.compact_monitor_readings();
        let full = table.iter().filter(|r| !r.item.traffic()).all(|r| {
            r.visible
                && (!r.item.ring() || r.show_value)
                && (!r.item.has_figures()
                    || r.figures == [CompactFigure::Usage, CompactFigure::Temperature])
                && (r.item != CompactMonitorItem::Frames || r.show_program_icon)
        });
        let brief = table
            .iter()
            .filter(|r| !r.item.traffic())
            .all(|r| r.visible == r.item.ring() && (!r.item.ring() || !r.show_value));
        if full {
            0
        } else if brief {
            1
        } else {
            usize::MAX
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn table_keeps_order_deduplicates_and_adds_missing_items_hidden() {
        let mut table = vec![
            CompactMonitorReading::new(CompactMonitorItem::Gpu),
            CompactMonitorReading::new(CompactMonitorItem::Download),
            CompactMonitorReading::new(CompactMonitorItem::Gpu),
        ];
        normalize_compact_readings(&mut table);
        assert_eq!(table.len(), 12);
        assert_eq!(table[0].item, CompactMonitorItem::Gpu);
        assert_eq!(table[2].item, CompactMonitorItem::DownloadTotal);
        assert!(table.iter().all(|r| !r.visible));
    }
    #[test]
    fn presets_do_not_overwrite_order_drives_totals_or_colors() {
        let mut c = GlintConfig::default();
        let colors = c.monitor_options.custom.clone();
        let mut table = c.compact_monitor_readings();
        table.reverse();
        table
            .iter_mut()
            .find(|r| r.item == CompactMonitorItem::Storage)
            .unwrap()
            .drives = vec!["D:".into(), "C:".into()];
        table
            .iter_mut()
            .find(|r| r.item == CompactMonitorItem::DownloadTotal)
            .unwrap()
            .visible = true;
        c.set_compact_monitor_readings(table.clone());
        c.compact_monitor_preset(true);
        assert_eq!(c.compact_monitor_preset_index(), 0);
        c.compact_monitor_preset(false);
        assert_eq!(c.compact_monitor_preset_index(), 1);
        let after = c.compact_monitor_readings();
        assert_eq!(
            after.iter().map(|r| r.item).collect::<Vec<_>>(),
            table.iter().map(|r| r.item).collect::<Vec<_>>()
        );
        assert!(
            after
                .iter()
                .find(|r| r.item == CompactMonitorItem::DownloadTotal)
                .unwrap()
                .visible
        );
        assert_eq!(
            after
                .iter()
                .find(|r| r.item == CompactMonitorItem::Storage)
                .unwrap()
                .drives,
            ["C:", "D:"]
        );
        assert_eq!(c.monitor_options.custom.colors, colors.colors);
    }
    #[test]
    fn figure_and_volume_choices_have_no_duplicate_or_invalid_channels() {
        let mut r = CompactMonitorReading::new(CompactMonitorItem::Storage);
        r.figures = vec![
            CompactFigure::Vram,
            CompactFigure::Temperature,
            CompactFigure::Temperature,
        ];
        r.drives = vec![
            "c:\\".into(),
            " D: ".into(),
            "C:".into(),
            "network".into(),
            "AA:".into(),
        ];
        r.normalize();
        assert_eq!(r.figures, [CompactFigure::Temperature]);
        assert_eq!(r.drives, ["C:", "D:"]);
        r.item = CompactMonitorItem::Gpu;
        r.figures = vec![CompactFigure::Vram];
        r.normalize();
        assert!(r.figures_in_line);
        assert!(r.drives.is_empty());
    }
    #[test]
    fn all_twelve_readings_are_saved_separately_for_each_shape() {
        let mut c = GlintConfig::default();
        c.edit_compact_monitor_reading(CompactMonitorItem::Upload, |r| r.visible = true);
        c.select_compact_style(crate::CompactStyle::Capsule);
        assert!(!c.compact_monitor_enabled());
        c.edit_compact_monitor_reading(CompactMonitorItem::Power, |r| r.visible = true);
        c.select_compact_style(crate::CompactStyle::Notch);
        assert!(
            c.compact_monitor_readings()
                .iter()
                .any(|r| r.item == CompactMonitorItem::Upload && r.visible)
        );
        assert!(
            !c.compact_monitor_readings()
                .iter()
                .any(|r| r.item == CompactMonitorItem::Power && r.visible)
        );
        let mut saved: GlintConfig =
            serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        saved.select_compact_style(crate::CompactStyle::Capsule);
        assert!(
            saved
                .compact_monitor_readings()
                .iter()
                .any(|r| r.item == CompactMonitorItem::Power && r.visible)
        );
    }
}
