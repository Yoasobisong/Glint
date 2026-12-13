//! monitor-redesign-v1: one layout for painting, hit testing and sampler demand.
//! The surrounding dock, toolbar, material and all other pages are intentionally unchanged.
use crate::state::{RectDip, UiAction, UiViewState};
use glint_core::{
    Color4, CoreDisplay, CoreTier, GlintConfig, GpuAdapterSample, MonitorColors,
    MonitorDetailKind as Kind, MonitorHistory, MonitorProcessView, MonitorRole as Role,
    MonitorSnapshot, ProcEntry, ProcessSort, ThemePalette, format_memory, format_process_memory,
    format_process_share, format_rate, format_traffic, memory_total, rate_level, rate_parts,
    reading_level, total_parts,
};
use glint_render::{IconKind, TextAlign, TextStyle, UiPainter};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TileTier {
    Small,
    Medium,
    Large,
    ExtraLarge,
}
impl TileTier {
    fn for_height(height: f32) -> Self {
        if height >= 120.0 {
            Self::ExtraLarge
        } else if height >= 76.0 {
            Self::Large
        } else if height >= 56.0 {
            Self::Medium
        } else {
            Self::Small
        }
    }
    fn number_size(self) -> f32 {
        match self {
            Self::ExtraLarge => 30.0,
            Self::Large => 23.0,
            Self::Medium => 17.0,
            Self::Small => 15.0,
        }
    }
    fn number_height(self) -> f32 {
        match self {
            Self::ExtraLarge => 34.0,
            Self::Large => 26.0,
            Self::Medium => 20.0,
            Self::Small => 18.0,
        }
    }
    fn padding(self) -> (f32, f32, f32) {
        match self {
            Self::ExtraLarge => (12.0, 10.0, 11.0),
            Self::Large => (10.0, 7.0, 8.0),
            _ => (10.0, 6.0, 7.0),
        }
    }
}

struct TileTextLayout {
    number: RectDip,
    note: RectDip,
    viz: RectDip,
}
fn tile_text_layout(r: RectDip, tier: TileTier, heading_h: f32, note_h: f32) -> TileTextLayout {
    let (pad, pad_top, pad_bottom) = tier.padding();
    let big = matches!(tier, TileTier::Large | TileTier::ExtraLarge);
    let heading_extra = (heading_h - if big { 14.0 } else { 20.0 }).max(0.0);
    let x = r.x + pad;
    let w = (r.w - pad * 2.0).max(0.0);
    let bottom = (r.y + r.h - pad_bottom).max(r.y);
    let number = RectDip::new(x, r.y + pad_top + if big { 15.0 + heading_extra } else { 0.0 }, w, tier.number_height());
    let note_y = (number.y + number.h).max(if big { number.y + number.h } else { r.y + pad_top + heading_h });
    let note = RectDip::new(x, note_y, w, note_h.max(0.0).min((bottom - note_y).max(0.0)));
    let base_top = r.y + match tier { TileTier::ExtraLarge => 77.0, TileTier::Large => 52.0, _ => 30.0 } + heading_extra;
    let top = if note.h > 0.0 { base_top.max(note.y + note.h + 4.0) } else { base_top }.min(bottom);
    TileTextLayout { number, note, viz: RectDip::new(x, top, w, (bottom - top).max(0.0)) }
}

fn detail_inner(card: RectDip) -> RectDip {
    RectDip::new(
        card.x + 12.0,
        card.y + 36.0,
        (card.w - 24.0).max(0.0),
        (card.h - 46.0).max(0.0),
    )
}

struct MemoryDetailLayout {
    segments: RectDip,
    legend: Option<RectDip>,
    commit: Option<RectDip>,
    hint: Option<RectDip>,
}
fn memory_detail_layout(card: RectDip) -> MemoryDetailLayout {
    let inner = detail_inner(card);
    let legend_h = if inner.w >= 265.0 { 14.0 } else { 28.0 };
    let legend = (inner.h >= 32.0 + legend_h)
        .then(|| RectDip::new(inner.x, inner.y + 32.0, inner.w, legend_h));
    let top_h = 32.0 + legend_h;
    let extra = card.h >= 150.0 && inner.h >= top_h + 44.0;
    let commit_y = inner.y + top_h + 6.0 + (inner.h - top_h - 44.0).max(0.0) * 0.5;
    MemoryDetailLayout {
        segments: RectDip::new(inner.x, inner.y, inner.w, inner.h.min(26.0)),
        legend,
        commit: extra.then(|| RectDip::new(inner.x, commit_y, inner.w, 18.0)),
        hint: extra.then(|| RectDip::new(inner.x, commit_y + 24.0, inner.w, 14.0)),
    }
}

struct DiskDetailLayout {
    viewport: RectDip,
    capacity: usize,
    hint: Option<RectDip>,
}
fn disk_detail_layout(card: RectDip, count: usize) -> DiskDetailLayout {
    let mut viewport = detail_inner(card);
    let capacity = ((viewport.h + 2.0) / 20.0).floor().max(0.0) as usize;
    let hint = (count > capacity)
        .then(|| RectDip::new(viewport.x, viewport.y + viewport.h - 12.0, viewport.w, 12.0));
    if hint.is_some() {
        viewport.h = (viewport.h - 14.0).max(0.0);
    }
    DiskDetailLayout {
        viewport,
        capacity: ((viewport.h + 2.0) / 20.0).floor().max(0.0) as usize,
        hint,
    }
}
fn disk_row_rects(layout: &DiskDetailLayout, count: usize) -> Vec<RectDip> {
    let n = count.min(layout.capacity);
    if n == 0 {
        return Vec::new();
    }
    let extra =
        ((layout.viewport.h - n as f32 * 18.0 - (n - 1) as f32 * 2.0) / (n + 1) as f32).max(0.0);
    (0..n)
        .map(|i| {
            RectDip::new(
                layout.viewport.x,
                layout.viewport.y + extra + i as f32 * (20.0 + extra),
                layout.viewport.w,
                18.0,
            )
        })
        .collect()
}
fn disk_columns(row: RectDip, temperatures: bool) -> [RectDip; 4] {
    let full = row.w >= 282.0;
    let temp_w = if temperatures && (full || row.w >= 240.0) {
        if full { 40.0 } else { 36.0 }
    } else {
        0.0
    };
    let label_w = if full {
        74.0
    } else if row.w >= 240.0 {
        64.0
    } else if row.w >= 180.0 {
        48.0
    } else {
        28.0
    };
    let figure_w = if full {
        104.0
    } else if row.w >= 240.0 {
        88.0
    } else {
        64.0
    };
    let gap = if full { 8.0 } else { 6.0 };
    let meter_w =
        (row.w - label_w - figure_w - temp_w - gap * if temp_w > 0.0 { 3.0 } else { 2.0 }).max(0.0);
    let meter_x = row.x + label_w + gap;
    let figure_x = meter_x + meter_w + gap;
    [
        RectDip::new(row.x, row.y, label_w, row.h),
        RectDip::new(meter_x, row.y + 6.0, meter_w, 6.0),
        RectDip::new(figure_x, row.y, figure_w, row.h),
        RectDip::new(figure_x + figure_w + gap, row.y, temp_w, row.h),
    ]
}

#[derive(Debug, Clone)]
pub struct MonitorPageLayout {
    pub metrics: RectDip,
    pub processes: Option<RectDip>,
    pub row_height: f32,
    pub tiles: Vec<(Kind, RectDip)>,
    pub rail: Vec<(Kind, RectDip)>,
    pub detail: Option<(Kind, RectDip)>,
    pub close: Option<RectDip>,
}
/// Reading demand follows the destination page, never the transient animation
/// width. Otherwise each opening drops/restarts the right-hand process CPU deltas.
pub fn page_request(state:&glint_core::IslandState,cfg:&GlintConfig,ui:&UiViewState)->glint_core::MonitorRequest {
    let target=page_layout(crate::shell::settled_page_body(state,glint_core::PageKind::Monitor),cfg,ui);
    cfg.monitor_request(true,target.processes.is_some(),false)
}
/// Only cheap initial readings, including the right-hand process CPU baseline.
pub fn warm_request(cfg:&GlintConfig)->glint_core::MonitorRequest {
    let (w,h)=cfg.page_size_pref(glint_core::PageKind::Monitor);
    let target=page_layout(crate::shell::page_body(RectDip::new(0.0,0.0,w,h),glint_core::PageKind::Monitor),cfg,&UiViewState::default());
    let mut r=cfg.monitor_request(true,target.processes.is_some(),false);
    r.demand.0&=glint_core::MonitorDemand::CPU|glint_core::MonitorDemand::MEMORY|glint_core::MonitorDemand::PROCESSES;
    r
}
pub fn page_layout(area: RectDip, cfg: &GlintConfig, ui: &UiViewState) -> MonitorPageLayout {
    // The shell supplies 20 DIP sides, a 44 DIP top inset and a 16 DIP
    // bottom inset for this page only. Arrange, hit testing and demand share it.
    let shown = cfg.monitor_options.shown();
    let row_height = match cfg.monitor_options.process_view {
        MonitorProcessView::Compact => 19.0,
        MonitorProcessView::Detailed => 26.0,
        MonitorProcessView::Auto => {
            if area.h < 130.0 {
                19.0
            } else {
                22.0
            }
        }
    };
    let side = cfg.monitor_show_processes && area.w >= 560.0 && area.h >= 24.0 + row_height * 2.0;
    let below = cfg.monitor_show_processes && !side && area.h >= 250.0;
    let mut metrics = area;
    let processes = if cfg.monitor_show_processes && shown.is_empty() {
        metrics.w = 0.0;
        Some(area)
    } else if side {
        let w = (area.w * 0.38).round().clamp(220.0, 420.0);
        metrics.w = (area.w - w - 16.0).max(0.0);
        Some(RectDip::new(area.x + area.w - w, area.y, w, area.h))
    } else if below {
        metrics.h = (area.h * 0.42).round().min(138.0);
        Some(RectDip::new(
            area.x,
            area.y + metrics.h + 10.0,
            area.w,
            (area.h - metrics.h - 10.0).max(0.0),
        ))
    } else {
        None
    };
    let selected = if shown.len() == 1 {
        shown.first().copied()
    } else {
        ui.monitor_detail.filter(|k| shown.contains(k))
    };
    let mut l = MonitorPageLayout {
        metrics,
        processes,
        row_height,
        tiles: Vec::new(),
        rail: Vec::new(),
        detail: None,
        close: None,
    };
    if shown.is_empty() {
        return l;
    }
    if let Some(k) = selected {
        let mut card = metrics;
        if shown.len() > 1 {
            let rail_w = 104.0_f32.min((metrics.w - 140.0).max(56.0));
            let gap = 3.0;
            let h = ((metrics.h - gap * (shown.len() - 1) as f32) / shown.len() as f32).max(0.0);
            for (i, item) in shown.into_iter().enumerate() {
                l.rail.push((
                    item,
                    RectDip::new(metrics.x, metrics.y + i as f32 * (h + gap), rail_w, h),
                ));
            }
            card.x += rail_w + 8.0;
            card.w = (card.w - rail_w - 8.0).max(0.0);
            l.close = Some(RectDip::new(
                card.x + card.w - 28.0,
                card.y + 7.0,
                20.0,
                20.0,
            ));
        }
        l.detail = Some((k, card));
    } else {
        let rows = if shown.len() <= 3 || (metrics.h - 8.0) * 0.5 < 44.0 {
            1
        } else {
            2
        };
        let cols = shown.len().div_ceil(rows);
        let w = (metrics.w - 8.0 * (cols - 1) as f32) / cols as f32;
        let h = (metrics.h - 8.0 * (rows - 1) as f32) / rows as f32;
        for (i, k) in shown.iter().copied().enumerate() {
            let row = i / cols;
            let col = i % cols;
            let span = if i + 1 == shown.len() {
                rows * cols - shown.len() + 1
            } else {
                1
            };
            l.tiles.push((
                k,
                RectDip::new(
                    metrics.x + col as f32 * (w + 8.0),
                    metrics.y + row as f32 * (h + 8.0),
                    w * span as f32 + 8.0 * (span - 1) as f32,
                    h,
                ),
            ));
        }
    }
    l
}

