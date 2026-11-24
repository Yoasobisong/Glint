use std::fs::File;
use std::io::Write;
use std::path::Path;

use glint_core::{
    AgentPhase, AgentProvider, AgentSession, AppSnapshot, ClipEntry, Color4, DeviceBattery,
    DiskVolume, GlintConfig, GpuAdapterSample, IslandState, MonitorDetailKind, PageKind, PowerPlan,
    ThemeKind, scan_local_usage_with_config,
};
use glint_platform::{HardwareMonitor, render_settings_preview_on_target};
use glint_render::{GlassDrawParams, render_ui_offscreen};
use glint_ui::{UiViewState, compute_layout, compute_orb_uniforms, draw_island_ui};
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
        f.write_all(&rgb_topdown[start..start + (w * 3) as usize]).unwrap();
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
    d.controls.volume_percent = 35;
    d.controls.power_plan = PowerPlan::Ultimate;
    d.controls.batteries = vec![
        DeviceBattery { name: "PRO 2 LIGHTSPEED".into(), percent: 20, charging: false, kind_label: "鼠标".into() },
        DeviceBattery { name: "WH-CH720N".into(), percent: 70, charging: false, kind_label: "耳机".into() },
    ];
    d.monitor.cpu_percent = 28.0;
    d.monitor.cpu_cores = vec![34.0, 18.0, 42.0, 16.0, 14.0, 22.0, 18.0, 24.0, 15.0, 25.0, 17.0, 26.0, 48.0, 21.0, 22.0, 31.0];
    d.monitor.cpu_history = (0..40).map(|i| 0.22 + 0.08 * ((i as f32) * 0.4).sin()).collect();
    d.monitor.mem_used_gb = 15.0;
    d.monitor.mem_total_gb = 31.8;
    d.monitor.mem_percent = 47.0;
    d.monitor.mem_history = (0..40).map(|_| 0.47).collect();
    d.monitor.gpus = vec![GpuAdapterSample {
        name: "NVIDIA GeForce RTX 4070".into(),
        short_name: "RTX 4070".into(),
        util_percent: 8.0,
        vram_used_gb: 2.6,
        vram_total_gb: 12.0,
        history: (0..40).map(|i| 0.08 + 0.03 * ((i as f32) * 0.3).cos()).collect(),
    }];
    d.monitor.net_down_kbps = 3.0;
    d.monitor.net_up_kbps = 1.0;
    d.monitor.net_down_history = (0..40).map(|i| if i % 7 == 0 { 0.4 } else { 0.06 }).collect();
    d.monitor.net_up_history = (0..40).map(|i| if i % 11 == 0 { 0.3 } else { 0.03 }).collect();
    d.monitor.disks = vec![
        DiskVolume { mount: "C:".into(), used_gb: 251.0, total_gb: 399.0 },
        DiskVolume { mount: "D:".into(), used_gb: 145.0, total_gb: 531.0 },
    ];
    // Sample REAL running Windows processes with REAL extracted 16x16 EXE shell icons!
    let mut hw = HardwareMonitor::new();
    let real_mon = hw.sample(true);
    d.monitor.top_cpu_procs = real_mon.top_cpu_procs;
    d.monitor.top_mem_procs = real_mon.top_mem_procs;
    d.hub.localsend_active = true;
    d.hub.localsend_alias = "Glint-PC".into();
    d.hub.localsend_port = 53317;
    d.hub.clips = vec![
        ClipEntry { id: 1, preview: "针对这个项目，我需要你帮我想想优化方案，主要就是页面布局，毛玻...".into(), full_text: "针对这个项目，我需要你帮我想想优化方案，主要就是页面布局、液态玻璃光学效果以及各个功能模块的深度移植细节。".into(), time_label: "44 分钟前".into(), kind_label: "文本".into(), pinned: false, is_image: false, image_w: 0, image_h: 0, image_bgra: None },
        ClipEntry { id: 2, preview: "sk-88cd87563fc04ad599b2172cee94ca1b".into(), full_text: "sk-88cd87563fc04ad599b2172cee94ca1b".into(), time_label: "11月21日".into(), kind_label: "文本".into(), pinned: true, is_image: false, image_w: 0, image_h: 0, image_bgra: None },
    ];
    // Sample REAL Usage (including read-only BrimDeck usage-last-seen.json live quota & balance!)
    let cfg_default = GlintConfig::default();
    d.usage = scan_local_usage_with_config(&cfg_default);
    d.agents.sessions = vec![
        AgentSession {
            key: "a1".into(), provider: AgentProvider::Antigravity, phase: AgentPhase::Done,
            title: "实测 BrimDeck 动画和圆形图标".into(), directory: "BrimDeck".into(),
            model: "Gemini".into(), effort: "".into(), status_detail: "已完成".into(),
            resume_command: "agy open a1".into(),
            duration_sec: 61, age_sec: 2640, updated_epoch_sec: 1000,
        },
        AgentSession {
            key: "a2".into(), provider: AgentProvider::Codex, phase: AgentPhase::Done,
            title: "System32".into(), directory: "System32".into(),
            model: "Codex".into(), effort: "".into(), status_detail: "状态未确认".into(),
            resume_command: "codex resume a2".into(),
            duration_sec: 15, age_sec: 3200, updated_epoch_sec: 900,
        },
    ];
    d
}

