//! Collapsed monitor figures share a single measurement/drawing model.
//! Numeric labels use the latest sample; only the dials and core columns ease.
use crate::UiViewState;
use glint_core::{
    Color4, CompactFigure as Figure, CompactMonitorItem as Item, CompactMonitorReading,
    CoreDisplay, CoreTier, GlintConfig, MonitorColors, MonitorRole, MonitorSnapshot, ReadingState,
    ThemePalette, reading_level,
};
use glint_render::{IconKind, TextStyle, TextAlign, UiPainter};

#[derive(Debug, Clone)]
pub(crate) struct Field {
    text: String,
    level: u8,
    width: f32,
}
#[derive(Debug, Clone)]
pub(crate) struct ReadingView {
    pub item: Item,
    pub width: f32,
    groups: Vec<Vec<Field>>,
    stacked: bool,
    raw: Option<f32>,
    ring_index: Option<usize>,
    letter: &'static str,
    program_icon: bool,
}
fn field(text: String, level: u8) -> Field {
    let width = field_width(&text);
    Field { text, level, width }
}
fn field_width(text: &str) -> f32 {
    text.chars()
        .map(|c| match c {
            ' ' | '.' => 3.5,
            '%' | 'W' | 'M' | '↓' | '↑' | '⇊' | '⇈' | '—' => 9.0,
            c if c.is_ascii() => 7.0,
            _ => 11.0,
        })
        .sum::<f32>()
        + 2.0
}
fn group_width(group: &[Field], stacked: bool) -> f32 {
    if stacked && group.len() == 2 {
        group.iter().map(|f| f.width).fold(0.0, f32::max)
    } else {
        group.iter().map(|f| f.width + 3.0).sum::<f32>().max(3.0) - 3.0
    }
}
fn temp_level(t: f32, item: Item) -> u8 {
    let (warning, critical) = match item {
        Item::Cpu => (85.0, 95.0),
        Item::Gpu => (80.0, 90.0),
        _ => (60.0, 70.0),
    };
    if t >= critical {
        2
    } else if t >= warning {
        1
    } else {
        0
    }
}
fn finite(value: Option<f32>) -> Option<f32> {
    value.filter(|v| v.is_finite())
}

