use std::fs::File;
use std::io::Write;
use std::path::Path;

use glint_core::{
    AgentPhase, AgentProvider, AgentSession, AppSnapshot, ClipEntry, Color4, DeviceBattery,
    DiskVolume, GlintConfig, GpuAdapterSample, IslandState, MonitorDetailKind, PageKind, PowerPlan,
    ProcEntry, ProviderUsage, ThemeKind, UsageSnapshot,
};
use glint_platform::{render_settings_preview_with_options,SettingsPreviewOptions,SettingsPreviewPopup};
use glint_render::{GlassDrawParams, render_ui_offscreen};
use glint_ui::{
    UiViewState, compact_width_hint, compute_layout, compute_orb_uniforms, draw_island_ui,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1CreateFactory,
    ID2D1Factory1, ID2D1RenderTarget,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11CreateDevice,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};
use windows::core::Interface;

fn write_bmp(path: &Path, w: u32, h: u32, bgra: &[u8]) {
    // Composite premultiplied BGRA onto a neutral dark slate desktop backdrop (#1E222B)
    let mut rgb_topdown = vec![0u8; (w * h * 3) as usize];
    for y in 0..h as usize {
        for x in 0..w as usize {
            let si = (y * w as usize + x) * 4;
            let b = bgra[si] as f32 / 255.0;
            let g = bgra[si + 1] as f32 / 255.0;
            let r = bgra[si + 2] as f32 / 255.0;
            let a = bgra[si + 3] as f32 / 255.0;
            let inv = 1.0 - a;
            let ob = ((b + (0x2B as f32 / 255.0) * inv).clamp(0.0, 1.0) * 255.0) as u8;
            let og = ((g + (0x22 as f32 / 255.0) * inv).clamp(0.0, 1.0) * 255.0) as u8;
            let or = ((r + (0x1E as f32 / 255.0) * inv).clamp(0.0, 1.0) * 255.0) as u8;
            let di = ((h as usize - 1 - y) * w as usize + x) * 3;
            rgb_topdown[di] = ob;
            rgb_topdown[di + 1] = og;
            rgb_topdown[di + 2] = or;
        }
    }
    let row_stride = ((w * 3 + 3) & !3) as usize;
    let img_size = row_stride * h as usize;
    let file_size = 54 + img_size;
    let mut hdr = [0u8; 54];
    hdr[0..2].copy_from_slice(b"BM");
    hdr[2..6].copy_from_slice(&(file_size as u32).to_le_bytes());
    hdr[10..14].copy_from_slice(&54u32.to_le_bytes());
    hdr[14..18].copy_from_slice(&40u32.to_le_bytes());
    hdr[18..22].copy_from_slice(&w.to_le_bytes());
    hdr[22..26].copy_from_slice(&h.to_le_bytes());
    hdr[26..28].copy_from_slice(&1u16.to_le_bytes());
    hdr[28..30].copy_from_slice(&24u16.to_le_bytes());
    hdr[34..38].copy_from_slice(&(img_size as u32).to_le_bytes());
    let mut f = File::create(path).unwrap();
    f.write_all(&hdr).unwrap();
    let pad = [0u8; 4];
    let pad_len = row_stride - (w * 3) as usize;
    for y in 0..h as usize {
        let start = y * (w * 3) as usize;
        f.write_all(&rgb_topdown[start..start + (w * 3) as usize])
            .unwrap();
        if pad_len > 0 {
            f.write_all(&pad[..pad_len]).unwrap();
        }
    }
}

fn sample_snapshot() -> AppSnapshot {
    let mut d = AppSnapshot::default();
    d.clock_hhmm = "12:46".into();
    d.clock_hhmmss = "12:46:56".into();
    d.controls.wifi_label = "5G".into();
    d.controls.wifi_connected = true;
    d.controls.bluetooth_on = true;
    d.controls.bt_connected_count = 1;
    d.controls.brightness_percent = 100;
    d.controls.volume_percent = 25;
    d.controls.power_plan = PowerPlan::Balanced;
    d.controls.batteries = vec![
        DeviceBattery {
            name: "PRO 2 LIGHTSPEED".into(),
            percent: 66,
            charging: false,
            kind_label: "鼠标".into(),
        },
        DeviceBattery {
            name: "WH-CH720N".into(),
            percent: 40,
            charging: false,
            kind_label: "耳机".into(),
        },
    ];
    d.monitor.cpu_percent = 28.0;
    d.monitor.sampled_at=100.0;
    d.monitor.cpu_state=glint_core::ReadingState::Ready;
    d.monitor.cpu_name="Demo CPU · 16 logical processors".into();
    d.monitor.cpu_frequency_mhz=Some(3450.0);
    d.monitor.cpu_temperature=Some(58.0);
    d.monitor.cpu_cores = vec![
        34.0, 18.0, 42.0, 16.0, 14.0, 22.0, 18.0, 24.0, 15.0, 25.0, 17.0, 26.0, 48.0, 21.0, 22.0,
        31.0,
    ];
    d.monitor.cpu_history = (0..40)
        .map(|i| 0.22 + 0.08 * ((i as f32) * 0.4).sin())
        .collect();
    d.monitor.mem_used_gb = 15.0;
    d.monitor.mem_state=glint_core::ReadingState::Ready;
    d.monitor.mem_cached_gb=Some(5.2);
    d.monitor.mem_commit_used_gb=Some(19.4);
    d.monitor.mem_commit_limit_gb=Some(40.0);
    d.monitor.mem_total_gb = 31.8;
    d.monitor.mem_percent = 47.0;
    d.monitor.mem_history = (0..40).map(|_| 0.47).collect();
    d.monitor.gpus = vec![GpuAdapterSample {
        name: "NVIDIA GeForce RTX 4070".into(),
        short_name: "RTX 4070".into(),
        util_percent: 8.0,
        vram_used_gb: 2.6,
        vram_total_gb: 12.0,
        history: (0..40)
            .map(|i| 0.08 + 0.03 * ((i as f32) * 0.3).cos())
            .collect(),
        key:"demo-discrete".into(),
        state:glint_core::ReadingState::Ready,
        kind:glint_core::GpuKind::Discrete,
        vram_available:true,
        driver_percent:Some(8.0),windows_percent:Some(7.0),
        temperature:Some(52.0),board_watts:Some(28.0),
        source:"演示 · 显卡驱动".into(),
        engines:vec![glint_core::GpuEngineSample{name:"3D".into(),percent:7.0},glint_core::GpuEngineSample{name:"复制".into(),percent:1.0},glint_core::GpuEngineSample{name:"视频解码".into(),percent:5.0}],
        ..Default::default()
    }];
    d.monitor.net_down_kbps = 3.0;
    d.monitor.net_up_kbps = 1.0;
    d.monitor.net_state=glint_core::ReadingState::Ready;
    d.monitor.net_down_kbps=3400.0;d.monitor.net_up_kbps=420.0;
    d.monitor.net_totals=Some((2.31e9,3.1e8));
    d.monitor.net_down_history = (0..40)
        .map(|i| if i % 7 == 0 { 0.4 } else { 0.06 })
        .collect();
    d.monitor.net_up_history = (0..40)
        .map(|i| if i % 11 == 0 { 0.3 } else { 0.03 })
        .collect();
    d.monitor.disks = vec![
        DiskVolume {
            mount: "C:".into(),
            used_gb: 251.0,
            total_gb: 399.0,
            name:"系统".into(),physical_id:Some(0),temperature:Some(41.0),
            ..Default::default()
        },
        DiskVolume {
            mount: "D:".into(),
            used_gb: 145.0,
            total_gb: 531.0,
            name:"数据".into(),physical_id:Some(1),temperature:Some(38.0),
            ..Default::default()
        },
    ];
    // Fixed fixtures only: this audit never reads the desktop, processes or account caches.
    d.monitor.top_cpu_procs = ["Editor", "Demo Browser", "Glint", "Music Player"]
        .iter()
        .enumerate()
        .map(|(i, name)| ProcEntry {
            pid: 100 + i as u32,
            name: (*name).into(),
            exe_path: String::new(),
            cpu_percent: 8.0 - i as f32 * 1.5,
            mem_mb: 320.0 - i as f32 * 40.0,
            icon_bgra: None,
            created_at:100+i as u64,members:vec![(100+i as u32,100+i as u64)],
            cpu_available:true,memory_available:true,
            ..Default::default()
        })
        .collect();
    d.monitor.top_mem_procs = d.monitor.top_cpu_procs.clone();
    d.monitor.process_state=glint_core::ReadingState::Ready;
    d.monitor.disk_state=glint_core::ReadingState::Ready;
    d.monitor.cpu_topology=d.monitor.cpu_cores.iter().enumerate().map(|(i,v)|glint_core::CpuCoreSample{
        id:i,processor_group:0,logical_number:i as u8,group:usize::from(i>=12),number:if i<12{i/2+1}else{i-11},
        tier:if i<12{glint_core::CoreTier::Performance}else{glint_core::CoreTier::Efficiency},thread:if i<12{Some(i%2+1)}else{None},
        usage_percent:Some(*v),frequency_mhz:Some(if i<12{3800.0}else{2200.0}),..Default::default()
    }).collect();
    d.monitor.power=glint_core::PowerSample{state:glint_core::ReadingState::Ready,watts:79.0,estimated:true,
        parts:vec![glint_core::PowerPart{key:"cpu".into(),name:"CPU".into(),watts:31.0,source:"演示".into()},
            glint_core::PowerPart{key:"gpu".into(),name:"GPU".into(),watts:48.0,source:"演示".into()}],..Default::default()};
    d.monitor.battery=Some(glint_core::MachineBattery{percent:82.0,charging:true,on_ac:true,..Default::default()});
    d.monitor.frames=glint_core::FrameSample{state:glint_core::ReadingState::Ready,fps:144.0,app:"Demo game".into(),refresh_hz:Some(165.0),..Default::default()};
    for i in 0..60{let at=41.0+i as f64;let t=i as f32;
        d.monitor.cpu_track.push(at,Some(28.0+(t*0.4).sin()*8.0));
        d.monitor.gpus[0].track.push(at,Some(8.0+(t*0.3).cos()*3.0));
        d.monitor.gpus[0].windows_track.push(at,Some(7.0+(t*0.3).cos()*2.0));
        d.monitor.net_down_track.push(at,Some(3.4e6+(t*0.25).sin()*1.7e6));d.monitor.net_up_track.push(at,Some(4.2e5+(t*0.22).cos()*2e5));
        d.monitor.power.history.push(at,Some(79.0+(t*0.3).sin()*12.0));d.monitor.frames.history.push(at,Some(144.0+(t*0.23).sin()*10.0));
    }
    d.hub.localsend_active = true;
    d.hub.localsend_alias = "Glint-PC".into();
    d.hub.localsend_port = 53317;
    d.hub.clips = vec![
        ClipEntry {
            id: 1,
            preview: "针对这个项目，我需要你帮我想想优化方案，主要就是页面布局，毛玻...".into(),
            full_text: "针对这个项目，我需要你帮我想想优化方案，主要就是页面布局、液态玻璃光学效果以及各个功能模块的深度移植细节。".into(),
            time_label: "44 分钟前".into(),
            kind_label: "文本".into(),
            source_app: "微信".into(),
            lines: 2,
            ..Default::default()
        },
        ClipEntry {
            id: 2,
            preview: "演示记录：今天的待办清单".into(),
            full_text: "演示记录：今天的待办清单".into(),
            time_label: "11月21日".into(),
            kind_label: "文本".into(),
            source_app: "记事本".into(),
            lines: 1,
            pinned: true,
            ..Default::default()
        },
    ];
    d.usage = UsageSnapshot {
        providers: ["Claude", "Codex", "Antigravity"]
            .iter()
            .map(|name| ProviderUsage {
                name: (*name).into(),
                plan_badge: "演示".into(),
                color: Color4::from_hex(0x88B0EE, 1.0),
                today_tokens: 12_000,
                week_tokens: 80_000,
                month_tokens: 160_000,
                today_cost_usd: 0.0,
                week_cost_usd: 0.0,
                month_cost_usd: 0.0,
                sessions_7d: 4,
                quota_fraction: Some(0.35),
                status_label: "演示数据".into(),
                primary_label: String::new(),
                primary_value: String::new(),
                primary_sub: String::new(),
                primary_frac: None,
                secondary_label: String::new(),
                secondary_value: String::new(),
                secondary_sub: String::new(),
                secondary_frac: None,
                top_models: Vec::new(),
            })
            .collect(),
        total_today_tokens: 36_000,
        total_week_tokens: 240_000,
        total_month_tokens: 480_000,
        total_week_cost_usd: 0.0,
        ..Default::default()
    };
    d.agents.sessions = vec![
        AgentSession {
            key: "a1".into(),
            provider: AgentProvider::Antigravity,
            phase: AgentPhase::Done,
            title: "实测 BrimDeck 动画和圆形图标".into(),
            directory: "BrimDeck".into(),
            model: "Gemini".into(),
            effort: "".into(),
            status_detail: "已完成".into(),
            resume_command: "agy open a1".into(),
            duration_sec: 61,
            age_sec: 2640,
            updated_epoch_sec: 1000,
                ..Default::default()
        },
        AgentSession {
            key: "a2".into(),
            provider: AgentProvider::Codex,
            phase: AgentPhase::Done,
            title: "System32".into(),
            directory: "System32".into(),
            model: "Codex".into(),
            effort: "".into(),
            status_detail: "状态未确认".into(),
            resume_command: "codex resume a2".into(),
            duration_sec: 15,
            age_sec: 3200,
            updated_epoch_sec: 900,
                ..Default::default()
        },
    ];
    d
}

fn dump(name: &str, state: &IslandState, data: &AppSnapshot, cfg: &GlintConfig, ui: &UiViewState) {
    dump_dpi(name, state, data, cfg, ui, 96 * cfg.panel_scale_pct / 100);
}

