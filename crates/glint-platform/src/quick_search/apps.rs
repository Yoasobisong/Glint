//! Installed application discovery (Start Menu / Desktop `.lnk` shortcuts)
//! and safe recursive-descent instant calculator for Quick Search.
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AppEntry {
    pub name: String,
    pub name_lower: String,
    pub path: PathBuf,
    pub subtitle: String,
}

/// Scans Start Menu & Desktop shortcut folders for installed Windows applications.
pub fn scan_installed_apps() -> Vec<AppEntry> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(pd) = std::env::var("PROGRAMDATA") {
        roots.push(PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(ad) = std::env::var("APPDATA") {
        roots.push(PathBuf::from(ad).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(up) = std::env::var("USERPROFILE") {
        roots.push(PathBuf::from(up).join("Desktop"));
    }
    if let Ok(pub_dir) = std::env::var("PUBLIC") {
        roots.push(PathBuf::from(pub_dir).join("Desktop"));
    }

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for root in roots {
        if root.is_dir() {
            walk_shortcuts(&root, 0, &mut seen, &mut out);
        }
    }
    out.sort_by(|a, b| a.name_lower.cmp(&b.name_lower));
    out
}

fn walk_shortcuts(dir: &Path, depth: usize, seen: &mut HashSet<String>, out: &mut Vec<AppEntry>) {
    if depth > 4 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_shortcuts(&path, depth + 1, seen, out);
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if ext != "lnk" && ext != "appref-ms" {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let trimmed = stem.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_lowercase();
        // Skip noisy uninstaller / help / readme shortcuts
        if lower.contains("uninstall")
            || lower.contains("卸载")
            || lower.contains("readme")
            || lower.starts_with("help ")
        {
            continue;
        }
        if !seen.insert(lower.clone()) {
            continue;
        }
        let subtitle = path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("应用程序")
            .to_string();
        out.push(AppEntry {
            name: trimmed.to_string(),
            name_lower: lower,
            path,
            subtitle,
        });
    }
}

/// Evaluates an arithmetic expression like `(128 + 32) * 1.5` or `2^10`.
/// Returns `None` for plain numbers or non-expressions so normal searches aren't polluted.
pub fn eval_calc(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.len() < 3 || s.len() > 120 {
        return None;
    }
    // Must contain at least one arithmetic operator
    if !s.bytes().any(|b| matches!(b, b'+' | b'-' | b'*' | b'/' | b'^' | b'%')) {
        return None;
    }
    // Must only contain calculator characters
    if !s.bytes().all(|b| {
        b.is_ascii_digit()
            || matches!(
                b,
                b'+' | b'-' | b'*' | b'/' | b'^' | b'%' | b'(' | b')' | b'.' | b' ' | b'\t'
            )
    }) {
        return None;
    }
    let tokens = tokenize(s)?;
    let mut pos = 0;
    let val = parse_expr(&tokens, &mut pos)?;
    if pos != tokens.len() || !val.is_finite() {
        return None;
    }
    Some(format_number(val))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tok {
    Num(f64),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
}

fn tokenize(s: &str) -> Option<Vec<Tok>> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < bytes.len() {
        match bytes[i] {
            b' ' | b'\t' => i += 1,
            b'+' => {
                out.push(Tok::Plus);
                i += 1;
            }
            b'-' => {
                out.push(Tok::Minus);
                i += 1;
            }
            b'*' => {
                out.push(Tok::Star);
                i += 1;
            }
            b'/' => {
                out.push(Tok::Slash);
                i += 1;
            }
            b'%' => {
                out.push(Tok::Percent);
                i += 1;
            }
            b'^' => {
                out.push(Tok::Caret);
                i += 1;
            }
            b'(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            b')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            b'0'..=b'9' | b'.' => {
                let start = i;
                let mut dots = 0;
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                    if bytes[i] == b'.' {
                        dots += 1;
                    }
                    i += 1;
                }
                if dots > 1 {
                    return None;
                }
                let v: f64 = s[start..i].parse().ok()?;
                out.push(Tok::Num(v));
            }
            _ => return None,
        }
    }
    Some(out)
}

fn parse_expr(toks: &[Tok], pos: &mut usize) -> Option<f64> {
    let mut lhs = parse_term(toks, pos)?;
    while let Some(&tok) = toks.get(*pos) {
        match tok {
            Tok::Plus => {
                *pos += 1;
                lhs += parse_term(toks, pos)?;
            }
            Tok::Minus => {
                *pos += 1;
                lhs -= parse_term(toks, pos)?;
            }
            _ => break,
        }
    }
    Some(lhs)
}

fn parse_term(toks: &[Tok], pos: &mut usize) -> Option<f64> {
    let mut lhs = parse_pow(toks, pos)?;
    while let Some(&tok) = toks.get(*pos) {
        match tok {
            Tok::Star => {
                *pos += 1;
                lhs *= parse_pow(toks, pos)?;
            }
            Tok::Slash => {
                *pos += 1;
                let rhs = parse_pow(toks, pos)?;
                if rhs.abs() < 1e-15 {
                    return None;
                }
                lhs /= rhs;
            }
            Tok::Percent => {
                *pos += 1;
                let rhs = parse_pow(toks, pos)?;
                if rhs.abs() < 1e-15 {
                    return None;
                }
                lhs %= rhs;
            }
            _ => break,
        }
    }
    Some(lhs)
}

fn parse_pow(toks: &[Tok], pos: &mut usize) -> Option<f64> {
    let base = parse_unary(toks, pos)?;
    if matches!(toks.get(*pos), Some(Tok::Caret)) {
        *pos += 1;
        let exp = parse_pow(toks, pos)?;
        Some(base.powf(exp))
    } else {
        Some(base)
    }
}

fn parse_unary(toks: &[Tok], pos: &mut usize) -> Option<f64> {
    match toks.get(*pos).copied()? {
        Tok::Plus => {
            *pos += 1;
            parse_unary(toks, pos)
        }
        Tok::Minus => {
            *pos += 1;
            Some(-parse_unary(toks, pos)?)
        }
        Tok::LParen => {
            *pos += 1;
            let v = parse_expr(toks, pos)?;
            if !matches!(toks.get(*pos), Some(Tok::RParen)) {
                return None;
            }
            *pos += 1;
            Some(v)
        }
        Tok::Num(n) => {
            *pos += 1;
            Some(n)
        }
        _ => None,
    }
}

fn format_number(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 && v.abs() < 1e15 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.8}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calc_evaluates_expressions_and_ignores_plain_numbers() {
        assert_eq!(eval_calc("1 + 2 * 3").as_deref(), Some("7"));
        assert_eq!(eval_calc("(10 + 5) / 2").as_deref(), Some("7.5"));
        assert_eq!(eval_calc("2^10").as_deref(), Some("1024"));
        assert_eq!(eval_calc("12345"), None);
        assert_eq!(eval_calc("hello + world"), None);
        assert_eq!(eval_calc("10 / 0"), None);
    }
}
