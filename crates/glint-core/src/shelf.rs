use serde::{Deserialize, Serialize};

/// Semantic content type of a clipboard entry, matching BrimDeck `Shelf.Classify` & `shelf-redesign-v1.html`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ClipKind {
    #[default]
    Text,
    Link,
    Code,
    Color,
    Image,
}

impl ClipKind {
    pub const ORDER: [ClipKind; 5] = [
        ClipKind::Text,
        ClipKind::Link,
        ClipKind::Code,
        ClipKind::Image,
        ClipKind::Color,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ClipKind::Text => "文本",
            ClipKind::Link => "链接",
            ClipKind::Code => "代码",
            ClipKind::Color => "颜色",
            ClipKind::Image => "图片",
        }
    }
}

/// User-created clipboard category (plus built-in "常用" favorites).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShelfCategory {
    pub id: String,
    pub name: String,
    pub color_hex: u32,
    #[serde(default)]
    pub keep: bool,
}

/// Palette swatches for newly created categories matching `shelf-redesign-v1.html`.
pub const CATEGORY_SWATCHES: [u32; 6] = [
    0x5B9BFF, 0x45D1BD, 0xB294FF, 0xE08A5B, 0xF2777F, 0xE5C890,
];

/// Responsive layout tier matching `shelf-redesign-v1.html`'s `tier()` and BrimDeck `ShelfLayout`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShelfTier {
    pub row_h: f32,
    pub head_h: f32,
    pub two_line_clip: bool,
    pub two_line_file: bool,
}

impl ShelfTier {
    pub const RAIL_WIDTH: f32 = 38.0;

    pub fn for_height(panel_h: f32) -> Self {
        if panel_h < 180.0 {
            Self {
                row_h: 22.0,
                head_h: 26.0,
                two_line_clip: false,
                two_line_file: false,
            }
        } else if panel_h < 280.0 {
            Self {
                row_h: 26.0,
                head_h: 30.0,
                two_line_clip: false,
                two_line_file: true,
            }
        } else {
            Self {
                row_h: 30.0,
                head_h: 32.0,
                two_line_clip: true,
                two_line_file: true,
            }
        }
    }

    pub fn clip_row_height(self) -> f32 {
        if self.two_line_clip {
            44.0
        } else {
            self.row_h
        }
    }

    pub fn file_row_height(self) -> f32 {
        if self.two_line_clip {
            38.0
        } else if self.two_line_file {
            33.0
        } else {
            self.row_h
        }
    }

    /// Expanded right-side file tray width (`36%` of panel width, clamped `170..=300`).
    pub fn tray_width(panel_w: f32) -> f32 {
        (panel_w * 0.36).clamp(170.0, 300.0).round()
    }

    /// Permanent topbar search box width (`30%` of panel width, clamped `150..=280`).
    pub fn search_width(panel_w: f32) -> f32 {
        (panel_w * 0.30).clamp(150.0, 280.0).round()
    }
}

/// Port of BrimDeck `Shelf.Classify(string text)`.
pub fn classify_clip_text(text: &str) -> ClipKind {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return ClipKind::Text;
    }
    if !trimmed.contains('\n') && trimmed.len() <= 2048 && is_link(trimmed) {
        return ClipKind::Link;
    }
    if !trimmed.contains('\n') && try_parse_color(trimmed).is_some() {
        return ClipKind::Color;
    }
    if looks_like_code(trimmed) {
        ClipKind::Code
    } else {
        ClipKind::Text
    }
}

pub fn is_link(text: &str) -> bool {
    if text.chars().any(char::is_whitespace) {
        return false;
    }
    let rest = if let Some(r) = text.strip_prefix("https://") {
        r
    } else if let Some(r) = text.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_no_port = host.split(':').next().unwrap_or("");
    !host_no_port.is_empty()
        && (host_no_port.contains('.') || host_no_port.eq_ignore_ascii_case("localhost"))
        && !host_no_port.starts_with('.')
        && !host_no_port.ends_with('.')
}

/// Splits a link into `(host, path_and_query_and_fragment)` for two-tone rendering.
pub fn split_link(text: &str) -> (String, String) {
    let trimmed = text.trim();
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let cut = without_scheme
        .find(['/', '?', '#'])
        .unwrap_or(without_scheme.len());
    let raw_host = &without_scheme[..cut];
    let host = raw_host
        .strip_prefix("www.")
        .or_else(|| raw_host.strip_prefix("WWW."))
        .unwrap_or(raw_host)
        .to_string();
    let rest = &without_scheme[cut..];
    let path = if rest == "/" {
        String::new()
    } else {
        rest.to_string()
    };
    (host, path)
}