fn dump_dpi(
    name: &str,
    state: &IslandState,
    data: &AppSnapshot,
    cfg: &GlintConfig,
    ui: &UiViewState,
    dpi: u32,
) {
    dump_dpi_frame(name,state,data,cfg,ui,dpi,None);
}
fn dump_dpi_frame(name:&str,state:&IslandState,data:&AppSnapshot,cfg:&GlintConfig,ui:&UiViewState,dpi:u32,startup:Option<glint_core::startup::StartupFrame>) {
    let s = dpi as f32 / 96.0;
    let w = (state.canvas_width_dip * s).round() as u32;
    let h = (state.canvas_height_dip * s).round() as u32;
    let active_orbs =
        if cfg.agent_show_orbs && (!state.expanded || cfg.agent_expanded_vertical_orbs) {
            data.agents.active_count()
        } else {
            0
        };
    let placed=compute_layout(state, active_orbs);
    let layout=startup.map_or(placed,|frame|glint_ui::startup_layout(placed,state.edge,frame));
    let pal = cfg.panel_palette();
    let m = state.metrics();
    let orbs = compute_orb_uniforms(state, data, cfg, s, 0.5);
    let params = GlassDrawParams {
        canvas_w_px: w as f32,
        canvas_h_px: h as f32,
        dpi_scale: s,
        tall_factor: m.tall_factor,
        time_sec: 0.5,
        rect_left_px: layout.island.x * s,
        rect_top_px: layout.island.y * s,
        rect_w_px: layout.island.w * s,
        rect_h_px: layout.island.h * s,
        radius_top_px: layout.radius_top * s,
        radius_bot_px: layout.radius_bot * s,
        shoulder_px: layout.shoulder * s,
        refraction_mix: 0.0,
        is_glass: state.theme.is_glass(),
        is_light: state.theme.is_light(),
        shadow_opacity: 0.0,
        surface_top: pal.surface_top,
        surface_bot: pal.surface_bottom,
        rim_color: pal.rim,
        ripples: state.ripple_uniforms(),
        orbs,
        effects: glint_render::GlassEffects::from_palette(pal,state.edge,state.theme.is_glass()),
    };
    let mut bgra = render_ui_offscreen(w, h, dpi, &params, |f, d2d, p| {
        let content=startup.map_or(1.0,|frame|frame.content);if content<=0.001{return;}
        let clip=content<0.999&&p.push_round_clip_opacity(layout.island.x,layout.island.y,layout.island.w,layout.island.h,layout.radius_bot,content);
        draw_island_ui(f, d2d, p, state, data, cfg, ui, cfg.wave_color(), 0.5);
        if clip{p.pop_round_clip();}
    })
    .unwrap();
    if let Some(frame)=startup{for channel in &mut bgra{*channel=(*channel as f32*frame.opacity).round() as u8;}}
    let layout=placed; // A fixed crop for startup frames; the jumping dot never moves its HWND.

    // Crop around island with 12px margin
    let cx = ((layout.hit_bounds.x - 12.0) * s).floor().max(0.0) as u32;
    let cy = ((layout.hit_bounds.y - 6.0) * s).floor().max(0.0) as u32;
    let right = ((layout.hit_bounds.x + layout.hit_bounds.w + 12.0) * s)
        .ceil()
        .min(w as f32) as u32;
    let bottom = ((layout.hit_bounds.y + layout.hit_bounds.h + 12.0) * s)
        .ceil()
        .min(h as f32) as u32;
    let cw = right - cx;
    let ch = bottom - cy;
    let mut cropped = vec![0u8; (cw * ch * 4) as usize];
    for row in 0..ch {
        let src_off = (((cy + row) * w + cx) * 4) as usize;
        let dst_off = (row * cw * 4) as usize;
        cropped[dst_off..dst_off + (cw * 4) as usize]
            .copy_from_slice(&bgra[src_off..src_off + (cw * 4) as usize]);
    }
    let out_dir = output_dir();
    std::fs::create_dir_all(&out_dir).unwrap();
    write_bmp(&out_dir.join(format!("{name}.bmp")), cw, ch, &cropped);
}

fn preview_state(
    cfg: &GlintConfig,
    data: &AppSnapshot,
    page: PageKind,
    expanded: bool,
) -> IslandState {
    let mut state = IslandState::new(cfg.theme, cfg.expanded_refraction, cfg.music_page_enabled);
    state.hover_to_expand = cfg.hover_to_expand;
    state.set_visible_pages(&cfg.ordered_visible_pages());
    state.set_page_sizes(
        &cfg.page_sizes
            .iter()
            .map(|p| (p.kind, p.width_dip, p.height_dip))
            .collect::<Vec<_>>(),
    );
    state.apply_motion_prefs(
        cfg.animations_enabled,
        cfg.anim_duration_ms,
        cfg.expand_delay_ms,
        cfg.collapse_delay_ms,
        cfg.collapsed_height_dip,
    );
    state.apply_compact_style(cfg.compact_style, cfg.collapsed_width_dip);
    state.set_compact_width(compact_width_hint(data, cfg));
    state.set_edge_frame(cfg.collapsed_pref().edge,1920.0,1080.0);
    state.set_compact_depth(glint_ui::compact_config_extent(data,cfg).1);
    state.set_live_audio(
        cfg.audio_wave_enabled && data.audio.sound_active,
        data.audio.levels,
    );
    state.switch_page(page, false);
    state.set_expanded(expanded);
    for _ in 0..100 {
        state.tick(0.016);
    }
    state
}

fn main() {
    if std::env::args().any(|s|s=="--process-resume-audit") {audit_process_resume();return;}
    if std::env::args().any(|s|s=="--monitor-live-audit") {audit_monitor_live();return;}
    let data = sample_snapshot();
    let cfg = GlintConfig {
        theme: ThemeKind::Dark,
        ui_theme_mode: 2,
        ..GlintConfig::default()
    };
    if std::env::args().any(|s|s=="--compact-music-audit") {audit_compact_music(&cfg,&data);return;}
    if std::env::args().any(|s|s=="--compact-devices-audit") {audit_compact_devices(&cfg,&data);return;}
    if std::env::args().any(|s|s=="--reference-polish-audit") {audit_reference_polish(&cfg,&data);return;}
    if std::env::args().any(|s|s=="--basic-settings") {audit_basic_settings(&cfg,&data);return;}
    if std::env::args().any(|s|s=="--color-settings") {audit_color_settings(&cfg,&data);return;}
    if std::env::args().any(|s|s=="--settings-segments-audit") {audit_settings_segments(&cfg,&data);return;}
    if std::env::args().any(|s|s=="--controls-audit") {audit_controls_and_popups(&data);return;}
    if std::env::args().any(|s|s=="--hub-audit") {audit_hub(&data);return;}
    if std::env::args().any(|s|s=="--monitor-audit") {audit_monitor(&cfg,&data);return;}
    let mut ui = UiViewState::default();

    let mut state = preview_state(&cfg, &data, PageKind::Controls, false);
    dump("glint_collapsed", &state, &data, &cfg, &ui);

    state.set_expanded(true);
    for (name, page) in [
        ("glint_controls", PageKind::Controls),
        ("glint_monitor", PageKind::Monitor),
        ("glint_hub", PageKind::Hub),
        ("glint_usage", PageKind::Usage),
        ("glint_agents", PageKind::Agents),
    ] {
        state.switch_page(page, false);
        for _ in 0..100 {
            state.tick(0.016);
        }
        dump(name, &state, &data, &cfg, &ui);
    }

    // Verify Transfer Hub List view & Long-text Detail overlay
    state.switch_page(PageKind::Hub, false);
    for _ in 0..100 {
        state.tick(0.016);
    }
    let mut list_cfg = cfg.clone();
    list_cfg.clipboard_layout = glint_core::ClipLayoutKind::List;
    dump("glint_hub_list", &state, &data, &list_cfg, &ui);
    ui.clip_detail_idx = Some(0);
    dump("glint_hub_detail", &state, &data, &cfg, &ui);
    ui.clip_detail_idx = None;

    state.switch_page(PageKind::Monitor, false);
    for _ in 0..100 {
        state.tick(0.016);
    }
    ui.monitor_detail = Some(MonitorDetailKind::Cpu);
    dump("glint_monitor_detail", &state, &data, &cfg, &ui);

    // Also render real BrimDeck-grade Settings Center pages!
    for (name, tab) in [
        ("glint_settings_general", 0usize),
        ("glint_settings_compact", 1usize),
        ("glint_settings_theme", 3usize),
        ("glint_settings_expanded", 2usize),
        ("glint_settings_control_tiles", 5usize),
        ("glint_settings_devices", 12usize),
        ("glint_settings_hub", 7usize),
    ] {
        dump_settings(name, &cfg, tab);
    }

    audit_controls_matrix(&cfg, &data);
}

fn dump_settings(name: &str, cfg: &GlintConfig, tab: usize) {
    dump_settings_case(name, cfg, &sample_snapshot(), tab, 0.0, 96, 960.0, 1000.0);
}

