use serde::{Deserialize, Serialize};

/// Linear/sRGB RGBA color in `[0.0, 1.0]`.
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

    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn from_hex(hex: u32, alpha: f32) -> Self {
        let r = ((hex >> 16) & 0xFF) as f32 / 255.0;
        let g = ((hex >> 8) & 0xFF) as f32 / 255.0;
        let b = (hex & 0xFF) as f32 / 255.0;
        Self { r, g, b, a: alpha }
    }

    pub const fn from_argb(argb: u32) -> Self {
        let a = ((argb >> 24) & 0xFF) as f32 / 255.0;
        let r = ((argb >> 16) & 0xFF) as f32 / 255.0;
        let g = ((argb >> 8) & 0xFF) as f32 / 255.0;
        let b = (argb & 0xFF) as f32 / 255.0;
        Self { r, g, b, a }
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

/// Glint ships strictly 3 curated themes matching BrimDeck: Dark, Light, and Liquid Glass.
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

    pub fn is_light(self) -> bool {
        matches!(self, ThemeKind::Light)
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            // Exact tokens from BrimDeck dark.json
            ThemeKind::Dark => ThemePalette {
                surface_top: Color4::from_hex(0x000000, 0.985),
                surface_bottom: Color4::from_hex(0x000000, 0.975),
                rim: Color4::from_argb(0x12FFFFFF),
                switch_fill: Color4::from_argb(0x0FFFFFFF),
                pill_fill: Color4::from_argb(0x24FFFFFF),
                card_fill: Color4::from_argb(0x12FFFFFF),
                card_hover: Color4::from_argb(0x18FFFFFF),
                card_border: Color4::from_argb(0x17FFFFFF),
                track: Color4::from_argb(0x32FFFFFF),
                text_primary: Color4::from_hex(0xF5F5F7, 1.0),
                text_secondary: Color4::from_argb(0x9EEBEBF5),
                text_muted: Color4::from_argb(0x8CEBEBF5),
                accent: Color4::from_hex(0x0A84FF, 1.0),
                warning: Color4::from_hex(0xE5C890, 1.0),
                critical: Color4::from_hex(0xE78284, 1.0),
                good: Color4::from_hex(0x98DBB0, 1.0),
                claude: Color4::from_hex(0xE5A385, 1.0),
                codex: Color4::from_hex(0x98DBB0, 1.0),
                antigravity: Color4::from_hex(0x9CB9FF, 1.0),
                cursor: Color4::from_hex(0xD4D5DF, 1.0),
                shadow_opacity: 0.28,
                ..ThemePalette::secondary_tokens(false)
            },
            // Exact tokens from BrimDeck light.json
            ThemeKind::Light => ThemePalette {
                surface_top: Color4::from_hex(0xFAFAFC, 0.97),
                surface_bottom: Color4::from_hex(0xF4F5F8, 0.96),
                rim: Color4::from_argb(0x1F000000),
                switch_fill: Color4::from_argb(0x0A000000),
                pill_fill: Color4::from_argb(0x1A000000),
                card_fill: Color4::from_argb(0x0D000000),
                card_hover: Color4::from_argb(0x12000000),
                card_border: Color4::from_argb(0x18000000),
                track: Color4::from_argb(0x28000000),
                text_primary: Color4::from_hex(0x1D1D1F, 1.0),
                text_secondary: Color4::from_argb(0xA6000000),
                text_muted: Color4::from_argb(0x8F000000),
                accent: Color4::from_hex(0x0066CC, 1.0),
                warning: Color4::from_hex(0x9C6A00, 1.0),
                critical: Color4::from_hex(0xD1343B, 1.0),
                good: Color4::from_hex(0x1E8A55, 1.0),
                claude: Color4::from_hex(0xC15F3C, 1.0),
                codex: Color4::from_hex(0x1E8A55, 1.0),
                antigravity: Color4::from_hex(0x3B6FE0, 1.0),
                cursor: Color4::from_hex(0x6E6E78, 1.0),
                shadow_opacity: 0.20,
                ..ThemePalette::secondary_tokens(true)
            },
            // Exact tokens from BrimDeck glass.json + GlassPaint.cs
            ThemeKind::Glass => ThemePalette {
                surface_top: Color4::from_hex(0x030508, 0.96),
                surface_bottom: Color4::from_hex(0x030508, 0.08),
                rim: Color4::from_argb(0x26FFFFFF),
                switch_fill: Color4::from_argb(0x0EFFFFFF),
                pill_fill: Color4::from_argb(0x22FFFFFF),
                card_fill: Color4::from_argb(0x0DFFFFFF),
                card_hover: Color4::from_argb(0x1AFFFFFF),
                card_border: Color4::from_argb(0x22FFFFFF),
                track: Color4::from_argb(0x30FFFFFF),
                text_primary: Color4::from_hex(0xF5F5F7, 1.0),
                text_secondary: Color4::from_argb(0xB8EBEBF5),
                text_muted: Color4::from_argb(0x9AEBEBF5),
                accent: Color4::from_hex(0x0A84FF, 1.0),
                warning: Color4::from_hex(0xE5C890, 1.0),
                critical: Color4::from_hex(0xE78284, 1.0),
                good: Color4::from_hex(0x98DBB0, 1.0),
                claude: Color4::from_hex(0xE5A385, 1.0),
                codex: Color4::from_hex(0x98DBB0, 1.0),
                antigravity: Color4::from_hex(0x9CB9FF, 1.0),
                cursor: Color4::from_hex(0xD4D5DF, 1.0),
                shadow_opacity: 0.30,
                ..ThemePalette::secondary_tokens(false)
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemePalette {
    pub surface_top: Color4,
    pub surface_bottom: Color4,
    pub rim: Color4,
    pub switch_fill: Color4,
    pub pill_fill: Color4,
    pub card_fill: Color4,
    pub card_hover: Color4,
    pub card_border: Color4,
    pub track: Color4,
    pub text_primary: Color4,
    pub text_secondary: Color4,
    pub text_muted: Color4,
    pub accent: Color4,
    pub warning: Color4,
    pub critical: Color4,
    pub good: Color4,
    pub claude: Color4,
    pub codex: Color4,
    pub antigravity: Color4,
    pub cursor: Color4,
    pub shadow_opacity: f32,
    pub menu_detail: Color4,
    pub on_accent: Color4,
    pub danger: Color4,
    pub liked: Color4,
    pub range_fill: Color4,
    pub clock: Color4,
    pub equalizer: Color4,
    pub shadow: Color4,
    pub indicator: Color4,
    pub indicator_progress: Color4,
    pub cover_placeholder: Color4,
    pub cover_outline: Color4,
    pub ring_track: Color4,
    pub pressed: Color4,
    pub outline: Color4,
    pub input: Color4,
    pub scroll_thumb: Color4,
    pub seek_rail: Color4,
    pub row_divider: Color4,
    pub row_hover: Color4,
    pub popup: Color4,
    pub popup_border: Color4,
    pub tooltip: Color4,
    pub tooltip_border: Color4,
    pub bubble: Color4,
    pub bubble_border: Color4,
    pub rim_width:f32, pub shadow_blur:f32, pub shadow_depth:f32, pub scanlines:f32,
    pub pixel:f32, pub texture:f32,
}

impl ThemePalette {
    fn secondary_tokens(light:bool)->Self {
        let ink = Color4::from_hex(if light {0x1D1D1F}else{0xF5F5F7},1.0);
        let fill = Color4::from_hex(if light {0xFFFFFF}else{0x1A1A1D},1.0);
        Self {
            surface_top: ink,
            surface_bottom: ink,
            rim: ink,
            switch_fill: ink,
            pill_fill: ink,
            card_fill: ink,
            card_hover: ink,
            card_border: ink,
            track: ink,
            text_primary: ink,
            text_secondary: ink,
            text_muted: ink,
            accent: ink,
            warning: ink,
            critical: ink,
            good: ink,
            claude: ink,
            codex: ink,
            antigravity: ink,
            cursor: ink,
            menu_detail: ink,
            on_accent: ink,
            danger: ink,
            liked: ink,
            range_fill: ink,
            clock: ink,
            equalizer: ink,
            shadow: Color4::from_hex(0x000000,1.0),
            indicator: ink,
            indicator_progress: ink,
            cover_placeholder: ink,
            cover_outline: ink,
            ring_track: ink,
            pressed: ink,
            outline: ink,
            input: fill,
            scroll_thumb: ink,
            seek_rail: ink,
            row_divider: ink,
            row_hover: ink,
            popup: fill,
            popup_border: ink,
            tooltip: fill,
            tooltip_border: ink,
            bubble: fill,
            bubble_border: ink,
            shadow_opacity:0.28,rim_width:1.0,shadow_blur:14.0,shadow_depth:4.0,scanlines:0.0,pixel:0.0,texture:0.0,
        }
    }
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
    fn glass_theme_matches_brimdeck_obsidian_to_crystal_alpha() {
        let p = ThemeKind::Glass.palette();
        assert!(p.surface_top.a >= 0.94);
        assert!(p.surface_bottom.a <= 0.12);
    }
}