pub fn active_gpu<'a>(
    s: &'a MonitorSnapshot,
    cfg: &GlintConfig,
    ui: &UiViewState,
) -> Option<&'a GpuAdapterSample> {
    if let Some(key) = ui
        .selected_gpu_key
        .as_ref()
        .or(cfg.monitor_options.gpu_key.as_ref())
    {
        return s.gpus.iter().find(|g| &g.key == key);
    } else if ui.selected_gpu_override {
        if let Some(g) = s.gpus.get(ui.selected_gpu_idx) {
            return Some(g);
        }
    }
    glint_core::select_monitor_gpu_with_previous(&s.gpus, None, s.automatic_gpu_key.as_deref())
}
struct Metric {
    number: String,
    unit: String,
    prefix: Option<(char, Role)>,
    aux: String,
    sub: String,
    short: String,
    level: u8,
    aux_level: u8,
    reason: String,
}
fn local(text: &str, locale: &str) -> String {
    glint_core::locale::label(text, locale).into_owned()
}
// These words have different meanings on the other pages. Do not reuse the
// global translations ("可用" -> "left", "空闲" -> "idle") for physical memory.
fn memory_label(label: &str, locale: &str) -> String {
    if locale.starts_with("en") {
        match label {
            "已用" => "Used",
            "缓存" => "Cached",
            "空闲" => "Free",
            "可用" => "Available",
            "已提交" => "Committed",
            _ => label,
        }
        .into()
    } else {
        label.into()
    }
}
fn metric(k: Kind, s: &MonitorSnapshot, cfg: &GlintConfig, ui: &UiViewState) -> Metric {
    let lang = &cfg.language;
    let mut m = Metric {
        number: "—".into(),
        unit: String::new(),
        prefix: None,
        aux: String::new(),
        sub: String::new(),
        short: "—".into(),
        level: 0,
        aux_level: 0,
        reason: String::new(),
    };
    match k {
        Kind::Cpu => {
            m.unit = "%".into();
            if s.cpu_state.ready() {
                m.number = format!("{:.0}", s.cpu_percent);
                m.short = format!("{}%", m.number);
                m.level = reading_level(s.cpu_percent);
            } else {
                m.reason = s.cpu_state.reason().into();
            }
            if cfg.monitor_options.temperatures {
                if let Some(t) = s
                    .cpu_temperature
                    .filter(|v| glint_core::plausible_temperature(*v))
                {
                    m.aux = format!("{t:.0} °C");
                    m.aux_level = if t >= 95.0 {
                        2
                    } else if t >= 85.0 {
                        1
                    } else {
                        0
                    };
                    m.level = m.level.max(m.aux_level);
                }
            }
            m.sub = format!(
                "{}{} {}",
                s.cpu_frequency_mhz
                    .map(|v| format!("{:.2} GHz · ", v / 1000.0))
                    .unwrap_or_default(),
                s.cpu_topology.len(),
                local("个逻辑处理器", lang)
            );
        }
        Kind::Gpu => {
            m.unit = "%".into();
            if let Some(g) = active_gpu(s, cfg, ui) {
                if let Some(v) = g.usage(cfg.monitor_options.gpu_source) {
                    m.number = format!("{v:.0}");
                    m.short = format!("{}%", m.number);
                    m.level = reading_level(v);
                } else {
                    m.reason = if g.state.ready() {
                        "Windows 暂未提供占用率".into()
                    } else {
                        g.state.reason().into()
                    };
                }
                if cfg.monitor_options.temperatures {
                    if let Some(t) = g
                        .temperature
                        .filter(|v| glint_core::plausible_temperature(*v))
                    {
                        m.aux = format!("{t:.0} °C");
                        m.aux_level = if t >= 90.0 {
                            2
                        } else if t >= 80.0 {
                            1
                        } else {
                            0
                        };
                        m.level = m.level.max(m.aux_level);
                    }
                }
                m.sub = gpu_memory_label(g, lang);
            } else {
                m.reason = "未找到可读取的显卡".into();
            }
        }
        Kind::Memory => {
            m.unit = format!("/ {} GB", memory_total(s.mem_total_gb));
            if s.mem_state.ready() {
                m.number = format!("{:.1}", s.mem_used_gb);
                m.aux = format!("{:.0}%", s.mem_percent);
                m.short = m.aux.clone();
                m.level = reading_level(s.mem_percent);
                if let (Some(u), Some(t)) = (s.mem_commit_used_gb, s.mem_commit_limit_gb) {
                    if t > 0.0 {
                        m.level = m.level.max(if u / t >= 0.9 {
                            2
                        } else if u / t >= 0.8 {
                            1
                        } else {
                            0
                        });
                    }
                }
                m.aux_level = m.level;
            } else {
                m.unit = "GB".into();
                m.reason = s.mem_state.reason().into();
            }
            m.sub = s
                .mem_cached_gb
                .map(|v| format!("{} {v:.1} GB", memory_label("缓存", lang)))
                .unwrap_or_default();
        }
        Kind::Network => {
            let down = cfg.monitor_options.download;
            m.prefix = Some(if down {
                ('↓', Role::Download)
            } else {
                ('↑', Role::Upload)
            });
            let rate = if down { s.net_down_kbps } else { s.net_up_kbps };
            let (n, u) = rate_parts(rate as f64 * 1000.0);
            m.unit = u.into();
            if s.net_state.ready() {
                m.number = n;
                m.level = rate_level(rate as f64 * 1000.0);
                m.short = format!(
                    "{} {}{}",
                    if down { "↓" } else { "↑" },
                    m.number,
                    &m.unit[..1]
                );
            } else {
                m.reason = s.net_state.reason().into();
            }
            if down && cfg.monitor_options.upload && s.net_state.ready() {
                m.aux = format!("↑ {}", format_rate(s.net_up_kbps as f64 * 1000.0));
                m.aux_level = rate_level(s.net_up_kbps as f64 * 1000.0);
            }
            let period = cfg.monitor_options.traffic_period;
            let totals = s.net_totals_by_period[period as usize].or_else(|| {
                (period == s.traffic_period)
                    .then_some(s.net_totals)
                    .flatten()
            });
            m.sub = if let Some((d, u)) = totals {
                format!(
                    "{} ↓ {} · ↑ {}",
                    local(period.label(), lang),
                    format_traffic(d),
                    format_traffic(u)
                )
            } else {
                "累计流量暂不可读".into()
            };
        }
        Kind::Disk => {
            let total = s.disks.iter().map(|d| d.total_gb).sum::<f32>();
            let used = s.disks.iter().map(|d| d.used_gb).sum::<f32>();
            if s.disk_state.ready() && total > 0.0 {
                let (used_number, used_unit) = total_parts(used as f64 * 1_073_741_824.0);
                m.number = used_number;
                m.unit = format!(
                    "{used_unit} / {}",
                    format_traffic(total as f64 * 1_073_741_824.0)
                );
                m.short = format!("{:.0}%", used / total * 100.0);
                m.level = s
                    .disks
                    .iter()
                    .map(|d| reading_level(d.used_fraction() * 100.0))
                    .max()
                    .unwrap_or(0);
            } else {
                m.reason = s.disk_state.reason().into();
                m.unit = "GB".into();
            }
            m.sub = format!("{} {}", s.disks.len(), local("个内部分区", lang));
            if cfg.monitor_options.temperatures {
                if let Some(disk) = s
                    .disks
                    .iter()
                    .filter(|d| d.temperature.is_some_and(glint_core::plausible_temperature))
                    .max_by(|a, b| {
                        a.temperature_level()
                            .cmp(&b.temperature_level())
                            .then_with(|| a.temperature.unwrap().total_cmp(&b.temperature.unwrap()))
                    })
                {
                    let t = disk.temperature.unwrap();
                    m.aux = format!("{t:.0} °C");
                    m.aux_level = disk.temperature_level();
                    m.level = m.level.max(m.aux_level);
                }
            }
        }
        Kind::Power => {
            m.unit = "W".into();
            if s.power.state.ready() {
                m.number = format!(
                    "{}{:.0}",
                    if s.power.estimated { "≈ " } else { "" },
                    s.power.watts
                );
                m.short = format!("{:.0} W", s.power.watts);
                if let Some(avg) = s.power.history.mean() {
                    m.sub = format!(
                        "{} {avg:.0} W · {} {:.0} W",
                        local("均值", lang),
                        local("峰值", lang),
                        s.power.history.max()
                    );
                }
            } else {
                m.reason = s.power.state.reason().into();
                m.sub = "仅显示实际可读的功率来源".into();
            }
            if let Some(b) = &s.battery {
                m.aux = format!(
                    "{} {:.0}%{}",
                    local("电池", lang),
                    b.percent,
                    if b.charging {
                        format!(" · {}", local("充电", lang))
                    } else {
                        String::new()
                    }
                );
            }
        }
        Kind::Frames => {
            m.unit = "FPS".into();
            if s.frames.state.ready() {
                m.number = format!("{:.0}", s.frames.fps);
                m.short = m.number.clone();
            } else {
                m.reason = s.frames.state.reason().into();
            }
            m.aux = s
                .frames
                .refresh_hz
                .map(|v| format!("{v:.0} Hz"))
                .unwrap_or_default();
            m.sub = s.frames.app.clone();
        }
    }
    if m.number == "—" {
        // Missing is not a zero-valued percentage, GB count or frame rate.
        m.unit.clear();
        m.prefix = None;
        m.level = 0;
        m.aux_level = 0;
        if k != Kind::Gpu {
            m.aux.clear();
            m.sub.clear();
        }
    }
    m
}
fn ink(level: u8, p: &ThemePalette, colors: MonitorColors) -> Color4 {
    match level {
        2 => colors.critical,
        1 => colors.warning,
        _ => p.text_primary,
    }
}
fn font(dip: f32, semibold: bool, right: bool) -> TextStyle {
    TextStyle::Sized {
        dip,
        semibold,
        align: if right {
            TextAlign::Right
        } else {
            TextAlign::Left
        },
    }
}
fn monitor_style(style: TextStyle) -> TextStyle {
    match style {
        TextStyle::Micro => font(10.5, false, false),
        TextStyle::MicroRight => font(10.5, false, true),
        TextStyle::MicroCenter => TextStyle::Sized {
            dip: 10.5,
            semibold: false,
            align: TextAlign::Center,
        },
        TextStyle::Caption => font(11.0, false, false),
        TextStyle::CaptionRight => font(11.0, false, true),
        TextStyle::CaptionCenter => TextStyle::Sized {
            dip: 11.0,
            semibold: false,
            align: TextAlign::Center,
        },
        TextStyle::Body => font(12.0, false, false),
        TextStyle::BodyRight => font(12.0, false, true),
        _ => style,
    }
}
fn measure(p: &UiPainter<'_>, s: &str, style: TextStyle) -> f32 {
    p.measure_text_width(s, monitor_style(style))
}
fn text(p: &mut UiPainter<'_>, s: &str, r: RectDip, style: TextStyle, c: Color4, a: f32) {
    if r.w > 0.0 && r.h > 0.0 {
        p.draw_text(
            s,
            r.x,
            r.y,
            r.w,
            r.h,
            monitor_style(style),
            c.with_alpha(c.a * a),
        );
    }
}
fn wrapped_height(p: &UiPainter<'_>, s: &str, style: TextStyle, width: f32) -> f32 {
    if s.is_empty() || width <= 0.0 { return 0.0; }
    if measure(p, s, style) <= width { return 14.0; }
    p.measure_wrapped_text_size(s, monitor_style(style), width).1.ceil().max(28.0)
}
fn wrapped_text(p: &mut UiPainter<'_>, s: &str, r: RectDip, style: TextStyle, c: Color4, a: f32) {
    if r.w > 0.0 && r.h > 0.0 {
        p.draw_text_wrapped(s, r.x, r.y, r.w, r.h, monitor_style(style), c.with_alpha(c.a * a));
    }
}
fn literal_text(p: &mut UiPainter<'_>, s: &str, r: RectDip, style: TextStyle, c: Color4, a: f32) {
    if r.w > 0.0 && r.h > 0.0 {
        p.draw_text_literal(
            s,
            r.x,
            r.y,
            r.w,
            r.h,
            monitor_style(style),
            c.with_alpha(c.a * a),
        );
    }
}
fn card(p: &mut UiPainter<'_>, r: RectDip, pal: &ThemePalette, hover: bool, a: f32) {
    if r.w < 1.0 || r.h < 1.0 {
        return;
    }
    let fill = if hover { pal.card_hover } else { pal.card_fill };
    p.fill_round_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        12.0_f32.min(r.h * 0.3),
        fill.with_alpha(fill.a * a),
    );
}
fn meter(p: &mut UiPainter<'_>, r: RectDip, f: f32, c: Color4, pal: &ThemePalette, a: f32) {
    if r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    p.fill_round_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        r.h * 0.5,
        pal.track.with_alpha(pal.track.a * a),
    );
    let w = r.w * f.clamp(0.0, 1.0);
    if w > 0.01 {
        p.fill_round_rect(r.x, r.y, w, r.h, r.h * 0.5, c.with_alpha(c.a * a));
    }
}
fn legend(
    p: &mut UiPainter<'_>,
    items: &[(String, Color4)],
    r: RectDip,
    pal: &ThemePalette,
    a: f32,
) {
    let mut x = r.x;
    let mut y = r.y;
    for (label, color) in items {
        let label_w = measure(p, label, TextStyle::Micro);
        let width = 12.0 + label_w;
        if x > r.x && x + width > r.x + r.w && y + 28.0 <= r.y + r.h {
            x = r.x;
            y += 14.0;
        }
        if x + 12.0 >= r.x + r.w {
            break;
        }
        p.fill_round_rect(x, y + 3.0, 8.0, 8.0, 2.0, color.with_alpha(color.a * a));
        text(
            p,
            label,
            RectDip::new(x + 12.0, y, label_w.min(r.x + r.w - x - 12.0) + 0.2, 14.0),
            TextStyle::Micro,
            pal.text_muted,
            a,
        );
        x += width + 10.0;
    }
}

fn segment_ink(color: Color4, pal: &ThemePalette) -> Color4 {
    let bg = Color4::rgba(
        color.r * color.a + pal.card_fill.r * (1.0 - color.a),
        color.g * color.a + pal.card_fill.g * (1.0 - color.a),
        color.b * color.a + pal.card_fill.b * (1.0 - color.a),
        1.0,
    );
    let dark = Color4::from_hex(0x04211c, 1.0);
    let light = Color4::from_hex(0xffffff, 1.0);
    if glint_core::theme_readability::contrast(dark, bg)
        > glint_core::theme_readability::contrast(light, bg)
    {
        dark
    } else {
        light
    }
}
fn value(
    p: &mut UiPainter<'_>,
    m: &Metric,
    r: RectDip,
    size: f32,
    pal: &ThemePalette,
    colors: MonitorColors,
    a: f32,
) {
    if r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    let style = font(size, true, false);
    let unit_size = if size < 18.0 { 10.0 } else { 11.0 };
    let unit_style = font(unit_size, false, false);
    let number_w = measure(p, &m.number, style) + 2.0;
    let unit_w = measure(p, &m.unit, unit_style);
    let prefix_w = m.prefix.map_or(0.0, |(ch, _)| {
        measure(p, &ch.to_string(), font(13.0, false, false)) + 4.0
    });
    let fit = (r.w / (prefix_w + number_w + 3.0 + unit_w).max(1.0)).min(1.0);
    // Keep the complete value and unit together; do not ellipsize half a denominator.
    p.with_scale_at(r.x, r.y, fit, |p| {
        if let Some((ch, role)) = m.prefix {
            text(
                p,
                &ch.to_string(),
                RectDip::new(0.0, (size - 13.0) * 0.4, prefix_w, r.h / fit),
                font(13.0, false, false),
                colors.role(role),
                a,
            );
        }
        text(
            p,
            &m.number,
            RectDip::new(prefix_w, 0.0, number_w, r.h / fit),
            style,
            ink(m.level, pal, colors),
            a,
        );
        text(
            p,
            &m.unit,
            RectDip::new(
                prefix_w + number_w + 3.0,
                (size - unit_size) * 0.4,
                unit_w + 1.0,
                r.h / fit,
            ),
            unit_style,
            pal.text_muted,
            a,
        );
    });
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    p: &mut UiPainter<'_>,
    area: RectDip,
    s: &MonitorSnapshot,
    pal: &ThemePalette,
    cfg: &GlintConfig,
    ui: &UiViewState,
    _glass: bool,
    light: bool,
    a: f32,
) {
    let l = page_layout(area, cfg, ui);
    let colors = MonitorColors::new(cfg, pal, light);
    let mut adjusted = *pal;
    adjusted.warning = colors.warning;
    adjusted.critical = colors.critical;
    let pal = &adjusted;
    p.push_clip(area.x, area.y, area.w, area.h);
    if !ui.monitor_leaving.is_empty() {
        let progress = ui.monitor_crossfade.value().clamp(0.0, 1.0);
        for (from, weight) in &ui.monitor_leaving {
            let previous = UiViewState {
                monitor_detail: *from,
                hovered_pt: None,
                ..ui.clone()
            };
            let previous_layout = page_layout(area, cfg, &previous);
            draw_metrics(
                p,
                &previous_layout,
                s,
                pal,
                cfg,
                &previous,
                colors,
                a * weight * (1.0 - progress),
            );
        }
        draw_metrics(p, &l, s, pal, cfg, ui, colors, a * progress);
    } else {
        draw_metrics(p, &l, s, pal, cfg, ui, colors, a);
    }
    // Keep the process table steady while only the metric area crossfades.
    if let Some(r) = l.processes {
        draw_processes(p, r, l.row_height, s, pal, ui, a);
    }
    if l.tiles.is_empty() && l.detail.is_none() && l.processes.is_none() {
        text(
            p,
            "还没有选择要显示的监控项",
            RectDip::new(area.x, area.y + area.h * 0.5 - 22.0, area.w, 22.0),
            TextStyle::CaptionCenter,
            pal.text_secondary,
            a,
        );
        text(
            p,
            "在设置中选择展开时显示的项目",
            RectDip::new(area.x, area.y + area.h * 0.5, area.w, 20.0),
            TextStyle::MicroCenter,
            pal.text_muted,
            a,
        );
    }
    p.pop_clip();
}