pub(crate) fn core_columns(cores: usize) -> (f32, f32, f32) {
    let n = cores.max(1) as f32;
    let mut gap = 1.0;
    let mut column = 2.0;
    if n * column + (n - 1.0) * gap > 56.0 {
        column = (56.0 - (n - 1.0) * gap) / n;
        if column < 1.0 {
            gap = 0.5;
            column = ((56.0 - (n - 1.0) * gap) / n).max(1.0);
        }
    }
    (column, gap, n * column + (n - 1.0) * gap)
}
fn use_matrix(count: usize, display: CoreDisplay) -> bool {
    display == CoreDisplay::Matrix || (display == CoreDisplay::Auto && core_columns(count).0 < 2.0)
}
/// Compact CoreMatrix.Strip, at the unscaled DIP grid. Fill down each column so
/// performance and efficiency cores remain bands, rather than a shuffled row grid.
fn core_matrix(count: usize) -> (usize, f32, f32, f32, f32) {
    let count = count.max(1);
    let choose = |pitch: usize| {
        let gap = if pitch < 3 {
            0
        } else if pitch < 8 {
            1
        } else {
            (pitch as f32 / 7.0).round() as usize
        };
        let rows = ((14 + gap) / pitch).clamp(1, count);
        let cols = count.div_ceil(rows);
        let rows = count.div_ceil(cols);
        (rows, cols, pitch - gap, gap)
    };
    let (rows, cols, cell, gap) = (2..=14)
        .rev()
        .find_map(|pitch| {
            let g = choose(pitch);
            (g.1 * pitch - g.3 <= 56 && g.0 * pitch - g.3 <= 14).then_some(g)
        })
        .unwrap_or_else(|| choose(2));
    (
        rows,
        cell as f32,
        gap as f32,
        (cols * (cell + gap) - gap) as f32,
        (rows * (cell + gap) - gap) as f32,
    )
}
pub(crate) fn views(s: &MonitorSnapshot, cfg: &GlintConfig) -> Vec<ReadingView> {
    cfg.compact_monitor_readings()
        .iter()
        .filter(|r| r.visible)
        .filter_map(|r| view(r, s, cfg))
        .collect()
}
pub(crate) fn view(
    r: &CompactMonitorReading,
    s: &MonitorSnapshot,
    cfg: &GlintConfig,
) -> Option<ReadingView> {
    let item = r.item;
    let gpu = glint_core::select_monitor_gpu_with_previous(&s.gpus, cfg.monitor_options.gpu_key.as_deref(), s.automatic_gpu_key.as_deref());
    let mut v = ReadingView {
        item,
        width: 21.0,
        groups: vec![],
        stacked: r.stacked(),
        raw: None,
        ring_index: None,
        letter: "",
        program_icon: r.show_program_icon,
    };
    match item {
        Item::Columns => {
            let n = s.cpu_topology.len();
            v.width = if s.cpu_state.ready() && n > 0 {
                if use_matrix(n, cfg.monitor_options.core_display) {
                    core_matrix(n).3
                } else {
                    core_columns(n).2
                }
            } else {
                25.0
            };
            return Some(v);
        }
        Item::Cpu | Item::Gpu | Item::Memory => {
            let (letter, index, raw) = match item {
                Item::Cpu => ("C", 0, s.cpu_state.ready().then_some(s.cpu_percent)),
                Item::Gpu => (
                    "G",
                    1,
                    gpu.and_then(|g| g.usage(cfg.monitor_options.gpu_source)),
                ),
                _ => ("M", 2, s.mem_state.ready().then_some(s.mem_percent)),
            };
            v.raw = finite(raw);
            v.ring_index = Some(index);
            v.letter = letter;
            if r.show_value {
                let mut group = Vec::new();
                if item == Item::Memory {
                    group.push(field(
                        v.raw
                            .map(|v| format!("{v:.0}%"))
                            .unwrap_or_else(|| "—".into()),
                        v.raw.map(reading_level).unwrap_or(0),
                    ));
                } else {
                    for figure in &r.figures {
                        match figure {
                            Figure::Usage => group.push(field(
                                v.raw
                                    .map(|v| format!("{v:.0}%"))
                                    .unwrap_or_else(|| "—".into()),
                                v.raw.map(reading_level).unwrap_or(0),
                            )),
                            Figure::Vram => {
                                if let Some(g) = gpu {
                                    if g.vram_available && g.vram_total_gb > 0.0 {
                                        let share = (g.vram_used_gb / g.vram_total_gb * 100.0)
                                            .clamp(0.0, 100.0);
                                        group.push(field(
                                            format!("{share:.0}%"),
                                            reading_level(share),
                                        ));
                                    }
                                }
                            }
                            Figure::Temperature => {
                                let t = if item == Item::Cpu {
                                    s.cpu_temperature
                                } else {
                                    gpu.and_then(|g| g.temperature)
                                };
                                if let Some(t) = finite(t) {
                                    group.push(field(format!("{t:.0}°"), temp_level(t, item)));
                                }
                            }
                        }
                    }
                }
                if !group.is_empty() {
                    v.groups.push(group);
                }
            }
        }
        Item::Download | Item::Upload => {
            let down = item == Item::Download;
            let raw = if down { s.net_down_kbps } else { s.net_up_kbps };
            let known = s.net_state.ready() && raw.is_finite();
            v.raw = known.then_some(raw);
            let text = if known {
                compact_amount(raw as f64 * 1000.0, true)
            } else {
                "—".into()
            };
            v.groups.push(vec![field(
                text,
                if known && raw >= 50_000.0 {
                    2
                } else if known && raw >= 10_000.0 {
                    1
                } else {
                    0
                },
            )]);
        }
        Item::DownloadTotal | Item::UploadTotal => {
            let period = cfg.monitor_options.traffic_period;
            let totals = s.net_totals_by_period[period as usize].or_else(|| {
                (period == s.traffic_period)
                    .then_some(s.net_totals)
                    .flatten()
            });
            let raw = totals
                .map(|(down, up)| {
                    if item == Item::DownloadTotal {
                        down
                    } else {
                        up
                    }
                })
                .filter(|v| v.is_finite() && *v >= 0.0);
            v.raw = raw.map(|v| v as f32);
            v.groups.push(vec![field(
                raw.map(|n| compact_amount(n, false))
                    .unwrap_or_else(|| "—".into()),
                0,
            )]);
        }
        Item::Storage => {
            if matches!(s.disk_state, ReadingState::Unavailable(_)) {
                return None;
            }
            let drives = if r.drives.is_empty() {
                vec![glint_core::system_drive()]
            } else {
                r.drives.clone()
            };
            for drive in drives {
                if let Some(d) = s
                    .disks
                    .iter()
                    .find(|d| glint_core::normalize_drive(&d.mount).as_ref() == Some(&drive))
                {
                    let mut group = Vec::new();
                    for f in &r.figures {
                        match f {
                            Figure::Usage => {
                                if d.total_gb > 0.0 {
                                    let used = d.used_fraction() * 100.0;
                                    v.raw = Some(used);
                                    group.push(field(
                                        format!("{drive} {used:.0}%"),
                                        reading_level(used),
                                    ));
                                }
                            }
                            Figure::Temperature => {
                                if let Some(t) = finite(d.temperature) {
                                    group.push(field(
                                        format!("{drive} {t:.0}°C"),
                                        d.temperature_level(),
                                    ));
                                }
                            }
                            Figure::Vram => {}
                        }
                    }
                    if !group.is_empty() {
                        v.groups.push(group);
                    }
                }
            }
            if v.groups.is_empty() {
                if s.disk_state.ready() {
                    return None;
                }
                v.groups.push(vec![field("—".into(), 0)]);
            }
        }
        Item::Power => {
            if matches!(s.power.state, ReadingState::Unavailable(_)) {
                return None;
            }
            v.raw = s.power.state.ready().then_some(s.power.watts);
            v.groups.push(vec![field(
                v.raw
                    .map(|n| format!("{}{n:.0} W", if s.power.estimated { "≈ " } else { "" }))
                    .unwrap_or_else(|| "—".into()),
                0,
            )]);
        }
        Item::Charge => {
            let b = s.battery.as_ref()?;
            v.raw = Some(b.percent);
            v.groups.push(vec![field(
                format!("{:.0}%{}", b.percent, if b.charging { " +" } else { "" }),
                if !b.charging && b.percent <= 10.0 {
                    2
                } else if !b.charging && b.percent <= 20.0 {
                    1
                } else {
                    0
                },
            )]);
        }
        Item::Frames => {
            if matches!(s.frames.state, ReadingState::Unavailable(_)) {
                return None;
            }
            v.raw = s.frames.state.ready().then_some(s.frames.fps);
            v.groups.push(vec![field(
                v.raw
                    .map(|n| format!("{n:.0} FPS"))
                    .unwrap_or_else(|| "—".into()),
                0,
            )]);
        }
    }
    // Reserve a reading's normal numeric range. Changing 9% to 90%, or KB/s to
    // MB/s, must not make the island breathe in and out on every sample.
    for group in &mut v.groups {
        let size=if v.stacked&&group.len()==2{8.5}else{11.5};
        for f in group {
            let samples:&[&str]=match item {
                Item::Cpu|Item::Gpu|Item::Memory=>if f.text.contains('°'){&["125°"]}else{&["100%"]},
                Item::Download|Item::Upload=>&["99.9M","99.9G"],
                Item::DownloadTotal|Item::UploadTotal=>&["999M","999G","99.9M","99.9G","999B"],
                Item::Storage=>if f.text.contains('°'){&["C: 125°C"]}else{&["C: 100%"]},
                Item::Power=>&["999W"],Item::Charge=>&["100% +"],Item::Frames=>&["999 FPS"],_=>&[],
            };
            if !samples.is_empty(){f.width=samples.iter().map(|s|glint_render::compact_text_metrics(&cfg.ui_font,&cfg.language,size,s).width).fold(0.0,f32::max).ceil();}
        }
    }
    let glyph = if matches!(
        item,
        Item::Download | Item::Upload | Item::DownloadTotal | Item::UploadTotal
    ) {
        12.0
    } else {
        19.0
    };
    let glyph=if v.ring_index.is_some(){20.0}else{glyph};
    v.width=glyph+if !v.groups.is_empty(){if glyph>0.0&&item.ring(){4.0}else{0.0}}else{0.0}
        +v.groups.iter().map(|g|group_width(g,v.stacked)).sum::<f32>()
        +v.groups.len().saturating_sub(1) as f32*5.0;
    v.width=v.width.max(if item.ring(){20.0}else{20.0});
    Some(v)
}