fn audit_monitor(cfg:&GlintConfig,data:&AppSnapshot){
    let mut primary = cfg.clone(); primary.set_page_size(PageKind::Monitor, 780.0, 310.0);
    primary.monitor_palette = glint_core::MonitorPaletteKind::Ocean;
    let primary_state = preview_state(&primary, data, PageKind::Monitor, true);
    let mut transition = UiViewState::default(); transition.select_monitor_detail(Some(MonitorDetailKind::Cpu), true);
    for (name, frames) in [("start", 0), ("middle", 6), ("settled", 16)] {
        for _ in 0..frames { transition.tick(0.016); }
        dump_dpi(&format!("monitor_detail_crossfade_{name}"), &primary_state, data, &primary, &transition, 115);
    }
    let mut animated = data.clone(); animated.monitor.cpu_topology.iter_mut().for_each(|core| core.usage_percent = Some(90.0));
    let mut core_ui = UiViewState { monitor_expanded: true, monitor_detail: Some(MonitorDetailKind::Cpu), ..Default::default() };
    core_ui.sync_monitor(&data.monitor, &primary, true); core_ui.sync_monitor(&animated.monitor, &primary, true);
    for (name, dt) in [("start", 0.0), ("middle", 0.12), ("settled", 0.5)] {
        core_ui.step_monitor(dt);
        dump_dpi(&format!("monitor_expanded_core_animation_{name}"), &primary_state, &animated, &primary, &core_ui, 115);
    }
    // User's primary 780×310 DIP size, not a stretched image of an old preset.
    // Inspect every real drawing branch in both languages at the user's 120% scale.
    for lang in ["zh-CN", "en-US"] {
        for (theme_tag, theme) in [("dark", ThemeKind::Dark), ("light", ThemeKind::Light), ("glass", ThemeKind::Glass)] {
            let mut c = cfg.clone(); c.language = lang.into(); c.theme = theme;
            c.monitor_palette = glint_core::MonitorPaletteKind::Ocean;
            c.monitor_options.temperatures = true;
            c.set_page_size(PageKind::Monitor, 780.0, 310.0);
            let state = preview_state(&c, data, PageKind::Monitor, true);
            dump(&format!("monitor_primary_{theme_tag}_{lang}"), &state, data, &c, &UiViewState::default());
            dump_dpi(&format!("monitor_primary_{theme_tag}_{lang}_120pct"), &state, data, &c, &UiViewState::default(), 115);
            for k in MonitorDetailKind::ALL.into_iter().filter(|k| *k != MonitorDetailKind::Frames) {
                let u = UiViewState { monitor_detail: Some(k),
                    process_sort: if k == MonitorDetailKind::Memory { glint_core::ProcessSort::Memory } else { glint_core::ProcessSort::Cpu },
                    ..Default::default() };
                dump_dpi(&format!("monitor_primary_{theme_tag}_{}_{lang}_120pct", k.label()), &state, data, &c, &u, 115);
            }
        }
    }
    audit_monitor_primary_edges(&primary, data);
    let mut regression=data.clone();
    regression.monitor.mem_total_gb=31.78;regression.monitor.mem_used_gb=18.43;
    regression.monitor.mem_percent=18.43/31.78*100.0;regression.monitor.mem_cached_gb=Some(14.34);
    let mut mirror=regression.monitor.gpus[0].clone();mirror.key="demo-mirror".into();
    mirror.state=glint_core::ReadingState::Unavailable("No GPU engine counters".into());
    mirror.driver_percent=None;mirror.windows_percent=None;mirror.vram_available=false;
    mirror.engines.clear();mirror.track.clear();mirror.windows_track.clear();
    regression.monitor.gpus.push(mirror);
    for lang in ["zh-CN","en-US"] {
        let mut c=cfg.clone();c.language=lang.into();c.theme=ThemeKind::Light;
        c.monitor_options.temperatures=true;c.set_page_size(PageKind::Monitor,860.0,320.0);
        let state=preview_state(&c,&regression,PageKind::Monitor,true);
        dump(&format!("monitor_regression_duplicate_gpu_{lang}"),&state,&regression,&c,&UiViewState::default());
        let u=UiViewState{monitor_detail:Some(MonitorDetailKind::Memory),..Default::default()};
        dump(&format!("monitor_regression_cache_available_{lang}"),&state,&regression,&c,&u);
        c.set_page_size(PageKind::Monitor,480.0,160.0);
        let state=preview_state(&c,&regression,PageKind::Monitor,true);
        dump(&format!("monitor_regression_memory_minimum_{lang}"),&state,&regression,&c,&u);
    }
    for (tag,w,h) in [("minimum",480.0,150.0),("primary",780.0,310.0),("reference_default",760.0,240.0),
        ("maximum",1100.0,400.0),("narrow_tall",480.0,400.0),("legacy_default",620.0,220.0),("legacy_narrow",480.0,320.0)]{
        let mut c=cfg.clone();c.set_page_size(PageKind::Monitor,w,h);c.monitor_palette=glint_core::MonitorPaletteKind::Ocean;
        c.monitor_options.temperatures=true;
        let state=preview_state(&c,data,PageKind::Monitor,true);
        dump(&format!("monitor_{tag}"),&state,data,&c,&UiViewState::default());
        for k in MonitorDetailKind::ALL{
            let mut c=c.clone();c.monitor_options.frames=k==MonitorDetailKind::Frames;
            let u=UiViewState{monitor_detail:Some(k),process_sort:if k==MonitorDetailKind::Memory{glint_core::ProcessSort::Memory}else{glint_core::ProcessSort::Cpu},..Default::default()};
            let state=preview_state(&c,data,PageKind::Monitor,true);
            dump(&format!("monitor_{tag}_{}",k.label()),&state,data,&c,&u);
        }
    }
    let mut c=cfg.clone();c.monitor_palette=glint_core::MonitorPaletteKind::Ocean;c.monitor_options.frames=true;c.monitor_options.temperatures=true;
    for (tag,theme) in [("dark",ThemeKind::Dark),("light",ThemeKind::Light),("glass",ThemeKind::Glass)]{
        let mut c=c.clone();c.theme=theme;
        let state=preview_state(&c,data,PageKind::Monitor,true);
        dump(&format!("monitor_all_{tag}"),&state,data,&c,&UiViewState::default());
        dump_dpi(&format!("monitor_all_{tag}_144dpi"),&state,data,&c,&UiViewState::default(),144);
    }
    let mut unknown=data.clone();unknown.monitor=glint_core::MonitorSnapshot{sampled_at:100.0,..Default::default()};
    let state=preview_state(&c,&unknown,PageKind::Monitor,true);dump("monitor_unknown",&state,&unknown,&c,&UiViewState::default());
    let u=UiViewState{selected_proc_pid:Some(100),selected_proc_created:Some(100),selected_proc_entry:Some(data.monitor.top_cpu_procs[0].clone()),confirm_kill_pid:Some(100),..Default::default()};
    dump("monitor_process_confirmation",&state,data,&c,&u);
    let mut multiple=data.clone();let mut integrated=data.monitor.gpus[0].clone();integrated.key="demo-integrated".into();integrated.kind=glint_core::GpuKind::Integrated;
    integrated.name="Demo integrated GPU".into();integrated.short_name="Demo integrated".into();integrated.vram_available=false;integrated.vram_total_gb=0.0;integrated.shared_used_gb=Some(0.5);integrated.shared_total_gb=Some(16.0);
    multiple.monitor.gpus.push(integrated);
    let u=UiViewState{monitor_detail:Some(MonitorDetailKind::Gpu),selected_gpu_key:Some("demo-integrated".into()),..Default::default()};
    dump("monitor_multi_gpu",&state,&multiple,&c,&u);
    let mut partially_readable = data.clone();
    partially_readable.monitor.gpus[0].driver_percent = None;
    partially_readable.monitor.gpus[0].windows_percent = None;
    partially_readable.monitor.gpus[0].state = glint_core::ReadingState::Unavailable("Windows 暂未提供占用率".into());
    partially_readable.monitor.gpus[0].track.clear();
    partially_readable.monitor.gpus[0].windows_track.clear();
    dump("monitor_gpu_vram_without_usage", &state, &partially_readable, &c, &UiViewState { monitor_detail: Some(MonitorDetailKind::Gpu), ..Default::default() });
    let mut windows=c.clone();windows.monitor_options.gpu_source=glint_core::GpuUsageSource::Windows;
    dump("monitor_windows_gpu",&state,data,&windows,&UiViewState{monitor_detail:Some(MonitorDetailKind::Gpu),..Default::default()});
    let mut high=data.clone();high.monitor.cpu_percent=94.0;high.monitor.mem_percent=92.0;
    high.monitor.gpus[0].driver_percent=Some(96.0);high.monitor.gpus[0].util_percent=96.0;
    let mut custom=c.clone();custom.set_monitor_color(glint_core::MonitorRole::Cpu,Some(0xF0AA77));
    custom.monitor_options.warning_color=Some(0xFFBC66);custom.monitor_options.critical_color=Some(0xF57999);
    dump("monitor_custom_high_load",&state,&high,&custom,&UiViewState::default());
    let mut unknown_ui=UiViewState{monitor_detail:Some(MonitorDetailKind::Power),..Default::default()};
    dump("monitor_power_unavailable",&state,&unknown,&c,&unknown_ui);
    unknown_ui.monitor_detail=Some(MonitorDetailKind::Memory);dump("monitor_memory_unavailable",&state,&unknown,&c,&unknown_ui);
    let mut single=c.clone();single.monitor_options=glint_core::MonitorOptions{gpu:false,memory:false,download:false,upload:false,storage:false,power:false,..Default::default()};
    let state=preview_state(&single,data,PageKind::Monitor,true);dump("monitor_single_cpu",&state,data,&single,&UiViewState::default());
    single.monitor_options.cpu=false;single.monitor_show_processes=false;dump("monitor_empty",&state,data,&single,&UiViewState::default());
    let mut collapsed=c.clone();collapsed.compact_show_cpu=true;collapsed.compact_show_gpu=true;collapsed.compact_show_mem=true;collapsed.compact_show_net=true;collapsed.save_active_collapsed();
    let state=preview_state(&collapsed,data,PageKind::Monitor,false);
    dump("monitor_collapsed",&state,data,&collapsed,&UiViewState::default());dump("monitor_collapsed_unknown",&state,&unknown,&collapsed,&UiViewState::default());
    for (tag,palette) in [("theme",glint_core::MonitorPaletteKind::Theme),("warm",glint_core::MonitorPaletteKind::Warm),("graphite",glint_core::MonitorPaletteKind::Graphite),("load",glint_core::MonitorPaletteKind::Load)]{
        let mut c=c.clone();c.monitor_palette=palette;let state=preview_state(&c,data,PageKind::Monitor,true);dump(&format!("monitor_palette_{tag}"),&state,data,&c,&UiViewState::default());
    }
    for (tag,scroll) in [("colors",0.0),("display",490.0),("compact_sources",1100.0)]{
        dump_settings_case(&format!("monitor_settings_{tag}"),&c,data,6,scroll,96,960.0,900.0);
    }
    let mut full=collapsed.clone();full.compact_show_music=false;full.compact_show_quota=false;full.audio_wave_enabled=false;
    full.compact_monitor_preset(true);full.edit_compact_monitor_reading(glint_core::CompactMonitorItem::Storage,|r|r.drives=vec!["C:".into(),"D:".into()]);
    full.edit_compact_monitor_reading(glint_core::CompactMonitorItem::DownloadTotal,|r|r.visible=true);
    full.edit_compact_monitor_reading(glint_core::CompactMonitorItem::UploadTotal,|r|r.visible=true);
    let state=preview_state(&full,data,PageKind::Monitor,false);dump("monitor_compact_full",&state,data,&full,&UiViewState::default());
    let mut brief=full.clone();brief.compact_monitor_preset(false);let state=preview_state(&brief,data,PageKind::Monitor,false);dump("monitor_compact_brief",&state,data,&brief,&UiViewState::default());
    let mut manual=full.clone();manual.compact_auto_width=false;manual.collapsed_width_dip=238.0;manual.save_active_collapsed();
    let state=preview_state(&manual,data,PageKind::Monitor,false);dump("monitor_compact_manual_fit",&state,data,&manual,&UiViewState::default());
    let mut many=data.clone();many.monitor.cpu_topology=(0..128).map(|i|glint_core::CpuCoreSample{id:i,logical_number:(i%64) as u8,processor_group:(i/64) as u16,usage_percent:Some((i*13%100) as f32),..Default::default()}).collect();
    let mut matrix=full.clone();matrix.compact_monitor_preset(false);matrix.edit_compact_monitor_reading(glint_core::CompactMonitorItem::Columns,|r|r.visible=true);
    let state=preview_state(&matrix,&many,PageKind::Monitor,false);dump("monitor_compact_many_cores",&state,&many,&matrix,&UiViewState::default());
    let mut u=UiViewState::default();u.sync_monitor(&data.monitor,&full,true);let mut next=data.clone();next.monitor.cpu_percent=94.0;
    next.monitor.cpu_topology.iter_mut().for_each(|c|c.usage_percent=Some(80.0));u.sync_monitor(&next.monitor,&full,true);
    let state=preview_state(&full,&next,PageKind::Monitor,false);
    for (tag,step) in [("start",0.0),("middle",0.1),("settled",0.4)]{u.step_monitor(step);dump(&format!("monitor_compact_animation_{tag}"),&state,&next,&full,&u);}
    for lang in ["zh-CN","en-US"]{for (tag,theme) in [("dark",ThemeKind::Dark),("light",ThemeKind::Light)]{
        let mut c=full.clone();c.language=lang.into();c.theme=theme;
        let options=SettingsPreviewOptions{monitor_gpus:data.monitor.gpus.iter().map(|g|(g.key.clone(),g.name.clone())).collect(),
            monitor_drives:vec!["C:".into(),"D:".into()],..Default::default()};
        let end=dump_settings_options(&format!("monitor_settings_{tag}_{lang}_top"),&c,data,6,0.0,115,960.0,780.0,&options);
        dump_settings_options(&format!("monitor_settings_{tag}_{lang}_middle"),&c,data,6,end*0.5,115,960.0,780.0,&options);
        dump_settings_options(&format!("monitor_settings_{tag}_{lang}_end"),&c,data,6,end,115,960.0,780.0,&options);
        let state=preview_state(&c,data,PageKind::Monitor,true);dump(&format!("monitor_page_{tag}_{lang}"),&state,data,&c,&UiViewState::default());
    }}
    let mut options=SettingsPreviewOptions{monitor_gpus:data.monitor.gpus.iter().map(|g|(g.key.clone(),g.name.clone())).collect(),monitor_drives:vec!["C:".into(),"D:".into()],
        open_monitor_readings:vec![glint_core::CompactMonitorItem::Gpu,glint_core::CompactMonitorItem::Storage],..Default::default()};
    for lang in ["zh-CN", "en-US"] {
        for (tag, access) in [("pending", "已授权，需重新登录"), ("ready", "已授权")] {
            let mut c = full.clone(); c.language = lang.into();
            let access_options = SettingsPreviewOptions { monitor_frame_access: Some(access.into()), ..options.clone() };
            let end = dump_settings_options(&format!("monitor_frame_access_{tag}_{lang}_top"), &c, data, 6, 0.0, 115, 960.0, 780.0, &access_options);
            dump_settings_options(&format!("monitor_frame_access_{tag}_{lang}"), &c, data, 6, end, 115, 960.0, 780.0, &access_options);
        }
    }
    let end=dump_settings_options("monitor_settings_expanded_choices",&full,data,6,0.0,96,960.0,900.0,&options);
    for (tag,scroll,popup) in [("gpu",610.0,SettingsPreviewPopup::MonitorGpu),("color",0.0,SettingsPreviewPopup::MonitorColor(glint_core::MonitorRole::Cpu)),
        ("figures",end*0.65,SettingsPreviewPopup::MonitorFigures(glint_core::CompactMonitorItem::Gpu)),("drives",end*0.90,SettingsPreviewPopup::MonitorDrives)]{
        options.popup=Some(popup);dump_settings_options(&format!("monitor_popup_{tag}"),&full,data,6,scroll,96,960.0,900.0,&options);
    }
    println!("Monitor visual audit complete (fixed fixtures; no desktop capture).");
}

/// Fixed edge cases at the user's normal size, without opening any real app.
fn audit_monitor_primary_edges(cfg: &GlintConfig, data: &AppSnapshot) {
    for language in ["zh-CN", "en-US"] {
        let mut cfg = cfg.clone();
        cfg.language = language.into();
        cfg.monitor_options.temperatures = true;
        cfg.set_page_size(PageKind::Monitor, 780.0, 310.0);
        let state = preview_state(&cfg, data, PageKind::Monitor, true);
        let entry = data.monitor.top_cpu_procs[0].clone();
        let mut selected = UiViewState {
            selected_proc_pid: Some(entry.pid),
            selected_proc_created: Some(entry.created_at),
            selected_proc_entry: Some(entry),
            ..Default::default()
        };
        dump_dpi(&format!("monitor_primary_process_selected_{language}"), &state, data, &cfg, &selected, 115);
        selected.confirm_kill_pid = selected.selected_proc_pid;
        dump_dpi(&format!("monitor_primary_process_confirm_{language}"), &state, data, &cfg, &selected, 115);

        let mut many_disks = data.clone();
        many_disks.monitor.disks = (0..16).map(|index| DiskVolume {
            mount: format!("{}:", char::from(b'C' + index as u8)),
            name: if language == "en-US" { format!("Data volume {}", index + 1) } else { format!("数据分区 {}", index + 1) },
            used_gb: 80.0 + index as f32 * 8.0,
            total_gb: 300.0,
            physical_id: Some(index as u32),
            temperature: Some(35.0 + index as f32),
            ..Default::default()
        }).collect();
        for (tag, scroll) in [("top", 0), ("end", usize::MAX)] {
            let ui = UiViewState {
                monitor_detail: Some(MonitorDetailKind::Disk),
                monitor_disk_scroll: scroll,
                ..Default::default()
            };
            dump_dpi(&format!("monitor_primary_many_disks_{tag}_{language}"), &state, &many_disks, &cfg, &ui, 115);
        }
        let mut core_ui = UiViewState { monitor_detail: Some(MonitorDetailKind::Cpu), ..Default::default() };
        let layout = glint_ui::views::monitor::page_layout(compute_layout(&state, 0).body, &cfg, &core_ui);
        let card = layout.detail.unwrap().1;
        core_ui.hovered_pt = Some((card.x + 18.0, card.y + card.h - 30.0));
        dump_dpi(&format!("monitor_primary_core_tooltip_{language}"), &state, data, &cfg, &core_ui, 115);
        let mut load_cfg = cfg.clone();
        load_cfg.monitor_palette = glint_core::MonitorPaletteKind::Load;
        let memory_ui = UiViewState { monitor_detail: Some(MonitorDetailKind::Memory), process_sort: glint_core::ProcessSort::Memory, ..Default::default() };
        dump_dpi(&format!("monitor_primary_memory_load_{language}"), &state, data, &load_cfg, &memory_ui, 115);
        for kind in [MonitorDetailKind::Cpu, MonitorDetailKind::Gpu, MonitorDetailKind::Network, MonitorDetailKind::Power, MonitorDetailKind::Frames] {
            let mut c = cfg.clone(); c.monitor_options.frames = kind == MonitorDetailKind::Frames;
            let state = preview_state(&c, data, PageKind::Monitor, true);
            let mut ui = UiViewState { monitor_detail: Some(kind), ..Default::default() };
            let bounds = glint_ui::views::monitor::chart_hover_bounds(compute_layout(&state, 0).body, &data.monitor, &c, &ui).unwrap();
            for (tag, fraction) in [("middle", 0.5), ("right", 0.98)] {
                ui.hovered_pt = Some((bounds.x + bounds.w * fraction, bounds.y + 3.0));
                dump_dpi(&format!("monitor_hover_{}_{tag}_{language}", kind.label()), &state, data, &c, &ui, 115);
            }
        }
    }
}

