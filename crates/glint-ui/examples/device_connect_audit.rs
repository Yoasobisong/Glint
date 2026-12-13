//! Read-only synthetic device/monitor visual audit; never changes a live session.
use std::fs::File;
use std::io::Write;
use std::path::{Path,PathBuf};
use glint_core::{AppSnapshot,GlintConfig,IslandState,PageKind,ThemeKind,DeviceBattery,ReadingState,GpuAdapterSample,CompactStyle,ScreenEdge};
use glint_render::{GlassDrawParams,render_ui_offscreen};
use glint_ui::{UiViewState,compute_orb_uniforms,draw_island_ui};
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
    let (length,depth)=glint_ui::compact_content_extent_with_ui(&state,data,&cfg,ui);
    state.set_compact_width(length);state.set_compact_depth(depth);
    state.collapsed_height_dip=cfg.collapsed_pref().height;
    state.notch_mode=cfg.compact_style==glint_core::CompactStyle::Notch;
    state.line_mode=cfg.compact_style==glint_core::CompactStyle::Line;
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


fn fixture(name:&str,percent:u8)->AppSnapshot {
    let mut d=AppSnapshot::default();d.controls.bluetooth_devices_ready=true;
    let battery=DeviceBattery{name:name.into(),percent,charging:false,kind_label:"耳机".into()};
    d.controls.batteries=vec![battery.clone()];d.controls.bluetooth_devices=vec![("AABBCCDDEEFF".into(),battery)];
    d.monitor.cpu_state=ReadingState::Ready;d.monitor.cpu_percent=42.0;
    d.monitor.mem_state=ReadingState::Ready;d.monitor.mem_percent=63.0;
    d.monitor.gpus=vec![GpuAdapterSample{name:"Demo GPU".into(),key:"demo".into(),state:ReadingState::Ready,driver_percent:Some(25.0),windows_percent:Some(25.0),..Default::default()}];
    d
}
fn main() {
    for (theme,label) in [(ThemeKind::Dark,"dark"),(ThemeKind::Light,"light")] {
        let mut cfg=GlintConfig::default();cfg.theme=theme;cfg.agent_show_orbs=false;
        cfg.compact_show_battery=true;cfg.device_show_figures=true;cfg.compact_show_cpu=true;cfg.compact_show_gpu=true;cfg.compact_show_mem=true;
        cfg.compact_show_music=false;cfg.compact_show_quota=false;cfg.audio_wave_enabled=false;cfg.compact_show_net=false;cfg.compact_show_clock=false;
        let d=fixture("AirPods Pro",86);let mut ui=UiViewState::default();ui.sync_monitor(&d.monitor,&cfg,false);
        dump_scene_at(&format!("icons_{label}"),&cfg,&d,&ui,760.0,340.0,1.0,PageKind::Controls,false);
        cfg.device_show_figures=false;dump_scene_at(&format!("icons_no_figures_{label}"),&cfg,&d,&ui,760.0,340.0,1.0,PageKind::Controls,false);
        cfg.device_show_figures=true;
        for (style,tag) in [(CompactStyle::Capsule,"capsule"),(CompactStyle::Notch,"notch")] {
            cfg.compact_style=style;
            for (mode,name) in [(0,"AirPods Pro"),(1,"WH-CH720N"),(2,"很长的设备名称 Bluetooth Headphones 测试末尾")]{
                let mut ui=UiViewState::default();let mut empty=AppSnapshot::default();empty.controls.bluetooth_devices_ready=true;
                ui.device_notice.sync(&empty,&cfg,true,0.0);let mut d=fixture(name,if mode==0{86}else{255});
                let times=[0.0,0.08,0.16,0.24,0.34,0.5,0.7,1.0,1.3,2.0,3.0,3.12,3.25,3.35,3.4];let mut last=0.0;
                for (i,t) in times.into_iter().enumerate(){
                    if mode==2&&t>=0.7 {d.controls.bluetooth_devices[0].1.percent=86;d.controls.batteries[0].percent=86;}
                    ui.device_notice.sync(&d,&cfg,true,t-last);last=t;
                    dump_scene_at(&format!("notice_{label}_{tag}_{mode}_{i:02}"),&cfg,&d,&ui,760.0,340.0,t,PageKind::Controls,false);
                }
            }
        }
        cfg.compact_style=CompactStyle::Capsule;
        for (name,pct,kind) in [("Mouse",255,"鼠标"),("MX Keys",100,"键盘"),("Earbuds",10,"耳塞")]{
            let mut d=fixture(name,pct);d.controls.batteries[0].kind_label=kind.into();
            let mut ui=UiViewState::default();let mut empty=AppSnapshot::default();empty.controls.bluetooth_devices_ready=true;
            ui.device_notice.sync(&empty,&cfg,true,0.0);ui.device_notice.sync(&d,&cfg,true,0.0);ui.device_notice.sync(&d,&cfg,true,1.3);
            dump_scene_at(&format!("device_{name}_{label}"),&cfg,&d,&ui,760.0,340.0,1.3,PageKind::Controls,false);
        }
        let d=fixture("AirPods Pro",255);let ui=UiViewState::default();
        dump_scene_at(&format!("unknown_expanded_{label}"),&cfg,&d,&ui,760.0,340.0,1.0,PageKind::Controls,true);
        cfg.animations_enabled=false;let mut ui=UiViewState::default();let mut empty=AppSnapshot::default();empty.controls.bluetooth_devices_ready=true;
        ui.device_notice.sync(&empty,&cfg,true,0.0);ui.device_notice.sync(&d,&cfg,true,0.0);
        dump_scene_at(&format!("motion_off_{label}"),&cfg,&d,&ui,760.0,340.0,0.0,PageKind::Controls,false);
        cfg.compact_style=CompactStyle::Line;cfg.collapsed_height_dip=4.0;cfg.collapsed_width_dip=56.0;ui.device_notice.sync(&d,&cfg,true,0.1);
        dump_scene_at(&format!("line_{label}"),&cfg,&d,&ui,760.0,340.0,0.0,PageKind::Controls,false);
        cfg.compact_style=CompactStyle::Notch;cfg.collapsed_height_dip=32.0;
        for edge in [ScreenEdge::Left,ScreenEdge::Right] {
            cfg.basic.collapsed.iter_mut().filter(|p|p.style==cfg.compact_style).for_each(|p|p.edge=edge);
            ui.device_notice.sync(&d,&cfg,true,0.1);
            dump_scene_at(&format!("side_{edge:?}_{label}"),&cfg,&d,&ui,760.0,340.0,0.0,PageKind::Controls,false);
        }
    }
    println!("Device connection and compact glyph visual frames rendered.");
}
