use serde::{Deserialize, Serialize};

/// Linear/sRGB premultiplied-ready RGBA color in `[0.0, 1.0]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Color4 {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color4 {
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn from_hex(hex: u32, alpha: f32) -> Self {
        let r = ((hex >> 16) & 0xFF) as f32 / 255.0;
        let g = ((hex >> 8) & 0xFF) as f32 / 255.0;
        let b = (hex & 0xFF) as f32 / 255.0;
        Self { r, g, b, a: alpha }
    }

    pub fn with_alpha(self, a: f32) -> Self {
        Self {
            a: a.clamp(0.0, 1.0),
            ..self
        }
    }

    pub fn to_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

/// Glint ships strictly 3 curated themes: Dark, Light, and Liquid Glass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ThemeKind {
    Dark,
    Light,
    #[default]
    Glass,
}

impl ThemeKind {
    pub const ALL: [ThemeKind; 3] = [ThemeKind::Dark, ThemeKind::Light, ThemeKind::Glass];

    pub fn next(self) -> Self {
        match self {
            ThemeKind::Dark => ThemeKind::Light,
            ThemeKind::Light => ThemeKind::Glass,
            ThemeKind::Glass => ThemeKind::Dark,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            ThemeKind::Dark => "深色",
            ThemeKind::Light => "浅色",
            ThemeKind::Glass => "液态玻璃",
        }
    }

    pub fn is_glass(self) -> bool {
        matches!(self, ThemeKind::Glass)
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            ThemeKind::Dark => ThemePalette {
                surface_top: Color4::from_hex(0x121419, 0.96),
                surface_bottom: Color4::from_hex(0x0B0D11, 0.94),
                rim_top: Color4::rgba(1.0, 1.0, 1.0, 0.14),
                rim_bottom: Color4::rgba(1.0, 1.0, 1.0, 0.05),
                card_fill: Color4::rgba(1.0, 1.0, 1.0, 0.055),
                card_border: Color4::rgba(1.0, 1.0, 1.0, 0.08),
                pill_fill: Color4::rgba(1.0, 1.0, 1.0, 0.13),
                text_primary: Color4::from_hex(0xF5F7FA, 0.98),
                text_secondary: Color4::from_hex(0xA4B0C2, 0.85),
                text_muted: Color4::from_hex(0x7B879B, 0.72),
                accent: Color4::from_hex(0x4EA1FF, 1.0),
                refraction_strength: 0.0,
                chromatic_dispersion: 0.0,
            },
            ThemeKind::Light => ThemePalette {
                surface_top: Color4::from_hex(0xF6F8FB, 0.95),
                surface_bottom: Color4::from_hex(0xE9EEF6, 0.92),
                rim_top: Color4::rgba(1.0, 1.0, 1.0, 0.85),
                rim_bottom: Color4::rgba(0.10, 0.14, 0.22, 0.12),
                card_fill: Color4::rgba(0.08, 0.11, 0.18, 0.045),
                card_border: Color4::rgba(0.08, 0.11, 0.18, 0.09),
                pill_fill: Color4::rgba(0.08, 0.11, 0.18, 0.095),
                text_primary: Color4::from_hex(0x101520, 0.96),
                text_secondary: Color4::from_hex(0x475368, 0.88),
                text_muted: Color4::from_hex(0x6D7A91, 0.78),
                accent: Color4::from_hex(0x0A78FF, 1.0),
                refraction_strength: 0.0,
                chromatic_dispersion: 0.0,
            },
            ThemeKind::Glass => ThemePalette {
                // Continuous smoked obsidian top dissolving gently into translucent crystal bottom
                surface_top: Color4::from_hex(0x0D1119, 0.78),
                surface_bottom: Color4::from_hex(0x131A26, 0.34),
                rim_top: Color4::rgba(1.0, 1.0, 1.0, 0.36),
                rim_bottom: Color4::rgba(0.76, 0.89, 1.0, 0.18),
                card_fill: Color4::rgba(0.08, 0.11, 0.17, 0.38),
                card_border: Color4::rgba(1.0, 1.0, 1.0, 0.16),
                pill_fill: Color4::rgba(1.0, 1.0, 1.0, 0.18),
                text_primary: Color4::from_hex(0xF8FAFF, 0.98),
                text_secondary: Color4::from_hex(0xD0DCF0, 0.88),
                text_muted: Color4::from_hex(0x9FB2CF, 0.76),
                accent: Color4::from_hex(0x52B2FF, 1.0),
                refraction_strength: 1.0,
                chromatic_dispersion: 1.0,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemePalette {
    pub surface_top: Color4,
    pub surface_bottom: Color4,
    pub rim_top: Color4,
    pub rim_bottom: Color4,
    pub card_fill: Color4,
    pub card_border: Color4,
    pub pill_fill: Color4,
    pub text_primary: Color4,
    pub text_secondary: Color4,
    pub text_muted: Color4,
    pub accent: Color4,
    pub refraction_strength: f32,
    pub chromatic_dispersion: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_three_themes_and_cycle_wraps() {
        assert_eq!(ThemeKind::ALL.len(), 3);
        assert_eq!(ThemeKind::Dark.next(), ThemeKind::Light);
        assert_eq!(ThemeKind::Light.next(), ThemeKind::Glass);
        assert_eq!(ThemeKind::Glass.next(), ThemeKind::Dark);
    }

    #[test]
    fn glass_theme_has_continuous_top_to_bottom_alpha_gradient() {
        let p = ThemeKind::Glass.palette();
        assert!(p.surface_top.a > 0.7);
        assert!(p.surface_bottom.a < 0.45);
        assert!(p.refraction_strength > 0.5);
    }
}