/// Only native monitoring reads and offscreen drawing. Never migrate/save the
/// user's config, capture their desktop, drive UI or start FPS ETW/elevation.
fn audit_monitor_live() {
    use glint_core::{MonitorDemand, ReadingState};
    use windows::core::w;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, KEY_READ, RegOpenKeyExW, RegQueryValueExW, RegCloseKey};
    let config_path=GlintConfig::default_path();
    let mut cfg:GlintConfig=std::fs::read_to_string(&config_path).ok()
        .and_then(|s|serde_json::from_str(&s).ok()).unwrap_or_default();
    cfg.normalize_limits();
    let mut system_dark=true;
    unsafe {
        let mut key=Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER,w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),0,KEY_READ,&mut key).is_ok() {
            let mut value=0u32;let mut size=4;
            if RegQueryValueExW(key,w!("AppsUseLightTheme"),None,None,Some((&mut value as *mut u32).cast()),Some(&mut size)).is_ok() {system_dark=value==0;}
            let _=RegCloseKey(key);
        }
    }
    let mut data=AppSnapshot::default();
    data.clock_hhmm=glint_platform::hotkey::local_clock_hhmm();
    data.clock_hhmmss=glint_platform::hotkey::local_clock_hhmmss();
    let minute=glint_core::theme_resolver::parse_time(&data.clock_hhmm).unwrap_or(0);
    let doc=cfg.active_theme_document(system_dark,minute);cfg.theme=doc.kind();cfg.active_theme=Some(doc);
    let mut request=cfg.monitor_request(true,cfg.monitor_show_processes,false);
    // Read the seven native sources for comparison, regardless of tile visibility,
    // but leave frame tracing explicitly off, including on FPS-enabled configs.
    request.demand.0|=MonitorDemand::CPU|MonitorDemand::GPU|MonitorDemand::MEMORY|MonitorDemand::NETWORK|MonitorDemand::DISKS|MonitorDemand::POWER;
    request.demand.0&=!MonitorDemand::FRAMES;
    let mut reader=glint_platform::HardwareMonitor::new();reader.request(request);
    let until=std::time::Instant::now()+std::time::Duration::from_secs(8);
    while std::time::Instant::now()<until {reader.poll();std::thread::sleep(std::time::Duration::from_millis(100));}
    data.monitor=reader.snapshot().clone();
    data.monitor.frames.state=ReadingState::Unavailable("本次只读检查未启用帧率采集".into());
    let s=&data.monitor;
    let automatic=glint_core::select_monitor_gpu_with_previous(&s.gpus,None,s.automatic_gpu_key.as_deref());
    let report=serde_json::json!({"read_only":true,"desktop_capture":false,"fps_tracing":false,"config_written":false,
        "revision":s.revision,"theme":format!("{:?}",cfg.theme),"panel_scale_percent":cfg.panel_scale_pct,"gpu_key_configured":cfg.monitor_options.gpu_key,
        "gpu_key_automatic":automatic.map(|g|&g.key),"cpu_state":format!("{:?}",s.cpu_state),"cpu_percent":s.cpu_percent,"logical_processors":s.cpu_topology.len(),
        "memory":{"state":format!("{:?}",s.mem_state),"total_gb":s.mem_total_gb,"used_gb":s.mem_used_gb,"cached_gb":s.mem_cached_gb,
            "available_gb":(s.mem_total_gb-s.mem_used_gb).max(0.0),"meter_parts":glint_core::physical_memory_parts(s.mem_total_gb,s.mem_used_gb,s.mem_cached_gb)},
        "gpus":s.gpus.iter().map(|g|serde_json::json!({"key":g.key,"name":g.name,"state":format!("{:?}",g.state),"driver_percent":g.driver_percent,
            "windows_percent":g.windows_percent,"vram_available":g.vram_available,"vram_used_gb":g.vram_used_gb,"vram_total_gb":g.vram_total_gb})).collect::<Vec<_>>(),
        "network_state":format!("{:?}",s.net_state),"disk_state":format!("{:?}",s.disk_state),"disk_count":s.disks.len(),
        "power_state":format!("{:?}",s.power.state),"power_watts":s.power.state.ready().then_some(s.power.watts),"process_count":s.top_cpu_procs.len()});
    std::fs::create_dir_all(output_dir()).unwrap();
    std::fs::write(output_dir().join("live-readings.json"),serde_json::to_vec_pretty(&report).unwrap()).unwrap();
    println!("{}",serde_json::to_string_pretty(&report).unwrap());
    for lang in ["zh-CN","en-US"] {
        let mut c=cfg.clone();c.language=lang.into();
        c.set_page_size(PageKind::Monitor,780.0,310.0);
        let state=preview_state(&c,&data,PageKind::Monitor,true);
        dump(&format!("monitor_live_current_{lang}"),&state,&data,&c,&UiViewState::default());
        for k in c.monitor_options.shown().into_iter().filter(|k|*k!=MonitorDetailKind::Frames) {
            let u=UiViewState{monitor_detail:Some(k),..Default::default()};
            dump(&format!("monitor_live_current_{}_{lang}",k.label()),&state,&data,&c,&u);
        }
    }
    let mut automatic_cfg=cfg.clone();automatic_cfg.monitor_options.gpu_key=None;automatic_cfg.monitor_options.gpu_name=None;
    let state=preview_state(&automatic_cfg,&data,PageKind::Monitor,true);
    dump("monitor_live_automatic_gpu",&state,&data,&automatic_cfg,&UiViewState::default());
    dump_dpi("monitor_live_current_144dpi",&state,&data,&automatic_cfg,&UiViewState::default(),144);
    for (tag,w,h) in [("minimum",480.0,150.0),("primary",780.0,310.0),("reference_default",760.0,240.0),("maximum",1100.0,400.0)] {
        let mut c=automatic_cfg.clone();c.set_page_size(PageKind::Monitor,w,h);
        let state=preview_state(&c,&data,PageKind::Monitor,true);
        dump(&format!("monitor_live_size_{tag}"),&state,&data,&c,&UiViewState::default());
    }
    let options=SettingsPreviewOptions{monitor_gpus:glint_platform::monitor::gpu_choices(),monitor_drives:glint_platform::monitor::drive_choices(),..Default::default()};
    let end=dump_settings_options("monitor_live_settings_top",&cfg,&data,6,0.0,115,960.0,780.0,&options);
    dump_settings_options("monitor_live_settings_middle",&cfg,&data,6,end*0.5,115,960.0,780.0,&options);
    dump_settings_options("monitor_live_settings_end",&cfg,&data,6,end,115,960.0,780.0,&options);
    println!("Live monitor audit complete (native readings and offscreen panels only).");
}

fn audit_controls_matrix(cfg: &GlintConfig, data: &AppSnapshot) {
    let ui = UiViewState::default();
    for (tag, theme) in [
        ("dark", ThemeKind::Dark),
        ("light", ThemeKind::Light),
        ("glass", ThemeKind::Glass),
    ] {
        let mut themed = cfg.clone();
        themed.theme = theme;
        let state = preview_state(&themed, data, PageKind::Controls, true);
        dump(&format!("glint_controls_{tag}"), &state, data, &themed, &ui);
        themed.panel_scale_pct = 120;
        dump(
            &format!("glint_controls_{tag}_120pct"),
            &state,
            data,
            &themed,
            &ui,
        );
    }
    let state = preview_state(cfg, data, PageKind::Controls, true);
    dump_dpi("glint_controls_144dpi", &state, data, cfg, &ui, 144);

    for (tag, width, height) in [("minimum", 780.0, 290.0), ("resized", 824.0, 360.0)] {
        let mut resized = cfg.clone();
        resized.set_page_size(PageKind::Controls, width, height);
        let state = preview_state(&resized, data, PageKind::Controls, true);
        dump(
            &format!("glint_controls_{tag}"),
            &state,
            data,
            &resized,
            &ui,
        );
    }

    let mut empty = data.clone();
    empty.controls.batteries.clear();
    dump("glint_controls_no_devices", &state, &empty, cfg, &ui);
    dump_settings_case(
        "glint_settings_no_devices",
        cfg,
        &empty,
        12,
        0.0,
        96,
        960.0,
        760.0,
    );
    let mut single = data.clone();
    single.controls.batteries.truncate(1);
    dump("glint_controls_one_device", &state, &single, cfg, &ui);

    let mut four = data.clone();
    four.controls.batteries.extend([
        DeviceBattery {
            name: "Keychron K3 演示键盘".into(),
            percent: 25,
            charging: false,
            kind_label: "键盘".into(),
        },
        DeviceBattery {
            name: "本机电池".into(),
            percent: 12,
            charging: true,
            kind_label: "充电中".into(),
        },
    ]);
    dump("glint_controls_four_devices", &state, &four, cfg, &ui);
    let mut scrolled = ui.clone();
    scrolled.device_scroll_dip = 100.0;
    dump(
        "glint_controls_four_devices_scrolled",
        &state,
        &four,
        cfg,
        &scrolled,
    );

    let mut long = four.clone();
    long.controls.wifi_label = "Example Studio · 很长的无线网络名称".into();
    long.controls.batteries[0].name = "PRO 2 LIGHTSPEED · 演示长名称，不应遮挡电量".into();
    long.audio.has_session = true;
    long.audio.playing = true;
    long.audio.title = "测试长曲目名称是否在音乐磁贴内正确截断".into();
    long.audio.artist = "Demo Artist / 名称很长的演示艺术家".into();
    long.audio.sound_active = true;
    long.audio.levels = [0.55, 0.8, 0.65, 0.9, 0.45, 0.7];
    long.controls.volume_percent = 100;
    long.controls.brightness_percent = 0;
    let state = preview_state(cfg, &long, PageKind::Controls, true);
    dump("glint_controls_long_labels", &state, &long, cfg, &ui);
    let collapsed = preview_state(cfg, &long, PageKind::Controls, false);
    dump(
        "glint_collapsed_music_and_devices",
        &collapsed,
        &long,
        cfg,
        &ui,
    );

    let mut reordered = cfg.clone();
    reordered.control_tiles.swap(0, 7);
    reordered.device_prefs = long
        .controls
        .batteries
        .iter()
        .rev()
        .map(|b| glint_core::DevicePref::new_default(&b.name))
        .collect();
    reordered.device_prefs[0].color_hex = 0x9B7BFF;
    let state = preview_state(&reordered, &long, PageKind::Controls, true);
    dump("glint_controls_reordered", &state, &long, &reordered, &ui);
    dump_settings_case(
        "glint_settings_devices_long",
        &reordered,
        &long,
        12,
        0.0,
        96,
        960.0,
        1000.0,
    );
    dump_settings_case(
        "glint_settings_devices_minimum",
        &reordered,
        &long,
        12,
        160.0,
        96,
        840.0,
        600.0,
    );
    reordered.device_prefs[1].read_enabled = false;
    dump_settings_case(
        "glint_settings_device_read_disabled",
        &reordered,
        &long,
        12,
        0.0,
        96,
        960.0,
        1000.0,
    );

    let mut hidden = cfg.clone();
    for tile in &mut hidden.control_tiles {
        tile.visible = matches!(
            tile.kind,
            glint_core::ControlTileKind::Music
                | glint_core::ControlTileKind::Volume
                | glint_core::ControlTileKind::Wifi
        );
    }
    let state = preview_state(&hidden, data, PageKind::Controls, true);
    dump("glint_controls_hidden_tiles", &state, data, &hidden, &ui);
    for tile in &mut hidden.control_tiles {
        tile.visible = false;
    }
    dump("glint_controls_empty", &state, data, &hidden, &ui);

    let mut orb_data = data.clone();
    orb_data.agents.sessions = [
        AgentProvider::Codex,
        AgentProvider::Claude,
        AgentProvider::Antigravity,
    ]
    .into_iter()
    .enumerate()
    .map(|(i, provider)| AgentSession {
        key: format!("demo-{i}"),
        provider,
        phase: AgentPhase::Thinking,
        title: "演示任务".into(),
        directory: "Demo".into(),
        model: "Demo".into(),
        effort: String::new(),
        status_detail: "演示中".into(),
        resume_command: String::new(),
        duration_sec: 20,
        age_sec: 0,
        updated_epoch_sec: 1000,
                ..Default::default()
    })
    .collect();
    let expanded = preview_state(cfg, &orb_data, PageKind::Controls, true);
    dump("glint_controls_three_orbs", &expanded, &orb_data, cfg, &ui);
    let collapsed = preview_state(cfg, &orb_data, PageKind::Controls, false);
    dump(
        "glint_collapsed_three_orbs",
        &collapsed,
        &orb_data,
        cfg,
        &ui,
    );

    let mut motion = preview_state(cfg, &long, PageKind::Controls, false);
    motion.set_expanded(true);
    for _ in 0..2 {
        motion.tick(0.016);
    }
    dump("glint_controls_opening_32ms", &motion, &long, cfg, &ui);
    for _ in 0..3 {
        motion.tick(0.016);
    }
    dump("glint_controls_opening_80ms", &motion, &long, cfg, &ui);
    for _ in 0..30 {
        motion.tick(0.016);
    }
    motion.set_expanded(false);
    for _ in 0..4 {
        motion.tick(0.016);
    }
    dump("glint_controls_closing_64ms", &motion, &long, cfg, &ui);
    for _ in 0..8 {
        motion.tick(0.016);
    }
    dump("glint_controls_closing_192ms", &motion, &long, cfg, &ui);

    let mut light = cfg.clone();
    light.ui_theme_mode = 1;
    light.theme = ThemeKind::Light;
    dump_settings_case(
        "glint_settings_light",
        &light,
        data,
        5,
        0.0,
        96,
        960.0,
        1000.0,
    );
    dump_settings_case(
        "glint_settings_144dpi",
        cfg,
        data,
        0,
        0.0,
        144,
        960.0,
        800.0,
    );
    dump_settings_case(
        "glint_settings_general_scrolled",
        cfg,
        data,
        0,
        220.0,
        96,
        960.0,
        700.0,
    );
    dump_settings_case(
        "glint_settings_shortcuts",
        cfg,
        data,
        4,
        0.0,
        96,
        960.0,
        700.0,
    );
    dump_settings_case(
        "glint_settings_assistant_placeholder",
        cfg,
        data,
        10,
        0.0,
        96,
        960.0,
        700.0,
    );
}

