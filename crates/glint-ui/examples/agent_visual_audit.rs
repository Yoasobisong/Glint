use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use glint_core::{
    AgentPhase, AgentProvider, AgentSession, AgentSnapshot, AppSnapshot, GlintConfig, IslandState,
    PageKind, ThemeKind,
};
use glint_platform::{SettingsPreviewOptions, render_settings_preview_with_options};
use glint_render::{GlassDrawParams, render_ui_offscreen};
use glint_ui::{
    UiViewState, compute_orb_uniforms, draw_island_ui,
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

fn out_dir() -> PathBuf {
    if let Some(arg) = std::env::args().nth(1) {
        PathBuf::from(arg)
    } else {
        PathBuf::from(r"D:\PRJ\Glint\target\agent_audit")
    }
}

fn write_bmp(path: &Path, w: u32, h: u32, bgra: &[u8], backdrop: (u8, u8, u8)) {
    let mut rgb_topdown = vec![0u8; (w * h * 3) as usize];
    for y in 0..h as usize {
        for x in 0..w as usize {
            let si = (y * w as usize + x) * 4;
            let b = bgra[si] as f32 / 255.0;
            let g = bgra[si + 1] as f32 / 255.0;
            let r = bgra[si + 2] as f32 / 255.0;
            let a = bgra[si + 3] as f32 / 255.0;
            let inv = 1.0 - a;
            let ob = ((b + (backdrop.2 as f32 / 255.0) * inv).clamp(0.0, 1.0) * 255.0) as u8;
            let og = ((g + (backdrop.1 as f32 / 255.0) * inv).clamp(0.0, 1.0) * 255.0) as u8;
            let or = ((r + (backdrop.0 as f32 / 255.0) * inv).clamp(0.0, 1.0) * 255.0) as u8;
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

fn dump_island(
    name: &str,
    cfg: &GlintConfig,
    data: &AppSnapshot,
    ui: &UiViewState,
    w_dip: f32,
    h_dip: f32,
) {
    dump_island_at(name, cfg, data, ui, w_dip, h_dip, 0.5);
}

fn dump_island_at(
    name: &str,
    cfg: &GlintConfig,
    data: &AppSnapshot,
    ui: &UiViewState,
    w_dip: f32,
    h_dip: f32,
    time_sec: f32,
) {
    dump_scene_at(name,cfg,data,ui,w_dip,h_dip,time_sec,PageKind::Agents,true);
}
#[allow(clippy::too_many_arguments)]
fn dump_scene_at(name:&str,cfg:&GlintConfig,data:&AppSnapshot,ui:&UiViewState,w_dip:f32,h_dip:f32,
    time_sec:f32,page:PageKind,expanded:bool) {
    let mut cfg = cfg.clone();
    let mut found = false;
    for p in &mut cfg.page_sizes {
        if p.kind == page {
            p.width_dip = w_dip;
            p.height_dip = h_dip;
            found = true;
        }
    }
    if !found {
        cfg.page_sizes.push(glint_core::PageSizePref {
            kind: page,
            width_dip: w_dip,
            height_dip: h_dip,
        });
    }
    let mut state = IslandState::new(cfg.theme, cfg.expanded_refraction, cfg.music_page_enabled);
    state.set_visible_pages(&cfg.ordered_visible_pages());
    state.set_page_sizes(
        &cfg.page_sizes
            .iter()
            .map(|p| (p.kind, p.width_dip, p.height_dip))
            .collect::<Vec<_>>(),
    );
    let (length,depth)=glint_ui::compact_config_extent(data,&cfg);
    state.set_compact_width(length);state.set_compact_depth(depth);
    state.notch_mode=cfg.compact_style==glint_core::CompactStyle::Notch;
    state.set_edge_frame(cfg.collapsed_pref().edge, 1920.0, 1080.0);
    state.animations_enabled = cfg.animations_enabled;
    state.switch_page(page, false);
    state.set_expanded(expanded);
    for _ in 0..80 {
        state.tick(0.016);
    }

    let dpi = 144u32; // 1.5x crisp DPI
    let s = dpi as f32 / 96.0;
    let cw = (state.canvas_width_dip * s).round() as u32;
    let ch = (state.canvas_height_dip * s).round() as u32;
    let layout = glint_ui::compute_layout_with_ui(&state,data,&cfg,ui);
    let pal = cfg.panel_palette();
    let m = state.metrics();
    let orbs = compute_orb_uniforms(&state, data, &cfg, s, time_sec);
    let params = GlassDrawParams {
        canvas_w_px: cw as f32,
        canvas_h_px: ch as f32,
        dpi_scale: s,
        tall_factor: m.tall_factor,
        time_sec,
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
        effects: glint_render::GlassEffects::from_palette(pal, state.edge, state.theme.is_glass()),
    };
    let bgra = render_ui_offscreen(cw, ch, dpi, &params, |f, d2d, p| {
        draw_island_ui(
            f,
            d2d,
            p,
            &state,
            data,
            &cfg,
            ui,
            cfg.wave_color(),
            time_sec,
        );
    })
    .unwrap();

    let cx = ((layout.hit_bounds.x - 12.0) * s).floor().max(0.0) as u32;
    let cy = ((layout.hit_bounds.y - 6.0) * s).floor().max(0.0) as u32;
    let right = ((layout.hit_bounds.x + layout.hit_bounds.w + 12.0) * s)
        .ceil()
        .min(cw as f32) as u32;
    let bottom = ((layout.hit_bounds.y + layout.hit_bounds.h + 12.0) * s)
        .ceil()
        .min(ch as f32) as u32;
    let rw = right - cx;
    let rh = bottom - cy;
    let mut cropped = vec![0u8; (rw * rh * 4) as usize];
    for row in 0..rh {
        let src = (((cy + row) * cw + cx) * 4) as usize;
        let dst = (row * rw * 4) as usize;
        cropped[dst..dst + (rw * 4) as usize].copy_from_slice(&bgra[src..src + (rw * 4) as usize]);
    }
    let dir = out_dir();
    std::fs::create_dir_all(&dir).unwrap();
    write_bmp(
        &dir.join(format!("{name}.bmp")),
        rw,
        rh,
        &cropped,
        (0x1E, 0x22, 0x2B),
    );
}

fn dump_settings(
    name: &str,
    cfg: &GlintConfig,
    tab: usize,
    scroll_y: f32,
    opts: &SettingsPreviewOptions,
) {
    unsafe {
        let w = 960u32;
        let h = 760u32;
        let mut dev = None;
        let mut ctx = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )
        .unwrap();
        let dev = dev.unwrap();
        let ctx = ctx.unwrap();
        let tex_desc = D3D11_TEXTURE2D_DESC {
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
        dev.CreateTexture2D(&tex_desc, None, Some(&mut tex))
            .unwrap();
        let tex = tex.unwrap();
        let dxgi_dev: IDXGIDevice = dev.cast().unwrap();
        let d2d_factory: ID2D1Factory1 =
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
        let d2d_dev = d2d_factory.CreateDevice(&dxgi_dev).unwrap();
        let d2d_ctx = d2d_dev
            .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
            .unwrap();
        let surf: IDXGISurface = tex.cast().unwrap();
        let bmp_props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let target_bmp = d2d_ctx
            .CreateBitmapFromDxgiSurface(&surf, Some(&bmp_props))
            .unwrap();
        d2d_ctx.SetTarget(&target_bmp);
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();
        let rt: ID2D1RenderTarget = d2d_ctx.cast().unwrap();
        render_settings_preview_with_options(
            &rt,
            &dwrite,
            cfg,
            &Default::default(),
            tab,
            scroll_y,
            w as f32,
            h as f32,
            opts,
        )
        .unwrap();

        let mut staging_desc = tex_desc;
        staging_desc.Usage = D3D11_USAGE_STAGING;
        staging_desc.BindFlags = 0;
        staging_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut staging = None;
        dev.CreateTexture2D(&staging_desc, None, Some(&mut staging))
            .unwrap();
        let staging = staging.unwrap();
        ctx.CopyResource(&staging, &tex);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .unwrap();
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for row in 0..h as usize {
            let src = std::slice::from_raw_parts(
                (mapped.pData as *const u8).add(row * mapped.RowPitch as usize),
                (w * 4) as usize,
            );
            bgra[row * (w * 4) as usize..(row + 1) * (w * 4) as usize].copy_from_slice(src);
        }
        ctx.Unmap(&staging, 0);
        let dir = out_dir();
        std::fs::create_dir_all(&dir).unwrap();
        write_bmp(
            &dir.join(format!("{name}.bmp")),
            w,
            h,
            &bgra,
            (0x18, 0x18, 0x1A),
        );
    }
}

fn fixture(active: usize, ended: usize) -> AppSnapshot {
    let now = 10000;
    let sessions = (0..active + ended)
        .map(|i| {
            let provider = AgentProvider::ALL[i % 4];
            let phase = if i < active {
                [
                    AgentPhase::Tool,
                    AgentPhase::Thinking,
                    AgentPhase::Approval,
                    AgentPhase::Replying,
                ][i % 4]
            } else {
                [
                    AgentPhase::Done,
                    AgentPhase::Failed,
                    AgentPhase::Interrupted,
                ][i % 3]
            };
            let id = format!("00000000-0000-0000-0000-{i:012}");
            AgentSession {
                key: format!("{}:{id}", provider.name()),
                id: id.clone(),
                provider,
                phase,
                title: [
                    "重构工作台 · Agent 页面",
                    "验证系统监控数据",
                    "等待工具授权",
                    "优化展开动画",
                ][i % 4]
                    .into(),
                directory: r"D:\PRJ\Glint".into(),
                model: [
                    "gpt-5.5",
                    "claude-opus-4-6",
                    "deepseek-v4-pro",
                    "gemini-3-pro",
                ][i % 4]
                    .into(),
                effort: "high".into(),
                status_detail: phase.label().into(),
                turn_id: Some(format!("turn-{i}")),
                started_epoch_sec: Some(now - 240 - i as u64 * 17),
                ended_epoch_sec: phase.is_ending().then_some(now - 80),
                updated_epoch_sec: now - 2,
                age_sec: 2,
                resume_command: glint_core::agent_tasks::resume_command(provider, &id).unwrap(),
                output_tokens_per_sec: Some(36.4),
                output_rate_epoch_sec: Some(now),
                ..Default::default()
            }
        })
        .collect();
    let agents = AgentSnapshot {
        sessions,
        observed_epoch_sec: now,
        ..Default::default()
    };
    AppSnapshot {
        agents,
        clock_hhmm: "20:48".into(),
        ..Default::default()
    }
}
fn main() {
    let cfg = GlintConfig {
        theme: ThemeKind::Dark,
        ui_theme_mode: 2,
        ..Default::default()
    };
    let ui = UiViewState::default();
    let data = fixture(3, 8);
    dump_island("01_agent_default_dark", &cfg, &data, &ui, 760.0, 340.0);
    dump_island("02_agent_single", &cfg, &fixture(1, 7), &ui, 760.0, 340.0);
    dump_island(
        "03_agent_overflow",
        &cfg,
        &fixture(14, 10),
        &ui,
        760.0,
        340.0,
    );
    dump_island("04_agent_narrow", &cfg, &data, &ui, 440.0, 260.0);
    let all = UiViewState {
        agent_filter: glint_ui::AgentFilter::Active,
        agent_scroll: 46.0,
        ..Default::default()
    };
    dump_island(
        "05_agent_running_scroll",
        &cfg,
        &fixture(14, 0),
        &all,
        760.0,
        340.0,
    );
    let mut light = cfg.clone();
    light.theme = ThemeKind::Light;
    light.language = "en-US".into();
    light.ui_theme_mode = 1;
    dump_island("06_agent_light_english", &light, &data, &ui, 760.0, 340.0);
    let mut ended = UiViewState::default();
    ended.agent_filter = glint_ui::AgentFilter::Ended;
    ended.agent_recent_page = 1;
    dump_island(
        "07_agent_recent_page",
        &cfg,
        &fixture(0, 24),
        &ended,
        760.0,
        340.0,
    );
    dump_island(
        "08_agent_empty",
        &cfg,
        &AppSnapshot::default(),
        &ui,
        760.0,
        340.0,
    );
    dump_settings(
        "09_agent_settings",
        &cfg,
        9,
        0.0,
        &SettingsPreviewOptions::default(),
    );
    dump_settings(
        "10_agent_settings_dock",
        &cfg,
        9,
        540.0,
        &SettingsPreviewOptions::default(),
    );
    let four=fixture(4,3);
    for (n,t) in [(0,0.0),(1,0.18),(2,0.43),(3,0.72)] {
        dump_island_at(&format!("11_four_states_dark_{n}"),&cfg,&four,&ui,760.0,340.0,t);
        dump_island_at(&format!("12_four_states_light_{n}"),&light,&four,&ui,760.0,340.0,t);
    }
    let mut still=cfg.clone();still.animations_enabled=false;
    dump_island_at("13_reduced_motion",&still,&four,&ui,760.0,340.0,123.0);
    for theme in [ThemeKind::Dark,ThemeKind::Light] {
        let mut cf=cfg.clone();cf.theme=theme;cf.ui_theme_mode=if theme.is_light(){1}else{2};
        cf.select_compact_style(glint_core::CompactStyle::Capsule);
        let label=if theme.is_light(){"light"}else{"dark"};
        let dock=fixture(3,0);let sessions=dock.agents.dock_sessions().cloned().collect::<Vec<_>>();
        let mut motion=UiViewState::default();motion.agent_dock.sync(&sessions,true,true);
        for frame in 0..25 {
            dump_scene_at(&format!("20_dock_enter_{label}_{frame:02}"),&cf,&dock,&motion,760.0,340.0,frame as f32/60.0,PageKind::Agents,false);
            motion.agent_dock.step(1.0/60.0,true);
        }
        motion.agent_dock.press(Some(sessions[0].visual_key()));motion.agent_dock.sync(&sessions,true,true);
        for frame in 0..9 {
            dump_scene_at(&format!("21_dock_press_{label}_{frame:02}"),&cf,&dock,&motion,760.0,340.0,0.5+frame as f32/60.0,PageKind::Agents,false);
            motion.agent_dock.step(1.0/60.0,true);
        }
        motion.agent_dock.press(None);motion.agent_dock.sync(&[],true,true);
        let empty=AppSnapshot::default();
        for frame in 0..17 {
            dump_scene_at(&format!("22_dock_exit_{label}_{frame:02}"),&cf,&empty,&motion,760.0,340.0,1.0+frame as f32/60.0,PageKind::Agents,false);
            motion.agent_dock.step(1.0/60.0,true);
        }
    }
    for theme in [ThemeKind::Dark,ThemeKind::Light] {
        let mut cf=cfg.clone();cf.theme=theme;cf.ui_theme_mode=if theme.is_light(){1}else{2};
        for (label,phase,fraction,incoming) in [
            ("wait",glint_core::TransferPhase::Waiting,0.0,false),
            ("send32",glint_core::TransferPhase::Running,0.32,false),
            ("send72",glint_core::TransferPhase::Running,0.72,false),
            ("receive32",glint_core::TransferPhase::Running,0.32,true),
            ("done",glint_core::TransferPhase::Done,1.0,false),
            ("failed",glint_core::TransferPhase::Failed,0.32,false),
        ] {
            let mut tr=AppSnapshot::default();tr.clock_hhmm="20:48".into();
            tr.hub.localsend_active=true;
            tr.hub.localsend_peers=vec![glint_core::LocalSendPeerInfo {
                fingerprint:"audit-only".into(),alias:"测试手机".into(),device_model:"Android".into(),
                mobile:true,ip:"127.0.0.1".into(),port:53317,https:false,
            }];
            tr.hub.active_transfer=Some(glint_core::ActiveTransferSnapshot {
                peer_fingerprint:"audit-only".into(),peer_alias:"测试手机".into(),incoming,phase,fraction,
                label:"传输测试.zip".into(),outcome:if phase==glint_core::TransferPhase::Done{"传输完成".into()}else{String::new()},
            });
            if matches!(phase,glint_core::TransferPhase::Waiting|glint_core::TransferPhase::Running) {
                tr.hub.transfer_progress=Some(fraction);tr.hub.transfer_label="传输测试.zip".into();
            }
            let th=if theme.is_light(){"light"}else{"dark"};
            dump_scene_at(&format!("14_transfer_{th}_{label}_expanded"),&cf,&tr,&ui,760.0,340.0,0.43,PageKind::Hub,true);
            for edge in [glint_core::ScreenEdge::Top,glint_core::ScreenEdge::Bottom,glint_core::ScreenEdge::Left,glint_core::ScreenEdge::Right] {
                if edge!=glint_core::ScreenEdge::Top {cf.select_compact_style(glint_core::CompactStyle::Notch);} else {cf.select_compact_style(glint_core::CompactStyle::Capsule);}
                let mut pref=cf.collapsed_pref();pref.edge=edge;
                if let Some(old)=cf.basic.collapsed.iter_mut().find(|old|old.style==pref.style){*old=pref.clone();}
                cf.load_collapsed_pref(pref);
                dump_scene_at(&format!("15_transfer_{th}_{label}_{edge:?}"),&cf,&tr,&ui,760.0,340.0,0.43,PageKind::Hub,false);
            }
        }
    }

    // Pending receive has no fabricated transfer_progress; compact offer must still paint.
    for theme in [ThemeKind::Dark,ThemeKind::Light] {
        let mut cf=cfg.clone();cf.theme=theme;cf.ui_theme_mode=if theme.is_light(){1}else{2};cf.compact_show_transfer=true;
        let th=if theme.is_light(){"light"}else{"dark"};
        cf.select_compact_style(glint_core::CompactStyle::Capsule);cf.compact_show_transfer=true;
        let mut tr=AppSnapshot::default();tr.hub.localsend_active=true;
        tr.hub.incoming_offer=Some(glint_core::IncomingTransferOffer{
            peer_fingerprint:"visual-only".into(),peer_alias:"iPhone 16 Pro".into(),mobile:true,
            summary:"BrimDeck_Design.zip".into(),is_text:false,file_count:1,total_bytes:44879053,
        });
        for n in 0..12 {
            let t=n as f32/6.0;
            dump_scene_at(&format!("16_offer_{th}_{n:02}"),&cf,&tr,&ui,760.0,340.0,t,PageKind::Hub,false);
            dump_island_at(&format!("17_orbs_{th}_{n:02}"),&cf,&four,&ui,760.0,340.0,t);
        }
        tr.hub.incoming_offer.as_mut().unwrap().peer_alias="非常长的设备名称 iPhone 16 Pro Max".into();
        tr.hub.incoming_offer.as_mut().unwrap().summary="多文件资料归档以及很长很长的文件名称.zip".into();
        dump_scene_at(&format!("18_offer_long_{th}"),&cf,&tr,&ui,760.0,340.0,0.5,PageKind::Hub,false);
        for edge in [glint_core::ScreenEdge::Left,glint_core::ScreenEdge::Right]{
            cf.select_compact_style(glint_core::CompactStyle::Notch);
            let mut pref=cf.collapsed_pref();pref.edge=edge;
            if let Some(old)=cf.basic.collapsed.iter_mut().find(|old|old.style==pref.style){*old=pref.clone();}
            cf.load_collapsed_pref(pref);cf.compact_show_transfer=true;
            dump_scene_at(&format!("19_offer_{th}_{edge:?}"),&cf,&tr,&ui,760.0,340.0,0.5,PageKind::Hub,false);
        }
    }

}