/// Original strip uses K/M/G, not the expanded page's long KB/s/MB/s units.
fn compact_amount(bytes:f64,rate:bool)->String {
    let bytes=if bytes.is_finite(){bytes.max(0.0)}else{0.0};
    let (v,unit)=if bytes>=1e9{(bytes/1e9,"G")}else if bytes>=1e6{(bytes/1e6,"M")}else if bytes>=1e3{(bytes/1e3,"K")}else{(bytes,"B")};
    if v>=100.0||unit=="B"{format!("{v:.0}{unit}")}else if rate||v>=10.0{format!("{v:.1}{unit}")}else{format!("{v:.2}{unit}")}
}
fn draw_dial(p:&mut UiPainter<'_>,fraction:f32,track:Color4,color:Color4) {
    let angle=|t:f32| {let a=(130.0+t*280.0).to_radians();(10.0+9.0*a.cos(),12.0+9.0*a.sin())};
    for i in 0..40 {let (x,y)=angle(i as f32/40.0);let (xx,yy)=angle((i+1) as f32/40.0);p.draw_line(x,y,xx,yy,2.0,track);}
    let f=fraction.clamp(0.0,1.0);let count=(f*40.0).ceil() as usize;
    for i in 0..count{let (x,y)=angle(i as f32/40.0);let (xx,yy)=angle(((i+1) as f32/40.0).min(f));p.draw_line(x,y,xx,yy,2.0,color);}
}

