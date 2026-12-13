//! Synthetic, offscreen palette review: never opens a task or accepts a transfer.
use glint_core::{AgentPhase, Color4, ThemeKind};
use glint_render::{
    DropletOrbUniform, GlassDrawParams, GlassEffects, TextAlign, TextStyle, render_ui_offscreen,
};
use std::{fs, io::Write, path::Path};

fn frame(dir: &Path, light: bool, n: usize, time: f32, size: f32) {
    let theme = if light {
        ThemeKind::Light
    } else {
        ThemeKind::Dark
    };
    let pal = theme.palette();
    let width = 690.0;
    let height = 285.0;
    let scale = 1.5;
    let w = (width * scale) as u32;
    let h = (height * scale) as u32;
    let params = GlassDrawParams {
        canvas_w_px: w as f32,
        canvas_h_px: h as f32,
        dpi_scale: scale,
        tall_factor: 0.0,
        time_sec: time,
        rect_left_px: 0.0,
        rect_top_px: 0.0,
        rect_w_px: w as f32,
        rect_h_px: h as f32,
        radius_top_px: 0.0,
        radius_bot_px: 0.0,
        shoulder_px: 0.0,
        refraction_mix: 0.0,
        is_glass: false,
        is_light: light,
        shadow_opacity: 0.0,
        surface_top: pal.surface_top,
        surface_bot: pal.surface_bottom,
        rim_color: pal.rim,
        ripples: [[0.0; 4]; 2],
        orbs: [DropletOrbUniform::default(); 3],
        effects: GlassEffects::from_palette(pal, glint_core::ScreenEdge::Top, false),
    };
    let pixels = render_ui_offscreen(w, h, 144, &params, |_, _, p| {
        p.fill_round_rect(0.0, 0.0, width, height, 0.0, pal.surface_top);
        let colors = [
            ("Claude orange", 0xFF8900),
            ("Green", 0x00FF5B),
            ("Blue", 0x007BFB),
            ("Purple", 0xAE00FF),
            ("White", 0xFFFFFF),
            ("Black", 0x000000),
        ];
        for (col, (name, hex)) in colors.into_iter().enumerate() {
            let x = 110.0 + col as f32 * 94.0;
            p.draw_text_literal(
                name,
                x - 4.0,
                8.0,
                94.0,
                24.0,
                TextStyle::Sized {
                    dip: 11.0,
                    semibold: false,
                    align: TextAlign::Center,
                },
                pal.text_primary,
            );
            for (row, (phase, label)) in [
                (AgentPhase::Thinking, "Thinking"),
                (AgentPhase::Tool, "Using tool"),
                (AgentPhase::Replying, "Replying"),
                (AgentPhase::Approval, "Waiting"),
            ]
            .into_iter()
            .enumerate()
            {
                let y = 47.0 + row as f32 * 58.0;
                if col == 0 {
                    p.draw_text_literal(
                        label,
                        12.0,
                        y + 13.0,
                        86.0,
                        24.0,
                        TextStyle::Sized {
                            dip: 12.0,
                            semibold: false,
                            align: TextAlign::Left,
                        },
                        pal.text_primary,
                    );
                }
                p.draw_agent_fluid(
                    x + (86.0 - size) * 0.5,
                    y,
                    size,
                    phase,
                    Color4::from_hex(hex, 1.0),
                    light,
                    time,
                    true,
                );
            }
        }
    })
    .unwrap();
    let theme = if light { "light" } else { "dark" };
    let path = dir.join(format!("palette_{theme}_{size:.0}_{n:02}.ppm"));
    let mut f = fs::File::create(path).unwrap();
    write!(f, "P6\n{w} {h}\n255\n").unwrap();
    let rgb: Vec<u8> = pixels
        .chunks_exact(4)
        .flat_map(|px| [px[2], px[1], px[0]])
        .collect();
    f.write_all(&rgb).unwrap();
}
fn main() {
    let dir = std::env::args().nth(1).expect("output directory");
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    for light in [false, true] {
        for n in 0..48 {
            frame(dir, light, n, n as f32 / 8.0, 40.0);
        }
        frame(dir, light, 0, 0.43, 52.0);
    }
}
