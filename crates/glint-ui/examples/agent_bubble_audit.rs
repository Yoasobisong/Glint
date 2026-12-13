//! Synthetic offscreen dock animation review. No local sessions, windows or transfers.
use glint_core::{
    AgentPhase, AgentProvider, AgentSession, AppSnapshot, Color4, GlintConfig, IslandState,
    ThemeKind,
};
use glint_render::{DropletOrbUniform, GlassDrawParams, GlassEffects, render_ui_offscreen};
use glint_ui::{UiViewState, compute_dock_glass_state, compute_layout, draw_island_ui};
use std::{fs, io::Write, path::Path};

fn ppm(path: &Path, pixels: &[u8], canvas_w: u32, crop: (u32, u32, u32, u32), light: bool) {
    let (x, y, w, h) = crop;
    let bg = if light {
        [218.0, 223.0, 232.0]
    } else {
        [39.0, 43.0, 53.0]
    };
    let mut f = fs::File::create(path).unwrap();
    write!(f, "P6\n{w} {h}\n255\n").unwrap();
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for py in y..y + h {
        for px in x..x + w {
            let i = ((py * canvas_w + px) * 4) as usize;
            let a = pixels[i + 3] as f32 / 255.0;
            for c in 0..3 {
                rgb.push((pixels[i + 2 - c] as f32 + bg[c] * (1.0 - a)).clamp(0.0, 255.0) as u8);
            }
        }
    }
    f.write_all(&rgb).unwrap();
}
fn draw(
    dir: &Path,
    name: &str,
    state: &IslandState,
    data: &AppSnapshot,
    cfg: &GlintConfig,
    ui: &UiViewState,
    time: f32,
) {
    let s = 2.0;
    let cw = (state.canvas_width_dip * s).ceil() as u32;
    let ch = (state.canvas_height_dip * s).ceil() as u32;
    let l = compute_layout(state, 0);
    let pal = cfg.panel_palette();
    let m = state.metrics();
    let dock_glass = compute_dock_glass_state(state, data, cfg, ui, l.island, s);
    let mut effects = GlassEffects::from_palette(pal, state.edge, false);
    effects.orb_liquid = dock_glass.orb_liquid;
    let params = GlassDrawParams {
        canvas_w_px: cw as f32,
        canvas_h_px: ch as f32,
        dpi_scale: s,
        tall_factor: m.tall_factor,
        time_sec: time,
        rect_left_px: dock_glass.island_rect.x * s,
        rect_top_px: dock_glass.island_rect.y * s,
        rect_w_px: dock_glass.island_rect.w * s,
        rect_h_px: dock_glass.island_rect.h * s,
        radius_top_px: l.radius_top * s,
        radius_bot_px: l.radius_bot * s,
        shoulder_px: l.shoulder * s,
        refraction_mix: 0.0,
        is_glass: false,
        is_light: state.theme.is_light(),
        shadow_opacity: 0.0,
        surface_top: pal.surface_top,
        surface_bot: pal.surface_bottom,
        rim_color: pal.rim,
        ripples: [[0.0; 4]; 2],
        orbs: dock_glass.orbs,
        effects,
    };
    let pixels = render_ui_offscreen(cw, ch, 192, &params, |f, d, p| {
        draw_island_ui(f, d, p, state, data, cfg, ui, cfg.wave_color(), time);
    })
    .unwrap();
    let left = ((l.island.x - 12.0) * s).max(0.0).floor() as u32;
    let top = ((l.island.y - 16.0) * s).max(0.0).floor() as u32;
    let right = ((l.island.x + l.island.w + 3.0 * (52.0 + 8.0) + 18.0) * s)
        .ceil()
        .min(cw as f32) as u32;
    let bottom = ((l.island.y + l.island.h + 16.0) * s).ceil().min(ch as f32) as u32;
    ppm(
        &dir.join(format!("{name}.ppm")),
        &pixels,
        cw,
        (left, top, right - left, bottom - top),
        state.theme.is_light(),
    );
}
fn task(n: usize) -> AgentSession {
    AgentSession {
        key: format!("fixture-{n}"),
        provider: [
            AgentProvider::Claude,
            AgentProvider::Codex,
            AgentProvider::Antigravity,
        ][n],
        phase: [AgentPhase::Tool, AgentPhase::Thinking, AgentPhase::Replying][n],
        ..Default::default()
    }
}
fn main() {
    let dir = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/agent_bubble_audit".into());
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let frames: usize = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(176);
    for (name, theme) in [("dark", ThemeKind::Dark), ("light", ThemeKind::Light)] {
        let mut cfg = GlintConfig::default();
        cfg.choose_builtin_theme(theme);
        cfg.compact_auto_width = false;
        cfg.collapsed_width_dip = 260.0;
        cfg.collapsed_height_dip = 52.0;
        cfg.compact_show_clock = true;
        cfg.compact_show_cpu = false;
        cfg.compact_show_gpu = false;
        cfg.compact_show_mem = false;
        cfg.compact_show_net = false;
        cfg.compact_show_battery = false;
        cfg.compact_show_music = false;
        cfg.compact_show_quota = false;
        cfg.compact_show_transfer = false;
        cfg.agent_colors = [
            Some(0x00FF5B),
            Some(0xFF8900),
            Some(0x007BFB),
            Some(0xAE00FF),
        ];
        let mut state = IslandState::new(theme, false, false);
        state.set_compact_width(260.0);
        state.set_compact_depth(52.0);
        state.apply_motion_prefs(true, 260, 0, 60, 52.0);
        state.settle_geometry();
        let mut ui = UiViewState::default();
        let mut data = AppSnapshot::default();
        data.clock_hhmm = "23:10".into();
        for frame in 0..frames {
            if frame == 0 {
                data.agents.sessions.insert(0, task(0));
            }
            if frame == 36 {
                data.agents.sessions.insert(0, task(1));
            }
            if frame == 76 {
                data.agents.sessions.insert(0, task(2));
            }
            if frame == 120 {
                data.agents.sessions[0].phase = AgentPhase::Done;
            }
            if frame == 140 {
                ui.agent_dock
                    .press(Some(data.agents.sessions[0].visual_key()));
            }
            if frame == 146 {
                ui.agent_dock.press(None);
            }
            if frame == 160 {
                data.agents.sessions.remove(0);
            }
            data.agents.dock = Some(data.agents.sessions.clone());
            ui.agent_dock.sync(&data.agents.sessions, true, true);
            ui.agent_dock.step(1.0 / 30.0, true);
            draw(
                dir,
                &format!("{name}-{frame:03}"),
                &state,
                &data,
                &cfg,
                &ui,
                frame as f32 / 30.0,
            );
        }
        // Completion's five colors are verified independently at the same actual size.
        for n in 0..24 {
            let pal = cfg.panel_palette();
            let params = GlassDrawParams {
                canvas_w_px: 600.0,
                canvas_h_px: 140.0,
                dpi_scale: 2.0,
                tall_factor: 0.0,
                time_sec: n as f32 * 0.1,
                rect_left_px: 0.0,
                rect_top_px: 0.0,
                rect_w_px: 600.0,
                rect_h_px: 140.0,
                radius_top_px: 0.0,
                radius_bot_px: 0.0,
                shoulder_px: 0.0,
                refraction_mix: 0.0,
                is_glass: false,
                surface_top: pal.surface_top,
                surface_bot: pal.surface_bottom,
                rim_color: pal.rim,
                shadow_opacity: 0.0,
                is_light: theme.is_light(),
                orbs: [DropletOrbUniform::default(); 3],
                ripples: [[0.0; 4]; 2],
                effects: GlassEffects::from_palette(pal, state.edge, false),
            };
            let pixels = render_ui_offscreen(600, 140, 192, &params, |_, _, p| {
                for (i, color) in [0xFF8900, 0x00FF5B, 0x007BFB, 0xAE00FF, 0xFFFFFF]
                    .into_iter()
                    .enumerate()
                {
                    p.draw_agent_fluid(
                        4.0 + i as f32 * 59.0,
                        9.0,
                        52.0,
                        AgentPhase::Done,
                        Color4::from_hex(color, 1.0),
                        theme.is_light(),
                        n as f32 * 0.10,
                        true,
                    );
                }
            })
            .unwrap();
            ppm(
                &dir.join(format!("completion-{name}-{n:03}.ppm")),
                &pixels,
                600,
                (0, 0, 600, 140),
                theme.is_light(),
            );
        }
    }
    println!("Synthetic bubble frames: {}", dir.display());
}