fn level_color(level: u8, normal: Color4, colors: MonitorColors) -> Color4 {
    match level {
        2 => colors.critical,
        1 => colors.warning,
        _ => normal,
    }
}
fn fitted_text(
    p: &mut UiPainter<'_>,
    text: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    style: TextStyle,
    c: Color4,
) {
    let measured = p.measure_text_width(text, style);
    let scale = (w / measured.max(1.0)).min(1.0);
    p.with_scale_at(x, y, scale, |p| {
        p.draw_text(text, 0.0, 0.0, w / scale, h / scale, style, c)
    });
}
pub(crate) fn draw(
    p: &mut UiPainter<'_>,
    v: &ReadingView,
    s: &MonitorSnapshot,
    cfg: &GlintConfig,
    ui: &UiViewState,
    pal: &ThemePalette,
    colors: MonitorColors,
    a: f32,
) {
    let normal = colors.role(v.item.role());
    let primary = pal.text_primary.with_alpha(a);
    let muted = pal.text_muted.with_alpha(a);
    if v.item == Item::Columns {
        if !s.cpu_state.ready() || s.cpu_topology.is_empty() {
            p.draw_text("—", 0.0, 0.0, 20.0, 24.0, TextStyle::Sized { dip: 11.5, semibold: false, align: TextAlign::Left }, muted);
            return;
        }
        let (w, gap, _) = core_columns(s.cpu_topology.len());
        let matrix = use_matrix(s.cpu_topology.len(), cfg.monitor_options.core_display);
        let (rows, cell, mgap, _, height) = core_matrix(s.cpu_topology.len());
        for (i, core) in s.cpu_topology.iter().enumerate() {
            let raw = finite(core.usage_percent);
            let value = ui
                .monitor_core_value(i, raw)
                .unwrap_or(0.0)
                .clamp(0.0, 100.0);
            let role = if core.tier == CoreTier::Efficiency {
                MonitorRole::Efficiency
            } else {
                MonitorRole::Cpu
            };
            let base = colors.role_share(raw.unwrap_or(0.0), role);
            let color = if let Some(raw) = raw {
                level_color(reading_level(raw), base, colors).with_alpha(a)
            } else {
                muted
            };
            let x = i as f32 * (w + gap);
            if matrix {
                let x = (i / rows) as f32 * (cell + mgap);
                let y = (24.0 - height) * 0.5 + (i % rows) as f32 * (cell + mgap);
                let step = (value / 100.0 * 7.0).round() / 7.0;
                let opacity = if raw.is_some() {
                    0.22 + 0.78 * step
                } else {
                    0.10
                };
                p.fill_round_rect(x, y, cell, cell, 0.75, color.with_alpha(a * opacity));
            } else {
                p.fill_round_rect(
                    x,
                    5.0,
                    w,
                    14.0,
                    w * 0.45,
                    pal.ring_track.with_alpha(pal.ring_track.a * a),
                );
                let h = 1.5 + value * 0.125;
                p.fill_round_rect(x, 19.0 - h, w, h, w * 0.45, color);
            }
        }
        return;
    }
    let glyph = !matches!(
        v.item,
        Item::Download | Item::Upload | Item::DownloadTotal | Item::UploadTotal
    );
    if let Some(index) = v.ring_index {
        let color = v
            .raw
            .map(|raw| {
                level_color(
                    reading_level(raw),
                    colors.role_share(raw, v.item.role()),
                    colors,
                )
            })
            .unwrap_or(pal.text_muted);
        draw_dial(p, ui.monitor_value(index, v.raw).unwrap_or(0.0) / 100.0,
            pal.ring_track.with_alpha(pal.ring_track.a * a),color.with_alpha(a));
        p.draw_text(
            v.letter,
            0.0,
            4.0,
            20.0,
            16.0,
            TextStyle::Sized {dip:8.5,semibold:true,align:TextAlign::Center},
            primary,
        );
    } else if glyph {
        let color = if v.raw.is_some() {
            normal.with_alpha(a)
        } else {
            muted
        };
        match v.item {
            Item::Frames if s.frames.icon_bgra.is_some() && v.program_icon => {
                p.draw_bgra_bitmap(
                    0.0,
                    4.5,
                    15.0,
                    15.0,
                    2.0,
                    16,
                    16,
                    s.frames.icon_bgra.as_ref().unwrap(),
                    a,
                );
            }
            Item::Storage => {
                p.fill_round_rect(0.0, 5.0, 15.0, 14.0, 3.0, color.with_alpha(a * 0.15));
                p.stroke_round_rect(0.0, 5.0, 15.0, 14.0, 3.0, 1.2, color);
                p.draw_line(2.0, 13.5, 13.0, 13.5, 1.2, color);
                p.fill_round_rect(10.0, 15.5, 2.0, 1.5, 0.75, color);
            }
            Item::Charge => p.draw_icon(IconKind::BatteryDevice, 0.0, 4.5, 15.0, color),
            Item::Power => p.draw_icon(IconKind::PowerGauge, 0.0, 4.5, 15.0, color),
            _ => p.draw_icon(IconKind::MonitorDisplay, 0.0, 4.5, 15.0, color),
        }
    }
    if !glyph {
        // MonitorDraw's 16-coordinate geometry, in a 9 DIP square; not a font arrow.
        let down=matches!(v.item,Item::Download|Item::DownloadTotal);
        let total=matches!(v.item,Item::DownloadTotal|Item::UploadTotal);
        let scale=9.0/16.0;let color=if v.raw.is_some(){normal.with_alpha(a)}else{muted};
        p.with_scale_at(0.0,7.5,scale,|p| {
            let stroke=1.4/scale;
            if total {for y in [4.0,8.67]{let (first,tip)=if down{(y,y+3.33)}else{(16.0-y,16.0-y-3.33)};
                p.draw_line(4.67,first,8.0,tip,stroke,color);p.draw_line(8.0,tip,11.33,first,stroke,color);}}
            else {let (top,tip,wing)=if down{(2.5,13.0,8.8)}else{(13.5,3.0,7.2)};
                p.draw_line(8.0,top,8.0,tip,stroke,color);p.draw_line(3.8,wing,8.0,tip,stroke,color);p.draw_line(8.0,tip,12.2,wing,stroke,color);}
        });
    }
    let mut x = if v.ring_index.is_some() {24.0} else if glyph { 19.0 } else { 12.0 };
    for group in &v.groups {
        let stacked = v.stacked && group.len() == 2;
        let w = group_width(group, stacked);
        let mut local = 0.0;
        for (i, f) in group.iter().enumerate() {
            let color = level_color(
                f.level,
                if f.text.contains('—') {
                    pal.text_muted
                } else {
                    pal.text_primary
                },
                colors,
            )
            .with_alpha(a);
            if stacked {
                fitted_text(
                    p,
                    &f.text,
                    x,
                    if i == 0 { 0.0 } else { 12.0 },
                    w,
                    12.0,
                    TextStyle::Sized { dip: 8.5, semibold: false, align: TextAlign::Left },
                    color,
                );
            } else {
                let fw = f.width;
                p.draw_compact_figure(&f.text,x+local,16.0,fw,11.5,color);
                local += fw + 3.0;
            }
        }
        x += w + 5.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn download_width_matches_the_reference_widest_figure_not_a_48_dip_spacer(){
        let cfg=GlintConfig::default();let reading=CompactMonitorReading::new(Item::Download);
        let s=MonitorSnapshot{net_state:ReadingState::Ready,net_down_kbps:13.5,..Default::default()};let v=view(&reading,&s,&cfg).unwrap();
        let want=["99.9M","99.9G"].iter().map(|text|glint_render::compact_text_metrics(&cfg.ui_font,&cfg.language,11.5,text).width).fold(0.0,f32::max).ceil();
        assert_eq!(v.width,12.0+want);assert!(!v.groups[0][0].text.contains('↓'));assert_eq!(v.groups[0][0].text,"13.5K");assert!(want<48.0);
    }
    #[test]
    fn figures_are_immediate_and_missing_sensors_are_omitted_not_zero() {
        let mut c = GlintConfig::default();
        c.compact_monitor_preset(true);
        let s = MonitorSnapshot {
            cpu_state: ReadingState::Ready,
            cpu_percent: 90.0,
            ..Default::default()
        };
        let r = c
            .compact_monitor_readings()
            .into_iter()
            .find(|r| r.item == Item::Cpu)
            .unwrap();
        let v = view(&r, &s, &c).unwrap();
        assert_eq!(v.groups.len(), 1);
        assert_eq!(v.groups[0].len(), 1);
        assert_eq!(v.groups[0][0].text, "90%");
        let mut ui = UiViewState::default();
        ui.sync_monitor(
            &MonitorSnapshot {
                cpu_state: ReadingState::Ready,
                ..Default::default()
            },
            &c,
            true,
        );
        ui.sync_monitor(&s, &c, true);
        assert_eq!(ui.monitor_value(0, Some(90.0)), Some(0.0));
        assert_eq!(v.groups[0][0].text, "90%");
    }
    #[test]
    fn no_machine_battery_no_power_no_frame_access_do_not_make_fake_slots() {
        let mut c = GlintConfig::default();
        c.compact_monitor_preset(true);
        let s = MonitorSnapshot {
            power: glint_core::PowerSample {
                state: ReadingState::Unavailable("No sensor".into()),
                ..Default::default()
            },
            frames: glint_core::FrameSample {
                state: ReadingState::Unavailable("No permission".into()),
                ..Default::default()
            },
            ..Default::default()
        };
        let all = views(&s, &c);
        assert!(
            !all.iter()
                .any(|v| matches!(v.item, Item::Power | Item::Charge | Item::Frames))
        );
    }
    #[test]
    fn missing_selected_drive_is_not_replaced_and_multidrive_values_are_grouped() {
        let c = GlintConfig::default();
        let s = MonitorSnapshot {
            disk_state: ReadingState::Ready,
            disks: vec![glint_core::DiskVolume {
                mount: "C:".into(),
                used_gb: 50.0,
                total_gb: 100.0,
                temperature: Some(50.0),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut r = CompactMonitorReading::new(Item::Storage);
        r.drives = vec!["D:".into()];
        assert!(view(&r, &s, &c).is_none());
        r.drives = vec!["C:".into()];
        r.figures = vec![Figure::Usage, Figure::Temperature];
        let v = view(&r, &s, &c).unwrap();
        assert!(v.stacked);
        assert_eq!(v.groups[0][0].text, "C: 50%");
        assert_eq!(v.groups[0][1].text, "C: 50°C");
    }
    #[test]
    fn core_column_measurement_reserves_every_core_without_overlap() {
        for n in [1, 8, 16, 32, 64, 128, 256] {
            let (w, gap, width) = core_columns(n);
            assert!(w >= 1.0);
            assert!(gap >= 0.5);
            assert!((width - (n as f32 * w + (n - 1) as f32 * gap)).abs() < 0.01);
        }
    }
    #[test]
    fn matrix_cells_fill_columns_and_fit_the_measured_strip() {
        for n in [
            0usize, 1, 2, 3, 7, 8, 12, 16, 24, 32, 48, 64, 96, 128, 192, 256,
        ] {
            let count = n.max(1);
            let (rows, cell, gap, width, height) = core_matrix(n);
            assert!((1..=count).contains(&rows));
            assert!(cell >= 1.0 && gap >= 0.0);
            assert!(height <= 14.0);
            let cols = count.div_ceil(rows);
            assert!((width - (cols as f32 * (cell + gap) - gap)).abs() < 0.01);
            for i in 0..count {
                let right = (i / rows) as f32 * (cell + gap) + cell;
                let bottom = (i % rows) as f32 * (cell + gap) + cell;
                assert!(right <= width && bottom <= height);
            }
            assert!(use_matrix(n, CoreDisplay::Matrix));
            assert!(!use_matrix(n, CoreDisplay::Columns));
        }
        assert!(!use_matrix(16, CoreDisplay::Auto));
        assert!(use_matrix(64, CoreDisplay::Auto));
    }
}