/// Port of BrimDeck `Shelf.TryColor` supporting `#RGB`, `#RRGGBB`, `#AARRGGBB`, `rgb(...)`, `rgba(...)`.
pub fn try_parse_color(text: &str) -> Option<(u8, u8, u8)> {
    let t = text.trim();
    if let Some(hex) = t.strip_prefix('#') {
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        return match hex.len() {
            3 => {
                let mut it = hex.chars().map(|c| c.to_digit(16).unwrap() as u8);
                let r = it.next()?;
                let g = it.next()?;
                let b = it.next()?;
                Some((r * 17, g * 17, b * 17))
            }
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                Some((r, g, b))
            }
            8 => {
                // #AARRGGBB (WPF/BrimDeck convention)
                let r = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let g = u8::from_str_radix(&hex[4..6], 16).ok()?;
                let b = u8::from_str_radix(&hex[6..8], 16).ok()?;
                Some((r, g, b))
            }
            _ => None,
        };
    }

    let lower = t.to_ascii_lowercase();
    let inner = lower
        .strip_prefix("rgba(")
        .or_else(|| lower.strip_prefix("rgb("))?
        .strip_suffix(')')?;
    let nums: Vec<&str> = inner
        .split(|c: char| c == ',' || c == '/' || c.is_ascii_whitespace())
        .filter(|s| !s.is_empty())
        .collect();
    if nums.len() < 3 || nums.len() > 4 {
        return None;
    }
    let r: u16 = nums[0].parse().ok()?;
    let g: u16 = nums[1].parse().ok()?;
    let b: u16 = nums[2].parse().ok()?;
    if r > 255 || g > 255 || b > 255 {
        return None;
    }
    Some((r as u8, g as u8, b as u8))
}

/// Port of BrimDeck `Shelf.ColorForms`: returns `(HEX, rgb(...), hsl(...))`.
pub fn color_forms((r, g, b): (u8, u8, u8)) -> (String, String, String) {
    let rf = r as f64 / 255.0;
    let gf = g as f64 / 255.0;
    let bf = b as f64 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let l = (max + min) * 0.5;
    let (h, s) = if (max - min).abs() < 1e-9 {
        (0.0, 0.0)
    } else {
        let d = max - min;
        let s = if l > 0.5 {
            d / (2.0 - max - min)
        } else {
            d / (max + min)
        };
        let mut h = if (max - rf).abs() < 1e-9 {
            (gf - bf) / d + if gf < bf { 6.0 } else { 0.0 }
        } else if (max - gf).abs() < 1e-9 {
            (bf - rf) / d + 2.0
        } else {
            (rf - gf) / d + 4.0
        };
        h *= 60.0;
        (h, s)
    };
    (
        format!("#{r:02X}{g:02X}{b:02X}"),
        format!("rgb({r}, {g}, {b})"),
        format!("hsl({}, {}%, {}%)", h.round() as i32, (s * 100.0).round() as i32, (l * 100.0).round() as i32),
    )
}

fn starts_like_code(line: &str) -> bool {
    let t = line.trim_start();
    const PREFIXES: &[&str] = &[
        "using ",
        "import ",
        "from ",
        "def ",
        "class ",
        "public ",
        "private ",
        "internal ",
        "static ",
        "function ",
        "const ",
        "let ",
        "var ",
        "return ",
        "if(",
        "if (",
        "for(",
        "for (",
        "while(",
        "while (",
        "#include",
        "package ",
        "fn ",
        "pub fn ",
        "pub struct ",
        "struct ",
        "enum ",
        "impl ",
        "use ",
        "func ",
        "git ",
        "cargo ",
        "npm ",
        "docker ",
        "curl ",
        "//",
        "/*",
        "#!",
        "{",
        "}",
    ];
    if PREFIXES.iter().any(|p| t.starts_with(p)) {
        return true;
    }
    if t.starts_with('<') && t.len() >= 3 {
        let mut chars = t[1..].chars();
        if chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '/') {
            return t.contains('>');
        }
    }
    false
}