#[allow(clippy::too_many_arguments)]
fn draw_metrics(
    p: &mut UiPainter<'_>,
    l: &MonitorPageLayout,
    s: &MonitorSnapshot,
    pal: &ThemePalette,
    cfg: &GlintConfig,
    ui: &UiViewState,
    colors: MonitorColors,
    a: f32,
) {
    if a <= 0.001 {
        return;
    }
    if let Some((kind, r)) = l.detail {
        for (k, rail) in &l.rail {
            let active = *k == kind;
            let hover = ui.hovered_pt.is_some_and(|(x, y)| rail.contains(x, y));
            if active || hover {
                let c = if active {
                    pal.pill_fill
                } else {
                    pal.card_hover
                };
                p.fill_round_rect(rail.x, rail.y, rail.w, rail.h, 8.0, c.with_alpha(c.a * a));
            }
            if active {
                p.fill_round_rect(
                    rail.x + 4.0,
                    rail.y + rail.h * 0.26,
                    2.5,
                    rail.h * 0.48,
                    1.2,
                    colors.kind(*k).with_alpha(a),
                );
            }
            let m = metric(*k, s, cfg, ui);
            let split = (rail.w * 0.5).min(52.0);
            text(
                p,
                k.label(),
                RectDip::new(rail.x + 11.0, rail.y, split - 9.0, rail.h),
                font(11.0, false, false),
                pal.text_secondary,
                a,
            );
            text(
                p,
                &m.short,
                RectDip::new(rail.x + split, rail.y, rail.w - split - 7.0, rail.h),
                font(11.5, true, true),
                ink(m.level, pal, colors),
                a,
            );
        }
        draw_detail(
            p,
            kind,
            r,
            s,
            pal,
            cfg,
            ui,
            colors,
            l.close,
            l.processes.is_some(),
            a,
        );
    } else {
        for (k, r) in &l.tiles {
            draw_tile(p, *k, *r, s, pal, cfg, ui, colors, a);
        }
    }
}
fn draw_tile(
    p: &mut UiPainter<'_>,
    k: Kind,
    r: RectDip,
    s: &MonitorSnapshot,
    pal: &ThemePalette,
    cfg: &GlintConfig,
    ui: &UiViewState,
    c: MonitorColors,
    a: f32,
) {
    let hover = ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));
    card(p, r, pal, hover, a);
    p.push_clip(
        r.x + 1.0,
        r.y + 1.0,
        (r.w - 2.0).max(0.0),
        (r.h - 2.0).max(0.0),
    );
    let tier = TileTier::for_height(r.h);
    let big = matches!(tier, TileTier::Large | TileTier::ExtraLarge);
    let xl = tier == TileTier::ExtraLarge;
    let (pad, pad_top, pad_bottom) = tier.padding();
    let mut m = metric(k, s, cfg, ui);
    if r.w < 94.0 && matches!(k, Kind::Memory | Kind::Disk) && m.number != "—" {
        m.number = m.short.trim_end_matches('%').into();
        m.unit = "%".into();
    }
    if r.w < 116.0 && k == Kind::Power {
        if let Some(b) = &s.battery {
            m.aux = format!("{:.0}%", b.percent);
        }
    }
    let x = r.x + pad;
    let w = (r.w - pad * 2.0).max(0.0);
    let title = format!(
        "{} ›",
        local(
            if k == Kind::Network {
                if cfg.monitor_options.download {
                    "网络"
                } else {
                    "上传"
                }
            } else {
                k.label()
            },
            &cfg.language
        )
    );
    let alert_w = if m.level > 0 && w >= 72.0 { 11.0 } else { 0.0 };
    if alert_w > 0.0 {
        p.fill_circle(
            x + 3.0,
            r.y + pad_top + 7.0,
            3.0,
            ink(m.level, pal, c).with_alpha(a),
        );
    }
    let title_style = font(if xl { 12.0 } else { 11.0 }, true, false);
    let aux_style = font(if xl { 12.0 } else { 11.0 }, false, true);
    let titlew = (measure(p, &title, title_style) + 2.0).min((w - alert_w - if big { 0.0 } else { 27.0 }).max(0.0));
    let auxw = w - alert_w - titlew - 4.0;
    let heading_h = if big {
        wrapped_height(p, &title, title_style, titlew)
            .max(if auxw >= 24.0 { wrapped_height(p, &m.aux, aux_style, auxw) } else { 0.0 })
            .max(14.0)
    } else { wrapped_height(p, &title, title_style, titlew).max(20.0) };
    // Waiting/error messages use the same note slot as readable figures. They
    // are never painted over an old sparkline at the bottom of the card.
    let note = if m.reason.is_empty() { &m.sub } else { &m.reason };
    let note_h = if xl || !m.reason.is_empty() { wrapped_height(p, note, TextStyle::Micro, w) } else { 0.0 };
    let body = tile_text_layout(r, tier, heading_h, note_h);
    if big {
        // Keep the heading legible in narrow cards; secondary readings may be omitted.
        wrapped_text(
            p,
            &title,
            RectDip::new(x + alert_w, r.y + pad_top, titlew, heading_h),
            title_style,
            pal.text_secondary,
            a,
        );
        if auxw >= 24.0 {
            wrapped_text(
                p,
                &m.aux,
                RectDip::new(x + alert_w + titlew + 4.0, r.y + pad_top, auxw, heading_h),
                aux_style,
                if m.aux_level > 0 {
                    ink(m.aux_level, pal, c)
                } else if k == Kind::Network {
                    c.role(Role::Upload)
                } else {
                    pal.text_muted
                },
                a,
            );
        }
        value(
            p,
            &m,
            body.number,
            tier.number_size(),
            pal,
            c,
            a,
        );
    } else {
        let tw = titlew;
        let title_rect = RectDip::new(x + alert_w, r.y + pad_top, tw, heading_h);
        if heading_h > 20.0 { wrapped_text(p, &title, title_rect, title_style, pal.text_secondary, a); }
        else { text(p, &title, title_rect, title_style, pal.text_secondary, a); }
        let mut small = Metric {
            number: m.number.clone(),
            unit: m.unit.clone(),
            prefix: m.prefix,
            aux: String::new(),
            sub: String::new(),
            short: String::new(),
            level: m.level,
            aux_level: 0,
            reason: String::new(),
        };
        if r.w < 116.0 && matches!(k, Kind::Memory | Kind::Disk) && small.number != "—" {
            small.number = m.short.trim_end_matches('%').into();
            small.unit = "%".into();
        }
        value(
            p,
            &small,
            RectDip::new(
                x + alert_w + tw + 3.0,
                r.y + pad_top,
                w - alert_w - tw - 3.0,
                tier.number_height(),
            ),
            tier.number_size(),
            pal,
            c,
            a,
        );
    }
    wrapped_text(p, note, body.note, TextStyle::Micro, pal.text_muted, a);
    let viz = body.viz;
    let top = viz.y;
    let h = viz.h;
    match k {
        Kind::Cpu => {
            if big {
                let strip = 5.0;
                history_line(
                    p,
                    RectDip::new(x, top, w, (h - strip - 3.0).max(0.0)),
                    &s.cpu_track,
                    s.sampled_at,
                    100.0,
                    c.role_share(s.cpu_percent, Role::Cpu),
                    a,
                    false,
                );
                if h >= strip {
                    core_strip(
                        p,
                        RectDip::new(x, r.y + r.h - pad_bottom - strip, w, strip),
                        s,
                        c,
                        a,
                    );
                }
            } else if r.h < 56.0 {
                if s.cpu_state.ready() {
                    meter(
                        p,
                        RectDip::new(x, r.y + r.h - 10.0, w, 3.0),
                        s.cpu_percent / 100.0,
                        c.role_share(s.cpu_percent, Role::Cpu),
                        pal,
                        a,
                    );
                }
            } else {
                history_line(
                    p,
                    viz,
                    &s.cpu_track,
                    s.sampled_at,
                    100.0,
                    c.role_share(s.cpu_percent, Role::Cpu),
                    a,
                    false,
                );
            }
        }
        Kind::Gpu => {
            if let Some(g) = active_gpu(s, cfg, ui) {
                if r.h < 56.0 && g.state.ready() {
                    if let Some(v) = g.usage(cfg.monitor_options.gpu_source) {
                        meter(
                            p,
                            RectDip::new(x, r.y + r.h - 10.0, w, 3.0),
                            v / 100.0,
                            c.role_share(v, Role::Gpu),
                            pal,
                            a,
                        );
                    }
                } else {
                    history_line(
                        p,
                        viz,
                        g.track_for(cfg.monitor_options.gpu_source),
                        s.sampled_at,
                        100.0,
                        c.role_share(
                            g.usage(cfg.monitor_options.gpu_source).unwrap_or(0.0),
                            Role::Gpu,
                        ),
                        a,
                        false,
                    );
                }
            }
        }
        Kind::Memory => {
            // The reference overview has only the value, cache note and bottom meter.
            // Detailed figures belong in Memory details, not over the meter in a tall tile.
            if s.mem_state.ready() {
                if xl && h >= 71.0 {
                    let rows = [
                        ("已用", format_memory(s.mem_used_gb)),
                        (
                            "缓存",
                            s.mem_cached_gb
                                .map(format_memory)
                                .unwrap_or_else(|| "—".into()),
                        ),
                        (
                            "可用",
                            memory_available(s)
                                .map(format_memory)
                                .unwrap_or_else(|| "—".into()),
                        ),
                        ("已提交", commit_text(s)),
                    ];
                    for (i, (label, v)) in rows.iter().enumerate() {
                        let label = memory_label(label, &cfg.language);
                        let lw = measure(p, &label, TextStyle::Micro) + 4.0;
                        text(
                            p,
                            &label,
                            RectDip::new(x, top + i as f32 * 16.0, lw, 14.0),
                            TextStyle::Micro,
                            pal.text_muted,
                            a,
                        );
                        text(
                            p,
                            v,
                            RectDip::new(x + lw + 4.0, top + i as f32 * 16.0, w - lw - 4.0, 14.0),
                            TextStyle::MicroRight,
                            pal.text_secondary,
                            a,
                        );
                    }
                }
                let mh = if r.h < 56.0 { 3.0 } else { 6.0 };
                memory_meter(
                    p,
                    RectDip::new(x, r.y + r.h - pad_bottom - mh, w, mh),
                    s,
                    c,
                    pal,
                    a,
                );
            }
        }
        Kind::Network => {
            let max = s
                .net_down_track
                .max()
                .max(s.net_up_track.max())
                .max(64_000.0);
            if cfg.monitor_options.download {
                history_line(
                    p,
                    viz,
                    &s.net_down_track,
                    s.sampled_at,
                    max,
                    c.role(Role::Download),
                    a,
                    false,
                );
            }
            if cfg.monitor_options.upload {
                history_line(
                    p,
                    viz,
                    &s.net_up_track,
                    s.sampled_at,
                    max,
                    c.role(Role::Upload),
                    a,
                    false,
                );
            }
        }
        Kind::Disk => {
            if s.disk_state.ready() {
                if xl && h >= s.disks.len() as f32 * 18.0 && s.disks.len() <= 5 {
                    for (i, d) in s.disks.iter().enumerate() {
                        let y = top + i as f32 * 18.0;
                        let figures = if w >= 190.0 {
                            format!(
                                "{} / {}",
                                format_traffic(d.used_gb as f64 * 1_073_741_824.0),
                                format_traffic(d.total_gb as f64 * 1_073_741_824.0)
                            )
                        } else {
                            format!("{:.0}%", d.used_fraction() * 100.0)
                        };
                        let fw = measure(p, &figures, TextStyle::MicroRight) + 1.0;
                        text(
                            p,
                            &d.mount,
                            RectDip::new(x, y, 22.0, 16.0),
                            TextStyle::Micro,
                            pal.text_muted,
                            a,
                        );
                        meter(
                            p,
                            RectDip::new(x + 26.0, y + 5.0, (w - 34.0 - fw).max(0.0), 6.0),
                            d.used_fraction(),
                            c.role_share(d.used_fraction() * 100.0, Role::Storage),
                            pal,
                            a,
                        );
                        text(
                            p,
                            &figures,
                            RectDip::new(x + w - fw, y, fw, 16.0),
                            TextStyle::MicroRight,
                            pal.text_secondary,
                            a,
                        );
                    }
                } else if big && !xl && !s.disks.is_empty() && s.disks.len() <= 4 {
                    let segment = (w - 8.0 * (s.disks.len() - 1) as f32) / s.disks.len() as f32;
                    for (i, d) in s.disks.iter().enumerate() {
                        let x = x + i as f32 * (segment + 8.0);
                        let y = r.y + r.h - pad_bottom - 12.0;
                        text(
                            p,
                            d.mount.trim_end_matches(':'),
                            RectDip::new(x, y, 10.0, 12.0),
                            font(9.5, false, false),
                            pal.text_muted,
                            a,
                        );
                        meter(
                            p,
                            RectDip::new(x + 14.0, y + 4.0, segment - 14.0, 4.0),
                            d.used_fraction(),
                            c.role_share(d.used_fraction() * 100.0, Role::Storage),
                            pal,
                            a,
                        );
                    }
                } else {
                    let total = s.disks.iter().map(|d| d.total_gb).sum::<f32>();
                    let used = s.disks.iter().map(|d| d.used_gb).sum::<f32>();
                    meter(
                        p,
                        RectDip::new(x, r.y + r.h - 14.0, w, 6.0),
                        if total > 0.0 { used / total } else { 0.0 },
                        c.role_share(
                            if total > 0.0 {
                                used / total * 100.0
                            } else {
                                0.0
                            },
                            Role::Storage,
                        ),
                        pal,
                        a,
                    );
                }
            }
        }
        Kind::Power => {
            history_line(
                p,
                viz,
                &s.power.history,
                s.sampled_at,
                s.power.history.max().max(20.0) * 1.15,
                c.role(Role::Power),
                a,
                false,
            );
        }
        Kind::Frames => {
            history_line(
                p,
                viz,
                &s.frames.history,
                s.sampled_at,
                s.frames
                    .history
                    .max()
                    .max(s.frames.refresh_hz.unwrap_or(60.0)),
                c.role(Role::Frames),
                a,
                false,
            );
        }
    }
    p.pop_clip();
    if hover && !m.reason.is_empty() {
        tooltip(p, &m.reason, r, ui.hovered_pt.unwrap(), pal, a);
    }
}
fn core_strip(p: &mut UiPainter<'_>, r: RectDip, s: &MonitorSnapshot, c: MonitorColors, a: f32) {
    let n = s.cpu_topology.len();
    if n == 0 || r.w <= 0.0 {
        return;
    }
    let groups = s
        .cpu_topology
        .windows(2)
        .filter(|v| v[0].group != v[1].group)
        .count();
    let gap = 1.5_f32.min(r.w / n as f32 * 0.2);
    let extra = 3.0_f32.min(r.w / n as f32 * 0.5);
    let w = ((r.w - gap * (n - 1) as f32 - extra * groups as f32) / n as f32).max(0.2);
    let mut x = r.x;
    let mut prev = None;
    for core in &s.cpu_topology {
        if prev.is_some_and(|g| g != core.group) {
            x += extra;
        }
        let role = if core.tier == CoreTier::Efficiency {
            Role::Efficiency
        } else {
            Role::Cpu
        };
        let col = c.role_share(core.usage_percent.unwrap_or(0.0), role);
        let opacity = core
            .usage_percent
            .map(|v| 0.15 + v / 100.0 * 0.85)
            .unwrap_or(0.06);
        p.fill_round_rect(x, r.y, w, r.h, 1.0, col.with_alpha(opacity * a));
        x += w + gap;
        prev = Some(core.group);
    }
}
fn memory_meter(
    p: &mut UiPainter<'_>,
    r: RectDip,
    s: &MonitorSnapshot,
    c: MonitorColors,
    pal: &ThemePalette,
    a: f32,
) {
    let Some([used, cached, _]) =
        glint_core::physical_memory_parts(s.mem_total_gb, s.mem_used_gb, s.mem_cached_gb)
    else {
        return;
    };
    let col = c.role_share(s.mem_percent, Role::Memory);
    meter(
        p,
        r,
        (used + cached) / s.mem_total_gb,
        col.with_alpha(0.38),
        pal,
        a,
    );
    if used > 0.0 {
        p.fill_round_rect(
            r.x,
            r.y,
            r.w * used / s.mem_total_gb,
            r.h,
            r.h * 0.5,
            col.with_alpha(a),
        );
    }
}
fn memory_available(s: &MonitorSnapshot) -> Option<f32> {
    s.mem_state
        .ready()
        .then(|| glint_core::physical_memory_parts(s.mem_total_gb, s.mem_used_gb, s.mem_cached_gb))
        .flatten()
        .map(|v| v[1] + v[2])
}
fn gpu_memory_label(g: &GpuAdapterSample, locale: &str) -> String {
    let shared = local("共享显存", locale);
    let dedicated = local("专用显存", locale);
    if g.kind == glint_core::GpuKind::Integrated {
        match (g.shared_used_gb, g.shared_total_gb) {
            (Some(u), Some(t)) => format!("{shared} {u:.1} / {t:.1} GB"),
            (Some(u), None) => format!("{shared} {u:.1} GB"),
            _ => format!("{shared} —"),
        }
    } else if g.vram_available {
        format!(
            "{dedicated} {:.1} / {:.1} GB",
            g.vram_used_gb, g.vram_total_gb
        )
    } else {
        format!("{dedicated} —")
    }
}
fn memory_segment_colors(s: &MonitorSnapshot, c: MonitorColors, pal: &ThemePalette) -> [Color4; 3] {
    let used = c.role_share(s.mem_percent, Role::Memory);
    [used, used.with_alpha(0.42), pal.track]
}
fn memory_segments(
    p: &mut UiPainter<'_>,
    r: RectDip,
    s: &MonitorSnapshot,
    c: MonitorColors,
    pal: &ThemePalette,
    ui: &UiViewState,
    a: f32,
) {
    let Some(parts) =
        glint_core::physical_memory_parts(s.mem_total_gb, s.mem_used_gb, s.mem_cached_gb)
    else {
        return;
    };
    let colors = memory_segment_colors(s, c, pal);
    let labels = ["已用", "缓存", "空闲"];
    let width = (r.w - 4.0).max(0.0);
    let mut x = r.x;
    for (i, v) in parts.into_iter().enumerate() {
        let w = width * v / s.mem_total_gb;
        if w >= 0.5 {
            p.fill_round_rect(x, r.y, w, r.h, 4.0, colors[i].with_alpha(colors[i].a * a));
            let label = format!("{} {:.1} GB", memory_label(labels[i], p.locale()), v);
            if measure(p, &label, font(11.0, true, false)) + 14.0 <= w {
                text(
                    p,
                    &label,
                    RectDip::new(x + 7.0, r.y, w - 14.0, r.h),
                    font(11.0, true, false),
                    if i == 2 {
                        pal.text_secondary
                    } else {
                        segment_ink(colors[i], pal)
                    },
                    a,
                );
            }
            if ui
                .hovered_pt
                .is_some_and(|(px, py)| RectDip::new(x, r.y, w, r.h).contains(px, py))
            {
                let suffix = if i == 1 {
                    format!(" · {}", local("可按需回收", p.locale()))
                } else {
                    String::new()
                };
                tooltip(
                    p,
                    &format!("{label} · {:.0}%{suffix}", v / s.mem_total_gb * 100.0),
                    RectDip::new(r.x, r.y - 24.0, r.w, r.h + 24.0),
                    ui.hovered_pt.unwrap(),
                    pal,
                    a,
                );
            }
        }
        x += w + 2.0;
    }
}
fn commit_text(s: &MonitorSnapshot) -> String {
    match (s.mem_commit_used_gb, s.mem_commit_limit_gb) {
        (Some(u), Some(t)) => format!("{u:.1} / {} GB", memory_total(t)),
        _ => "—".into(),
    }
}

fn gpu_buttons(card: RectDip, count: usize) -> Vec<RectDip> {
    if count < 2 {
        return Vec::new();
    }
    if gpu_inline(card, count) {
        let width = if card.w >= 440.0 && count == 2 {
            100.0
        } else {
            64.0
        };
        let total = width * count as f32 + 2.0 * (count - 1) as f32;
        return (0..count)
            .map(|i| {
                RectDip::new(
                    card.x + card.w - 38.0 - total + i as f32 * (width + 2.0),
                    card.y + 8.0,
                    width,
                    20.0,
                )
            })
            .collect();
    }
    let available = (card.w - 24.0).max(0.0);
    let cols = ((available / 72.0).floor() as usize).clamp(1, count);
    let w = available / cols as f32;
    (0..count)
        .map(|i| {
            RectDip::new(
                card.x + 12.0 + (i % cols) as f32 * w,
                card.y + 30.0 + (i / cols) as f32 * 22.0,
                w - 2.0,
                20.0,
            )
        })
        .collect()
}
fn gpu_inline(card: RectDip, count: usize) -> bool {
    (2..=3).contains(&count) && card.w >= 300.0
}
fn engine_name(name: &str, locale: &str) -> String {
    if !locale.starts_with("en") {
        match name {
            "Copy" => "复制",
            "Compute" => "计算",
            "VideoDecode" => "视频解码",
            "VideoEncode" => "视频编码",
            "VideoProcessing" => "视频处理",
            _ => name,
        }
        .into()
    } else {
        name.into()
    }
}
struct GpuDetailChart {
    rect: RectDip,
    footer_h: f32,
    engine_count: usize,
}
fn gpu_detail_chart(card: RectDip, buttons: &[RectDip], gpu: &GpuAdapterSample) -> GpuDetailChart {
    let inner = detail_inner(card);
    let offset = buttons.last().map(|b| (b.y + b.h - inner.y + 4.0).max(0.0)).unwrap_or(0.0);
    let engine_count = if card.h >= 190.0 { 6 } else { 4 };
    let rows = if card.h >= 150.0 { gpu.engines.len().min(engine_count).div_ceil(2) } else { 0 };
    let footer_h = 18.0 + if rows > 0 { 6.0 + rows as f32 * 14.0 + (rows - 1) as f32 * 3.0 } else { 0.0 };
    GpuDetailChart {
        rect: RectDip::new(inner.x, inner.y + offset, inner.w, (inner.h - offset - footer_h - 6.0).max(12.0)),
        footer_h, engine_count,
    }
}
fn detail_chart_rect(k: Kind, card: RectDip, s: &MonitorSnapshot, cfg: &GlintConfig, ui: &UiViewState) -> Option<RectDip> {
    let inner = detail_inner(card);
    let extra = match k {
        Kind::Cpu => if card.h >= 150.0 { 64.0 } else { 0.0 },
        Kind::Gpu => return active_gpu(s, cfg, ui).map(|g| gpu_detail_chart(card, &gpu_buttons(card, s.gpus.len()), g).rect),
        Kind::Network | Kind::Frames => 20.0,
        Kind::Power => {
            let parts = card.h >= 150.0 && s.power.parts.iter().any(|p| glint_core::plausible_watts(p.watts) && p.watts > 0.0);
            (if parts { 34.0 } else { 0.0 }) + if s.battery.is_some() { 20.0 } else { 0.0 }
        }
        Kind::Memory | Kind::Disk => return None,
    };
    Some(RectDip::new(inner.x, inner.y, inner.w, (inner.h - extra).max(if k == Kind::Cpu { 22.0 } else { 16.0 })))
}