#[allow(clippy::too_many_arguments)]
fn dump_settings_case(
    name: &str,
    cfg: &GlintConfig,
    data: &AppSnapshot,
    tab: usize,
    scroll: f32,
    dpi: u32,
    dip_w: f32,
    dip_h: f32,
) {
    dump_settings_options(name,cfg,data,tab,scroll,dpi,dip_w,dip_h,&SettingsPreviewOptions::default());
}
#[allow(clippy::too_many_arguments)]
fn dump_settings_options(name:&str,cfg:&GlintConfig,data:&AppSnapshot,tab:usize,scroll:f32,dpi:u32,dip_w:f32,dip_h:f32,
    options:&SettingsPreviewOptions)->f32 {
    let (w, h) = (
        (dip_w * dpi as f32 / 96.0).round() as u32,
        (dip_h * dpi as f32 / 96.0).round() as u32,
    );
    unsafe {
        let levels = [D3D_FEATURE_LEVEL_11_0];
        let mut dev = None;
        let mut ctx = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )
        .unwrap();
        let dev = dev.unwrap();
        let ctx = ctx.unwrap();
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let mut tex = None;
        dev.CreateTexture2D(&desc, None, Some(&mut tex)).unwrap();
        let tex = tex.unwrap();
        let dxgi: IDXGIDevice = dev.cast().unwrap();
        let fac: ID2D1Factory1 =
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
        let d2d_dev = fac.CreateDevice(&dxgi).unwrap();
        let d2d_ctx = d2d_dev
            .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
            .unwrap();
        let surf: IDXGISurface = tex.cast().unwrap();
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi as f32,
            dpiY: dpi as f32,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let target = d2d_ctx
            .CreateBitmapFromDxgiSurface(&surf, Some(&props))
            .unwrap();
        d2d_ctx.SetTarget(&target);
        d2d_ctx.SetDpi(dpi as f32, dpi as f32);
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();
        let rt: ID2D1RenderTarget = d2d_ctx.cast().unwrap();
        let report=render_settings_preview_with_options(
            &rt,
            &dwrite,
            cfg,
            &data.controls,
            tab,
            scroll,
            dip_w,
            dip_h,
            options,
        )
        .unwrap();
        d2d_ctx.SetTarget(None);

        let mut stg_desc = desc;
        stg_desc.Usage = D3D11_USAGE_STAGING;
        stg_desc.BindFlags = 0;
        stg_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut stg = None;
        dev.CreateTexture2D(&stg_desc, None, Some(&mut stg))
            .unwrap();
        let stg = stg.unwrap();
        ctx.CopyResource(&stg, &tex);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&stg, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .unwrap();
        let row_bytes = (w * 4) as usize;
        let mut bgra = vec![0u8; row_bytes * h as usize];
        let src = mapped.pData as *const u8;
        for y in 0..h as usize {
            std::ptr::copy_nonoverlapping(
                src.add(y * mapped.RowPitch as usize),
                bgra.as_mut_ptr().add(y * row_bytes),
                row_bytes,
            );
        }
        ctx.Unmap(&stg, 0);
        let out_dir = output_dir();
        std::fs::create_dir_all(&out_dir).unwrap();
        write_bmp(&out_dir.join(format!("{name}.bmp")), w, h, &bgra);
        println!("{name}: {} controls, {} sliders, end={:.0} DIP",report.interactive_controls,report.sliders,report.max_scroll);
        report.max_scroll
    }
}

fn audit_basic_settings(config:&GlintConfig,data:&AppSnapshot) {
    use glint_core::{AppRule,CompactPart,DisplayPreference,ProfileRule,ProfileRuleDisplay,HotkeyBinding,HotkeyKind};
    use glint_platform::dpi::{DisplayInfo,MonitorGeometry};
    let mut cfg=config.clone();cfg.normalize_limits();let profile=cfg.create_profile(false).unwrap();cfg.activate_profile(1);
    cfg.basic.profiles[0].name="日常使用 · 这是用来检查最长四十字符名称的配置 · 长标题".into();
    cfg.basic.profiles[1].name="工作 · Project and bilingual profile".into();
    let displays=vec![DisplayInfo{id:"primary-fixture".into(),name:"主显示器 · Demo Display".into(),device_name:"fixture1".into(),primary:true,
        geometry:MonitorGeometry{monitor_left:0,monitor_top:0,monitor_right:1920,monitor_bottom:1080,work_left:0,work_top:48,work_right:1920,work_bottom:1080,dpi:96,scale:1.0}},
        DisplayInfo{id:"secondary-fixture".into(),name:"副显示器 · Second display with a long label".into(),device_name:"fixture2".into(),primary:false,
        geometry:MonitorGeometry{monitor_left:-2560,monitor_top:0,monitor_right:0,monitor_bottom:1440,work_left:-2560,work_top:0,work_right:0,work_bottom:1400,dpi:144,scale:1.5}}];
    cfg.basic.display_primary=false;cfg.basic.displays=displays.iter().map(|d|DisplayPreference{id:d.id.clone(),name:d.name.clone(),shown:true,profile_id:if d.primary{None}else{Some(profile)}}).collect();
    cfg.basic.fullscreen_rules.push(AppRule{name:"Demo Video Player".into(),borderless:Some(0),..Default::default()});
    cfg.basic.profile_rules.push(ProfileRule{id:42,app:AppRule{name:"Long Demo Editor Name".into(),path:"D:\\Fixture\\Editor.exe".into(),..Default::default()},
        while_running:true,profile_id:profile,displays:vec![ProfileRuleDisplay{id:"secondary-fixture".into(),hidden:true,..Default::default()}],..Default::default()});
    cfg.auto_avoid=true;cfg.click_through=true;
    cfg.basic.hotkeys=vec![HotkeyBinding{kind:HotkeyKind::Move,modifiers:3,key:0},HotkeyBinding{kind:HotkeyKind::Resize,modifiers:5,key:0},HotkeyBinding{kind:HotkeyKind::Expand,modifiers:3,key:0x47}];
    let mut theme=glint_core::PanelThemeDocument::builtin(ThemeKind::Glass);theme.id="audit-theme".into();theme.name="演示玻璃主题".into();theme.name_en="Demo glass theme".into();
    theme.night=Some(serde_json::json!({"colors":{"surface":"#030508"}}));
    theme.daylight=Some(glint_core::theme_settings::ThemeDaylight{mode:"clock".into(),day:"06:45".into(),night:"18:30".into(),dusk_minutes:Some(60)});
    cfg.basic.panel_theme_id=theme.id.clone();cfg.basic.own_themes.push(theme.clone());
    let mut options=SettingsPreviewOptions{displays,open_pages:PageKind::ALL.to_vec(),open_parts:vec![CompactPart::Clock],advanced:true,show_window_rules:true,open_rules:vec![42],..Default::default()};
    for (locale,light) in [("zh-CN",false),("en-US",true)] {
        let mut themed=cfg.clone();themed.language=locale.into();themed.ui_theme_mode=if light{1}else{2};
        for (tag,tab) in [("general",0),("compact",1),("expanded",2),("theme",3),("shortcuts",4),("profiles",14)] {
            let end=dump_settings_options(&format!("basics_{tag}_{locale}_top"),&themed,data,tab,0.0,96,960.0,780.0,&options);
            if end>0.0{dump_settings_options(&format!("basics_{tag}_{locale}_middle"),&themed,data,tab,end*0.5,96,960.0,780.0,&options);
                dump_settings_options(&format!("basics_{tag}_{locale}_end"),&themed,data,tab,end,96,960.0,780.0,&options);}
        }
    }
    options.popup=Some(SettingsPreviewPopup::Help);dump_settings_options("basics_help",&cfg,data,0,0.0,96,960.0,780.0,&options);
    options.popup=Some(SettingsPreviewPopup::ThemeColor(0));dump_settings_options("basics_theme_color_popup",&cfg,data,3,560.0,115,960.0,780.0,&options);
    options.popup=Some(SettingsPreviewPopup::DayBegin);dump_settings_options("basics_daytime_popup",&cfg,data,3,0.0,96,960.0,780.0,&options);
    options.popup=None;let mut draft=theme;draft.derive_seed("accent",Color4::from_hex(0xA279F0,1.0));options.theme_draft=Some(draft);
    dump_settings_options("basics_theme_unsaved",&cfg,data,3,2800.0,96,840.0,600.0,&options);
    options.theme_draft=None;
    let mut low_contrast=cfg.clone();
    let edited=low_contrast.basic.own_themes.iter_mut().find(|doc|doc.id=="audit-theme").unwrap();
    edited.colors.insert("textPrimary".into(),"#111116".into());
    edited.colors.insert("accent".into(),"#171A20".into());
    edited.apps.insert("cpu".into(),"#13161B".into());
    let mut readable_options=options.clone();readable_options.advanced=false;readable_options.readability_open=true;
    let end=dump_settings_options("basics_theme_readability_top",&low_contrast,data,3,0.0,115,960.0,780.0,&readable_options);
    dump_settings_options("basics_theme_readability_middle",&low_contrast,data,3,end*0.5,115,960.0,780.0,&readable_options);
    let mut broken=cfg.clone();broken.basic.own_themes.iter_mut().find(|doc|doc.id=="audit-theme").unwrap().file_error=Some("fixture-theme.json: invalid color at colors.accent".into());
    dump_settings_options("basics_theme_broken_file",&broken,data,3,0.0,96,960.0,780.0,&SettingsPreviewOptions::default());
    let mut second_options=options.clone();second_options.reference_display=Some("secondary-fixture".into());
    let end=dump_settings_options("basics_compact_secondary_top",&cfg,data,1,0.0,144,960.0,780.0,&second_options);
    dump_settings_options("basics_compact_secondary_end",&cfg,data,1,end,144,960.0,780.0,&second_options);
    for (tag,pct,dpi) in [("80pct",80,77),("120pct",120,115),("200pct",200,192)]{
        let mut scaled=cfg.clone();scaled.panel_scale_pct=pct;
        dump_settings_options(&format!("basics_general_{tag}"),&scaled,data,0,0.0,dpi,840.0,650.0,&options);
    }
    let mut compact=cfg.clone();compact.click_through=false;compact.compact_show_clock=true;
    for edge in [glint_core::ScreenEdge::Top,glint_core::ScreenEdge::Bottom,glint_core::ScreenEdge::Left,glint_core::ScreenEdge::Right] {
        if let Some(p)=compact.basic.collapsed.iter_mut().find(|p|p.style==compact.compact_style){p.edge=edge;}
        let mut state=preview_state(&compact,data,PageKind::Controls,false);state.set_edge_frame(edge,1920.0,1080.0);state.settle_geometry();
        let r=compute_layout(&state,0).island;let mut ui=UiViewState::default();ui.hovered_pt=Some((r.x+3.0,r.y+r.h*0.5));
        dump(&format!("basics_collapsed_{edge:?}"),&state,data,&compact,&ui);
        state.set_expanded(true);state.settle_geometry();dump(&format!("basics_expanded_{edge:?}"),&state,data,&compact,&ui);
    }
    audit_color_settings(config,data);
}

fn audit_settings_segments(config: &GlintConfig, data: &AppSnapshot) {
    for (tag, locale, theme, dpi, width) in [
        ("dark_120", "zh-CN", 2, 115, 960.0),
        ("light_120", "zh-CN", 1, 115, 960.0),
        ("english_120", "en-US", 2, 115, 960.0),
        ("english_narrow", "en-US", 1, 144, 720.0),
    ] {
        let mut cfg = config.clone(); cfg.language = locale.into(); cfg.ui_theme_mode = theme;
        cfg.ui_font = "Microsoft YaHei UI".into(); cfg.on_maximized = 2;
        let options = SettingsPreviewOptions { show_window_rules: true, ..Default::default() };
        let end = dump_settings_options(&format!("settings_segments_general_{tag}"), &cfg, data, 0, 0.0, dpi, width, 780.0, &options);
        dump_settings_options(&format!("settings_segments_rules_{tag}"), &cfg, data, 0, end, dpi, width, 780.0, &options);
        dump_settings_options(&format!("settings_segments_monitor_{tag}"), &cfg, data, 6, 560.0, dpi, width, 780.0, &options);
        let end = dump_settings_options(&format!("settings_segments_expanded_{tag}"), &cfg, data, 2, 0.0, dpi, width, 780.0, &options);
        dump_settings_options(&format!("settings_segments_expanded_end_{tag}"), &cfg, data, 2, end, dpi, width, 780.0, &options);
    }
}

