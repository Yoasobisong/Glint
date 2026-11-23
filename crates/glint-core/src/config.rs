use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::theme::{Color4, ThemeKind};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GlintConfig {
    pub theme: ThemeKind,
    /// Enable GPU-to-GPU desktop refraction on the expanded island as well (default: on).
    pub expanded_refraction: bool,
    /// Music expanded page is retained in settings, disabled by default.
    pub music_page_enabled: bool,
    /// BrimDeck-style hover over pill to expand, leave to auto-collapse.
    pub hover_to_expand: bool,
    /// Hug the top screen edge (r_top = 0, margin = 0) vs floating rounded capsule.
    pub notch_mode: bool,
    /// Customizable LocalSend-style audio wave accent color (0xRRGGBB).
    pub wave_color_hex: u32,
    /// Top margin from monitor top edge in DIP (ignored when `notch_mode == true`).
    pub top_margin_dip: f32,
    /// Automatically hide when a foreground app is fullscreen on the same monitor.
    pub hide_in_fullscreen: bool,
}

impl Default for GlintConfig {
    fn default() -> Self {
        Self {
            theme: ThemeKind::Glass,
            expanded_refraction: true,
            music_page_enabled: false,
            hover_to_expand: true,
            notch_mode: false,
            wave_color_hex: 0x38A3FF,
            top_margin_dip: 6.0,
            hide_in_fullscreen: true,
        }
    }
}

impl GlintConfig {
    pub fn wave_color(&self) -> Color4 {
        Color4::from_hex(self.wave_color_hex, 1.0)
    }

    pub fn effective_top_margin(&self) -> f32 {
        if self.notch_mode {
            0.0
        } else {
            self.top_margin_dip
        }
    }

    pub fn default_path() -> PathBuf {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            PathBuf::from(local).join("Glint").join("config.json")
        } else {
            PathBuf::from("glint-config.json")
        }
    }

    pub fn load_or_default(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        let payload = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        fs::write(&tmp, payload)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_disables_music_page_and_enables_expanded_refraction() {
        let cfg = GlintConfig::default();
        assert_eq!(cfg.theme, ThemeKind::Glass);
        assert!(cfg.expanded_refraction);
        assert!(cfg.hover_to_expand);
        assert!(!cfg.music_page_enabled);
    }
}