/// Used by the native cursor and visual fixtures; drawing uses these same chart bounds.
pub fn chart_hover_bounds(area: RectDip, s: &MonitorSnapshot, cfg: &GlintConfig, ui: &UiViewState) -> Option<RectDip> {
    let (kind, card) = page_layout(area, cfg, ui).detail?;
    if metric(kind, s, cfg, ui).number == "—" && kind != Kind::Gpu { return None; }
    let r = detail_chart_rect(kind, card, s, cfg, ui)?;
    (r.w > 0.0 && r.h > 0.0).then(|| chart_geometry(r, ChartOptions::for_kind(kind, cfg, s)).plot)
}

#[allow(clippy::too_many_arguments)]
fn draw_detail(
    p: &mut UiPainter<'_>,
    k: Kind,
    r: RectDip,
    s: &MonitorSnapshot,
    pal: &ThemePalette,
    cfg: &GlintConfig,
    ui: &UiViewState,
    c: MonitorColors,
    close: Option<RectDip>,
    processes_visible: bool,
    a: f32,
) {
    card(p, r, pal, false, a);
    p.push_clip(
        r.x + 1.0,
        r.y + 1.0,
        (r.w - 2.0).max(0.0),
        (r.h - 2.0).max(0.0),
    );
    let m = metric(k, s, cfg, ui);
    let buttons = if k == Kind::Gpu {
        gpu_buttons(r, s.gpus.len())
    } else {
        Vec::new()
    };
    let picker_width = if k == Kind::Gpu && gpu_inline(r, s.gpus.len()) {
        buttons.last().unwrap().x + buttons.last().unwrap().w - buttons[0].x + 6.0
    } else {
        0.0
    };
    let header_w = r.w - 24.0 - if close.is_some() { 22.0 } else { 0.0 } - picker_width;
    let heading = local(k.label(), &cfg.language);
    let heading_w = (measure(p, &heading, font(12.0, true, false)) + 2.0).min(header_w.max(0.0));
    text(
        p,
        &heading,
        RectDip::new(r.x + 12.0, r.y + 8.0, heading_w, 22.0),
        font(12.0, true, false),
        pal.text_secondary,
        a,
    );
    let nw = (measure(p, &m.number, font(18.0, true, false))
        + measure(p, &m.unit, font(11.0, false, false))
        + if m.prefix.is_some() { 18.0 } else { 0.0 }
        + 6.0)
        .min((header_w - heading_w - 7.0).max(0.0));
    let number_x = r.x + 12.0 + heading_w + 7.0;
    value(
        p,
        &m,
        RectDip::new(number_x, r.y + 8.0, nw, 22.0),
        18.0,
        pal,
        c,
        a,
    );
    let meta = match k {
        Kind::Cpu => format!(
            "{}{}{}",
            s.cpu_frequency_mhz
                .map(|v| format!("{:.2} GHz · ", v / 1000.0))
                .unwrap_or_default(),
            if m.aux.is_empty() {
                String::new()
            } else {
                format!("{} · ", m.aux)
            },
            local("过去 60 秒", &cfg.language)
        ),
        Kind::Gpu => {
            let source = active_gpu(s, cfg, ui)
                .map(|g| local(g.source_for(cfg.monitor_options.gpu_source), &cfg.language))
                .unwrap_or_default();
            format!(
                "{}{}",
                if m.aux.is_empty() {
                    String::new()
                } else {
                    format!("{} · ", m.aux)
                },
                source
            )
        }
        Kind::Disk => m.sub.clone(),
        Kind::Memory => {
            if m.aux.is_empty() {
                String::new()
            } else {
                format!("{} {}", memory_label("已用", &cfg.language), m.aux)
            }
        }
        Kind::Power => {
            if !s.power.state.ready() {
                String::new()
            } else if s.power.estimated {
                local("估算 · 可读部件", &cfg.language)
            } else {
                local(
                    if s.power.source == glint_core::PowerSource::Battery {
                        "实测 · 本机电池放电"
                    } else {
                        "实测 · 整机功率计"
                    },
                    &cfg.language,
                )
            }
        }
        Kind::Frames => format!(
            "{}{}",
            s.frames.app,
            if m.aux.is_empty() {
                String::new()
            } else {
                format!(" · {}", m.aux)
            }
        ),
        _ => m.aux.clone(),
    };
    text(
        p,
        &meta,
        RectDip::new(
            number_x + nw + 7.0,
            r.y + 8.0,
            header_w - heading_w - nw - 14.0,
            22.0,
        ),
        font(11.0, false, false),
        if m.aux_level > 0 {
            ink(m.aux_level, pal, c)
        } else {
            pal.text_muted
        },
        a,
    );
    if let Some(close) = close {
        if ui.hovered_pt.is_some_and(|(x, y)| close.contains(x, y)) {
            p.fill_round_rect(
                close.x,
                close.y,
                close.w,
                close.h,
                6.0,
                pal.pill_fill.with_alpha(pal.pill_fill.a * a),
            );
        }
        p.draw_icon(
            IconKind::Close,
            close.x + 4.0,
            close.y + 4.0,
            12.0,
            pal.text_muted.with_alpha(a),
        );
    }
    let inner = detail_inner(r);
    if m.number == "—" && k != Kind::Gpu {
        text(
            p,
            &m.reason,
            RectDip::new(
                inner.x,
                inner.y + (inner.h * 0.5 - 10.0).max(0.0),
                inner.w,
                20.0,
            ),
            TextStyle::CaptionCenter,
            pal.text_muted,
            a,
        );
        p.pop_clip();
        return;
    }
    match k {
        Kind::Cpu => {
            let extra = if r.h >= 150.0 { 64.0 } else { 0.0 };
            let chart = detail_chart_rect(k, r, s, cfg, ui).unwrap();
            draw_chart(
                p,
                chart,
                &s.cpu_track,
                s.sampled_at,
                100.0,
                c.role_share(s.cpu_percent, Role::Cpu),
                None,
                ChartOptions::default(),
                pal,
                ui,
                a,
                |v| format!("{v:.0}%"),
            );
            if extra > 0.0 {
                draw_cores(
                    p,
                    RectDip::new(inner.x, r.y + r.h - 48.0, inner.w, 38.0),
                    s,
                    cfg,
                    ui,
                    c,
                    pal,
                    a,
                );
                let mut groups = Vec::new();
                for (tier, label, role) in [
                    (CoreTier::Performance, "性能核", Role::Cpu),
                    (CoreTier::Efficiency, "能效核", Role::Efficiency),
                ] {
                    let count = s
                        .cpu_topology
                        .iter()
                        .filter(|core| core.tier == tier)
                        .count();
                    if count > 0 {
                        groups.push((
                            format!("{} {count}", local(label, &cfg.language)),
                            c.role(role),
                        ));
                    }
                }
                let legend_r = RectDip::new(inner.x, r.y + r.h - 67.0, inner.w, 14.0);
                if groups.is_empty() {
                    text(
                        p,
                        "各逻辑处理器",
                        legend_r,
                        TextStyle::Micro,
                        pal.text_muted,
                        a,
                    );
                } else {
                    let label = local("各核心", &cfg.language);
                    let label_w = measure(p, &label, TextStyle::Micro) + 10.0;
                    text(p, &label, legend_r, TextStyle::Micro, pal.text_muted, a);
                    legend(
                        p,
                        &groups,
                        RectDip::new(
                            legend_r.x + label_w,
                            legend_r.y,
                            legend_r.w - label_w,
                            legend_r.h,
                        ),
                        pal,
                        a,
                    );
                }
            }
        }
        Kind::Gpu => {
            let active = active_gpu(s, cfg, ui);
            for (i, (g, b)) in s.gpus.iter().zip(&buttons).enumerate() {
                let on = active.is_some_and(|a| a.key == g.key);
                let fill = if on { pal.pill_fill } else { pal.track };
                p.fill_round_rect(b.x, b.y, b.w, b.h, 6.0, fill.with_alpha(fill.a * a));
                let full = format!("{} {}", local(g.kind.label(), &cfg.language), g.short_name);
                let label = if measure(p, &full, TextStyle::MicroCenter) + 8.0 > b.w {
                    if s.gpus.iter().filter(|x| x.name == g.name).count() > 1 {
                        format!("GPU {}", i + 1)
                    } else {
                        local(g.kind.label(), &cfg.language)
                    }
                } else {
                    full
                };
                literal_text(
                    p,
                    &label,
                    *b,
                    TextStyle::MicroCenter,
                    if on { pal.text_primary } else { pal.text_muted },
                    a,
                );
            }
            if let Some(g) = active {
                let geometry = gpu_detail_chart(r, &buttons, g);
                let engine_count = geometry.engine_count;
                let footer_h = geometry.footer_h;
                let extra = footer_h + 6.0;
                let chart = geometry.rect;
                draw_chart(
                    p,
                    chart,
                    g.track_for(cfg.monitor_options.gpu_source),
                    s.sampled_at,
                    100.0,
                    c.role_share(
                        g.usage(cfg.monitor_options.gpu_source).unwrap_or(0.0),
                        Role::Gpu,
                    ),
                    None,
                    ChartOptions::default(),
                    pal,
                    ui,
                    a,
                    |v| format!("{v:.0}%"),
                );
                if extra > 0.0 {
                    let y = inner.y + inner.h - footer_h;
                    let (used, total) = if g.kind == glint_core::GpuKind::Integrated {
                        (g.shared_used_gb, g.shared_total_gb)
                    } else {
                        (
                            g.vram_available.then_some(g.vram_used_gb),
                            Some(g.vram_total_gb),
                        )
                    };
                    let v = match (used, total) {
                        (Some(u), Some(t)) => format!("{u:.1} / {} GB", memory_total(t)),
                        (Some(u), None) => format!("{u:.1} GB"),
                        _ => "—".into(),
                    };
                    text(
                        p,
                        &local(
                            if g.kind == glint_core::GpuKind::Integrated {
                                "共享显存"
                            } else {
                                "显存"
                            },
                            &cfg.language,
                        ),
                        RectDip::new(inner.x, y, 52.0, 18.0),
                        TextStyle::Micro,
                        pal.text_secondary,
                        a,
                    );
                    text(
                        p,
                        &v,
                        RectDip::new(inner.x + inner.w - 90.0, y, 90.0, 18.0),
                        TextStyle::MicroRight,
                        pal.text_secondary,
                        a,
                    );
                    if let (Some(u), Some(t)) = (used, total) {
                        if t > 0.0 {
                            meter(
                                p,
                                RectDip::new(inner.x + 58.0, y + 6.0, inner.w - 154.0, 6.0),
                                u / t,
                                c.role_share(u / t * 100.0, Role::Gpu),
                                pal,
                                a,
                            );
                        }
                    }
                    for (i, e) in g
                        .engines
                        .iter()
                        .take(if r.h >= 150.0 { engine_count } else { 0 })
                        .enumerate()
                    {
                        let half = (inner.w - 14.0) * 0.5;
                        let er = RectDip::new(
                            inner.x + (i % 2) as f32 * (half + 14.0),
                            y + 24.0 + (i / 2) as f32 * 17.0,
                            half,
                            14.0,
                        );
                        text(
                            p,
                            &engine_name(&e.name, &cfg.language),
                            RectDip::new(er.x, er.y, 50.0_f32.min(er.w * 0.45), 14.0),
                            TextStyle::Micro,
                            pal.text_muted,
                            a,
                        );
                        text(
                            p,
                            &format!("{:.0}%", e.percent),
                            RectDip::new(er.x + er.w - 28.0, er.y, 28.0, 14.0),
                            TextStyle::MicroRight,
                            pal.text_secondary,
                            a,
                        );
                        if er.w >= 110.0 {
                            meter(
                                p,
                                RectDip::new(er.x + 53.0, er.y + 5.0, er.w - 85.0, 4.0),
                                e.percent / 100.0,
                                c.role_share(e.percent, Role::Gpu),
                                pal,
                                a,
                            );
                        }
                    }
                }
                if !m.reason.is_empty() {
                    text(
                        p,
                        &m.reason,
                        RectDip::new(chart.x, chart.y, (chart.w - 36.0).max(0.0), chart.h),
                        TextStyle::CaptionCenter,
                        pal.text_muted,
                        a,
                    );
                }
            } else {
                text(
                    p,
                    &m.reason,
                    inner,
                    TextStyle::CaptionCenter,
                    pal.text_muted,
                    a,
                );
            }
        }
        Kind::Memory => {
            let layout = memory_detail_layout(r);
            memory_segments(p, layout.segments, s, c, pal, ui, a);
            if let Some(rect) = layout.legend {
                let colors = memory_segment_colors(s, c, pal);
                let reclaimable = if cfg.language.starts_with("en") {
                    "Cached (reclaimable)"
                } else {
                    "缓存（应用需要时会让出）"
                };
                legend(
                    p,
                    &[
                        (memory_label("已用", &cfg.language), colors[0]),
                        (reclaimable.into(), colors[1]),
                        (memory_label("空闲", &cfg.language), colors[2]),
                    ],
                    rect,
                    pal,
                    a,
                );
            }
            if let Some(rect) = layout.commit {
                let label = memory_label("已提交", &cfg.language);
                let label_w = measure(p, &label, TextStyle::Micro).max(52.0);
                let figure_w = measure(p, &commit_text(s), TextStyle::MicroRight).max(100.0);
                text(
                    p,
                    &label,
                    RectDip::new(rect.x, rect.y, label_w, rect.h),
                    TextStyle::Micro,
                    pal.text_muted,
                    a,
                );
                let level = s
                    .mem_commit_used_gb
                    .zip(s.mem_commit_limit_gb)
                    .filter(|(_, t)| *t > 0.0)
                    .map_or(0, |(u, t)| {
                        if u / t >= 0.9 {
                            2
                        } else if u / t >= 0.8 {
                            1
                        } else {
                            0
                        }
                    });
                let col = if level > 0 {
                    ink(level, pal, c)
                } else {
                    pal.text_secondary
                };
                text(
                    p,
                    &commit_text(s),
                    RectDip::new(rect.x + rect.w - figure_w, rect.y, figure_w, rect.h),
                    TextStyle::MicroRight,
                    col,
                    a,
                );
                if let (Some(u), Some(t)) = (s.mem_commit_used_gb, s.mem_commit_limit_gb) {
                    if t > 0.0 {
                        meter(
                            p,
                            RectDip::new(
                                rect.x + label_w + 6.0,
                                rect.y + 6.0,
                                rect.w - label_w - figure_w - 12.0,
                                6.0,
                            ),
                            u / t,
                            col,
                            pal,
                            a,
                        );
                    }
                }
                if ui.hovered_pt.is_some_and(|(x, y)| rect.contains(x, y)) {
                    tooltip(
                        p,
                        "已提交：系统答应给各程序的内存，上限是物理内存加页面文件",
                        inner,
                        ui.hovered_pt.unwrap(),
                        pal,
                        a,
                    );
                }
            }
            if let Some(rect) = layout.hint {
                if processes_visible && ui.process_sort == ProcessSort::Memory {
                    text(
                        p,
                        "进程列表已按内存排序",
                        rect,
                        TextStyle::Micro,
                        pal.text_muted,
                        a,
                    );
                } else {
                    let available = memory_available(s)
                        .map(format_memory)
                        .unwrap_or_else(|| "—".into());
                    text(
                        p,
                        &format!("{} {available}", memory_label("可用", &cfg.language)),
                        rect,
                        TextStyle::Micro,
                        pal.text_muted,
                        a,
                    );
                }
            }
        }
        Kind::Network => {
            let chart = detail_chart_rect(k, r, s, cfg, ui).unwrap();
            let max = s
                .net_down_track
                .max()
                .max(s.net_up_track.max())
                .max(64_000.0);
            let primary = if cfg.monitor_options.download {
                &s.net_down_track
            } else {
                &s.net_up_track
            };
            draw_chart(
                p,
                chart,
                primary,
                s.sampled_at,
                max,
                if cfg.monitor_options.download {
                    c.role(Role::Download)
                } else {
                    c.role(Role::Upload)
                },
                (cfg.monitor_options.download && cfg.monitor_options.upload)
                    .then_some((&s.net_up_track, c.role(Role::Upload))),
                ChartOptions::network(!cfg.monitor_options.download),
                pal,
                ui,
                a,
                |v| format_rate(v as f64),
            );
            let mut x = inner.x;
            let y = inner.y + inner.h - 14.0;
            for (on, label, role) in [
                (cfg.monitor_options.download, "下载", Role::Download),
                (cfg.monitor_options.upload, "上传", Role::Upload),
            ] {
                if on {
                    let label = local(label, &cfg.language);
                    let width = measure(p, &label, TextStyle::Micro);
                    p.draw_line(
                        x,
                        y + 7.0,
                        x + 10.0,
                        y + 7.0,
                        2.0,
                        c.role(role).with_alpha(a),
                    );
                    text(
                        p,
                        &label,
                        RectDip::new(x + 14.0, y, width + 0.5, 14.0),
                        TextStyle::Micro,
                        pal.text_muted,
                        a,
                    );
                    x += width + 24.0;
                }
            }
            text(
                p,
                &m.sub,
                RectDip::new(x, y, inner.x + inner.w - x, 14.0),
                TextStyle::MicroRight,
                pal.text_muted,
                a,
            );
        }
        Kind::Disk => {
            let layout = disk_detail_layout(r, s.disks.len());
            let off = ui
                .monitor_disk_scroll
                .min(s.disks.len().saturating_sub(layout.capacity));
            for (d, row) in s
                .disks
                .iter()
                .skip(off)
                .zip(disk_row_rects(&layout, s.disks.len()))
            {
                let [label, bar, figures, temp] =
                    disk_columns(row, cfg.monitor_options.temperatures);
                let frac = d.used_fraction();
                literal_text(
                    p,
                    &if label.w >= 55.0 {
                        format!("{} {}", d.mount, d.name)
                    } else {
                        d.mount.clone()
                    },
                    label,
                    font(11.0, false, false),
                    pal.text_secondary,
                    a,
                );
                let used = format_traffic(d.used_gb as f64 * 1_073_741_824.0);
                let tail = format!(" / {}", format_traffic(d.total_gb as f64 * 1_073_741_824.0));
                let used_w = measure(p, &used, font(11.0, true, false));
                let tail_w = measure(p, &tail, font(11.0, false, false));
                if used_w + tail_w + 1.0 <= figures.w {
                    let x = figures.x + figures.w - used_w - tail_w;
                    text(
                        p,
                        &used,
                        RectDip::new(x, figures.y, used_w + 0.5, figures.h),
                        font(11.0, true, false),
                        ink(reading_level(frac * 100.0), pal, c),
                        a,
                    );
                    text(
                        p,
                        &tail,
                        RectDip::new(x + used_w, figures.y, tail_w + 0.5, figures.h),
                        font(11.0, false, false),
                        pal.text_muted,
                        a,
                    );
                } else {
                    text(
                        p,
                        &format!("{:.0}%", frac * 100.0),
                        figures,
                        font(11.0, true, true),
                        ink(reading_level(frac * 100.0), pal, c),
                        a,
                    );
                    if ui.hovered_pt.is_some_and(|(x, y)| figures.contains(x, y)) {
                        tooltip(
                            p,
                            &format!("{used}{tail}"),
                            inner,
                            ui.hovered_pt.unwrap(),
                            pal,
                            a,
                        );
                    }
                }
                meter(
                    p,
                    bar,
                    frac,
                    c.role_share(frac * 100.0, Role::Storage),
                    pal,
                    a,
                );
                text(
                    p,
                    &d.temperature
                        .filter(|t| {
                            cfg.monitor_options.temperatures
                                && glint_core::plausible_temperature(*t)
                        })
                        .map(|v| format!("{v:.0} °C"))
                        .unwrap_or_else(|| "—".into()),
                    temp,
                    font(11.0, false, true),
                    if cfg.monitor_options.temperatures
                        && d.temperature.is_some()
                        && d.temperature_level() > 0
                    {
                        ink(d.temperature_level(), pal, c)
                    } else {
                        pal.text_muted
                    },
                    a,
                );
            }
            if let Some(hint) = layout.hint {
                text(
                    p,
                    "滚动查看更多分区",
                    hint,
                    font(9.5, false, true),
                    pal.text_muted,
                    a,
                );
            }
        }
        Kind::Power => {
            let mut parts: Vec<_> = s
                .power
                .parts
                .iter()
                .filter(|part| glint_core::plausible_watts(part.watts) && part.watts > 0.0)
                .map(|part| {
                    (
                        local(&part.name, &cfg.language),
                        part.watts,
                        match part.key.as_str() {
                            "cpu" => c.role(Role::Cpu),
                            "gpu" => c.role(Role::Gpu),
                            "memory" => c.role(Role::Memory),
                            _ => pal.text_muted,
                        },
                    )
                })
                .collect();
            let known_watts: f32 = parts.iter().map(|(_, watts, _)| *watts).sum();
            // Only a measured whole-machine total can have a measured remainder.
            // A sum of known components must not grow an invented "other" estimate.
            if !s.power.estimated && known_watts > 0.0 && s.power.watts - known_watts > 0.5 {
                parts.push((
                    local("其他", &cfg.language),
                    s.power.watts - known_watts,
                    pal.text_muted,
                ));
            }
            let show_parts = r.h >= 150.0 && !parts.is_empty();
            let parts_h = if show_parts { 28.0 } else { 0.0 };
            let battery_h = if s.battery.is_some() { 20.0 } else { 0.0 };
            let chart = detail_chart_rect(k, r, s, cfg, ui).unwrap();
            draw_chart(
                p,
                chart,
                &s.power.history,
                s.sampled_at,
                s.power.history.max().max(20.0) * 1.15,
                c.role(Role::Power),
                None,
                ChartOptions {
                    gutter: 62.0,
                    average: s.power.history.mean(),
                    tooltip_format: Some(|v| format!("{v:.1} W")),
                    ..Default::default()
                },
                pal,
                ui,
                a,
                |v| format!("{v:.0} W"),
            );
            if show_parts {
                let y = inner.y + inner.h - parts_h - battery_h;
                let total: f32 = parts.iter().map(|(_, watts, _)| *watts).sum();
                let available_w = (inner.w - (parts.len() - 1) as f32 * 2.0).max(0.0);
                let mut x = inner.x;
                for (name, watts, color) in &parts {
                    let w = available_w * *watts / total;
                    p.fill_round_rect(x, y, w, 8.0, 4.0, color.with_alpha(color.a * a));
                    if ui
                        .hovered_pt
                        .is_some_and(|(px, py)| RectDip::new(x, y, w, 8.0).contains(px, py))
                    {
                        tooltip(
                            p,
                            &format!("{name} {watts:.1} W"),
                            inner,
                            ui.hovered_pt.unwrap(),
                            pal,
                            a,
                        );
                    }
                    x += w + 2.0;
                }
                let labels: Vec<_> = parts
                    .iter()
                    .map(|(name, watts, color)| (format!("{name} {watts:.0} W"), *color))
                    .collect();
                legend(
                    p,
                    &labels,
                    RectDip::new(inner.x, y + 14.0, inner.w, 14.0),
                    pal,
                    a,
                );
            }
            if let Some(b) = &s.battery {
                let remaining = b
                    .remaining_minutes
                    .map(|v| {
                        if cfg.language == "en-US" {
                            format!(" · ~{} h {} min", v / 60, v % 60)
                        } else {
                            format!(" · 约 {} 小时 {} 分", v / 60, v % 60)
                        }
                    })
                    .unwrap_or_default();
                text(
                    p,
                    &format!(
                        "{} {:.0}% · {}{remaining}",
                        local("本机电池", &cfg.language),
                        b.percent,
                        local(
                            if b.charging {
                                "正在充电"
                            } else if b.on_ac {
                                "已接电源"
                            } else {
                                "正在放电"
                            },
                            &cfg.language
                        )
                    ),
                    RectDip::new(inner.x, inner.y + inner.h - 14.0, inner.w, 14.0),
                    TextStyle::Micro,
                    c.role(Role::Battery),
                    a,
                );
            }
        }
        Kind::Frames => {
            draw_chart(
                p,
                detail_chart_rect(k, r, s, cfg, ui).unwrap(),
                &s.frames.history,
                s.sampled_at,
                s.frames
                    .history
                    .max()
                    .max(s.frames.refresh_hz.unwrap_or(60.0)),
                c.role(Role::Frames),
                None,
                ChartOptions {
                    gutter: 44.0,
                    ..Default::default()
                },
                pal,
                ui,
                a,
                |v| format!("{v:.0} FPS"),
            );
            text(
                p,
                "最近 60 秒的帧率 · 不绘制时保留最近绘制程序",
                RectDip::new(inner.x, inner.y + inner.h - 14.0, inner.w, 14.0),
                TextStyle::Micro,
                pal.text_muted,
                a,
            );
        }
    }
    if !m.reason.is_empty() && k != Kind::Gpu {
        text(
            p,
            &m.reason,
            RectDip::new(inner.x, r.y + r.h - 21.0, inner.w, 15.0),
            TextStyle::Micro,
            pal.text_muted,
            a,
        );
    }
    p.pop_clip();
}