fn audit_color_settings(config:&GlintConfig,data:&AppSnapshot) {
    use glint_core::{ClockColorMode,CompactPart};
    let options=SettingsPreviewOptions{open_parts:vec![CompactPart::Clock],advanced:true,..Default::default()};
    for (tag,locale,light,width,dpi) in [("dark","zh-CN",false,960.0,96),("light","en-US",true,960.0,96),
        ("narrow","zh-CN",false,840.0,96),("120pct","zh-CN",false,960.0,115),("200pct","en-US",true,960.0,192)] {
        let mut cfg=config.clone();cfg.normalize_limits();cfg.language=locale.into();cfg.ui_theme_mode=if light{1}else{2};
        cfg.compact_show_clock=true;cfg.basic.clock_color_mode=ClockColorMode::Gradient;
        cfg.basic.clock_gradient=cfg.clock_gradient_presets()[0].1.clone();
        dump_settings_options(&format!("colors_clock_{tag}"),&cfg,data,1,600.0,dpi,width,720.0,&options);
        dump_settings_options(&format!("colors_theme_{tag}"),&cfg,data,3,320.0,dpi,width,720.0,&options);
        dump_settings_options(&format!("colors_wave_{tag}"),&cfg,data,13,0.0,dpi,width,720.0,&options);
    }
    let mut cfg=config.clone();cfg.normalize_limits();cfg.compact_show_clock=true;cfg.basic.clock_color_mode=ClockColorMode::Custom;
    let mut popup=options.clone();popup.popup=Some(SettingsPreviewPopup::ClockColor);
    dump_settings_options("colors_clock_custom_popup",&cfg,data,1,600.0,96,960.0,720.0,&popup);
    cfg.basic.clock_color_mode=ClockColorMode::Gradient;popup.popup=Some(SettingsPreviewPopup::GradientColor(1));
    dump_settings_options("colors_gradient_node_popup",&cfg,data,1,600.0,115,960.0,720.0,&popup);
    popup.popup=Some(SettingsPreviewPopup::DeviceColor(0,2));
    dump_settings_options("colors_device_popup",&cfg,data,12,0.0,96,960.0,720.0,&popup);
    popup.popup=Some(SettingsPreviewPopup::WaveColor);cfg.ui_theme_mode=1;cfg.language="en-US".into();
    dump_settings_options("colors_wave_custom_popup_light",&cfg,data,13,0.0,96,840.0,720.0,&popup);
    let mut theme=cfg.current_theme_document();theme.id="eight-gradients".into();
    theme.clock["gradients"]=serde_json::json!((0..8).map(|i|
        serde_json::json!({"name":format!("Preset {i}"),"nameEn":format!("Preset {i}"),"stops":["#FFB38A","#FF7EB3","#B69CFF"]})).collect::<Vec<_>>());
    cfg.basic.panel_theme_id=theme.id.clone();cfg.basic.own_themes.push(theme);cfg.basic.clock_gradient=cfg.clock_gradient_presets()[0].1.clone();
    dump_settings_options("colors_clock_eight_presets",&cfg,data,1,600.0,96,840.0,720.0,&options);
}

fn audit_controls_and_popups(data: &AppSnapshot) {
    use glint_core::{
        AppAudioGroup, AudioDetailsSnapshot, AudioOutputEndpoint, AudioOutputShape, CompactStyle,
    };
    use glint_platform::{ControlPopupKind, render_popup_preview_bgra};

    let out_dir = output_dir();
    std::fs::create_dir_all(&out_dir).unwrap();
    let ui = UiViewState::default();

    for (theme_tag, theme) in [("dark", ThemeKind::Dark), ("light", ThemeKind::Light)] {
        for (style_tag, style) in [
            ("capsule", CompactStyle::Capsule),
            ("notch", CompactStyle::Notch),
        ] {
            let mut cfg = GlintConfig::default();
            cfg.choose_builtin_theme(theme);
            cfg.select_compact_style(style);
            cfg.top_margin_dip = if style == CompactStyle::Capsule { 8.0 } else { 0.0 };
            cfg.normalize_limits();

            let mut state = preview_state(&cfg, data, PageKind::Controls, false);
            state.set_expanded(true);
            state.settle_geometry();
            dump_dpi(
                &format!("controls_{style_tag}_{theme_tag}"),
                &state,
                data,
                &cfg,
                &ui,
                144,
            );
        }
    }

    // Mid-morph Capsule snapshot to verify rounded top corners & clean clipping throughout animation
    let mut cap_cfg = GlintConfig::default();
    cap_cfg.choose_builtin_theme(ThemeKind::Dark);
    cap_cfg.select_compact_style(CompactStyle::Capsule);
    cap_cfg.top_margin_dip = 8.0;
    cap_cfg.normalize_limits();
    let mut mid_state = preview_state(&cap_cfg, data, PageKind::Controls, false);
    mid_state.set_expanded(true);
    for _ in 0..8 {
        mid_state.tick(0.016);
    }
    dump_dpi("controls_capsule_mid_morph", &mid_state, data, &cap_cfg, &ui, 144);

    // Mid-glide PowerMode pill snapshot (Saver -> Ultimate mid-flight) to verify smooth capsule travel
    let mut glide_state = preview_state(&cap_cfg, data, PageKind::Controls, false);
    glide_state.set_expanded(true);
    glide_state.settle_geometry();
    let mut glide_ui = UiViewState::default();
    glide_ui.sync_power_plan(glint_core::PowerPlan::Saver, false);
    glide_ui.sync_power_plan(glint_core::PowerPlan::Ultimate, true);
    for _ in 0..8 {
        glide_ui.tick(0.016);
    }
    let mut glide_data = data.clone();
    glide_data.controls.power_plan = glint_core::PowerPlan::Ultimate;
    dump_dpi(
        "controls_power_glide",
        &glide_state,
        &glide_data,
        &cap_cfg,
        &glide_ui,
        144,
    );

    // Sound Panel popup (matching Image 1 fixture)
    let sound_snap = AudioDetailsSnapshot {
        available: true,
        outputs: vec![
            AudioOutputEndpoint {
                id: "disp".into(),
                name: "H27T22S-3 Pro (NVIDIA High Definition Audio)".into(),
                shape: AudioOutputShape::Display,
                is_default: false,
            },
            AudioOutputEndpoint {
                id: "spk".into(),
                name: "扬声器 (7.1 Surround Sound)".into(),
                shape: AudioOutputShape::Speaker,
                is_default: true,
            },
        ],
        apps: vec![
            AppAudioGroup {
                key: "sys1".into(),
                name: "系统声音".into(),
                output_name: "H27T22S-3 Pro (NVIDIA High Definition Audio)".into(),
                volume: 0.90,
                muted: false,
                mixed: false,
                active: true,
                targets: vec![],
            },
            AppAudioGroup {
                key: "sys2".into(),
                name: "系统声音".into(),
                output_name: "扬声器 (7.1 Surround Sound)".into(),
                volume: 1.00,
                muted: false,
                mixed: false,
                active: true,
                targets: vec![],
            },
            AppAudioGroup {
                key: "agy".into(),
                name: "Antigravity".into(),
                output_name: "扬声器 (7.1 Surround Sound)".into(),
                volume: 0.72,
                muted: false,
                mixed: false,
                active: true,
                targets: vec![],
            },
        ],
    };
    let sound_kind = ControlPopupKind::SoundPanel(sound_snap);
    let timeout_kind = ControlPopupKind::ScreenTimeoutMenu {
        current_seconds: Some(300),
    };

    for (tag, is_light, is_glass) in [
        ("dark", false, false),
        ("light", true, false),
        ("glass", false, true),
    ] {
        let (w, h, bgra) =
            render_popup_preview_bgra(&sound_kind, is_light, is_glass, "Segoe UI Variable", 1.5)
                .unwrap();
        write_bmp(&out_dir.join(format!("popup_sound_{tag}.bmp")), w, h, &bgra);
        let (w, h, bgra) =
            render_popup_preview_bgra(&timeout_kind, is_light, is_glass, "Segoe UI Variable", 1.5)
                .unwrap();
        write_bmp(&out_dir.join(format!("popup_timeout_{tag}.bmp")), w, h, &bgra);
    }
    println!("Controls & popups visual audit complete.");
}

fn hub_audit_snapshot(base: &AppSnapshot) -> AppSnapshot {
    use glint_core::{
        ActiveTransferSnapshot, ClipKind, LocalSendPeerInfo, ShelfCategory, StagedFile,
        TransferPhase,
    };
    use std::path::PathBuf;

    let mut d = base.clone();
    // Create a crisp 36x24 synthetic thumbnail image (blue-cyan gradient)
    let (iw, ih) = (36u32, 24u32);
    let mut bgra = vec![0u8; (iw * ih * 4) as usize];
    for y in 0..ih {
        for x in 0..iw {
            let i = ((y * iw + x) * 4) as usize;
            let fx = x as f32 / (iw - 1) as f32;
            let fy = y as f32 / (ih - 1) as f32;
            bgra[i] = (235.0 - fx * 60.0) as u8;
            bgra[i + 1] = (145.0 + fy * 70.0) as u8;
            bgra[i + 2] = (50.0 + fx * 140.0) as u8;
            bgra[i + 3] = 255;
        }
    }

    d.hub.localsend_active = true;
    d.hub.localsend_alias = "Glint-PC".into();
    d.hub.localsend_port = 53317;
    d.hub.categories = vec![
        ShelfCategory {
            id: "work".into(),
            name: "工作".into(),
            color_hex: 0x5B9BFF,
            keep: true,
        },
        ShelfCategory {
            id: "todo".into(),
            name: "待办".into(),
            color_hex: 0x3FD398,
            keep: false,
        },
    ];
    d.hub.clips = vec![
        ClipEntry {
            id: 1,
            kind: ClipKind::Text,
            preview: "周五下午三点和设计组对齐液态玻璃中转站视觉稿".into(),
            full_text: "周五下午三点和设计组对齐液态玻璃中转站视觉稿\n重点核对 3 档高度排版与悬停操作".into(),
            time_label: "刚刚".into(),
            kind_label: "文本".into(),
            source_app: "微信".into(),
            lines: 2,
            pinned: true,
            categories: vec!["work".into()],
            ..Default::default()
        },
        ClipEntry {
            id: 2,
            kind: ClipKind::Link,
            preview: "https://github.com/localsend/protocol/blob/main/README.md".into(),
            full_text: "https://github.com/localsend/protocol/blob/main/README.md".into(),
            time_label: "2 分钟前".into(),
            kind_label: "链接".into(),
            source_app: "Edge".into(),
            lines: 1,
            categories: vec!["work".into()],
            ..Default::default()
        },
        ClipEntry {
            id: 3,
            kind: ClipKind::Code,
            preview: "let mut req = http_post(&peer, \"/api/localsend/v2/prepare-upload\", &body)?;".into(),
            full_text: "let mut req = http_post(&peer, \"/api/localsend/v2/prepare-upload\", &body)?;\nif req.status == 200 { upload_files(&peer, req)?; }".into(),
            time_label: "6 分钟前".into(),
            kind_label: "代码".into(),
            source_app: "VS Code".into(),
            lines: 2,
            ..Default::default()
        },
        ClipEntry {
            id: 4,
            kind: ClipKind::Color,
            preview: "#9CB9FF".into(),
            full_text: "#9CB9FF".into(),
            time_label: "14 分钟前".into(),
            kind_label: "颜色".into(),
            source_app: "Figma".into(),
            lines: 1,
            color_rgb: Some((156, 185, 255)),
            ..Default::default()
        },
        ClipEntry {
            id: 5,
            kind: ClipKind::Image,
            preview: "截图 1440×900".into(),
            full_text: String::new(),
            time_label: "21 分钟前".into(),
            kind_label: "图片".into(),
            source_app: "截图工具".into(),
            lines: 1,
            is_image: true,
            image_w: iw,
            image_h: ih,
            image_bgra: Some(bgra),
            ..Default::default()
        },
        ClipEntry {
            id: 6,
            kind: ClipKind::Text,
            preview: "顺丰单号 SF1482930471829（明天上午签收）".into(),
            full_text: "顺丰单号 SF1482930471829（明天上午签收）".into(),
            time_label: "1 小时前".into(),
            kind_label: "文本".into(),
            source_app: "记事本".into(),
            lines: 1,
            categories: vec!["todo".into()],
            ..Default::default()
        },
    ];
    d.hub.files = vec![
        StagedFile {
            id: 101,
            name: "Q4产品路线图.pptx".into(),
            path: PathBuf::from("C:\\Users\\demo\\Desktop\\Q4产品路线图.pptx"),
            size_bytes: 4_820_000,
            is_dir: false,
            item_count: 0,
            date_label: "11-25 09:42".into(),
            fresh_label: Some("来自 小米 14".into()),
            missing: false,
            accent_hex: 0xE08A5B,
        },
        StagedFile {
            id: 102,
            name: "设计交付包".into(),
            path: PathBuf::from("C:\\Users\\demo\\Desktop\\设计交付包"),
            size_bytes: 18_400_000,
            is_dir: true,
            item_count: 14,
            date_label: "11-24 20:15".into(),
            fresh_label: None,
            missing: false,
            accent_hex: 0xE6B555,
        },
        StagedFile {
            id: 103,
            name: "架构草图.png".into(),
            path: PathBuf::from("C:\\Users\\demo\\Desktop\\架构草图.png"),
            size_bytes: 1_260_000,
            is_dir: false,
            item_count: 0,
            date_label: "11-24 18:03".into(),
            fresh_label: None,
            missing: false,
            accent_hex: 0x5CC8FF,
        },
        StagedFile {
            id: 104,
            name: "已移动的旧压缩包.zip".into(),
            path: PathBuf::from("C:\\missing\\old.zip"),
            size_bytes: 9_100_000,
            is_dir: false,
            item_count: 0,
            date_label: "11-20 11:20".into(),
            fresh_label: None,
            missing: true,
            accent_hex: 0x9B7BFF,
        },
    ];
    d.hub.localsend_peers = vec![
        LocalSendPeerInfo {
            fingerprint: "fp-mi14".into(),
            alias: "小米 14".into(),
            device_model: "Xiaomi 14".into(),
            mobile: true,
            ip: "192.168.1.24".into(),
            port: 53317,
            https: true,
        },
        LocalSendPeerInfo {
            fingerprint: "fp-ipad".into(),
            alias: "iPad Pro".into(),
            device_model: "iPad".into(),
            mobile: true,
            ip: "192.168.1.31".into(),
            port: 53317,
            https: true,
        },
        LocalSendPeerInfo {
            fingerprint: "fp-desk".into(),
            alias: "书房台式机".into(),
            device_model: "Windows".into(),
            mobile: false,
            ip: "192.168.1.40".into(),
            port: 53317,
            https: true,
        },
    ];
    d.hub.active_transfer = Some(ActiveTransferSnapshot {
        peer_fingerprint: "fp-mi14".into(),
        peer_alias: "小米 14".into(),
        incoming: false,
        phase: TransferPhase::Running,
        fraction: 0.62,
        label: "正在发送 62%".into(),
        outcome: String::new(),
    });
    d
}

