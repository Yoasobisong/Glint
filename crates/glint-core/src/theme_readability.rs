//! Readability checks adapted from BrimDeck.Core's Apache-2.0 ThemeColor and
//! PanelThemes.Build contract. Only the displayed palette changes, never the file.
use std::{cell::RefCell, collections::{BTreeMap, VecDeque}, sync::{Arc, OnceLock}};
use crate::{Color4, PanelThemeDocument, parse_theme_color};

#[derive(Debug, Clone)]
pub struct ThemeColorAdjustment {
    pub key: String,
    pub before: String,
    pub after: String,
    pub ratio: f64,
    pub minimum: f64,
    pub reached: bool,
}
#[derive(Debug, Clone)]
pub struct ThemeReadability {
    pub colors: BTreeMap<String, Color4>,
    pub apps: BTreeMap<String, Color4>,
    pub adjustments: Vec<ThemeColorAdjustment>,
}
#[derive(Clone, Copy)]
struct Need { background: Color4, minimum: f64 }
#[derive(Clone, Copy)]
enum Backdrop { Surface, Popup, Accent, Indicator }

// Keep this order: text on accent is checked after the accent has been adjusted.
const TOKENS: [(&str, f64, Backdrop); 12] = [
    ("textPrimary", 7.0, Backdrop::Popup),
    ("textSecondary", 4.5, Backdrop::Popup),
    ("textTertiary", 4.5, Backdrop::Popup),
    ("accent", 3.0, Backdrop::Popup),
    ("onAccent", 4.5, Backdrop::Accent),
    ("danger", 4.5, Backdrop::Popup),
    ("liked", 3.0, Backdrop::Surface),
    ("clock", 4.5, Backdrop::Surface),
    ("equalizer", 3.0, Backdrop::Surface),
    ("scrollThumb", 2.0, Backdrop::Surface),
    ("indicatorProgress", 2.0, Backdrop::Indicator),
    ("menuDetail", 3.0, Backdrop::Popup),
];
fn byte(v: f32) -> u8 { (v.clamp(0.0, 1.0) * 255.0).round() as u8 }
fn quantized(c: Color4) -> Color4 {
    Color4::rgba(byte(c.r) as f32 / 255.0, byte(c.g) as f32 / 255.0,
        byte(c.b) as f32 / 255.0, byte(c.a) as f32 / 255.0)
}
pub fn color_hex(c: Color4) -> String {
    if byte(c.a) == 255 { format!("#{:02X}{:02X}{:02X}", byte(c.r), byte(c.g), byte(c.b)) }
    else { format!("#{:02X}{:02X}{:02X}{:02X}", byte(c.a), byte(c.r), byte(c.g), byte(c.b)) }
}
fn over(c: Color4, bg: Color4) -> Color4 {
    quantized(Color4::rgba(c.r * c.a + bg.r * (1.0 - c.a),
        c.g * c.a + bg.g * (1.0 - c.a), c.b * c.a + bg.b * (1.0 - c.a), 1.0))
}
fn luminance(c: Color4) -> f64 {
    static LINEAR: OnceLock<[f64; 256]> = OnceLock::new();
    let linear = LINEAR.get_or_init(|| std::array::from_fn(|i| {
        let v = i as f64 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    }));
    0.2126 * linear[byte(c.r) as usize] + 0.7152 * linear[byte(c.g) as usize]
        + 0.0722 * linear[byte(c.b) as usize]
}
pub fn contrast(fg: Color4, bg: Color4) -> f64 {
    let bg = over(bg, Color4::from_hex(0, 1.0));
    let (a, b) = (luminance(over(fg, bg)), luminance(bg));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
fn score(c: Color4, needs: &[Need]) -> f64 {
    needs.iter().map(|n| contrast(c, n.background) / n.minimum).fold(f64::INFINITY, f64::min)
}
fn to_hsl(c: Color4) -> (f64, f64, f64) {
    let (r, g, b) = (byte(c.r) as f64 / 255.0, byte(c.g) as f64 / 255.0, byte(c.b) as f64 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min; let l = (max + min) / 2.0;
    if d == 0.0 { return (0.0, 0.0, l); }
    let s = (d / (1.0 - (2.0 * l - 1.0).abs())).clamp(0.0, 1.0);
    let h = if max == r { ((g - b) / d) % 6.0 }
        else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    ((h * 60.0).rem_euclid(360.0), s, l)
}
fn from_hsl(h: f64, s: f64, l: f64) -> Color4 {
    let (h, s, l) = (h.rem_euclid(360.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs()); let m = l - c / 2.0;
    let (r, g, b) = match h {
        h if h < 60.0 => (c, x, 0.0), h if h < 120.0 => (x, c, 0.0),
        h if h < 180.0 => (0.0, c, x), h if h < 240.0 => (0.0, x, c),
        h if h < 300.0 => (x, 0.0, c), _ => (c, 0.0, x),
    };
    let channel = |v: f64| ((v.clamp(0.0, 1.0) * 255.0).round() / 255.0) as f32;
    Color4::rgba(channel(r + m), channel(g + m), channel(b + m), 1.0)
}
fn ensure(c: Color4, needs: &[Need]) -> Color4 {
    if needs.is_empty() || score(c, needs) >= 1.0 { return c; }
    let (h, s, l) = to_hsl(over(c, over(needs[0].background, Color4::from_hex(0, 1.0))));
    let passes = |at| score(from_hsl(h, s, at), needs) >= 1.0;
    let mut best: Option<f64> = None;
    for direction in [1.0, -1.0] {
        for i in 1..=256 {
            let at = (l + direction * i as f64 / 256.0).clamp(0.0, 1.0);
            if passes(at) {
                let (mut fail, mut pass) = (l + direction * (i - 1) as f64 / 256.0, at);
                for _ in 0..12 { let mid = (fail + pass) / 2.0; if passes(mid) { pass = mid; } else { fail = mid; } }
                if best.is_none_or(|old| (pass - l).abs() < (old - l).abs()) { best = Some(pass); }
                break;
            }
            if at == 0.0 || at == 1.0 { break; }
        }
    }
    if let Some(found) = best { return from_hsl(h, s, found); }
    // Some light/dark gradients cannot pass everywhere. Never make the worst case worse.
    let mut top = score(c, needs); let mut result = c;
    for i in 0..=256 {
        let candidate = from_hsl(h, s, i as f64 / 256.0); let candidate_score = score(candidate, needs);
        if candidate_score > top { top = candidate_score; result = candidate; }
    }
    result
}
fn adjust(map: &mut BTreeMap<String, Color4>, key: &str, needs: &[Need], out: &mut Vec<ThemeColorAdjustment>) {
    let Some(before) = map.get(key).copied() else { return; };
    let after = ensure(before, needs);
    if before == after { return; }
    map.insert(key.into(), after);
    let ratio = needs.iter().map(|n| contrast(after, n.background)).fold(21.0, f64::min);
    out.push(ThemeColorAdjustment { key: key.into(), before: color_hex(before), after: color_hex(after),
        ratio, minimum: needs.iter().map(|n| n.minimum).fold(0.0, f64::max), reached: score(after, needs) >= 1.0 });
}
fn build(doc: &PanelThemeDocument) -> ThemeReadability {
    let mut colors: BTreeMap<_, _> = doc.colors.iter().filter_map(|(k, v)| parse_theme_color(v).map(|c| (k.clone(), c))).collect();
    let mut apps: BTreeMap<_, _> = doc.apps.iter().filter_map(|(k, v)| parse_theme_color(v).map(|c| (k.clone(), c))).collect();
    let black = Color4::from_hex(0, 1.0);
    let surface = over(colors.get("surface").copied().unwrap_or(black), black);
    // Keep the authored surface alpha for Glint's optical material; use its known tint for contrast.
    for key in ["tooltip", "bubble"] { if let Some(c) = colors.get_mut(key) { *c = over(*c, surface); } }
    let popup = over(colors.get("popup").copied().unwrap_or(surface), surface);
    let mut surfaces = vec![surface];
    if let Some(stops) = doc.effects.get("surfaceGradient").and_then(|v| v.as_array()) {
        surfaces.extend(stops.iter().filter_map(|v| v.as_str().and_then(parse_theme_color)).map(|c| over(c, surface)));
    }
    let pixel = doc.effects.get("pixel").and_then(|v| v.as_f64()).unwrap_or(0.0).round();
    let texture = doc.effects.get("texture").and_then(|v| v.as_f64()).unwrap_or(0.0).clamp(0.0, 0.12) as f32;
    if pixel > 0.0 && texture > 0.0 {
        let light = colors.get("textPrimary").copied().unwrap_or(Color4::from_hex(0xffffff, 1.0));
        for bg in surfaces.clone() { surfaces.push(over(light.with_alpha(texture), bg)); surfaces.push(over(black.with_alpha(texture), bg)); }
    }
    let mut adjustments = Vec::new();
    for (key, minimum, backdrop) in TOKENS {
        let backgrounds = match backdrop {
            Backdrop::Surface => surfaces.clone(),
            Backdrop::Popup => { let mut b = surfaces.clone(); b.push(popup); b },
            Backdrop::Accent => { let accent = colors.get("accent").copied().unwrap_or(surface); vec![over(accent, popup), over(accent, surface)] },
            Backdrop::Indicator => vec![over(colors.get("indicator").copied().unwrap_or(surface), black)],
        };
        let mut needs: Vec<_> = backgrounds.into_iter().map(|background| Need { background, minimum }).collect();
        let fills: &[&str] = match key {
            "textPrimary" => &["fillSelected", "pressed", "input", "rangeFill", "tooltip", "bubble"],
            "textSecondary" => &["fill", "hover"], _ => &[],
        };
        for fill in fills {
            if let Some(c) = colors.get(*fill) {
                let bg = if matches!(*fill, "input" | "rangeFill") { popup } else { surface };
                needs.push(Need { background: over(*c, bg), minimum: 4.5 });
            }
        }
        adjust(&mut colors, key, &needs, &mut adjustments);
    }
    for key in apps.keys().cloned().collect::<Vec<_>>() {
        if let Some(c) = apps.get_mut(&key) { *c = over(*c, surface); }
        let minimum = if matches!(key.as_str(), "warning" | "critical") { 4.5 } else { 3.0 };
        let needs: Vec<_> = surfaces.iter().map(|background| Need { background: *background, minimum }).collect();
        adjust(&mut apps, &key, &needs, &mut adjustments);
    }
    ThemeReadability { colors, apps, adjustments }
}
thread_local! {
    // Value-keyed and bounded: a draft, repaired file or day/night layer cannot reuse a stale palette.
    static CACHE: RefCell<VecDeque<(String, Arc<ThemeReadability>)>> = const { RefCell::new(VecDeque::new()) };
}
pub fn readable(resolved: &PanelThemeDocument) -> Arc<ThemeReadability> {
    let key = serde_json::to_string(&(&resolved.colors, &resolved.apps, &resolved.effects)).unwrap_or_default();
    if let Some(found) = CACHE.with(|cache| cache.borrow().iter().find(|(k, _)| *k == key).map(|(_, p)| Arc::clone(p))) { return found; }
    let palette = Arc::new(build(resolved));
    CACHE.with(|cache| { let mut cache = cache.borrow_mut(); if cache.len() >= 32 { cache.pop_front(); } cache.push_back((key, Arc::clone(&palette))); });
    palette
}
impl PanelThemeDocument {
    pub fn readability(&self) -> Arc<ThemeReadability> { readable(&self.resolved()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ThemeKind;
    #[test]
    fn low_contrast_text_and_app_levels_are_corrected_without_rewriting_the_theme() {
        let mut doc = PanelThemeDocument::builtin(ThemeKind::Dark).resolved();
        for key in ["textPrimary", "textSecondary", "clock"] { doc.colors.insert(key.into(), "#111111".into()); }
        doc.apps.insert("warning".into(), "#222222".into());
        let before = serde_json::to_string(&doc).unwrap(); let palette = doc.readability();
        assert!(contrast(palette.colors["textPrimary"], palette.colors["surface"]) >= 7.0);
        assert!(contrast(palette.colors["clock"], palette.colors["surface"]) >= 4.5);
        assert!(contrast(palette.apps["warning"], palette.colors["surface"]) >= 4.5);
        assert!(palette.adjustments.iter().any(|a| a.key == "textPrimary" && a.reached));
        assert_eq!(before, serde_json::to_string(&doc).unwrap());
    }
    #[test]
    fn translucent_foregrounds_are_measured_over_their_actual_fill() {
        let fg = parse_theme_color("#4000FF00").unwrap(); let bg = Color4::from_hex(0xffffff, 1.0);
        let needs = [Need { background: bg, minimum: 4.5 }];
        let adjusted = ensure(fg, &needs); assert_eq!(adjusted.a, 1.0); assert!(score(adjusted, &needs) >= 1.0);
        let (h, _, _) = to_hsl(over(fg, bg)); let (after, _, _) = to_hsl(adjusted);
        assert!((h - after).abs() < 2.0);
    }
    #[test]
    fn impossible_gradient_uses_the_best_worst_case_and_reports_it() {
        let before = Color4::from_hex(0x444444, 1.0);
        let needs = [Need { background: Color4::from_hex(0, 1.0), minimum: 7.0 },
            Need { background: Color4::from_hex(0xffffff, 1.0), minimum: 7.0 }];
        let after = ensure(before, &needs); assert!(score(after, &needs) >= score(before, &needs)); assert!(score(after, &needs) < 1.0);
        let mut doc = PanelThemeDocument::builtin(ThemeKind::Dark).resolved();
        doc.effects.insert("surfaceGradient".into(), serde_json::json!(["#000000", "#FFFFFF"]));
        assert!(doc.readability().adjustments.iter().any(|a| a.key == "textPrimary" && !a.reached));
    }
    #[test]
    fn palette_cache_is_value_keyed_and_authored_surface_opacity_is_preserved() {
        let mut doc = PanelThemeDocument::builtin(ThemeKind::Glass).resolved();
        let a = doc.readability(); assert!(Arc::ptr_eq(&a, &doc.readability()));
        doc.colors.insert("clock".into(), "#111111".into()); assert!(!Arc::ptr_eq(&a, &doc.readability()));
        doc.colors.insert("surface".into(), "#80000000".into()); assert_eq!(byte(doc.readability().colors["surface"].a), 128);
    }
}