fn dump(name: &str, state: &IslandState, data: &AppSnapshot, cfg: &GlintConfig, ui: &UiViewState) {
    let w = IslandState::MAX_CANVAS_WIDTH as u32;
    let h = IslandState::MAX_CANVAS_HEIGHT as u32;
    let layout = compute_layout(state, data.agents.active_count());
    let pal = state.theme.palette();
    let m = state.metrics();
    let orbs = compute_orb_uniforms(state, data, cfg, 1.0, 0.5);
    let params = GlassDrawParams {
        canvas_w_px: w as f32,
        canvas_h_px: h as f32,
        dpi_scale: 1.0,
        tall_factor: m.tall_factor,
        time_sec: 0.5,
        rect_left_px: layout.island.x,
        rect_top_px: layout.island.y,
        rect_w_px: layout.island.w,
        rect_h_px: layout.island.h,
        radius_top_px: layout.radius_top,
        radius_bot_px: layout.radius_bot,
        shoulder_px: layout.shoulder,
        refraction_mix: 0.0,
        is_glass: state.theme.is_glass(),
        is_light: state.theme.is_light(),
        shadow_opacity: pal.shadow_opacity,
        surface_top: pal.surface_top,
        surface_bot: pal.surface_bottom,
        rim_color: pal.rim,
        ripples: [[0.0; 4]; 2],
        orbs,
    };
    let bgra = render_ui_offscreen(w, h, 96, &params, |f, d2d, p| {
        draw_island_ui(f, d2d, p, state, data, cfg, ui, Color4::from_hex(0x38A3FF, 1.0), 0.5);
    })
    .unwrap();

    // Crop around island with 12px margin
    let cx = (layout.island.x as i32 - 12).max(0) as u32;
    let cy = (layout.island.y as i32 - 6).max(0) as u32;
    let cw = ((layout.island.w as u32) + 24).min(w - cx);
    let ch = ((layout.island.h as u32) + 18).min(h - cy);
    let mut cropped = vec![0u8; (cw * ch * 4) as usize];
    for row in 0..ch {
        let src_off = (((cy + row) * w + cx) * 4) as usize;
        let dst_off = (row * cw * 4) as usize;
        cropped[dst_off..dst_off + (cw * 4) as usize]
            .copy_from_slice(&bgra[src_off..src_off + (cw * 4) as usize]);
    }
    let out_dir = Path::new(r"C:\Users\syq\.gemini\antigravity\brain\3ee21815-6f66-487a-8bc9-ec54af957382\scratch");
    let _ = std::fs::create_dir_all(out_dir);
    write_bmp(&out_dir.join(format!("{name}.bmp")), cw, ch, &cropped);
}

fn main() {
    let data = sample_snapshot();
    let cfg = GlintConfig::default();
    let mut ui = UiViewState::default();

    let mut state = IslandState::new(ThemeKind::Dark, true, false);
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
        ("glint_settings_hub", 7usize),
    ] {
        dump_settings(name, &cfg, tab);
    }
}

fn dump_settings(name: &str, cfg: &GlintConfig, tab: usize) {
    let (w, h) = (920u32, 680u32);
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
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let mut tex = None;
        dev.CreateTexture2D(&desc, None, Some(&mut tex)).unwrap();
        let tex = tex.unwrap();
        let dxgi: IDXGIDevice = dev.cast().unwrap();
        let fac: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
        let d2d_dev = fac.CreateDevice(&dxgi).unwrap();
        let d2d_ctx = d2d_dev.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE).unwrap();
        let surf: IDXGISurface = tex.cast().unwrap();
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let target = d2d_ctx.CreateBitmapFromDxgiSurface(&surf, Some(&props)).unwrap();
        d2d_ctx.SetTarget(&target);
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();
        let rt: ID2D1RenderTarget = d2d_ctx.cast().unwrap();
        render_settings_preview_on_target(&rt, &dwrite, cfg, tab, w as f32, h as f32).unwrap();
        d2d_ctx.SetTarget(None);

        let mut stg_desc = desc;
        stg_desc.Usage = D3D11_USAGE_STAGING;
        stg_desc.BindFlags = 0;
        stg_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut stg = None;
        dev.CreateTexture2D(&stg_desc, None, Some(&mut stg)).unwrap();
        let stg = stg.unwrap();
        ctx.CopyResource(&stg, &tex);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&stg, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).unwrap();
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
        let out_dir = Path::new(r"C:\Users\syq\.gemini\antigravity\brain\3ee21815-6f66-487a-8bc9-ec54af957382\scratch");
        write_bmp(&out_dir.join(format!("{name}.bmp")), w, h, &bgra);
    }
}