fn audit_hub(base: &AppSnapshot) {
    use glint_core::{IncomingTransferOffer, PageSizePref};

    let out_dir = output_dir();
    std::fs::create_dir_all(&out_dir).unwrap();
    let rich = hub_audit_snapshot(base);

    let make_state = |cfg: &mut GlintConfig, d: &AppSnapshot, w: f32, h: f32, theme: ThemeKind| {
        cfg.choose_builtin_theme(theme);
        cfg.page_sizes = vec![PageSizePref {
            kind: PageKind::Hub,
            width_dip: w,
            height_dip: h,
        }];
        cfg.normalize_limits();
        let mut st = preview_state(cfg, d, PageKind::Hub, true);
        st.settle_geometry();
        st
    };

    // 1. Default 620x220 Dark
    let mut cfg = GlintConfig::default();
    let st = make_state(&mut cfg, &rich, 620.0, 220.0, ThemeKind::Dark);
    let ui = UiViewState::default();
    dump_dpi("hub_default_dark", &st, &rich, &cfg, &ui, 144);

    // 2. Default 620x220 Light
    let mut cfg_l = GlintConfig::default();
    let st_l = make_state(&mut cfg_l, &rich, 620.0, 220.0, ThemeKind::Light);
    dump_dpi("hub_default_light", &st_l, &rich, &cfg_l, &ui, 144);

    // 3. Spacious 860x320 Dark (two-line clips & files + multi-select bottom action capsule)
    let mut cfg_s = GlintConfig::default();
    let st_s = make_state(&mut cfg_s, &rich, 860.0, 320.0, ThemeKind::Dark);
    let mut ui_sel = UiViewState::default();
    ui_sel.hub_selected_clips = vec![1, 3];
    dump_dpi("hub_spacious_dark", &st_s, &rich, &cfg_s, &ui_sel, 144);

    // 4. Compact 480x160 Dark (compact single-line + cycling "全部 ⌄" trigger)
    let mut cfg_c = GlintConfig::default();
    let st_c = make_state(&mut cfg_c, &rich, 480.0, 160.0, ThemeKind::Dark);
    dump_dpi("hub_compact_dark", &st_c, &rich, &cfg_c, &ui, 144);

    // 5. Railed 620x220 Dark (empty files & LocalSend OFF -> 38px right vertical rail)
    let mut railed = rich.clone();
    railed.hub.files.clear();
    railed.hub.localsend_active = false;
    railed.hub.localsend_peers.clear();
    railed.hub.active_transfer = None;
    let mut cfg_r = GlintConfig::default();
    let st_r = make_state(&mut cfg_r, &railed, 620.0, 220.0, ThemeKind::Dark);
    dump_dpi("hub_railed_dark", &st_r, &railed, &cfg_r, &ui, 144);

    // 6. Incoming LocalSend Offer inline card (NO right-side simplified orb!)
    let mut offer = rich.clone();
    offer.hub.active_transfer = None;
    offer.hub.incoming_offer = Some(IncomingTransferOffer {
        peer_fingerprint: "fp-mi14".into(),
        peer_alias: "小米 14".into(),
        mobile: true,
        file_count: 3,
        total_bytes: 12_450_000,
        is_text: false,
        summary: "3 个文件 · 11.9 MB".into(),
    });
    let mut cfg_o = GlintConfig::default();
    let st_o = make_state(&mut cfg_o, &offer, 620.0, 220.0, ThemeKind::Dark);
    dump_dpi("hub_offer_dark", &st_o, &offer, &cfg_o, &ui, 144);

    // 7. Hover actions on Color clip row (RGB / HSL / 存为文件 / ★)
    let layout = compute_layout(&st, 0);
    let mut ui_hov = UiViewState::default();
    // Row index 3 (4th clip: #9CB9FF color) at y = body.y + head(30) + 2 + 3 * row(26) + 12
    ui_hov.hovered_pt = Some((layout.body.x + 80.0, layout.body.y + 32.0 + 3.0 * 26.0 + 12.0));
    dump_dpi("hub_hover_dark", &st, &rich, &cfg, &ui_hov, 144);

    println!("Transfer Hub visual audit complete.");
}

fn output_dir() -> std::path::PathBuf {
    std::env::args_os()
        .nth(1)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/visual-audit")
        })
}