#[allow(clippy::too_many_arguments)]
fn history_line(
    p: &mut UiPainter<'_>,
    r: RectDip,
    h: &MonitorHistory,
    now: f64,
    max: f32,
    c: Color4,
    a: f32,
    negative: bool,
) {
    let plot = RectDip::new(r.x, r.y + r.h * 0.04, r.w, r.h * 0.94);
    history_path(p, plot, h, now, max, c, a, negative, 1.5);
}

fn history_runs(
    r: RectDip,
    h: &MonitorHistory,
    now: f64,
    max: f32,
    negative: bool,
) -> Vec<Vec<(f32, f32)>> {
    let mut runs = Vec::new();
    let mut run = Vec::new();
    let mut previous_at = None;
    for point in &h.points {
        if point.at < now - 60.0 || point.at > now || point.value.is_none() {
            if !run.is_empty() {
                runs.push(std::mem::take(&mut run));
            }
            previous_at = None;
            continue;
        }
        if previous_at.is_some_and(|at| point.at - at > 3.5) && !run.is_empty() {
            runs.push(std::mem::take(&mut run));
        }
        let x = r.x + ((point.at - (now - 60.0)) / 60.0) as f32 * r.w;
        let v = (point.value.unwrap() / max).clamp(0.0, 1.0);
        let y = if negative {
            r.y + v * r.h
        } else {
            r.y + (1.0 - v) * r.h
        };
        run.push((x, y));
        previous_at = Some(point.at);
    }
    if !run.is_empty() {
        runs.push(run);
    }
    runs
}

#[allow(clippy::too_many_arguments)]
fn history_path(
    p: &mut UiPainter<'_>,
    r: RectDip,
    h: &MonitorHistory,
    now: f64,
    max: f32,
    color: Color4,
    a: f32,
    negative: bool,
    stroke: f32,
) {
    if r.w <= 0.0 || r.h <= 0.0 || max <= 0.0 {
        return;
    }
    let baseline = if negative { r.y } else { r.y + r.h };
    for run in history_runs(r, h, now, max, negative) {
        p.draw_chart_path(&run, baseline, color.with_alpha(color.a * a), 0.12, stroke);
    }
}

#[derive(Clone, Copy)]
struct ChartOptions {
    gutter: f32,
    bipolar: bool,
    first_is_upload: bool,
    average: Option<f32>,
    tooltip_format: Option<fn(f32) -> String>,
}
impl Default for ChartOptions {
    fn default() -> Self {
        Self {
            gutter: 36.0,
            bipolar: false,
            first_is_upload: false,
            average: None,
            tooltip_format: None,
        }
    }
}
impl ChartOptions {
    fn network(first_is_upload: bool) -> Self {
        Self {
            gutter: 62.0,
            bipolar: true,
            first_is_upload,
            average: None,
            tooltip_format: None,
        }
    }
    fn for_kind(k: Kind, cfg: &GlintConfig, s: &MonitorSnapshot) -> Self {
        match k {
            Kind::Network => Self::network(!cfg.monitor_options.download),
            Kind::Power => Self { gutter: 62.0, average: s.power.history.mean(), tooltip_format: Some(|v| format!("{v:.1} W")), ..Default::default() },
            Kind::Frames => Self { gutter: 44.0, ..Default::default() },
            _ => Self::default(),
        }
    }
}