/// Port of BrimDeck `Shelf.LooksLikeCode`.
pub fn looks_like_code(text: &str) -> bool {
    let lines: Vec<&str> = text
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.trim().is_empty())
        .take(200)
        .collect();
    if lines.is_empty() {
        return false;
    }
    let coded = lines
        .iter()
        .filter(|l| {
            let trimmed = l.trim_end();
            starts_like_code(l)
                || trimmed.ends_with(';')
                || trimmed.ends_with('{')
                || trimmed.ends_with('}')
        })
        .count();
    if lines.len() >= 2 {
        return coded * 2 >= lines.len();
    }
    let one = lines[0].trim();
    (one.len() > 8 && one.ends_with(';') && (one.contains('(') || one.contains('=')))
        || (starts_like_code(one)
            && (one.contains('(')
                || one.contains('{')
                || one.contains('=')
                || one.starts_with("git ")
                || one.starts_with("cargo ")
                || one.starts_with("npm ")
                || one.starts_with("docker ")))
}

/// Returns `(first_non_empty_line, remaining_line_count)` for single-line row preview (`+N 行`).
pub fn first_line_and_more(text: &str) -> (String, usize) {
    let owned = text.replace("\r\n", "\n");
    let parts: Vec<&str> = owned.split('\n').collect();
    let Some(first) = parts.iter().position(|l| !l.trim().is_empty()) else {
        return (String::new(), 0);
    };
    let last = parts.iter().rposition(|l| !l.trim().is_empty()).unwrap_or(first);
    let head = parts[first].trim().replace('\t', " ");
    (head, last.saturating_sub(first))
}

pub fn count_lines(text: &str) -> usize {
    if text.is_empty() {
        0
    } else {
        text.bytes().filter(|&b| b == b'\n').count() + 1
    }
}

/// File icon accent color by extension matching `shelf-redesign-v1.html`.
pub fn file_accent_hex(name: &str, is_dir: bool) -> u32 {
    if is_dir {
        return 0xE5C890;
    }
    let ext = name
        .rsplit('.')
        .next()
        .filter(|_| name.contains('.'))
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "exe" | "msi" | "zip" | "7z" | "rar" | "tar" | "gz" | "apk" | "dmg" => 0x5B9BFF,
        "ppt" | "pptx" | "pdf" | "doc" | "docx" | "xls" | "xlsx" | "csv" => 0xE08A5B,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" | "heic" => 0xB294FF,
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "mp3" | "flac" | "wav" | "m4a" => 0xF2777F,
        "rs" | "cs" | "ts" | "tsx" | "js" | "py" | "json" | "toml" | "yaml" | "yml" | "md"
        | "html" | "css" | "txt" | "log" => 0x45D1BD,
        _ => 0x9AA0AD,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_links_colors_code_and_plain_text_like_brimdeck() {
        assert_eq!(
            classify_clip_text("https://github.com/localsend/protocol#52-discovery"),
            ClipKind::Link
        );
        assert_eq!(
            split_link("https://www.github.com/localsend/protocol#52"),
            ("github.com".into(), "/localsend/protocol#52".into())
        );
        assert_eq!(classify_clip_text("#9CB9FF"), ClipKind::Color);
        assert_eq!(try_parse_color("#9CB9FF"), Some((156, 185, 255)));
        let (hex, rgb, hsl) = color_forms((156, 185, 255));
        assert_eq!(hex, "#9CB9FF");
        assert_eq!(rgb, "rgb(156, 185, 255)");
        assert_eq!(hsl, "hsl(222, 100%, 81%)");

        assert_eq!(
            classify_clip_text("var layout = ShelfLayout.For(width, height);"),
            ClipKind::Code
        );
        assert_eq!(classify_clip_text("git log --oneline -5"), ClipKind::Code);
        assert_eq!(
            classify_clip_text("周五下午三点和设计评审中转站 v1"),
            ClipKind::Text
        );
    }

    #[test]
    fn shelf_tiers_and_tray_width_match_redesign_spec() {
        let compact = ShelfTier::for_height(160.0);
        assert_eq!(compact.row_h, 22.0);
        assert!(!compact.two_line_clip && !compact.two_line_file);

        let default = ShelfTier::for_height(220.0);
        assert_eq!(default.row_h, 26.0);
        assert!(!default.two_line_clip && default.two_line_file);

        let spacious = ShelfTier::for_height(320.0);
        assert_eq!(spacious.row_h, 30.0);
        assert!(spacious.two_line_clip && spacious.two_line_file);

        assert_eq!(ShelfTier::tray_width(620.0), 223.0);
        assert_eq!(ShelfTier::tray_width(440.0), 170.0);
        assert_eq!(ShelfTier::tray_width(1100.0), 300.0);
    }
}