/// Real right-hand process CPU with the user's saved monitor settings. Only
/// offscreen drawing: no desktop capture, config writes, or FPS tracing.
fn audit_process_resume(){
    use glint_core::{MonitorDemand as D,MonitorRequest};
    use glint_core::monitor_linger::MonitorLinger;
    use glint_ui::views::monitor::{page_request,warm_request};
    use std::time::{Duration,Instant};
    let source:GlintConfig=std::fs::read_to_string(GlintConfig::default_path()).ok()
        .and_then(|text|serde_json::from_str(&text).ok()).unwrap_or_default();
    let mut cfg=source.for_display(source.resolve_display("",true,None,true));
    cfg.monitor_options.frames=false;
    let mut data=AppSnapshot::default();let mut ui=UiViewState::default();
    let mut state=preview_state(&cfg,&data,PageKind::Monitor,false);
    let mut m=glint_platform::HardwareMonitor::new();let mut linger=MonitorLinger::default();
    let mut report=Vec::new();let started=Instant::now();m.request(warm_request(&cfg));
    fn fresh(m:&mut glint_platform::HardwareMonitor,after:Option<f64>)->glint_core::MonitorSnapshot{
        let deadline=Instant::now()+Duration::from_secs(5);
        while Instant::now()<deadline{
            m.poll();let s=m.snapshot();
            if s.process_cpu_at.is_some_and(|at|after.is_none_or(|old|at>old))&&s.top_cpu_procs.iter().any(|p|p.cpu_available){return s.clone();}
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("Live right-hand process CPU never became available");
    }
    data.monitor=fresh(&mut m,None);
    report.push(serde_json::json!({"phase":"startup","right_cpu_ready_ms":started.elapsed().as_millis(),"ready_rows":data.monitor.top_cpu_procs.iter().filter(|p|p.cpu_available).count()}));
    state.set_expanded(true);
    for frame in 0..100{
        let page=page_request(&state,&cfg,&ui);assert!(page.demand.has(D::PROCESSES));
        m.request(linger.request(frame*16,Some(page),page,cfg.resource_mode));
        state.tick_panel(0.016);
    }
    ui.monitor_expanded=true;ui.sync_monitor(&data.monitor,&cfg,false);
    dump_dpi("process_cpu_first_open",&state,&data,&cfg,&ui,115);
    data.monitor=fresh(&mut m,data.monitor.process_cpu_at);
    dump_dpi("process_cpu_before_collapse",&state,&data,&cfg,&ui,115);
    for (tag,expires) in [("quick",false),("expired_linger",true)]{
        let before=data.monitor.clone();state.set_expanded(false);
        let page=page_request(&state,&cfg,&ui);
        let now=if expires{10_000}else{2_000};
        let mut r=cfg.monitor_request(false,false,true);r.merge(linger.request(now,None,page,cfg.resource_mode));m.request(r);
        for _ in 0..100{state.tick_panel(0.016);}
        let returning=if expires{
            let end=now+match cfg.resource_mode{0=>3_000,1=>10_000,_=>60_000};
            let mut r=cfg.monitor_request(false,false,true);r.merge(linger.request(end,None,page,cfg.resource_mode));
            assert!(!r.demand.has(D::PROCESSES));m.request(r);
            std::thread::sleep(Duration::from_millis(400));end+1
        }else{now+100};
        state.set_expanded(true);let started=Instant::now();
        for frame in 0..100{
            let page=page_request(&state,&cfg,&ui);let r=linger.request(returning+frame*16,Some(page),page,cfg.resource_mode);
            assert!(r.demand.has(D::PROCESSES));m.request(r);m.poll();data.monitor=m.snapshot().clone();
            assert!(data.monitor.top_cpu_procs.iter().any(|p|p.cpu_available));
            for p in &data.monitor.top_cpu_procs{
                if before.top_cpu_procs.iter().any(|old|old.cpu_available&&old.pid==p.pid&&old.created_at==p.created_at&&old.members==p.members){assert!(p.cpu_available);}
            }
            state.tick_panel(0.016);
            if frame==8||frame==16{dump_dpi(&format!("process_cpu_{tag}_frame_{frame}"),&state,&data,&cfg,&ui,115);}
        }
        dump_dpi(&format!("process_cpu_{tag}_cached"),&state,&data,&cfg,&ui,115);
        let after=data.monitor.process_cpu_at;data.monitor=fresh(&mut m,after);
        report.push(serde_json::json!({"phase":tag,"cached_cpu_kept_every_frame":true,"fresh_cpu_ms":started.elapsed().as_millis(),"ready_rows":data.monitor.top_cpu_procs.iter().filter(|p|p.cpu_available).count()}));
        dump_dpi(&format!("process_cpu_{tag}_fresh"),&state,&data,&cfg,&ui,115);
    }
    m.request(MonitorRequest::default());
    let report=serde_json::json!({"config_written":false,"desktop_capture":false,"fps_tracing":false,"resource_mode":cfg.resource_mode,"page_size":cfg.page_size_pref(PageKind::Monitor),"right_hand_process_cpu":report});
    std::fs::write(output_dir().join("process-resume-live.json"),serde_json::to_vec_pretty(&report).unwrap()).unwrap();
    println!("{}",serde_json::to_string_pretty(&report).unwrap());
}

/// BrimDeck screenshot-style fixtures, plus boot and live renderer frame timings.
fn audit_reference_polish(config:&GlintConfig,data:&AppSnapshot) {
    use glint_core::{CompactPart,CompactMonitorItem as Item,CompactMonitorReading as Reading,CompactStyle,ScreenEdge};
    let mut cfg=config.clone();cfg.select_compact_style(CompactStyle::Capsule);cfg.compact_auto_width=true;cfg.agent_show_orbs=false;cfg.compact_show_transfer=false;
    for part in [CompactPart::Music,CompactPart::Rings,CompactPart::Monitor,CompactPart::Devices,CompactPart::Clock]{cfg.set_compact_part(part,true);}
    let mut readings=vec![];for item in [Item::Cpu,Item::Gpu,Item::Memory,Item::Download]{let mut r=Reading::new(item);r.visible=true;r.show_value=item==Item::Download;readings.push(r);}cfg.set_compact_monitor_readings(readings);
    cfg.music_page_enabled=false;cfg.music_compact_text=2;cfg.music_pause_hide=0;cfg.music.track_notice=false;cfg.music.lyric_auto_width=false;cfg.device_show_figures=false;cfg.lyrics_offset_ms=0;cfg.audio_wave_enabled=false;
    cfg.basic.clock_style=glint_core::ClockStyle::Neon;cfg.compact_clock_seconds=true;
    cfg.basic.clock_color_mode=glint_core::basic_settings::ClockColorMode::Gradient;
    cfg.basic.clock_gradient=vec![0xF3AF9B,0xC99BF8];
    let mut data=data.clone();data.hub.transfer_progress=None;data.agents.sessions.clear();data.usage.providers.retain(|p|p.name=="Antigravity");
    data.clock_hhmmss="11:45:08".into();data.monitor.net_down_kbps=13.5;data.audio=glint_core::AudioSnapshot{has_session:true,playing:true,title:"晴天".into(),artist:"周杰伦".into(),source_app:"网易云音乐".into(),
        levels:[0.35,0.7,0.9,0.8,0.6,0.3],sound_active:true,
        media:glint_core::music::MediaState{position_sec:20.5,duration_sec:269.0,track_age_sec:20.0,lyrics:glint_core::music::parse_lrc("[00:10.00]故事的小黄花\n[00:20.00]也许我自己太在意 被抛弃\n[00:30.00]童年的荡秋千"),..Default::default()},..Default::default()};
    data.audio.cover_w=32;data.audio.cover_h=32;data.audio.cover_bgra=Some((0..32*32).flat_map(|i|if (i/32+i%32)%2==0{[80,140,190,255]}else{[110,170,220,255]}).collect::<Vec<_>>().into());
    let ui=UiViewState::default();
    for dpi in [96,120,144]{let state=preview_state(&cfg,&data,PageKind::Monitor,false);dump_dpi(&format!("reference_compact_headphone_dpi{dpi}"),&state,&data,&cfg,&ui,dpi);}
    let mut fallback=data.clone();fallback.controls.batteries.retain(|b|b.kind_label!="耳机");let state=preview_state(&cfg,&fallback,PageKind::Monitor,false);dump("reference_no_headphone_fallback",&state,&fallback,&cfg,&ui);
    cfg.audio_wave_enabled=true;let state=preview_state(&cfg,&data,PageKind::Monitor,false);dump("reference_music_wave",&state,&data,&cfg,&ui);
    let mut paused=state;paused.set_live_audio(false,[0.0;6]);for i in 0..=8{if i>0{paused.tick(0.033);}dump(&format!("reference_wave_pause_{i:02}"),&paused,&data,&cfg,&ui);}
    cfg.audio_wave_enabled=false;
    for edge in [ScreenEdge::Top,ScreenEdge::Bottom,ScreenEdge::Left,ScreenEdge::Right]{
        cfg.save_active_collapsed();cfg.basic.collapsed.iter_mut().find(|p|p.style==cfg.compact_style).unwrap().edge=edge;
        let state=preview_state(&cfg,&data,PageKind::Monitor,false);
        for (i,t) in [0.0,0.13,0.26,0.35,0.5,0.68,0.71,0.92,1.10,1.155,1.20,1.255,1.355].into_iter().enumerate(){
            dump_dpi_frame(&format!("reference_startup_{edge:?}_{i:02}"),&state,&data,&cfg,&ui,96,Some(glint_core::startup::frame(t,0.2)));
        }
    }
    cfg.save_active_collapsed();cfg.basic.collapsed.iter_mut().find(|p|p.style==cfg.compact_style).unwrap().edge=ScreenEdge::Top;
    let mut state=preview_state(&cfg,&data,PageKind::Monitor,false);
    for expanding in [true,false]{state.set_expanded(expanding);for i in 0..=18{if i>0{state.tick(1.0/60.0);}if i%3==0{dump(&format!("reference_morph_{expanding}_{i:02}"),&state,&data,&cfg,&ui);}}for _ in 0..100{state.tick(0.016);}}
    // Hidden native host: real persistent D3D/DirectWrite caches, not a new device per frame.
    let host=glint_platform::WindowHost::create(state.canvas_width_dip,state.canvas_height_dip,16.0).unwrap();host.set_visible(false);
    let (w,h)=host.pixel_size();let dpi=host.render_dpi();let s=dpi as f32/96.0;let mut renderer=glint_render::RenderContext::new(host.hwnd(),w,h,dpi).unwrap();
    let mut timings=vec![];
    for cycle in 0..6{state.set_expanded(cycle%2==0);for _ in 0..20{state.tick(1.0/60.0);let l=compute_layout(&state,0);let pal=cfg.panel_palette();
        let params=GlassDrawParams{canvas_w_px:w as f32,canvas_h_px:h as f32,dpi_scale:s,tall_factor:state.metrics().tall_factor,time_sec:0.5,rect_left_px:l.island.x*s,rect_top_px:l.island.y*s,rect_w_px:l.island.w*s,rect_h_px:l.island.h*s,radius_top_px:l.radius_top*s,radius_bot_px:l.radius_bot*s,shoulder_px:l.shoulder*s,refraction_mix:0.0,is_glass:false,is_light:false,shadow_opacity:0.0,surface_top:pal.surface_top,surface_bot:pal.surface_bottom,rim_color:pal.rim,ripples:state.ripple_uniforms(),orbs:compute_orb_uniforms(&state,&data,&cfg,s,0.5),effects:glint_render::GlassEffects::from_palette(pal,state.edge,false)};
        let start=std::time::Instant::now();let (draw,present)=renderer.render_frame_paced(&params,0,|f,d,p|draw_island_ui(f,d,p,&state,&data,&cfg,&ui,cfg.wave_color(),0.5));draw.unwrap();present.unwrap();if cycle>0{timings.push(start.elapsed().as_secs_f64()*1000.0);}
    }}
    timings.sort_by(f64::total_cmp);let mean=timings.iter().sum::<f64>()/timings.len() as f64;let p95=timings[timings.len()*95/100];let max=*timings.last().unwrap();
    let report=format!("Persistent renderer expand/collapse draw+present, hidden host, after warmup: samples={}, mean={mean:.3}ms, p95={p95:.3}ms, max={max:.3}ms. Does not include DWM/display refresh pacing or user input.\n",timings.len());
    std::fs::write(output_dir().join("render-timings.txt"),&report).unwrap();print!("{report}");
    println!("Reference compact/wave/boot/morph audit complete.");
}

/// Fixed data only. No application window, desktop capture, configuration writes or media commands.
fn audit_compact_music(config:&GlintConfig,data:&AppSnapshot) {
    let mut data=data.clone();data.agents.sessions.clear();
    data.audio.has_session=true;data.audio.playing=true;data.audio.title="来自 BrimDeck 的紧凑音乐排版".into();
    data.audio.artist="演示歌手".into();data.audio.source_app="演示播放器".into();
    data.audio.media=glint_core::music::MediaState {source_id:"Example.exe".into(),position_sec:43.0,duration_sec:215.0,
        sources:vec![glint_core::music::MediaSource{id:"Example.exe".into(),name:"演示播放器".into(),playing:true},glint_core::music::MediaSource{id:"Other.exe".into(),name:"其他播放器".into(),playing:false}],
        can_play_pause:true,can_prev:true,can_next:true,can_seek:true,can_repeat:true,can_shuffle:true,
        lyrics:glint_core::music::parse_lrc("[00:20.00]这是前一行歌词\n[00:40.00]当前歌词与原版一样紧凑\n[00:50.00]这是下一行歌词"),
        track_age_sec:10.0,..Default::default()};
    let mut cfg=config.clone();cfg.sync_music_choice(true);cfg.compact_show_transfer=false;cfg.agent_show_orbs=false;
    cfg.set_compact_part(glint_core::CompactPart::Monitor,true);cfg.set_compact_part(glint_core::CompactPart::Clock,true);
    cfg.set_compact_part(glint_core::CompactPart::Devices,true);
    for (theme,language,dpi,tag) in [(ThemeKind::Dark,"zh-CN",96,"dark-cn"),(ThemeKind::Light,"en-US",115,"light-en-120")] {
        cfg.choose_builtin_theme(theme);cfg.language=language.into();cfg.music_compact_text=0;cfg.compact_show_music=false;
        let state=preview_state(&cfg,&data,PageKind::Monitor,false);dump_dpi(&format!("compact_monitor_{tag}"),&state,&data,&cfg,&UiViewState::default(),dpi);
        cfg.select_compact_style(glint_core::CompactStyle::Capsule);cfg.compact_show_music=true;cfg.music_compact_text=2;
        let state=preview_state(&cfg,&data,PageKind::Music,false);dump_dpi(&format!("compact_music_{tag}"),&state,&data,&cfg,&UiViewState::default(),dpi);
        cfg.music_show_cover=true;cfg.music_layout_split=true;
        let state=preview_state(&cfg,&data,PageKind::Music,true);dump_dpi(&format!("music_columns_{tag}"),&state,&data,&cfg,&UiViewState::default(),dpi);
        cfg.music_layout_split=false;let state=preview_state(&cfg,&data,PageKind::Music,true);dump_dpi(&format!("music_stacked_{tag}"),&state,&data,&cfg,&UiViewState::default(),dpi);
        let mut minimum=cfg.clone();minimum.set_page_size(PageKind::Music,440.0,140.0);
        let state=preview_state(&minimum,&data,PageKind::Music,true);dump_dpi(&format!("music_minimum_{tag}"),&state,&data,&minimum,&UiViewState::default(),dpi);
        let mut spacious=cfg.clone();spacious.set_page_size(PageKind::Music,760.0,300.0);spacious.music_layout_split=true;
        let state=preview_state(&spacious,&data,PageKind::Music,true);dump_dpi(&format!("music_spacious_{tag}"),&state,&data,&spacious,&UiViewState::default(),dpi);
        cfg.music_show_cover=false;cfg.music_layout_split=false;cfg.music.centered=true;
        let state=preview_state(&cfg,&data,PageKind::Music,true);dump_dpi(&format!("music_centered_{tag}"),&state,&data,&cfg,&UiViewState::default(),dpi);
        cfg.music_show_cover=true;cfg.music_layout_split=true;
        for tab in [13,16,17,12] {
            let end=dump_settings_options(&format!("settings_{tab}_top_{tag}"),&cfg,&data,tab,0.0,dpi,960.0,780.0,&SettingsPreviewOptions::default());
            dump_settings_options(&format!("settings_{tab}_end_{tag}"),&cfg,&data,tab,end,dpi,960.0,780.0,&SettingsPreviewOptions::default());
        }
        cfg.select_compact_style(glint_core::CompactStyle::Notch);
    }
    cfg.music_compact_text=1;cfg.compact_auto_width=false;cfg.collapsed_width_dip=200.0;
    cfg.set_compact_part(glint_core::CompactPart::Music,true);
    let state=preview_state(&cfg,&data,PageKind::Music,false);dump("compact_narrow_whole_items",&state,&data,&cfg,&UiViewState::default());
    data.audio.playing=false;cfg.music_pause_hide=1;cfg.compact_auto_width=true;
    let state=preview_state(&cfg,&data,PageKind::Music,false);dump("compact_paused_cover_only",&state,&data,&cfg,&UiViewState::default());
    cfg.compact_auto_width=true;cfg.music_pause_hide=0;cfg.compact_show_music=false;cfg.compact_show_quota=false;cfg.compact_show_clock=false;cfg.compact_show_battery=false;
    for edge in [glint_core::ScreenEdge::Top,glint_core::ScreenEdge::Bottom,glint_core::ScreenEdge::Left,glint_core::ScreenEdge::Right] {
        cfg.save_active_collapsed();let pref=cfg.basic.collapsed.iter_mut().find(|p|p.style==cfg.compact_style).unwrap();pref.edge=edge;
        let state=preview_state(&cfg,&data,PageKind::Monitor,false);dump(&format!("compact_monitor_{edge:?}"),&state,&data,&cfg,&UiViewState::default());
    }
}

/// Compact fixtures only, including every original device glyph and NetEase lyric rendering.
fn audit_compact_devices(config:&GlintConfig,data:&AppSnapshot) {
    let mut data=data.clone();data.agents.sessions.clear();
    data.controls.batteries=[("Mouse","鼠标",100,false),("Keyboard","键盘",75,false),("WH-CH720N","耳机",40,false),
        ("AirPods Pro","耳机",20,false),("DualSense","手柄",10,false),("Surface Pen","笔",66,true),
        ("JBL","音箱",88,false),("iPhone","手机",0,true),("Unknown","蓝牙",255,false)]
        .into_iter().map(|(name,label,percent,charging)|DeviceBattery{name:name.into(),kind_label:label.into(),percent,charging}).collect();
    let mut cfg=config.clone();cfg.compact_show_transfer=false;cfg.agent_show_orbs=false;cfg.compact_auto_width=true;
    for part in [glint_core::CompactPart::Music,glint_core::CompactPart::Rings,glint_core::CompactPart::Monitor,glint_core::CompactPart::Clock,glint_core::CompactPart::Equalizer]{cfg.set_compact_part(part,false);}
    cfg.set_compact_part(glint_core::CompactPart::Devices,true);
    for theme in [ThemeKind::Dark,ThemeKind::Light] {
        cfg.choose_builtin_theme(theme);
        for style in [glint_core::CompactStyle::Notch,glint_core::CompactStyle::Capsule] {
            cfg.select_compact_style(style);cfg.compact_auto_width=true;
            for part in [glint_core::CompactPart::Music,glint_core::CompactPart::Rings,glint_core::CompactPart::Monitor,glint_core::CompactPart::Clock,glint_core::CompactPart::Equalizer]{cfg.set_compact_part(part,false);}
            cfg.set_compact_part(glint_core::CompactPart::Devices,true);
            for figures in [true,false] {cfg.device_show_figures=figures;
                for dpi in [96,115,144] {
                    let state=preview_state(&cfg,&data,PageKind::Monitor,false);
                    dump_dpi(&format!("devices_{theme:?}_{style:?}_figures_{figures}_dpi{dpi}"),&state,&data,&cfg,&UiViewState::default(),dpi);
                }
            }
        }
    }
    cfg.choose_builtin_theme(ThemeKind::Dark);cfg.select_compact_style(glint_core::CompactStyle::Capsule);
    cfg.device_show_figures=true;cfg.compact_auto_width=false;cfg.collapsed_width_dip=800.0;
    let state=preview_state(&cfg,&data,PageKind::Monitor,false);dump("devices_manual_centered",&state,&data,&cfg,&UiViewState::default());
    cfg.collapsed_width_dip=120.0;let state=preview_state(&cfg,&data,PageKind::Monitor,false);
    dump("devices_narrow_whole_slots",&state,&data,&cfg,&UiViewState::default());
    cfg.compact_auto_width=true;
    for height in [24.0,40.0,48.0] {cfg.collapsed_height_dip=height;
        let state=preview_state(&cfg,&data,PageKind::Monitor,false);dump(&format!("devices_row_height_{height}"),&state,&data,&cfg,&UiViewState::default());
    }
    cfg.collapsed_height_dip=32.0;
    cfg.select_compact_style(glint_core::CompactStyle::Notch);cfg.compact_auto_width=true;
    for part in [glint_core::CompactPart::Music,glint_core::CompactPart::Rings,glint_core::CompactPart::Monitor,glint_core::CompactPart::Clock,glint_core::CompactPart::Equalizer]{cfg.set_compact_part(part,false);}
    cfg.set_compact_part(glint_core::CompactPart::Devices,true);
    for edge in [glint_core::ScreenEdge::Top,glint_core::ScreenEdge::Bottom,glint_core::ScreenEdge::Left,glint_core::ScreenEdge::Right] {
        cfg.save_active_collapsed();let pref=cfg.basic.collapsed.iter_mut().find(|p|p.style==cfg.compact_style).unwrap();pref.edge=edge;
        let state=preview_state(&cfg,&data,PageKind::Monitor,false);dump(&format!("devices_edge_{edge:?}"),&state,&data,&cfg,&UiViewState::default());
    }
    cfg.save_active_collapsed();cfg.basic.collapsed.iter_mut().find(|p|p.style==cfg.compact_style).unwrap().edge=glint_core::ScreenEdge::Top;
    cfg.set_compact_part(glint_core::CompactPart::Music,true);cfg.music_compact_text=2;cfg.music.track_notice=false;cfg.music_page_enabled=false;cfg.lyrics_offset_ms=0;
    data.audio=glint_core::AudioSnapshot{has_session:true,playing:true,title:"晴天".into(),artist:"周杰伦".into(),source_app:"网易云音乐".into(),
        media:glint_core::music::MediaState{source_id:"cloudmusic.exe".into(),position_sec:20.0,duration_sec:269.0,track_age_sec:20.0,
            lyrics:glint_core::music::parse_lrc("[00:10.00]故事的小黄花\n[00:20.00]从出生那年就飘着\n[00:30.00]童年的荡秋千"),..Default::default()},..Default::default()};
    cfg.set_compact_part(glint_core::CompactPart::Monitor,true);cfg.set_compact_part(glint_core::CompactPart::Rings,true);
    let state=preview_state(&cfg,&data,PageKind::Monitor,false);dump("compact_netease_lyrics_with_devices",&state,&data,&cfg,&UiViewState::default());
    println!("Compact device and lyric fixture audit complete.");
}