#[derive(Clone, Copy)]
struct ChartGeometry {
    plot: RectDip,
    primary: RectDip,
    secondary: RectDip,
    primary_downward: bool,
}
fn chart_geometry(r: RectDip, options: ChartOptions) -> ChartGeometry {
    let gutter = options.gutter.min((r.w - 4.0).max(0.0));
    let plot = RectDip::new(r.x, r.y, (r.w - gutter).max(4.0), r.h);
    let lower = RectDip::new(plot.x, plot.y + plot.h * 0.5, plot.w, plot.h * 0.46);
    ChartGeometry {
        plot,
        primary: if options.bipolar {
            if options.first_is_upload { lower }
            else { RectDip::new(plot.x, plot.y + plot.h * 0.04, plot.w, plot.h * 0.46) }
        } else { RectDip::new(plot.x, plot.y + plot.h * 0.04, plot.w, plot.h * 0.94) },
        secondary: lower,
        primary_downward: options.bipolar && options.first_is_upload,
    }
}
#[derive(Debug, Clone, Copy)]
struct ChartDot { value: f32, x: f32, y: f32 }
#[derive(Debug)]
struct ChartHover {
    at: f64,
    x: f32,
    primary: Option<ChartDot>,
    secondary: Option<ChartDot>,
    anchor_y: f32,
}
fn nearby_point(h: &MonitorHistory, at: f64, now: f64) -> Option<glint_core::HistoryPoint> {
    h.points.iter().filter(|p| p.at >= now - MonitorHistory::SPAN && p.at <= now)
        .min_by(|a, b| (a.at - at).abs().total_cmp(&(b.at - at).abs()))
        .copied().filter(|p| (p.at - at).abs() <= 2.1)
}
fn chart_dot(r: RectDip, point: glint_core::HistoryPoint, now: f64, max: f32, downward: bool) -> Option<ChartDot> {
    let value = point.value.filter(|v| v.is_finite())?;
    let fraction = (value / max).clamp(0.0, 1.0);
    Some(ChartDot {
        value,
        x: r.x + ((point.at - (now - MonitorHistory::SPAN)) / MonitorHistory::SPAN) as f32 * r.w,
        y: r.y + if downward { fraction * r.h } else { (1.0 - fraction) * r.h },
    })
}
fn chart_hover(g: ChartGeometry, h: &MonitorHistory, second: Option<&MonitorHistory>, now: f64, max: f32, mouse: (f32, f32)) -> Option<ChartHover> {
    if !g.plot.contains(mouse.0, mouse.1) || max <= 0.0 || !max.is_finite() { return None; }
    let at = now - MonitorHistory::SPAN + ((mouse.0 - g.plot.x) / g.plot.w) as f64 * MonitorHistory::SPAN;
    let point = nearby_point(h, at, now).or_else(|| second.and_then(|s| nearby_point(s, at, now)))?;
    let primary = nearby_point(h, point.at, now).and_then(|p| chart_dot(g.primary, p, now, max, g.primary_downward));
    let secondary = second.and_then(|s| nearby_point(s, point.at, now)).and_then(|p| chart_dot(g.secondary, p, now, max, true));
    let anchor_y = primary.iter().chain(secondary.iter()).map(|p| p.y).reduce(f32::min).unwrap_or(g.plot.y + g.plot.h * 0.5);
    Some(ChartHover {
        at: point.at,
        x: g.plot.x + ((point.at - (now - MonitorHistory::SPAN)) / MonitorHistory::SPAN) as f32 * g.plot.w,
        primary, secondary, anchor_y,
    })
}
fn dash_ranges(length: f32, dash: f32, gap: f32) -> Vec<(f32, f32)> {
    let mut ranges = Vec::new();
    if !length.is_finite() || length <= 0.0 || dash <= 0.0 || gap < 0.0 { return ranges; }
    let mut at = 0.0;
    while at < length {
        ranges.push((at, (at + dash).min(length)));
        at += dash + gap;
    }
    ranges
}
fn chart_tooltip_rect(bounds: RectDip, point: (f32, f32), text_size: (f32, f32)) -> RectDip {
    let w = (text_size.0 + 14.0).min((bounds.w - 4.0).max(1.0));
    let h = (text_size.1 + 6.0).min((bounds.h - 4.0).max(1.0));
    let x = if point.0 + 8.0 + w <= bounds.x + bounds.w - 2.0 { point.0 + 8.0 }
        else { point.0 - 8.0 - w };
    RectDip::new(x.clamp(bounds.x + 2.0, (bounds.x + bounds.w - w - 2.0).max(bounds.x + 2.0)),
        (point.1 - h * 0.5).clamp(bounds.y + 2.0, (bounds.y + bounds.h - h - 2.0).max(bounds.y + 2.0)), w, h)
}
fn chart_tooltip(p: &mut UiPainter<'_>, label: &str, bounds: RectDip, point: (f32, f32), pal: &ThemePalette, a: f32) {
    let style = font(10.0, true, false);
    let r = chart_tooltip_rect(bounds, point, p.measure_text_size(label, style));
    p.fill_round_rect(r.x, r.y, r.w, r.h, 6.0, pal.tooltip.with_alpha(pal.tooltip.a * a));
    p.stroke_round_rect(r.x, r.y, r.w, r.h, 6.0, 1.0, pal.tooltip_border.with_alpha(pal.tooltip_border.a * a));
    text(p, label, RectDip::new(r.x + 7.0, r.y + 3.0, (r.w - 14.0).max(0.0), (r.h - 6.0).max(0.0)), style, pal.text_primary, a);
}
#[allow(clippy::too_many_arguments)]
fn draw_chart<F: Fn(f32) -> String>(
    p: &mut UiPainter<'_>,
    r: RectDip,
    h: &MonitorHistory,
    now: f64,
    max: f32,
    c: Color4,
    second: Option<(&MonitorHistory, Color4)>,
    options: ChartOptions,
    pal: &ThemePalette,
    ui: &UiViewState,
    a: f32,
    format: F,
) {
    if r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    let geometry = chart_geometry(r, options);
    let plot = geometry.plot;
    let gutter = r.w - plot.w;
    let labels = if options.bipolar {
        let down = if options.first_is_upload {
            String::new()
        } else {
            format!("↓ {}", format(max))
        };
        let up = if options.first_is_upload || second.is_some() {
            format!("↑ {}", format(max))
        } else {
            String::new()
        };
        vec![(0.04, down), (0.5, "0".into()), (0.96, up)]
    } else {
        let midpoint = if let Some(avg) = options.average {
            (
                0.98 - avg / max * 0.94,
                format!("{} {}", local("均值", p.locale()), format(avg)),
            )
        } else {
            (0.51, format(max * 0.5))
        };
        vec![(0.04, format(max)), midpoint]
    };
    for (f, label) in labels {
        let y = plot.y + plot.h * f;
        if !options.bipolar && options.average.is_some_and(|avg| avg > 0.0 && (f - (0.98 - avg / max * 0.94)).abs() < 0.001) {
            for (begin, end) in dash_ranges(plot.w, 3.0, 3.0) {
                p.draw_line(plot.x + begin, y, plot.x + end, y, 1.0, pal.text_muted.with_alpha(pal.text_muted.a * a));
            }
        } else {
            p.draw_line(plot.x, y, plot.x + plot.w, y, 0.6, pal.row_divider.with_alpha(pal.row_divider.a * a));
        }
        text(
            p,
            &label,
            RectDip::new(plot.x + plot.w + 3.0, y - 6.0, gutter - 3.0, 13.0),
            font(9.5, false, true),
            pal.text_muted,
            a,
        );
    }
    if options.bipolar {
        history_path(p, geometry.primary, h, now, max, c, a, geometry.primary_downward, 2.0);
        if let Some((up, col)) = second {
            history_path(
                p,
                geometry.secondary,
                up,
                now,
                max,
                col,
                a,
                true,
                2.0,
            );
        }
    } else {
        history_path(
            p,
            geometry.primary,
            h,
            now,
            max,
            c,
            a,
            false,
            2.0,
        );
    }
    if let Some(hover) = ui.hovered_pt.and_then(|mouse| chart_hover(geometry, h, second.map(|(h, _)| h), now, max, mouse)) {
        for (begin, end) in dash_ranges(plot.h, 2.0, 2.0) {
            p.draw_line(hover.x, plot.y + begin, hover.x, plot.y + end, 1.0, pal.text_secondary.with_alpha(pal.text_secondary.a * 0.45 * a));
        }
        for (dot, color) in [(hover.primary, c), (hover.secondary, second.map_or(c, |(_, color)| color))] {
            if let Some(dot) = dot {
                p.fill_circle(dot.x, dot.y, 3.4, color.with_alpha(color.a * a));
                p.stroke_circle(dot.x, dot.y, 3.4, 1.5, pal.surface_top.with_alpha(a));
            }
        }
        let format_value = |value| options.tooltip_format.map_or_else(|| format(value), |f| f(value));
        let mut val = hover.primary.map(|p| format_value(p.value)).unwrap_or_else(|| "—".into());
        if options.bipolar { val = format!("{} {val}", if options.first_is_upload { "↑" } else { "↓" }); }
        if second.is_some() {
            val = format!("{val} · ↑ {}", hover.secondary.map(|p| format_value(p.value)).unwrap_or_else(|| "—".into()));
        }
        let ago = (now - hover.at).round().max(0.0);
        let time = if ago <= 0.0 { local("现在", p.locale()) }
            else if p.locale().starts_with("en") { format!("{ago:.0}s ago") } else { format!("{ago:.0} 秒前") };
        chart_tooltip(p, &format!("{time} · {val}"), r, (hover.x, hover.anchor_y), pal, a);
    }
}
fn tooltip(
    p: &mut UiPainter<'_>,
    label: &str,
    bounds: RectDip,
    point: (f32, f32),
    pal: &ThemePalette,
    a: f32,
) {
    let label_width = measure(p, label, font(11.5, false, false));
    let w = (label_width + 18.0).min(bounds.w).max(1.0);
    let lines = (label_width / (w - 18.0).max(1.0)).ceil().clamp(1.0, 3.0);
    let h = (lines * 17.25 + 10.0).min(bounds.h).max(1.0);
    let x = (point.0 + 8.0).min(bounds.x + bounds.w - w).max(bounds.x);
    let y = (point.1 - h - 4.0).clamp(bounds.y, (bounds.y + bounds.h - h).max(bounds.y));
    p.fill_round_rect(x, y, w, h, 6.0, pal.tooltip.with_alpha(pal.tooltip.a * a));
    p.stroke_round_rect(
        x,
        y,
        w,
        h,
        6.0,
        0.6,
        pal.tooltip_border.with_alpha(pal.tooltip_border.a * a),
    );
    text(
        p,
        label,
        RectDip::new(x + 9.0, y + 5.0, (w - 18.0).max(0.0), (h - 10.0).max(0.0)),
        if lines > 1.0 {
            TextStyle::WrapCaption
        } else {
            font(11.5, false, false)
        },
        pal.text_primary,
        a,
    );
}
#[allow(clippy::too_many_arguments)]
fn draw_cores(
    p: &mut UiPainter<'_>,
    r: RectDip,
    s: &MonitorSnapshot,
    cfg: &GlintConfig,
    ui: &UiViewState,
    c: MonitorColors,
    pal: &ThemePalette,
    a: f32,
) {
    let cores = &s.cpu_topology;
    let (matrix, cells) = core_cell_layout(r, cores, cfg.monitor_options.core_display);
    for (i, (core, cell)) in cores.iter().zip(cells).enumerate() {
        let col = c.role_share(
            core.usage_percent.unwrap_or(0.0),
            if core.tier == CoreTier::Efficiency {
                Role::Efficiency
            } else {
                Role::Cpu
            },
        );
        if matrix {
            p.fill_round_rect(
                cell.x,
                cell.y,
                cell.w,
                cell.h,
                1.5,
                col.with_alpha(
                    ui.monitor_core_value(i, core.usage_percent)
                        .map(|v| 0.15 + v / 100.0 * 0.85)
                        .unwrap_or(0.05)
                        * a,
                ),
            );
        } else {
            p.fill_round_rect(
                cell.x,
                cell.y,
                cell.w,
                cell.h,
                3.0,
                pal.track.with_alpha(pal.track.a * a),
            );
            if let Some(v) = ui.monitor_core_value(i, core.usage_percent) {
                let bh = (cell.h * (v / 100.0).clamp(0.0, 1.0)).max(2.0_f32.min(cell.h));
                p.fill_round_rect(
                    cell.x,
                    cell.y + cell.h - bh,
                    cell.w,
                    bh,
                    3.0,
                    col.with_alpha(a),
                );
            }
        }
        if ui.hovered_pt.is_some_and(|(x, y)| cell.contains(x, y)) {
            let label = format!(
                "{} · {}{}",
                core.label_for(&cfg.language),
                core.usage_percent
                    .map(|v| format!("{v:.0}%"))
                    .unwrap_or_else(|| "—".into()),
                core.frequency_mhz
                    .map(|f| format!(" · {:.2} GHz", f / 1000.0))
                    .unwrap_or_default()
            );
            tooltip(
                p,
                &label,
                RectDip::new(r.x, r.y - 24.0, r.w, r.h + 24.0),
                ui.hovered_pt.unwrap(),
                pal,
                a,
            );
        }
    }
}

fn core_cell_layout(
    r: RectDip,
    cores: &[glint_core::CpuCoreSample],
    display: CoreDisplay,
) -> (bool, Vec<RectDip>) {
    if cores.is_empty() || r.w <= 0.0 || r.h <= 0.0 {
        return (false, Vec::new());
    }
    let n = cores.len();
    let matrix =
        display == CoreDisplay::Matrix || (display == CoreDisplay::Auto && r.w / (n as f32) < 4.5);
    let cols = if matrix {
        ((r.w / 7.0).floor() as usize).max(1).min(n)
    } else {
        n
    };
    let rows = n.div_ceil(cols);
    let gap = 2.0_f32.min(r.w / cols as f32 * 0.35);
    let group_gap = if matrix {
        0.0
    } else {
        6.0_f32.min(r.w / cols as f32 * 0.65)
    };
    let boundaries = if matrix {
        0
    } else {
        cores
            .windows(2)
            .filter(|pair| {
                (pair[0].processor_group, pair[0].group) != (pair[1].processor_group, pair[1].group)
            })
            .count()
    };
    let w = ((r.w - gap * (cols - 1) as f32 - group_gap * boundaries as f32) / cols as f32)
        .clamp(0.01, 16.0);
    let h = ((r.h - gap * (rows - 1) as f32) / rows as f32).max(0.5);
    let mut extra_x = 0.0;
    let mut cells = Vec::with_capacity(n);
    for (i, core) in cores.iter().enumerate() {
        if !matrix
            && i > 0
            && (core.processor_group, core.group)
                != (cores[i - 1].processor_group, cores[i - 1].group)
        {
            extra_x += group_gap;
        }
        let cell = RectDip::new(
            r.x + (i % cols) as f32 * (w + gap) + extra_x,
            r.y + (i / cols) as f32 * (h + gap),
            w,
            h,
        );
        cells.push(cell);
    }
    (matrix, cells)
}

