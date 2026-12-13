//! Color-only harmonies for Agent fluid; motion and task semantics remain independent.
use glint_core::Color4;

fn safe(x: f32) -> f32 {
    if x.is_finite() {
        x.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
fn linear(x: f32) -> f32 {
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}
fn srgb(x: f32) -> f32 {
    if x <= 0.0031308 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }
}
fn lab(rgb: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = rgb.map(linear);
    let l = (0.41222146 * r + 0.53633255 * g + 0.051445995 * b).cbrt();
    let m = (0.2119035 * r + 0.6806995 * g + 0.10739696 * b).cbrt();
    let s = (0.08830246 * r + 0.28171885 * g + 0.6299787 * b).cbrt();
    [
        0.21045426 * l + 0.7936178 * m - 0.004072047 * s,
        1.9779985 * l - 2.4285922 * m + 0.4505937 * s,
        0.025904037 * l + 0.78277177 * m - 0.80867577 * s,
    ]
}
fn rgb([l, a, b]: [f32; 3]) -> [f32; 3] {
    let ll = (l + 0.39633778 * a + 0.21580376 * b).powi(3);
    let mm = (l - 0.105561346 * a - 0.06385417 * b).powi(3);
    let ss = (l - 0.08948418 * a - 1.2914855 * b).powi(3);
    [
        4.0767417 * ll - 3.3077116 * mm + 0.23096994 * ss,
        -1.268438 * ll + 2.6097574 * mm - 0.34131938 * ss,
        -0.0041960863 * ll - 0.7034186 * mm + 1.7076147 * ss,
    ]
}
fn gamut(l: f32, mut c: f32, h: f32) -> [f32; 3] {
    let h = h.to_radians();
    for _ in 0..16 {
        let v = rgb([l, c * h.cos(), c * h.sin()]);
        if v.iter().all(|x| *x >= 0.0 && *x <= 1.0) {
            return v.map(srgb).map(safe);
        }
        c *= 0.8;
    }
    rgb([l, 0.0, 0.0]).map(srgb).map(safe)
}
fn companion(h: f32) -> f32 {
    // Continuous circular interpolation: orange -> blue-violet, green -> cyan-blue,
    // blue -> violet, violet -> rose. No hard sector switches or fixed cyan contamination.
    let anchors = [
        (0.0, 290.0),
        (60.0, 300.0),
        (100.0, 220.0),
        (150.0, 210.0),
        (210.0, 260.0),
        (270.0, 310.0),
        (320.0, 355.0),
        (360.0, 290.0),
    ];
    let h = h.rem_euclid(360.0);
    for pair in anchors.windows(2) {
        let [(x, a), (y, b)] = [pair[0], pair[1]];
        if h <= y {
            let delta = (b - a + 180.0_f32).rem_euclid(360.0) - 180.0;
            return (a + delta * (h - x) / (y - x)).rem_euclid(360.0);
        }
    }
    290.0
}
#[derive(Clone, Copy)]
pub(crate) struct AgentPalette {
    pub primary: [f32; 3],
    pub secondary: [f32; 3],
    pub white: [f32; 3],
}
impl AgentPalette {
    pub fn new(color: Color4) -> Self {
        let source = [color.r, color.g, color.b].map(safe);
        let [l, a, b] = lab(source);
        let c = a.hypot(b);
        let h = b.atan2(a).to_degrees().rem_euclid(360.0);
        let primary = if l < 0.38 { gamut(0.46, c, h) } else { source };
        let chroma = (c * 0.82).min(0.19);
        // Neutral choices stay silver/white; hue noise must not create a random neon accent.
        let secondary = gamut(
            (l + 0.04).clamp(0.62, 0.78),
            if c < 0.015 { 0.0 } else { chroma },
            companion(h),
        );
        Self {
            primary,
            secondary,
            white: std::array::from_fn(|i| 1.0 - (1.0 - primary[i]) * 0.035),
        }
    }
    pub fn compose(
        &self,
        base: [f32; 3],
        main: f32,
        aux: f32,
        white: f32,
        light: bool,
    ) -> [f32; 3] {
        let main = main.max(0.0);
        let aux = aux.max(0.0);
        let total = main + aux;
        let pigment = if total > 0.0001 {
            std::array::from_fn(|i| (self.primary[i] * main + self.secondary[i] * aux) / total)
        } else {
            self.primary
        };
        let intensity = 1.0 - (-total * 1.7).exp();
        let glow = 1.0 - (-white.max(0.0) * 2.5).exp();
        std::array::from_fn(|i| {
            let body = if light {
                base[i] + (pigment[i] - base[i]) * intensity * 0.90
            } else {
                base[i] + (1.0 - base[i]) * pigment[i] * intensity
            };
            // Local pearl-white light, separate from pigment energy. No RGB addition clipping.
            safe(body + (self.white[i] - body) * glow)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn companion_follows_the_source_and_is_continuous_at_the_red_seam() {
        let orange = AgentPalette::new(Color4::from_hex(0xFF8900, 1.0));
        assert!(orange.secondary[2] > orange.secondary[1] + 0.15);
        let green = AgentPalette::new(Color4::from_hex(0x00FF5B, 1.0));
        assert!(green.secondary[2] > green.secondary[0]);
        let blue = AgentPalette::new(Color4::from_hex(0x007BFB, 1.0));
        assert!(blue.secondary[0] > blue.secondary[1]);
        let purple = AgentPalette::new(Color4::from_hex(0xAE00FF, 1.0));
        assert!(purple.secondary[0] > purple.secondary[2]);
        assert!((companion(359.999) - companion(0.001)).abs() < 0.01);
    }
    #[test]
    fn extreme_and_neutral_choices_remain_bounded_and_neutral() {
        for hex in [
            0, 0xFFFFFF, 0x888888, 0xFF0000, 0x00FF00, 0x0000FF, 0x010002,
        ] {
            let p = AgentPalette::new(Color4::from_hex(hex, 1.0));
            for v in [
                p.primary,
                p.secondary,
                p.white,
                p.compose([0.03; 3], 1e5, 1e5, 1e5, false),
            ] {
                assert!(v.iter().all(|x| x.is_finite() && (0.0..=1.0).contains(x)));
            }
            if [0, 0xFFFFFF, 0x888888].contains(&hex) {
                assert!((p.secondary[0] - p.secondary[2]).abs() < 0.001);
            }
        }
    }
}
