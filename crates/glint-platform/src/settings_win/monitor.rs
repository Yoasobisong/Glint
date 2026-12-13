use super::*;
use glint_core::{
    CompactFigure, CompactMonitorItem as Item, CompactMonitorReading, CompactSmoothing,
    CoreDisplay, GpuUsageSource, MonitorColors, MonitorProcessView, MonitorRole, TrafficPeriod,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Flag {
    Cpu,
    Gpu,
    Memory,
    Download,
    Upload,
    Storage,
    Power,
    Frames,
    Temperatures,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    Interval,
    Traffic,
    Core,
    Process,
    GpuSource,
    Smoothing,
    Gpu,
    CompactFigures(Item),
    CompactLayout(Item),
    CompactDrives,
    CompactFrameIcon,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    ToggleItem(Item),
    ToggleValue(Item),
    OpenItem(Item),
    Preset(bool),
    ToggleDrive(u8),
    DefaultDrive,
}
fn reading(cfg: &GlintConfig, item: Item) -> CompactMonitorReading {
    cfg.compact_monitor_readings()
        .into_iter()
        .find(|r| r.item == item)
        .unwrap()
}
fn figure_choices(item: Item) -> Vec<Vec<CompactFigure>> {
    let offered = item.offered_figures();
    (1usize..1 << offered.len())
        .map(|mask| {
            offered
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, f)| *f)
                .collect()
        })
        .collect()
}
pub(super) fn key_id(key: &str) -> u64 {
    key.bytes().fold(0xcbf29ce484222325, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    })
}
fn localized_gpu_name(name: &str, locale: &str) -> String {
    for prefix in ["独显 ", "核显 "] {
        if let Some(model) = name.strip_prefix(prefix) {
            return format!("{} {model}", glint_core::locale::label(prefix.trim(), locale));
        }
    }
    // Only the discovery prefix is UI text; never translate a hardware name.
    name.into()
}
fn gpu_choice_name(key: &str, name: &str, cfg: &GlintConfig, ui: &basics::UiState) -> String {
    let label = localized_gpu_name(name, &cfg.language);
    if ui.monitor_gpus.iter().filter(|(_, n)| n == name).count() > 1 {
        let index = ui.monitor_gpus.iter().position(|(k, _)| k == key).unwrap_or(0) + 1;
        format!("{label} · GPU {index}")
    } else { label }
}
fn disconnected_gpu_name(name: &str, locale: &str) -> String {
    let name = localized_gpu_name(name, locale);
    if locale.starts_with("en") { format!("{name} (disconnected; waiting)") }
    else { format!("{name}（未连接，等待恢复）") }
}
pub(super) fn choices(
    id: Choice,
    cfg: &GlintConfig,
    ui: &basics::UiState,
) -> Vec<(String, SettingAction)> {
    if let Choice::CompactFigures(item) = id {
        return figure_choices(item)
            .into_iter()
            .enumerate()
            .map(|(i, figures)| {
                (
                    figures
                        .iter()
                        .map(|f| glint_core::locale::label(f.label(), &cfg.language).into_owned())
                        .collect::<Vec<_>>()
                        .join(" / "),
                    SettingAction::SetMonitorChoice(id, i),
                )
            })
            .collect();
    }
    if id == Choice::CompactDrives {
        let r = reading(cfg, Item::Storage);
        let mut drives = ui.monitor_drives.clone();
        drives.extend(r.drives.clone());
        drives.push(glint_core::system_drive());
        drives.sort();
        drives.dedup();
        let default = if cfg.language == "en-US" {
            "Windows volume"
        } else {
            "系统盘"
        };
        let mut rows = vec![(
            format!(
                "{} {default} ({})",
                if r.drives.is_empty() { "✓" } else { " " },
                glint_core::system_drive()
            ),
            SettingAction::Monitor(Action::DefaultDrive),
        )];
        rows.extend(drives.into_iter().filter_map(|d| {
            let drive = glint_core::normalize_drive(&d)?;
            let on = r.drives.contains(&drive)
                || (r.drives.is_empty() && drive == glint_core::system_drive());
            let key = drive.as_bytes()[0];
            Some((
                format!("{} {drive}", if on { "✓" } else { " " }),
                SettingAction::Monitor(Action::ToggleDrive(key)),
            ))
        }));
        return rows;
    }
    if id == Choice::Gpu {
        let mut rows = vec![(glint_core::locale::label("自动", &cfg.language).into_owned(), SettingAction::SetMonitorGpu(0))];
        rows.extend(
            ui.monitor_gpus
                .iter()
                .map(|(key, name)| (gpu_choice_name(key, name, cfg, ui), SettingAction::SetMonitorGpu(key_id(key)))),
        );
        if let Some(key) = &cfg.monitor_options.gpu_key {
            if !ui.monitor_gpus.iter().any(|(k, _)| k == key) {
                rows.push((
                    disconnected_gpu_name(cfg.monitor_options.gpu_name.as_deref().unwrap_or("GPU"), &cfg.language),
                    SettingAction::SetMonitorGpu(key_id(key)),
                ));
            }
        }
        return rows;
    }
    let labels: Vec<&str> = match id {
        Choice::Interval => vec!["1 秒", "2 秒"],
        Choice::Traffic => TrafficPeriod::ALL.map(|p| p.label()).to_vec(),
        Choice::Core => vec!["自动", "柱状", "点阵"],
        Choice::Process => vec!["自动", "简略", "详细"],
        Choice::GpuSource => vec!["显卡驱动", "Windows"],
        Choice::Smoothing => vec!["不平滑", "10 帧", "30 帧"],
        Choice::CompactLayout(_) => vec!["上下叠放", "同一行"],
        Choice::CompactFrameIcon => vec!["显示程序图标", "不显示程序图标"],
        Choice::CompactFigures(_) | Choice::CompactDrives | Choice::Gpu => unreachable!(),
    };
    labels
        .into_iter()
        .enumerate()
        .map(|(i, s)| (s.into(), SettingAction::SetMonitorChoice(id, i)))
        .collect()
}
fn choice_label(id: Choice, cfg: &GlintConfig, ui: &basics::UiState) -> String {
    if id == Choice::Gpu {
        return cfg
            .monitor_options
            .gpu_key
            .as_ref()
            .map(|k| {
                ui.monitor_gpus
                    .iter()
                    .find(|(key, _)| key == k)
                    .map(|(key, name)| gpu_choice_name(key, name, cfg, ui))
                    .unwrap_or_else(|| {
                        disconnected_gpu_name(cfg.monitor_options.gpu_name.as_deref().unwrap_or("GPU"), &cfg.language)
                    })
            })
            .unwrap_or_else(|| glint_core::locale::label("自动", &cfg.language).into_owned());
    }
    let o = &cfg.monitor_options;
    let idx = match id {
        Choice::Interval => o.interval_seconds.saturating_sub(1) as usize,
        Choice::Traffic => o.traffic_period as usize,
        Choice::Core => o.core_display as usize,
        Choice::Process => o.process_view as usize,
        Choice::GpuSource => o.gpu_source as usize,
        Choice::Smoothing => o.smoothing as usize,
        Choice::CompactFigures(item) => {
            let r = reading(cfg, item);
            figure_choices(item)
                .iter()
                .position(|f| *f == r.figures)
                .unwrap_or(0)
        }
        Choice::CompactLayout(item) => usize::from(reading(cfg, item).figures_in_line),
        Choice::CompactFrameIcon => usize::from(!reading(cfg, Item::Frames).show_program_icon),
        Choice::CompactDrives => {
            let r = reading(cfg, Item::Storage);
            return if r.drives.is_empty() {
                format!(
                    "{} ({})",
                    glint_core::locale::label("系统盘", &cfg.language),
                    glint_core::system_drive()
                )
            } else {
                r.drives.join(" ")
            };
        }
        Choice::Gpu => unreachable!(),
    };
    choices(id, cfg, ui)
        .get(idx)
        .map(|(s, _)| s.clone())
        .unwrap_or_else(|| "自动".into())
}
pub(super) fn chosen_choice_index(id: Choice, cfg: &GlintConfig, ui: &basics::UiState) -> usize {
    let label = choice_label(id, cfg, ui);
    choices(id, cfg, ui).iter().position(|(s, _)| *s == label).unwrap_or(0)
}
pub(super) fn render<Section, Group>(
    cfg: &GlintConfig,
    ui: &basics::UiState,
    y: &mut f32,
    hits: &mut Vec<HitZone>,
    sliders: &mut Vec<SliderHit>,
    section: Section,
    group: Group,
) where
    Section: Fn(&mut f32, &str),
    Group: Fn(&mut f32, &mut Vec<HitZone>, &mut Vec<SliderHit>, &[GroupRow<'_>]),
{
    section(y, "通用");
    let presets = [
        MonitorPaletteKind::Ocean,
        MonitorPaletteKind::Graphite,
        MonitorPaletteKind::Warm,
        MonitorPaletteKind::Theme,
        MonitorPaletteKind::Load,
    ];
    let segments: Vec<_> = presets
        .iter()
        .map(|p| (p.label(), SettingAction::SetMonitorPalette(*p)))
        .collect();
    group(
        y,
        hits,
        sliders,
        &[GroupRow::segments(
            "快捷预设",
            "各项颜色与收起时读数共用同一套配色",
            &segments,
            presets
                .iter()
                .position(|p| *p == cfg.monitor_palette)
                .unwrap_or(usize::MAX),
        )],
    );
    for role in MonitorRole::ALL {
        let target = basics::ColorTarget::Monitor(role);
        let mut row = GroupRow::colors(role.label(), "", colors::ColorSource::Target(target));
        if cfg.monitor_palette == MonitorPaletteKind::Custom
            && cfg.monitor_options.custom.colors.contains_key(&role)
        {
            row = row.disclosure(SettingAction::Basic(basics::Action::UndoColor(target)));
        }
        group(y, hits, sliders, &[row]);
        *y -= 28.0;
    }
    *y += 28.0;
    let gpu = choice_label(Choice::Gpu, cfg, ui);
    let core = choice_label(Choice::Core, cfg, ui);
    let traffic = choice_label(Choice::Traffic, cfg, ui);
    group(y,hits,sliders,&[
        GroupRow::choice("显卡",&gpu,ChoiceId::Monitor(Choice::Gpu),280.0).help("自动优先可读独显；多块独显选择显存最大的一块。没有可读独显时保留原显卡，首次选择最忙的一块。指定显卡未连接时等待恢复，不改用其他显卡。也可在 GPU 详情中切换。"),
        GroupRow::choice("核心显示",&core,ChoiceId::Monitor(Choice::Core),180.0).help("自动：核心较少时用柱状，柱子多到看不清时用点阵。核心种类以 Windows 实际报告的拓扑为准。"),
        GroupRow::choice("流量统计时长",&traffic,ChoiceId::Monitor(Choice::Traffic),180.0).help("从 Windows 的流量记录读取，与系统流量统计一致。当天从 0 点算起；最近流量可能稍后计入。")]);
    section(y, "展开时");
    let o = &cfg.monitor_options;
    let flags = [
        ("CPU", o.cpu, Flag::Cpu),
        ("GPU", o.gpu, Flag::Gpu),
        ("内存", o.memory, Flag::Memory),
        ("下载", o.download, Flag::Download),
        ("上传", o.upload, Flag::Upload),
        ("硬盘", o.storage, Flag::Storage),
        ("电源与本机电池", o.power, Flag::Power),
        ("帧率", o.frames, Flag::Frames),
        ("温度", o.temperatures, Flag::Temperatures),
    ];
    let rows: Vec<_> = flags
        .into_iter()
        .map(|(label, on, flag)| {
            GroupRow::toggle(
                label,
                match flag {
                    Flag::Temperatures => "读不到时不显示温度；不影响收起时单独选择的温度",
                    Flag::Frames => "读取前台程序提交的帧，不使用录屏估算帧率",
                    Flag::Power => "优先整机实测；部件相加会明确标记为估算",
                    _ => "",
                },
                on,
                SettingAction::ToggleMonitorFlag(flag),
            )
        })
        .collect();
    group(y, hits, sliders, &rows);
    let pv = choice_label(Choice::Process, cfg, ui);
    let interval = choice_label(Choice::Interval, cfg, ui);
    group(
        y,
        hits,
        sliders,
        &[
            GroupRow::toggle(
                "进程列表",
                "宽面板放右侧，窄而高时放下方；空间不足则隐藏",
                cfg.monitor_show_processes,
                SettingAction::ToggleMonitorProcs,
            ),
            GroupRow::choice("进程行", &pv, ChoiceId::Monitor(Choice::Process), 180.0),
            GroupRow::toggle(
                "默认按内存排序",
                "关闭时按 CPU 排序；在页面也可点击表头切换",
                cfg.monitor_default_sort_mem,
                SettingAction::ToggleMonitorSortMem,
            ),
            GroupRow::choice(
                "刷新间隔",
                &interval,
                ChoiceId::Monitor(Choice::Interval),
                180.0,
            ),
        ],
    );
    render_compact(cfg,ui,y,hits,sliders,&section,&group);
    let smoothing = choice_label(Choice::Smoothing, cfg, ui);
    group(
        y,
        hits,
        sliders,
        &[
            GroupRow::choice(
                "平滑过渡",
                &smoothing,
                ChoiceId::Monitor(Choice::Smoothing),
                180.0,
            )
            .help("仅圆环和核心柱做平滑过渡，数字立即显示最新采样值；采样仍为每 1 或 2 秒一次。"),
            GroupRow::colors(
                "提醒颜色",
                "CPU / GPU / 内存达到 80%；网速达到 10 MB/s",
                colors::ColorSource::Target(basics::ColorTarget::MonitorWarning),
            )
            .disclosure(SettingAction::Basic(basics::Action::UndoColor(
                basics::ColorTarget::MonitorWarning,
            ))),
            GroupRow::colors(
                "严重提醒颜色",
                "CPU / GPU / 内存达到 92%；网速达到 50 MB/s",
                colors::ColorSource::Target(basics::ColorTarget::MonitorCritical),
            )
            .disclosure(SettingAction::Basic(basics::Action::UndoColor(
                basics::ColorTarget::MonitorCritical,
            ))),
        ],
    );
    if o.frames || reading(cfg, Item::Frames).visible {
        let access = ui
            .monitor_frame_access
            .as_deref()
            .unwrap_or_else(|| crate::monitor::frames::access_label());
        if let Some(row) = frame_access_row(access) {
            group(y, hits, sliders, &[row]);
        }
    }
    section(y, "来源");
    let source = choice_label(Choice::GpuSource, cfg, ui);
    group(y,hits,sliders,&[GroupRow::choice("显卡占用率",&source,ChoiceId::Monitor(Choice::GpuSource),180.0)
        .help("显卡驱动：优先读取驱动提供的占用率，没有读数时使用 Windows。Windows：与任务管理器相同，按最忙的引擎统计；不把显存占比当作 GPU 占用率。"),
        GroupRow::value("温度 / 功耗","增强传感器、HWiNFO、LibreHardwareMonitor，或 Windows / GPU 驱动")]);
}
pub(super) fn render_compact<Section,Group>(cfg:&GlintConfig,ui:&basics::UiState,y:&mut f32,hits:&mut Vec<HitZone>,sliders:&mut Vec<SliderHit>,section:Section,group:Group)
where Section:Fn(&mut f32,&str),Group:Fn(&mut f32,&mut Vec<HitZone>,&mut Vec<SliderHit>,&[GroupRow<'_>]) {
    section(y, "收起时");
    let presets = [
        ("完整", SettingAction::Monitor(Action::Preset(true))),
        ("简洁", SettingAction::Monitor(Action::Preset(false))),
    ];
    group(
        y,
        hits,
        sliders,
        &[GroupRow::segments(
            "显示预设",
            "不改变项目顺序、盘符、累计流量和颜色",
            &presets,
            cfg.compact_monitor_preset_index(),
        )],
    );
    for (i, r) in cfg.compact_monitor_readings().iter().enumerate() {
        let configurable = r.item.ring() || r.item.has_figures() || r.item == Item::Frames;
        let sub = match r.item {
            Item::Columns => "每个逻辑处理器一条；圆环与核心柱平滑，数字立即更新",
            Item::Power => "无可读取的功耗时隐藏；≈ 表示部件相加估算",
            Item::Charge => "显示本机电池；没有电池的台式机不显示",
            Item::Frames => "前台程序的真实提交帧；首次开启需在下方授权",
            Item::DownloadTotal | Item::UploadTotal => "统计时长与上方通用设置共用",
            _ => "",
        };
        let mut row = GroupRow::toggle(
            r.item.label(),
            sub,
            r.visible,
            SettingAction::Monitor(Action::ToggleItem(r.item)),
        )
        .draggable(SettingAction::BeginListDrag(ListKind::MonitorReadings, i));
        if configurable {
            row = row.disclosure(SettingAction::Monitor(Action::OpenItem(r.item)));
        }
        group(y, hits, sliders, &[row]);
        *y -= 28.0;
        if ui.monitor_open.contains(&r.item) {
            if r.item.ring() {
                group(
                    y,
                    hits,
                    sliders,
                    &[GroupRow::toggle(
                        "显示数值",
                        "关闭后仅保留圆环",
                        r.show_value,
                        SettingAction::Monitor(Action::ToggleValue(r.item)),
                    )],
                );
                *y -= 28.0;
            }
            if r.item.has_figures() {
                let figures = choice_label(Choice::CompactFigures(r.item), cfg, ui);
                let layout = choice_label(Choice::CompactLayout(r.item), cfg, ui);
                group(
                    y,
                    hits,
                    sliders,
                    &[
                        GroupRow::choice(
                            "数值内容",
                            &figures,
                            ChoiceId::Monitor(Choice::CompactFigures(r.item)),
                            240.0,
                        )
                        .enabled(!r.item.ring() || r.show_value)
                        .help("温度或独立显存读不到时不显示该项；缺失读数不会显示为 0。"),
                        GroupRow::choice(
                            "多项数值排版",
                            &layout,
                            ChoiceId::Monitor(Choice::CompactLayout(r.item)),
                            180.0,
                        )
                        .enabled(r.figures.len() > 1 && !r.figures.contains(&CompactFigure::Vram)),
                    ],
                );
                *y -= 28.0;
            }
            if r.item == Item::Storage {
                let drives = choice_label(Choice::CompactDrives, cfg, ui);
                group(y,hits,sliders,&[GroupRow::choice("显示盘符",&drives,ChoiceId::Monitor(Choice::CompactDrives),240.0)
                .help("可逐项选择多个盘符；默认是 Windows 所在分区。被移除的分区不会自动替换成其他硬盘。")]);
                *y -= 28.0;
            }
            if r.item == Item::Frames {
                let icon = choice_label(Choice::CompactFrameIcon, cfg, ui);
                group(
                    y,
                    hits,
                    sliders,
                    &[GroupRow::choice(
                        "帧率图标",
                        &icon,
                        ChoiceId::Monitor(Choice::CompactFrameIcon),
                        180.0,
                    )],
                );
                *y -= 28.0;
            }
        }
    }
    *y += 28.0;
}
fn frame_access_row(access: &str) -> Option<GroupRow<'_>> {
    match access {
        "已授权" => None,
        "未授权" => Some(GroupRow::button(
            "读取帧率", access, "授权读取", SettingAction::GrantMonitorFrames, false,
        ).help("授权会把当前用户加入 Windows 的 Performance Log Users 组，Windows 将请求管理员确认；重新登录后生效。")),
        _ => Some(GroupRow::value("读取帧率", access)
            .help("已加入读取帧率所需的用户组；请重新登录 Windows，当前会话不再重复申请授权。")),
    }
}
pub(super) fn apply(st: &mut SettingsState, action: SettingAction) -> bool {
    st.popup = None;
    let o = &mut st.config.monitor_options;
    match action {
        SettingAction::Monitor(Action::OpenItem(item)) => {
            if !st.basic_ui.monitor_open.remove(&item) {
                st.basic_ui.monitor_open.insert(item);
            }
            false
        }
        SettingAction::Monitor(action) => {
            apply_compact(&mut st.config, action);
            true
        }
        SettingAction::ToggleMonitorFlag(f) => {
            toggle(&mut st.config, f);
            true
        }
        SettingAction::SetMonitorChoice(id, i) => {
            match id {
                Choice::Interval => o.interval_seconds = (i + 1).clamp(1, 2) as u8,
                Choice::Traffic => o.traffic_period = TrafficPeriod::ALL[i.min(3)],
                Choice::Core => {
                    o.core_display =
                        [CoreDisplay::Auto, CoreDisplay::Columns, CoreDisplay::Matrix][i.min(2)]
                }
                Choice::Process => {
                    o.process_view = [
                        MonitorProcessView::Auto,
                        MonitorProcessView::Compact,
                        MonitorProcessView::Detailed,
                    ][i.min(2)]
                }
                Choice::GpuSource => {
                    o.gpu_source = if i == 0 {
                        GpuUsageSource::Driver
                    } else {
                        GpuUsageSource::Windows
                    }
                }
                Choice::Smoothing => {
                    o.smoothing = [
                        CompactSmoothing::Off,
                        CompactSmoothing::Ten,
                        CompactSmoothing::Thirty,
                    ][i.min(2)]
                }
                Choice::CompactFigures(item) => {
                    if let Some(figures) = figure_choices(item).get(i) {
                        let f = figures.clone();
                        st.config
                            .edit_compact_monitor_reading(item, |r| r.figures = f);
                    }
                }
                Choice::CompactLayout(item) => st
                    .config
                    .edit_compact_monitor_reading(item, |r| r.figures_in_line = i != 0),
                Choice::CompactFrameIcon => st
                    .config
                    .edit_compact_monitor_reading(Item::Frames, |r| r.show_program_icon = i == 0),
                Choice::CompactDrives | Choice::Gpu => return false,
            };
            true
        }
        SettingAction::SetMonitorGpu(id) => {
            if id == 0 {
                o.gpu_key = None;
                o.gpu_name = None;
                true
            } else if let Some((key, name)) = st
                .basic_ui
                .monitor_gpus
                .iter()
                .find(|(k, _)| key_id(k) == id)
            {
                o.gpu_key = Some(key.clone());
                o.gpu_name = Some(name.clone());
                true
            } else {
                false
            }
        }
        SettingAction::GrantMonitorFrames => {
            let access = crate::monitor::frames::access_label();
            if access != "未授权" {
                st.basic_ui.status = access.into();
                return false;
            }
            if confirm_settings(
                st.hwnd,
                &st.config.language,
                "读取帧率需要把当前用户加入 Windows 的 Performance Log Users 组。Windows 会请求管理员确认，重新登录后生效。",
                "授权读取帧率",
            ) {
                st.basic_ui.status = match crate::monitor::frames::request_access() {
                    Ok(()) => "已发起授权，完成后重新登录 Windows 即可读取帧率".into(),
                    Err(e) => format!("帧率授权未完成：{e}"),
                };
            }
            false
        }
        _ => false,
    }
}
fn apply_compact(cfg: &mut GlintConfig, action: Action) {
    match action {
        Action::ToggleItem(item) => {
            cfg.edit_compact_monitor_reading(item, |r| r.visible = !r.visible)
        }
        Action::ToggleValue(item) => cfg.edit_compact_monitor_reading(item, |r| {
            if item.ring() {
                r.show_value = !r.show_value;
            }
        }),
        Action::Preset(full) => cfg.compact_monitor_preset(full),
        Action::DefaultDrive => {
            cfg.edit_compact_monitor_reading(Item::Storage, |r| r.drives.clear())
        }
        Action::ToggleDrive(key) => {
            if key.is_ascii_uppercase() {
                cfg.edit_compact_monitor_reading(Item::Storage, |r| {
                    if r.drives.is_empty() {
                        r.drives.push(glint_core::system_drive());
                    }
                    let drive = format!("{}:", key as char);
                    if let Some(i) = r.drives.iter().position(|d| *d == drive) {
                        r.drives.remove(i);
                    } else {
                        r.drives.push(drive);
                    }
                });
            }
        }
        Action::OpenItem(_) => {}
    }
}
pub(super) fn role_color(cfg: &GlintConfig, ui: &basics::UiState, role: MonitorRole) -> u32 {
    let doc = ui.theme(cfg);
    let pal = doc.palette();
    let c = MonitorColors::new(cfg, &pal, doc.kind().is_light()).role(role);
    ((c.r * 255.0).round() as u32) << 16
        | ((c.g * 255.0).round() as u32) << 8
        | (c.b * 255.0).round() as u32
}

fn toggle(cfg: &mut GlintConfig, f: Flag) {
    let o = &mut cfg.monitor_options;
    let v = match f {
        Flag::Cpu => &mut o.cpu,
        Flag::Gpu => &mut o.gpu,
        Flag::Memory => &mut o.memory,
        Flag::Download => &mut o.download,
        Flag::Upload => &mut o.upload,
        Flag::Storage => &mut o.storage,
        Flag::Power => &mut o.power,
        Flag::Frames => &mut o.frames,
        Flag::Temperatures => &mut o.temperatures,
    };
    *v = !*v;
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pending_frame_access_never_offers_a_second_elevation() {
        assert!(matches!(
            frame_access_row("未授权").unwrap().ctrl,
            RowCtrl::Button {
                action: SettingAction::GrantMonitorFrames,
                ..
            }
        ));
        assert!(matches!(
            frame_access_row("已授权，需重新登录").unwrap().ctrl,
            RowCtrl::Value("已授权，需重新登录")
        ));
        assert!(frame_access_row("已授权").is_none());
    }
    #[test]
    fn individual_compact_switches_never_turn_the_other_readings_on() {
        let mut c = GlintConfig::default();
        let pages = c.page_choices.clone();
        let tiles = c.control_tiles.clone();
        apply_compact(&mut c, Action::ToggleItem(Item::Cpu));
        assert_eq!(
            c.collapsed_pref().monitor_readings,
            Some([true, false, false, false])
        );
        apply_compact(&mut c, Action::ToggleItem(Item::Download));
        assert_eq!(
            c.collapsed_pref().monitor_readings,
            Some([true, false, false, true])
        );
        apply_compact(&mut c, Action::ToggleItem(Item::Cpu));
        assert_eq!(
            c.collapsed_pref().monitor_readings,
            Some([false, false, false, true])
        );
        apply_compact(&mut c, Action::ToggleItem(Item::Download));
        assert!(
            !c.collapsed_pref()
                .parts
                .iter()
                .find(|p| p.part == glint_core::CompactPart::Monitor)
                .unwrap()
                .shown
        );
        assert_eq!(c.page_choices, pages);
        assert_eq!(c.control_tiles, tiles);
    }
    #[test]
    fn shape_switches_and_json_keep_each_set_of_monitor_readings() {
        let mut c = GlintConfig::default();
        apply_compact(&mut c, Action::ToggleItem(Item::Cpu));
        c.select_compact_style(glint_core::CompactStyle::Capsule);
        apply_compact(&mut c, Action::ToggleItem(Item::Download));
        c.select_compact_style(glint_core::CompactStyle::Notch);
        assert_eq!(
            c.collapsed_pref().monitor_readings,
            Some([true, false, false, false])
        );
        let mut saved: GlintConfig =
            serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        saved.select_compact_style(glint_core::CompactStyle::Capsule);
        assert_eq!(
            saved.collapsed_pref().monitor_readings,
            Some([false, false, false, true])
        );
    }
    #[test]
    fn gpu_choices_keep_stable_keys_and_disconnected_selection() {
        let mut c = GlintConfig::default();
        let mut u = basics::UiState::default();
        u.monitor_gpus = vec![
            ("pci-one".into(), "Same model".into()),
            ("pci-two".into(), "Same model".into()),
        ];
        c.monitor_options.gpu_key = Some("missing".into());
        c.monitor_options.gpu_name = Some("Detached GPU".into());
        let choices = choices(Choice::Gpu, &c, &u);
        assert_eq!(choices.len(), 4);
        assert_ne!(key_id("pci-one"), key_id("pci-two"));
        assert_ne!(choices[1].0, choices[2].0);
        assert!(choices[1].0.ends_with("GPU 1") && choices[2].0.ends_with("GPU 2"));
        assert!(choices[3].0.contains("未连接"));
        assert!(!choices[3].0.contains("自动"));
    }
    #[test]
    fn english_gpu_choices_translate_prefixes_and_keep_model_names_literal() {
        let mut c = GlintConfig::default(); c.language = "en-US".into();
        let mut u = basics::UiState::default();
        u.monitor_gpus = vec![("a".into(), "独显 NVIDIA GeForce RTX 5060 Ti".into()), ("b".into(), "核显 控制台".into())];
        c.monitor_options.gpu_key = Some("missing".into());
        c.monitor_options.gpu_name = Some("独显 Device name".into());
        let list = choices(Choice::Gpu, &c, &u);
        assert_eq!(list[0].0, "Auto");
        assert_eq!(list[1].0, "Discrete NVIDIA GeForce RTX 5060 Ti");
        assert_eq!(list[2].0, "Integrated 控制台");
        assert_eq!(list[3].0, "Discrete Device name (disconnected; waiting)");
        assert_eq!(choice_label(Choice::Gpu, &c, &u), list[3].0);
    }
    #[test]
    fn figure_and_drive_menus_cover_combinations_without_changing_other_settings() {
        assert_eq!(figure_choices(Item::Cpu).len(), 3);
        assert_eq!(figure_choices(Item::Gpu).len(), 7);
        let mut c = GlintConfig::default();
        let size = c.page_size_pref(PageKind::Controls);
        let theme = c.theme;
        apply_compact(&mut c, Action::ToggleDrive(b'D'));
        assert_eq!(
            reading(&c, Item::Storage).drives,
            [glint_core::system_drive(), "D:".into()]
        );
        apply_compact(&mut c, Action::DefaultDrive);
        assert!(reading(&c, Item::Storage).drives.is_empty());
        apply_compact(&mut c, Action::Preset(true));
        assert!(reading(&c, Item::Frames).visible);
        assert_eq!(c.page_size_pref(PageKind::Controls), size);
        assert_eq!(c.theme, theme);
    }
}