fn processes<'a>(s: &'a MonitorSnapshot, ui: &UiViewState) -> &'a [ProcEntry] {
    match ui.process_sort {
        ProcessSort::Cpu => &s.top_cpu_procs,
        ProcessSort::Memory => &s.top_mem_procs,
    }
}
fn selected<'a>(s: &'a MonitorSnapshot, ui: &UiViewState) -> Option<&'a ProcEntry> {
    let pid = ui.selected_proc_pid?;
    processes(s, ui)
        .iter()
        .find(|p| p.pid == pid && ui.selected_proc_created.is_none_or(|v| v == p.created_at))
}
fn process_footer(r: RectDip) -> RectDip {
    RectDip::new(r.x, r.y + r.h - 28.0, r.w, 28.0)
}
fn process_footer_buttons(foot: RectDip, locale: &str) -> [RectDip; 2] {
    let (open_w, end_w) = if locale.starts_with("en") {
        (80.0, 86.0)
    } else {
        (50.0, 72.0)
    };
    [
        RectDip::new(
            foot.x + foot.w - open_w - end_w - 8.0,
            foot.y + 3.0,
            open_w,
            22.0,
        ),
        RectDip::new(foot.x + foot.w - end_w - 4.0, foot.y + 3.0, end_w, 22.0),
    ]
}
fn process_columns(r: RectDip) -> [RectDip; 3] {
    [
        RectDip::new(r.x + 24.0, r.y, (r.w - 150.0).max(0.0), r.h),
        RectDip::new(r.x + r.w - 118.0, r.y, 46.0, r.h),
        RectDip::new(r.x + r.w - 64.0, r.y, 64.0, r.h),
    ]
}
fn process_header(locale: &str) -> &'static str {
    if locale == "en-US" { "App" } else { "应用" }
}
pub fn visible_process_rows(r: RectDip, row_h: f32, has_selection: bool) -> usize {
    ((r.h - 24.0 - if has_selection { 30.0 } else { 0.0 }) / row_h)
        .floor()
        .max(0.0) as usize
}
fn draw_processes(
    p: &mut UiPainter<'_>,
    r: RectDip,
    row_h: f32,
    s: &MonitorSnapshot,
    pal: &ThemePalette,
    ui: &UiViewState,
    a: f32,
) {
    text(
        p,
        process_header(p.locale()),
        RectDip::new(r.x, r.y, r.w - 126.0, 24.0),
        TextStyle::Micro,
        pal.text_muted,
        a,
    );
    let [_, cpu_column, mem_column] = process_columns(r);
    let cpu = RectDip::new(cpu_column.x, r.y, cpu_column.w, 24.0);
    let mem = RectDip::new(mem_column.x, r.y, mem_column.w, 24.0);
    text(
        p,
        if ui.process_sort == ProcessSort::Cpu {
            "CPU ▾"
        } else {
            "CPU"
        },
        cpu,
        font(10.5, ui.process_sort == ProcessSort::Cpu, true),
        if ui.process_sort == ProcessSort::Cpu {
            pal.text_primary
        } else {
            pal.text_muted
        },
        a,
    );
    text(
        p,
        if ui.process_sort == ProcessSort::Memory {
            "内存 ▾"
        } else {
            "内存"
        },
        mem,
        font(10.5, ui.process_sort == ProcessSort::Memory, true),
        if ui.process_sort == ProcessSort::Memory {
            pal.text_primary
        } else {
            pal.text_muted
        },
        a,
    );
    p.draw_line(
        r.x,
        r.y + 24.0,
        r.x + r.w,
        r.y + 24.0,
        0.7,
        pal.row_divider.with_alpha(pal.row_divider.a * a),
    );
    let selected = selected(s, ui);
    let rows = visible_process_rows(r, row_h, selected.is_some());
    let procs = processes(s, ui);
    let off = ui.proc_scroll.min(procs.len().saturating_sub(rows));
    for (i, entry) in procs.iter().skip(off).take(rows).enumerate() {
        let rr = RectDip::new(r.x, r.y + 24.0 + i as f32 * row_h, r.w, row_h);
        let on = selected.is_some_and(|p| p.pid == entry.pid);
        let hover = ui.hovered_pt.is_some_and(|(x, y)| rr.contains(x, y));
        if on || hover {
            let c = if on { pal.pill_fill } else { pal.card_hover };
            p.fill_round_rect(rr.x, rr.y, rr.w, rr.h, 6.0, c.with_alpha(c.a * a));
        }
        if let Some(icon) = &entry.icon_bgra {
            p.draw_bgra_bitmap(
                rr.x,
                rr.y + (row_h - 14.0) * 0.5,
                14.0,
                14.0,
                2.0,
                16,
                16,
                icon,
                a,
            );
        } else {
            p.draw_icon(
                IconKind::MonitorDisplay,
                rr.x,
                rr.y + (row_h - 14.0) * 0.5,
                14.0,
                pal.text_muted.with_alpha(a),
            );
        }
        let label = if entry.members.len() > 1 {
            format!("{} ({})", entry.name, entry.members.len())
        } else {
            entry.name.clone()
        };
        let [name, _, _] = process_columns(rr);
        literal_text(
            p,
            &label,
            name,
            font(12.0, false, false),
            pal.text_primary,
            a,
        );
        text(
            p,
            &if entry.cpu_available {
                format!("{}%", format_process_share(entry.cpu_percent))
            } else {
                "—".into()
            },
            RectDip::new(cpu.x, rr.y, cpu.w, rr.h),
            font(12.0, false, true),
            if ui.process_sort == ProcessSort::Cpu {
                pal.text_primary
            } else {
                pal.text_muted
            },
            a,
        );
        text(
            p,
            &if entry.memory_available {
                format_process_memory(entry.mem_mb)
            } else {
                "—".into()
            },
            RectDip::new(mem.x, rr.y, mem.w, rr.h),
            font(12.0, false, true),
            if ui.process_sort == ProcessSort::Memory {
                pal.text_primary
            } else {
                pal.text_muted
            },
            a,
        );
    }
    if procs.is_empty() {
        text(
            p,
            s.process_state.reason(),
            RectDip::new(r.x, r.y + 28.0, r.w, r.h - 28.0),
            font(11.0, false, false),
            pal.text_muted,
            a,
        );
    }
    if let Some(entry) = selected {
        let foot = process_footer(r);
        let [open, end] = process_footer_buttons(foot, p.locale());
        p.fill_round_rect(
            foot.x,
            foot.y,
            foot.w,
            foot.h,
            8.0,
            pal.card_fill.with_alpha(pal.card_fill.a * a),
        );
        let label = if entry.members.len() > 1 {
            format!(
                "{} {} · {}",
                entry.members.len(),
                local("个进程", p.locale()),
                entry.name
            )
        } else {
            entry.name.clone()
        };
        literal_text(
            p,
            &label,
            RectDip::new(
                foot.x + 8.0,
                foot.y,
                (open.x - foot.x - 16.0).max(0.0),
                foot.h,
            ),
            font(11.0, false, false),
            pal.text_secondary,
            a,
        );
        let confirming = ui.confirm_kill_pid == Some(entry.pid);
        p.fill_round_rect(
            open.x,
            open.y,
            open.w,
            open.h,
            6.0,
            pal.pill_fill.with_alpha(pal.pill_fill.a * a),
        );
        text(
            p,
            "打开位置",
            open,
            TextStyle::Sized {
                dip: 11.0,
                semibold: false,
                align: TextAlign::Center,
            },
            if entry.exe_path.is_empty() {
                pal.text_muted
            } else {
                pal.text_primary
            },
            a,
        );
        p.fill_round_rect(
            end.x,
            end.y,
            end.w,
            end.h,
            6.0,
            if confirming {
                pal.critical.with_alpha(0.2 * a)
            } else {
                pal.pill_fill.with_alpha(pal.pill_fill.a * a)
            },
        );
        text(
            p,
            if confirming {
                "确认结束"
            } else {
                "结束进程"
            },
            end,
            TextStyle::Sized {
                dip: 11.0,
                semibold: false,
                align: TextAlign::Center,
            },
            pal.critical,
            a,
        );
    }
}
pub fn scroll(
    area: RectDip,
    cfg: &GlintConfig,
    s: &MonitorSnapshot,
    ui: &mut UiViewState,
    x: f32,
    y: f32,
    steps: i32,
) -> bool {
    let l = page_layout(area, cfg, ui);
    if let Some(r) = l.processes {
        if r.contains(x, y) {
            let rows = visible_process_rows(r, l.row_height, selected(s, ui).is_some());
            let max = processes(s, ui).len().saturating_sub(rows);
            ui.proc_scroll = (ui.proc_scroll as i64 + steps as i64).clamp(0, max as i64) as usize;
            return true;
        }
    }
    if let Some((Kind::Disk, r)) = l.detail {
        if r.contains(x, y) {
            let rows = disk_detail_layout(r, s.disks.len()).capacity;
            ui.monitor_disk_scroll = (ui.monitor_disk_scroll as i64 + steps as i64)
                .clamp(0, s.disks.len().saturating_sub(rows) as i64)
                as usize;
            return true;
        }
    }
    false
}
pub fn hit_test(
    area: RectDip,
    x: f32,
    y: f32,
    s: &MonitorSnapshot,
    cfg: &GlintConfig,
    ui: &UiViewState,
) -> UiAction {
    let l = page_layout(area, cfg, ui);
    if !area.contains(x, y) {
        return UiAction::None;
    }
    if let Some(r) = l.processes {
        if r.contains(x, y) {
            let [_, cpu_column, mem_column] = process_columns(r);
            let cpu = RectDip::new(cpu_column.x, r.y, cpu_column.w, 24.0);
            let mem = RectDip::new(mem_column.x, r.y, mem_column.w, 24.0);
            if cpu.contains(x, y) {
                return UiAction::SetProcessSort(ProcessSort::Cpu);
            }
            if mem.contains(x, y) {
                return UiAction::SetProcessSort(ProcessSort::Memory);
            }
            let selected = selected(s, ui);
            if let Some(entry) = selected {
                let foot = process_footer(r);
                let [open, end] = process_footer_buttons(foot, &cfg.language);
                if foot.contains(x, y) {
                    if open.contains(x, y) && !entry.exe_path.is_empty() {
                        return UiAction::OpenProcessFolder(entry.pid);
                    }
                    if end.contains(x, y) {
                        return UiAction::KillProcess(entry.pid);
                    }
                    return UiAction::None;
                }
            }
            let rows = visible_process_rows(r, l.row_height, selected.is_some());
            let list = processes(s, ui);
            let off = ui.proc_scroll.min(list.len().saturating_sub(rows));
            let top = r.y + 24.0;
            if y >= top && y < top + rows as f32 * l.row_height {
                let i = ((y - top) / l.row_height).floor() as usize;
                if let Some(p) = list.get(off + i) {
                    return UiAction::SelectProcess(p.pid);
                }
            }
            return UiAction::None;
        }
    }
    if l.close.is_some_and(|r| r.contains(x, y)) {
        return UiAction::SelectMonitorDetail(None);
    }
    for (k, r) in &l.rail {
        if r.contains(x, y) {
            return UiAction::SelectMonitorDetail(if ui.monitor_detail == Some(*k) {
                None
            } else {
                Some(*k)
            });
        }
    }
    if let Some((Kind::Gpu, r)) = l.detail {
        for (i, b) in gpu_buttons(r, s.gpus.len()).iter().enumerate() {
            if b.contains(x, y) {
                return UiAction::SelectGpu(i);
            }
        }
    }
    for (k, r) in &l.tiles {
        if r.contains(x, y) {
            return UiAction::SelectMonitorDetail(Some(*k));
        }
    }
    UiAction::None
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_core::ReadingState;
    #[test]
    fn animated_opening_requests_destination_process_list_without_restarting_it(){
        let mut cfg=GlintConfig::default();cfg.monitor_show_processes=true;cfg.set_page_size(glint_core::PageKind::Monitor,780.0,310.0);
        let mut state=glint_core::IslandState::new(glint_core::ThemeKind::Dark,false,false);
        state.set_page_sizes(&[(glint_core::PageKind::Monitor,780.0,310.0)]);
        state.switch_page(glint_core::PageKind::Monitor,false);state.set_expanded(true);
        let ui=UiViewState::default();
        assert!(page_layout(crate::compute_layout(&state,0).body,&cfg,&ui).processes.is_none(),"Fixture must start at the narrow collapsed geometry");
        for _ in 0..100{
            assert!(page_request(&state,&cfg,&ui).demand.has(glint_core::MonitorDemand::PROCESSES));
            state.tick_panel(0.016);
        }
        assert!(warm_request(&cfg).demand.has(glint_core::MonitorDemand::PROCESSES));
        cfg.monitor_show_processes=false;
        assert!(!page_request(&state,&cfg,&ui).demand.has(glint_core::MonitorDemand::PROCESSES));
        assert!(!warm_request(&cfg).demand.has(glint_core::MonitorDemand::PROCESSES));
    }
    fn rect(w: f32, h: f32) -> RectDip {
        RectDip::new(20.0, 44.0, w, h)
    }
    #[test]
    fn primary_card_keeps_single_line_positions_and_moves_only_the_chart_for_two_lines() {
        let card = rect(142.33333, 121.0);
        let one = tile_text_layout(card, TileTier::ExtraLarge, 14.0, 14.0);
        assert_eq!(one.number.y, card.y + 25.0);
        assert_eq!(one.note.y, card.y + 59.0);
        assert_eq!(one.viz.y, card.y + 77.0);
        let two = tile_text_layout(card, TileTier::ExtraLarge, 14.0, 28.0);
        assert_eq!(two.number.y, one.number.y);
        assert_eq!(two.note.y, one.note.y);
        assert!(two.note.y + two.note.h + 4.0 <= two.viz.y);
        assert_eq!(two.viz.y, card.y + 91.0);
        assert!(two.viz.h >= 19.0 && two.viz.y + two.viz.h <= card.y + card.h - 11.0);
    }
    #[test]
    fn waiting_notes_and_wrapped_headings_never_intersect_the_sparkline() {
        for height in [55.0, 56.0, 76.0, 119.0, 121.0, 200.0] {
            let card = rect(142.0, height); let tier = TileTier::for_height(height);
            for heading in [14.0, 20.0, 28.0, 32.0] {
                for note in [14.0, 28.0, 42.0, 80.0] {
                    let body = tile_text_layout(card, tier, heading, note);
                    assert!(body.note.h >= 0.0 && body.viz.h >= 0.0);
                    assert!(body.viz.y + body.viz.h <= card.y + card.h);
                    if body.note.h > 0.0 && body.viz.h > 0.0 {
                        assert!(body.note.y + body.note.h + 4.0 <= body.viz.y);
                    }
                    if body.note.h > 0.0 { assert!(body.note.y >= body.number.y + body.number.h); }
                }
            }
        }
    }
    #[test]
    fn design_breakpoints_and_reference_sizes_are_distinct() {
        let c = GlintConfig::default();
        let u = UiViewState::default();
        let l = page_layout(rect(440.0, 116.0), &c, &u);
        assert!(l.processes.is_none());
        assert_eq!(l.tiles.len(), 6);
        assert_eq!(l.tiles[0].1.h, 54.0);
        let l = page_layout(rect(580.0, 170.0), &c, &u);
        assert_eq!(l.processes.unwrap().w, 220.0);
        assert_eq!(l.tiles[0].1.h, 81.0);
        let l = page_layout(rect(440.0, 350.0), &c, &u);
        assert_eq!(l.metrics.h, 138.0);
        assert_eq!(l.processes.unwrap().w, 440.0);
    }
    #[test]
    fn chart_hover_follows_the_sample_not_the_mouse_height() {
        let r = RectDip::new(20.0, 44.0, 300.0, 100.0);
        let geometry = chart_geometry(r, ChartOptions::default());
        let mut h = MonitorHistory::default();
        h.push(70.0, Some(80.0)); h.push(80.0, Some(25.0)); h.push(90.0, Some(55.0));
        let x = geometry.plot.x + geometry.plot.w * 2.0 / 3.0;
        let high = chart_hover(geometry, &h, None, 100.0, 100.0, (x, r.y + 2.0)).unwrap();
        let low = chart_hover(geometry, &h, None, 100.0, 100.0, (x, r.y + r.h - 2.0)).unwrap();
        assert_eq!(high.at, 80.0);
        assert_eq!(high.anchor_y, low.anchor_y);
        let dot = high.primary.unwrap();
        let points = history_runs(geometry.primary, &h, 100.0, 100.0, false);
        // Ten-second gaps deliberately split the chart into separate real runs.
        let sample=points.iter().flatten().find(|p|(p.0-dot.x).abs()<0.001).unwrap();
        assert!((dot.x - sample.0).abs() < 0.001 && (dot.y - sample.1).abs() < 0.001);
        assert!(chart_hover(geometry, &h, None, 100.0, 100.0, (geometry.plot.x + geometry.plot.w + 3.0, r.y + 10.0)).is_none());
    }
    #[test]
    fn network_hover_has_two_real_curve_dots_and_never_turns_unknown_into_zero() {
        let r = RectDip::new(20.0, 44.0, 300.0, 100.0);
        let geometry = chart_geometry(r, ChartOptions::network(false));
        let mut down = MonitorHistory::default(); let mut up = MonitorHistory::default();
        down.push(80.0, Some(40.0)); up.push(80.0, Some(60.0));
        let mouse = (geometry.plot.x + geometry.plot.w * 2.0 / 3.0, r.y + 50.0);
        let hover = chart_hover(geometry, &down, Some(&up), 100.0, 100.0, mouse).unwrap();
        let d = hover.primary.unwrap(); let u = hover.secondary.unwrap();
        assert!(d.y < r.y + 50.0 && u.y > r.y + 50.0);
        assert_eq!(d.x, u.x);
        assert_eq!(hover.anchor_y, d.y);
        down.clear(); down.push(80.0, None);
        let hover = chart_hover(geometry, &down, Some(&up), 100.0, 100.0, mouse).unwrap();
        assert!(hover.primary.is_none() && hover.secondary.is_some());
        assert_eq!(hover.anchor_y, hover.secondary.unwrap().y);
        up.clear(); up.push(20.0, Some(90.0)); down.clear();
        assert!(chart_hover(geometry, &down, Some(&up), 100.0, 100.0, mouse).is_none());
    }
    #[test]
    fn chart_tooltip_has_reference_padding_and_flips_to_the_left_at_the_edge() {
        let bounds = RectDip::new(20.0, 44.0, 300.0, 100.0);
        let right = chart_tooltip_rect(bounds, (40.0, 80.0), (100.0, 14.0));
        assert_eq!((right.x, right.y, right.w, right.h), (48.0, 70.0, 114.0, 20.0));
        let left = chart_tooltip_rect(bounds, (300.0, 80.0), (100.0, 14.0));
        assert_eq!((left.x, left.y), (178.0, 70.0));
        for point in [(20.0, 44.0), (320.0, 144.0)] {
            let tip = chart_tooltip_rect(bounds, point, (500.0, 14.0));
            assert!(tip.x >= bounds.x + 2.0 && tip.y >= bounds.y + 2.0);
            assert!(tip.x + tip.w <= bounds.x + bounds.w - 2.0 && tip.y + tip.h <= bounds.y + bounds.h - 2.0);
        }
        let format = ChartOptions::for_kind(Kind::Power, &GlintConfig::default(), &MonitorSnapshot::default()).tooltip_format.unwrap();
        assert_eq!(format(21.24), "21.2 W");
    }
    #[test]
    fn crosshair_and_average_dashes_match_the_native_reference() {
        assert_eq!(dash_ranges(10.0, 2.0, 2.0), vec![(0.0, 2.0), (4.0, 6.0), (8.0, 10.0)]);
        assert_eq!(dash_ranges(16.0, 3.0, 3.0), vec![(0.0, 3.0), (6.0, 9.0), (12.0, 15.0)]);
    }
    #[test]
    fn native_cursor_uses_only_the_drawn_chart_not_cores_labels_or_other_details() {
        let cfg = GlintConfig::default();
        let area = rect(740.0, 250.0);
        let mut ui = UiViewState { monitor_detail: Some(Kind::Cpu), ..Default::default() };
        let mut s = MonitorSnapshot::default();
        assert!(chart_hover_bounds(area, &s, &cfg, &ui).is_none());
        s.cpu_state = ReadingState::Ready;
        let card = page_layout(area, &cfg, &ui).detail.unwrap().1;
        let chart = chart_hover_bounds(area, &s, &cfg, &ui).unwrap();
        assert_eq!(chart.x, card.x + 12.0);
        assert_eq!(chart.w, card.w - 24.0 - 36.0);
        assert!(!chart.contains(card.x + 18.0, card.y + card.h - 30.0));
        for kind in [Kind::Memory, Kind::Disk] {
            ui.monitor_detail = Some(kind);
            assert!(chart_hover_bounds(area, &s, &cfg, &ui).is_none());
        }
    }
    #[test]
    fn primary_780_by_310_matches_prototype_without_scaling_the_contents() {
        let c = GlintConfig::default();
        let u = UiViewState::default();
        let area = rect(740.0, 250.0);
        let l = page_layout(area, &c, &u);
        assert_eq!(
            (l.metrics.x, l.metrics.y, l.metrics.w, l.metrics.h),
            (20.0, 44.0, 443.0, 250.0)
        );
        let proc = l.processes.unwrap();
        assert_eq!(
            (proc.x, proc.y, proc.w, proc.h),
            (479.0, 44.0, 281.0, 250.0)
        );
        assert_eq!(l.row_height, 22.0);
        assert_eq!(visible_process_rows(proc, l.row_height, false), 10);
        for (_, tile) in l.tiles {
            assert!((tile.w - 142.33333).abs() < 0.001);
            assert_eq!(tile.h, 121.0);
            assert_eq!(TileTier::for_height(tile.h), TileTier::ExtraLarge);
            assert_eq!(TileTier::for_height(tile.h).number_size(), 30.0);
        }
        let u = UiViewState {
            monitor_detail: Some(Kind::Cpu),
            ..Default::default()
        };
        let l = page_layout(area, &c, &u);
        assert_eq!(l.rail[0].1.w, 104.0);
        assert_eq!(l.detail.unwrap().1.w, 331.0);
    }
    #[test]
    fn typography_changes_at_the_reference_card_heights_only() {
        for (height, tier, size, line) in [
            (55.99, TileTier::Small, 15.0, 18.0),
            (56.0, TileTier::Medium, 17.0, 20.0),
            (75.99, TileTier::Medium, 17.0, 20.0),
            (76.0, TileTier::Large, 23.0, 26.0),
            (119.99, TileTier::Large, 23.0, 26.0),
            (120.0, TileTier::ExtraLarge, 30.0, 34.0),
        ] {
            let actual = TileTier::for_height(height);
            assert_eq!(actual, tier);
            assert_eq!(actual.number_size(), size);
            assert_eq!(actual.number_height(), line);
        }
        assert_eq!(TileTier::ExtraLarge.padding(), (12.0, 10.0, 11.0));
        assert_eq!(TileTier::Large.padding(), (10.0, 7.0, 8.0));
    }
    #[test]
    fn memory_detail_uses_26_dip_segments_and_never_overlaps_the_commit_meter() {
        let card = RectDip::new(132.0, 34.0, 331.0, 260.0);
        let l = memory_detail_layout(card);
        assert_eq!((l.segments.w, l.segments.h), (307.0, 26.0));
        let legend = l.legend.unwrap();
        let commit = l.commit.unwrap();
        let hint = l.hint.unwrap();
        assert_eq!(legend.y - l.segments.y - l.segments.h, 6.0);
        assert!(legend.y + legend.h < commit.y);
        assert_eq!(hint.y - commit.y - commit.h, 6.0);
        assert!(hint.y + hint.h <= card.y + card.h - 10.0);
        let short = memory_detail_layout(RectDip::new(0.0, 0.0, 328.0, 116.0));
        assert_eq!(short.segments.h, 26.0);
        assert!(short.commit.is_none() && short.hint.is_none());
    }
    #[test]
    fn memory_segment_legend_shares_load_colors_and_explicit_overrides_with_the_bar() {
        let s = MonitorSnapshot {
            mem_percent: 60.0,
            ..Default::default()
        };
        let mut cfg = GlintConfig {
            monitor_palette: glint_core::MonitorPaletteKind::Load,
            ..Default::default()
        };
        let palette = cfg.panel_palette();
        let c = MonitorColors::new(&cfg, &palette, false);
        let colors = memory_segment_colors(&s, c, &palette);
        assert_eq!(colors[0], c.role_share(60.0, Role::Memory));
        assert_ne!(colors[0], c.role(Role::Memory));
        assert_eq!(colors[1], colors[0].with_alpha(0.42));
        assert_eq!(colors[2], palette.track);
        cfg.set_monitor_color(Role::Memory, Some(0xAABBCC));
        let custom = MonitorColors::new(&cfg, &palette, false);
        assert_eq!(
            memory_segment_colors(&s, custom, &palette)[0],
            Color4::from_hex(0xAABBCC, 1.0)
        );
    }
    #[test]
    fn disk_rows_are_horizontal_evenly_spaced_and_scroll_using_the_same_capacity() {
        let card = RectDip::new(132.0, 34.0, 331.0, 260.0);
        let layout = disk_detail_layout(card, 3);
        assert!(layout.hint.is_none());
        let rows = disk_row_rects(&layout, 3);
        let columns = disk_columns(rows[0], true);
        assert_eq!(
            (columns[0].w, columns[1].w, columns[2].w, columns[3].w),
            (74.0, 65.0, 104.0, 40.0)
        );
        assert_eq!(
            columns[3].x + columns[3].w,
            layout.viewport.x + layout.viewport.w
        );
        let first_gap = rows[0].y - layout.viewport.y;
        let last_gap = layout.viewport.y + layout.viewport.h - rows[2].y - rows[2].h;
        assert!((first_gap - last_gap).abs() < 0.001);
        let c = GlintConfig::default();
        let mut s = MonitorSnapshot::default();
        s.disks = vec![Default::default(); 18];
        let mut ui = UiViewState {
            monitor_detail: Some(Kind::Disk),
            ..Default::default()
        };
        let area = rect(740.0, 260.0);
        assert!(scroll(
            area,
            &c,
            &s,
            &mut ui,
            card.x + 30.0,
            card.y + 70.0,
            999
        ));
        let actual = disk_detail_layout(card, s.disks.len());
        assert_eq!(ui.monitor_disk_scroll, s.disks.len() - actual.capacity);
        assert_eq!(
            disk_row_rects(&actual, s.disks.len()).len(),
            actual.capacity
        );
        assert!(
            disk_row_rects(&actual, s.disks.len())
                .iter()
                .all(|row| row.y + row.h <= actual.viewport.y + actual.viewport.h + 0.001)
        );
    }
    #[test]
    fn core_columns_use_16_dip_maximum_and_real_group_gaps() {
        let cores: Vec<_> = (0..16)
            .map(|i| glint_core::CpuCoreSample {
                group: usize::from(i >= 12),
                ..Default::default()
            })
            .collect();
        let (matrix, cells) = core_cell_layout(
            RectDip::new(0.0, 0.0, 307.0, 38.0),
            &cores,
            CoreDisplay::Auto,
        );
        assert!(!matrix);
        assert_eq!((cells[0].w, cells[0].h), (16.0, 38.0));
        assert_eq!(cells[1].x - cells[0].x - cells[0].w, 2.0);
        assert_eq!(cells[12].x - cells[11].x - cells[11].w, 8.0);
        let many: Vec<_> = (0..128)
            .map(|i| glint_core::CpuCoreSample {
                logical_number: (i % 64) as u8,
                processor_group: (i / 64) as u16,
                ..Default::default()
            })
            .collect();
        let (matrix, cells) = core_cell_layout(
            RectDip::new(0.0, 0.0, 307.0, 38.0),
            &many,
            CoreDisplay::Auto,
        );
        assert!(matrix && cells.len() == 128);
        assert!(
            cells
                .iter()
                .all(|cell| cell.x + cell.w <= 307.01 && cell.y + cell.h <= 38.01)
        );
    }
    #[test]
    fn timestamped_paths_keep_sixty_seconds_and_break_both_line_and_fill() {
        let mut h = MonitorHistory::default();
        for (at, value) in [
            (40.0, Some(20.0)),
            (42.0, Some(40.0)),
            (44.0, None),
            (46.0, Some(30.0)),
            (48.0, Some(50.0)),
            (60.0, Some(0.0)),
            (62.0, Some(10.0)),
        ] {
            h.push(at, value);
        }
        let runs = history_runs(RectDip::new(0.0, 0.0, 60.0, 100.0), &h, 100.0, 100.0, false);
        assert_eq!(runs.len(), 3);
        assert_eq!(
            runs[0].iter().map(|point| point.0).collect::<Vec<_>>(),
            vec![0.0, 2.0]
        );
        assert!((runs[0][0].1 - 80.0).abs() < 0.001 && (runs[0][1].1 - 60.0).abs() < 0.001);
        assert_eq!(
            runs[2].iter().map(|point| point.0).collect::<Vec<_>>(),
            vec![20.0, 22.0]
        );
        assert!((runs[2][0].1 - 100.0).abs() < 0.001 && (runs[2][1].1 - 90.0).abs() < 0.001);
        let options = ChartOptions::network(false);
        assert_eq!(options.gutter, 62.0);
        assert!(options.bipolar && !options.first_is_upload);
    }
    #[test]
    fn process_table_uses_16_pixel_icon_cell_and_46_and_64_dip_figures() {
        let r = RectDip::new(479.0, 34.0, 281.0, 22.0);
        let [name, cpu, mem] = process_columns(r);
        assert_eq!(name.x - r.x, 24.0);
        assert_eq!((cpu.w, mem.w), (46.0, 64.0));
        assert_eq!(cpu.x - name.x - name.w, 8.0);
        assert_eq!(mem.x - cpu.x - cpu.w, 8.0);
        assert_eq!(mem.x + mem.w, r.x + r.w);
    }
    #[test]
    fn crossfade_uses_only_the_new_layout_for_clicks() {
        let cfg = GlintConfig::default();
        let data = MonitorSnapshot::default();
        let area = rect(740.0, 260.0);
        let mut ui = UiViewState::default();
        let old_gpu = page_layout(area, &cfg, &ui).tiles[1].1;
        ui.select_monitor_detail(Some(Kind::Cpu), true);
        assert!(!ui.monitor_leaving.is_empty());
        assert_eq!(
            hit_test(
                area,
                old_gpu.x + old_gpu.w * 0.5,
                old_gpu.y + old_gpu.h * 0.5,
                &data,
                &cfg,
                &ui
            ),
            UiAction::None
        );
        let new_gpu = page_layout(area, &cfg, &ui).rail[1].1;
        assert_eq!(
            hit_test(
                area,
                new_gpu.x + new_gpu.w * 0.5,
                new_gpu.y + new_gpu.h * 0.5,
                &data,
                &cfg,
                &ui
            ),
            UiAction::SelectMonitorDetail(Some(Kind::Gpu))
        );
    }
    #[test]
    fn every_display_combination_fits_and_hits_only_drawn_tiles() {
        let s = MonitorSnapshot::default();
        let u = UiViewState::default();
        for mask in 0u16..128 {
            for (w, h) in [
                (280.0, 90.0),
                (440.0, 116.0),
                (580.0, 170.0),
                (740.0, 260.0),
                (1060.0, 350.0),
                (440.0, 350.0),
            ] {
                let mut c = GlintConfig::default();
                let o = &mut c.monitor_options;
                o.cpu = mask & 1 != 0;
                o.gpu = mask & 2 != 0;
                o.memory = mask & 4 != 0;
                o.download = mask & 8 != 0;
                o.upload = o.download;
                o.storage = mask & 16 != 0;
                o.power = mask & 32 != 0;
                o.frames = mask & 64 != 0;
                let area = rect(w, h);
                let l = page_layout(area, &c, &u);
                for (k, t) in &l.tiles {
                    assert!(t.w > 0.0 && t.h > 0.0);
                    assert!(
                        area.contains(t.x, t.y)
                            && area.contains(t.x + t.w - 0.01, t.y + t.h - 0.01)
                    );
                    assert_eq!(
                        hit_test(area, t.x + t.w * 0.5, t.y + t.h * 0.5, &s, &c, &u),
                        UiAction::SelectMonitorDetail(Some(*k))
                    );
                }
                if let Some((_, d)) = l.detail {
                    assert!(area.contains(d.x + d.w - 0.01, d.y + d.h - 0.01));
                }
            }
        }
    }
    #[test]
    fn single_selection_is_detail_without_stale_close_or_rail() {
        let mut c = GlintConfig::default();
        let o = &mut c.monitor_options;
        o.gpu = false;
        o.memory = false;
        o.download = false;
        o.upload = false;
        o.storage = false;
        o.power = false;
        let l = page_layout(rect(580.0, 170.0), &c, &UiViewState::default());
        assert_eq!(l.detail.unwrap().0, Kind::Cpu);
        assert!(l.close.is_none());
        assert!(l.rail.is_empty());
    }
    #[test]
    fn last_tile_fills_the_hole_not_an_extra_blank_card() {
        let mut c = GlintConfig::default();
        c.monitor_options.frames = true;
        c.monitor_show_processes = false;
        let l = page_layout(rect(580.0, 170.0), &c, &UiViewState::default());
        assert_eq!(l.tiles.len(), 7);
        assert!(l.tiles[6].1.w > l.tiles[0].1.w * 1.9);
    }
    #[test]
    fn unknown_is_not_zero_and_zero_is_not_unknown() {
        let c = GlintConfig::default();
        let u = UiViewState::default();
        let mut s = MonitorSnapshot::default();
        assert_eq!(metric(Kind::Cpu, &s, &c, &u).number, "—");
        s.cpu_state = ReadingState::Ready;
        assert_eq!(metric(Kind::Cpu, &s, &c, &u).number, "0");
    }
    #[test]
    fn missing_metrics_clear_units_and_stale_secondary_data() {
        let c = GlintConfig::default();
        let u = UiViewState::default();
        let s = MonitorSnapshot {
            mem_total_gb: 32.0,
            mem_used_gb: 18.0,
            mem_cached_gb: Some(8.0),
            cpu_temperature: Some(98.0),
            ..Default::default()
        };
        for k in Kind::ALL {
            let m = metric(k, &s, &c, &u);
            assert_eq!(m.number, "—");
            assert!(
                m.unit.is_empty(),
                "{k:?} must not display a missing percentage/unit"
            );
            assert_eq!(m.level, 0);
            if k != Kind::Gpu {
                assert!(m.sub.is_empty() && m.aux.is_empty());
            }
        }
    }
    #[test]
    fn memory_available_contains_reclaimable_cache_not_only_the_free_segment() {
        let mut s = MonitorSnapshot {
            mem_state: ReadingState::Ready,
            mem_total_gb: 31.78,
            mem_used_gb: 18.43,
            mem_cached_gb: Some(14.34),
            ..Default::default()
        };
        let parts =
            glint_core::physical_memory_parts(s.mem_total_gb, s.mem_used_gb, s.mem_cached_gb)
                .unwrap();
        assert_eq!(parts[2], 0.0);
        assert!((memory_available(&s).unwrap() - 13.35).abs() < 0.001);
        s.mem_state = ReadingState::Waiting;
        assert!(memory_available(&s).is_none());
        assert_eq!(memory_label("可用", "en-US"), "Available");
        assert_eq!(memory_label("空闲", "en-US"), "Free");
        assert_eq!(memory_label("已提交", "en-US"), "Committed");
    }
    #[test]
    fn temperature_and_commit_alerts_reach_the_main_and_auxiliary_figures() {
        let mut c = GlintConfig::default();
        c.monitor_options.temperatures = true;
        c.monitor_options.warning_color = Some(0x123456);
        c.monitor_options.critical_color = Some(0x654321);
        let s = MonitorSnapshot {
            cpu_state: ReadingState::Ready,
            cpu_percent: 10.0,
            cpu_temperature: Some(96.0),
            mem_state: ReadingState::Ready,
            mem_total_gb: 32.0,
            mem_used_gb: 16.0,
            mem_percent: 50.0,
            mem_commit_used_gb: Some(37.0),
            mem_commit_limit_gb: Some(40.0),
            ..Default::default()
        };
        let u = UiViewState::default();
        let cpu = metric(Kind::Cpu, &s, &c, &u);
        let mem = metric(Kind::Memory, &s, &c, &u);
        assert_eq!(
            (cpu.level, cpu.aux_level, mem.level, mem.aux_level),
            (2, 2, 2, 2)
        );
        let pal = c.panel_palette();
        let colors = MonitorColors::new(&c, &pal, false);
        assert_eq!(ink(2, &pal, colors), Color4::from_hex(0x654321, 1.0));
        assert_eq!(ink(1, &pal, colors), Color4::from_hex(0x123456, 1.0));
    }
    #[test]
    fn gpu_overview_uses_the_readable_automatic_adapter_and_waits_for_a_fixed_missing_card() {
        let mut s = MonitorSnapshot::default();
        s.gpus = vec![
            GpuAdapterSample {
                key: "real".into(),
                state: ReadingState::Ready,
                kind: glint_core::GpuKind::Discrete,
                vram_total_gb: 8.0,
                driver_percent: Some(3.0),
                ..Default::default()
            },
            GpuAdapterSample {
                key: "mirror".into(),
                vram_total_gb: 8.0,
                kind: glint_core::GpuKind::Discrete,
                ..Default::default()
            },
        ];
        let mut c = GlintConfig::default();
        let u = UiViewState::default();
        assert_eq!(metric(Kind::Gpu, &s, &c, &u).number, "3");
        c.monitor_options.gpu_key = Some("unplugged".into());
        assert!(active_gpu(&s, &c, &u).is_none());
        assert_eq!(metric(Kind::Gpu, &s, &c, &u).number, "—");
    }
    #[test]
    fn english_monitor_headings_do_not_use_the_settings_apply_label() {
        assert_eq!(process_header("en-US"), "App");
        assert_eq!(process_header("zh-CN"), "应用");
        assert_eq!(local("电源", "en-US"), "Power");
        assert_eq!(
            local("已授权，需重新登录", "en-US"),
            "Authorized; sign in again"
        );
    }
    #[test]
    fn all_gpu_segments_are_clickable_not_only_first_three() {
        let mut c = GlintConfig::default();
        c.monitor_show_processes = false;
        let mut s = MonitorSnapshot::default();
        s.gpus = (0..7)
            .map(|i| GpuAdapterSample {
                key: format!("{i}"),
                ..Default::default()
            })
            .collect();
        let u = UiViewState {
            monitor_detail: Some(Kind::Gpu),
            ..Default::default()
        };
        let area = rect(580.0, 260.0);
        let card = page_layout(area, &c, &u).detail.unwrap().1;
        for (i, b) in gpu_buttons(card, 7).iter().enumerate() {
            assert_eq!(
                hit_test(area, b.x + b.w * 0.5, b.y + 10.0, &s, &c, &u),
                UiAction::SelectGpu(i)
            );
        }
    }
    #[test]
    fn english_process_footer_keeps_both_actions_separate_at_primary_and_small_widths() {
        let c = GlintConfig {
            language: "en-US".into(),
            ..Default::default()
        };
        let s = MonitorSnapshot {
            top_cpu_procs: vec![ProcEntry {
                pid: 42,
                created_at: 10,
                exe_path: "fixture.exe".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let u = UiViewState {
            selected_proc_pid: Some(42),
            selected_proc_created: Some(10),
            ..Default::default()
        };
        for area in [rect(740.0, 260.0), rect(580.0, 170.0)] {
            let r = page_layout(area, &c, &u).processes.unwrap();
            let foot = process_footer(r);
            let [open, end] = process_footer_buttons(foot, &c.language);
            assert_eq!((open.w, end.w), (80.0, 86.0));
            assert!(open.x >= foot.x + 8.0);
            assert!(open.x + open.w < end.x);
            assert!(end.x + end.w <= foot.x + foot.w - 4.0);
            assert_eq!(
                hit_test(area, open.x + open.w * 0.5, open.y + 11.0, &s, &c, &u),
                UiAction::OpenProcessFolder(42)
            );
            assert_eq!(
                hit_test(area, end.x + end.w * 0.5, end.y + 11.0, &s, &c, &u),
                UiAction::KillProcess(42)
            );
            assert_eq!(
                hit_test(area, open.x + open.w + 1.0, open.y + 11.0, &s, &c, &u),
                UiAction::None
            );
        }
    }
    #[test]
    fn footer_does_not_hit_rows_after_list_and_stale_pid_is_not_actionable() {
        let c = GlintConfig::default();
        let mut s = MonitorSnapshot::default();
        s.top_cpu_procs = vec![ProcEntry {
            pid: 42,
            created_at: 10,
            exe_path: "test.exe".into(),
            ..Default::default()
        }];
        let mut u = UiViewState {
            selected_proc_pid: Some(42),
            selected_proc_created: Some(10),
            ..Default::default()
        };
        let area = rect(580.0, 170.0);
        let r = page_layout(area, &c, &u).processes.unwrap();
        assert_eq!(
            hit_test(area, r.x + r.w - 35.0, r.y + r.h - 14.0, &s, &c, &u),
            UiAction::KillProcess(42)
        );
        u.selected_proc_created = Some(9);
        assert_eq!(
            hit_test(area, r.x + r.w - 35.0, r.y + r.h - 14.0, &s, &c, &u),
            UiAction::None
        );
    }
}
