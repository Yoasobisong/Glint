use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;

use crate::agents::{mtime_epoch_sec, now_epoch_sec, user_home_dir};
use crate::models::{ModelUsageRow, ProviderUsage, UsageSnapshot};
use crate::theme::Color4;

/// Streams local AI session logs across Claude Code, Codex, Cursor, and Antigravity
/// for Today / 7-day / 30-day totals + per-model breakdown, with accurate Claude/Codex token pricing.
pub fn scan_local_usage() -> UsageSnapshot {
    let now = now_epoch_sec();
    let day_cutoff = now.saturating_sub(24 * 3600);
    let week_cutoff = now.saturating_sub(7 * 24 * 3600);
    let month_cutoff = now.saturating_sub(30 * 24 * 3600);

    let mut providers = Vec::new();
    if let Some(h) = user_home_dir() {
        providers.push(scan_jsonl_provider(
            &h.join(".claude").join("projects"),
            "Claude",
            Color4::from_hex(0xE5A385, 1.0),
            day_cutoff,
            week_cutoff,
            month_cutoff,
            2,
        ));
        providers.push(scan_jsonl_provider(
            &h.join(".codex").join("sessions"),
            "Codex",
            Color4::from_hex(0x98DBB0, 1.0),
            day_cutoff,
            week_cutoff,
            month_cutoff,
            3,
        ));
        providers.push(scan_antigravity_usage(
            &h.join(".gemini").join("antigravity").join("brain"),
            day_cutoff,
            week_cutoff,
            month_cutoff,
        ));
        providers.push(scan_cursor_usage(&h, day_cutoff, week_cutoff, month_cutoff));
    }

    let total_today_tokens = providers.iter().map(|p| p.today_tokens).sum();
    let total_week_tokens = providers.iter().map(|p| p.week_tokens).sum();
    let total_month_tokens = providers.iter().map(|p| p.month_tokens).sum();
    let total_week_cost_usd = providers.iter().map(|p| p.week_cost_usd).sum();

    UsageSnapshot {
        providers,
        total_today_tokens,
        total_week_tokens,
        total_month_tokens,
        total_week_cost_usd,
    }
}

#[derive(Default)]
struct Accum {
    today_tok: u64,
    week_tok: u64,
    month_tok: u64,
    today_cost: f64,
    week_cost: f64,
    month_cost: f64,
    sessions_7d: u32,
    by_model: HashMap<String, (u64, f64)>,
}

fn scan_jsonl_provider(
    root: &Path,
    name: &str,
    color: Color4,
    day_cutoff: u64,
    week_cutoff: u64,
    month_cutoff: u64,
    depth: u8,
) -> ProviderUsage {
    let mut acc = Accum::default();
    if root.is_dir() {
        walk_jsonl_usage(root, day_cutoff, week_cutoff, month_cutoff, depth, &mut acc);
    }
    build_provider(name, color, acc, 5_000_000.0)
}

fn scan_antigravity_usage(
    root: &Path,
    day_cutoff: u64,
    week_cutoff: u64,
    month_cutoff: u64,
) -> ProviderUsage {
    let mut acc = Accum::default();
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            let log = entry
                .path()
                .join(".system_generated")
                .join("logs")
                .join("transcript.jsonl");
            let Ok(meta) = fs::metadata(&log) else {
                continue;
            };
            let mtime = mtime_epoch_sec(&meta);
            if mtime < month_cutoff {
                continue;
            }
            let est_tok = (meta.len() / 4).max(120);
            let cost = est_tok as f64 * (1.25 / 1_000_000.0);
            acc.month_tok += est_tok;
            acc.month_cost += cost;
            if mtime >= week_cutoff {
                acc.sessions_7d += 1;
                acc.week_tok += est_tok;
                acc.week_cost += cost;
            }
            if mtime >= day_cutoff {
                acc.today_tok += est_tok;
                acc.today_cost += cost;
            }
            let e = acc
                .by_model
                .entry("Gemini (AGY)".to_string())
                .or_insert((0, 0.0));
            e.0 += est_tok;
            e.1 += cost;
        }
    }
    build_provider(
        "Antigravity",
        Color4::from_hex(0x9CB9FF, 1.0),
        acc,
        8_000_000.0,
    )
}

fn scan_cursor_usage(
    home: &Path,
    day_cutoff: u64,
    week_cutoff: u64,
    month_cutoff: u64,
) -> ProviderUsage {
    let mut acc = Accum::default();
    let candidates = [
        home.join(".cursor").join("projects"),
        home.join("AppData")
            .join("Roaming")
            .join("Cursor")
            .join("logs"),
    ];
    for dir in candidates {
        if dir.is_dir() {
            walk_jsonl_usage(&dir, day_cutoff, week_cutoff, month_cutoff, 2, &mut acc);
        }
    }
    build_provider("Cursor", Color4::from_hex(0xD4D5DF, 1.0), acc, 4_000_000.0)
}

fn build_provider(name: &str, color: Color4, acc: Accum, scale_ref: f32) -> ProviderUsage {
    let mut top_models: Vec<ModelUsageRow> = acc
        .by_model
        .into_iter()
        .map(|(model, (tokens, cost_usd))| ModelUsageRow {
            model,
            tokens,
            cost_usd,
        })
        .collect();
    top_models.sort_by(|a, b| b.tokens.cmp(&a.tokens));
    top_models.truncate(4);

    let status_label = if acc.sessions_7d == 0 {
        "近 7 日无本地记录".to_string()
    } else {
        format!("7 日 {} 会话", acc.sessions_7d)
    };
    ProviderUsage {
        name: name.to_string(),
        color,
        today_tokens: acc.today_tok,
        week_tokens: acc.week_tok,
        month_tokens: acc.month_tok,
        today_cost_usd: acc.today_cost,
        week_cost_usd: acc.week_cost,
        month_cost_usd: acc.month_cost,
        sessions_7d: acc.sessions_7d,
        quota_fraction: if acc.week_tok > 0 {
            Some(((acc.week_tok as f32) / scale_ref).clamp(0.05, 1.0))
        } else {
            None
        },
        status_label,
        top_models,
    }
}

fn walk_jsonl_usage(
    dir: &Path,
    day_cutoff: u64,
    week_cutoff: u64,
    month_cutoff: u64,
    depth: u8,
    acc: &mut Accum,
) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_jsonl_usage(&path, day_cutoff, week_cutoff, month_cutoff, depth - 1, acc);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        let mtime = mtime_epoch_sec(&meta);
        if mtime < month_cutoff {
            continue;
        }
        let (tok, cost, models) = parse_jsonl_usage(&path);
        acc.month_tok += tok;
        acc.month_cost += cost;
        if mtime >= week_cutoff {
            acc.sessions_7d += 1;
            acc.week_tok += tok;
            acc.week_cost += cost;
        }
        if mtime >= day_cutoff {
            acc.today_tok += tok;
            acc.today_cost += cost;
        }
        for (m, (mt, mc)) in models {
            let e = acc.by_model.entry(m).or_insert((0, 0.0));
            e.0 += mt;
            e.1 += mc;
        }
    }
}

/// Model-aware USD per-1M-token pricing (input, output, cache_read, cache_write).
pub fn model_pricing_per_m(model: &str) -> (f64, f64, f64, f64) {
    let m = model.to_ascii_lowercase();
    if m.contains("opus") {
        (15.0, 75.0, 1.5, 18.75)
    } else if m.contains("sonnet") {
        (3.0, 15.0, 0.30, 3.75)
    } else if m.contains("haiku") {
        (0.80, 4.0, 0.08, 1.0)
    } else if m.contains("o3") || m.contains("gpt-5") || m.contains("codex") {
        (2.0, 8.0, 0.50, 2.0)
    } else if m.contains("gemini") {
        (1.25, 5.0, 0.31, 1.25)
    } else {
        (2.5, 10.0, 0.30, 3.0)
    }
}

pub fn parse_jsonl_usage(path: &Path) -> (u64, f64, HashMap<String, (u64, f64)>) {
    let Ok(file) = fs::File::open(path) else {
        return (0, 0.0, HashMap::new());
    };
    let reader = BufReader::with_capacity(16 * 1024, file);
    let mut total_tok = 0u64;
    let mut total_cost = 0.0f64;
    let mut by_model: HashMap<String, (u64, f64)> = HashMap::new();
    let mut last_codex_cum: Option<u64> = None;

    for line in reader.lines().take(2500).flatten() {
        if !line.contains("tokens") {
            continue;
        }
        if let Some((model, tok, cost, is_cumulative)) = parse_record_from_line(&line) {
            let effective_tok = if is_cumulative {
                let delta = match last_codex_cum {
                    Some(prev) => tok.saturating_sub(prev),
                    None => tok,
                };
                last_codex_cum = Some(tok.max(last_codex_cum.unwrap_or(0)));
                delta
            } else {
                tok
            };
            if effective_tok == 0 {
                continue;
            }
            let effective_cost = if is_cumulative && tok > 0 {
                cost * (effective_tok as f64 / tok as f64)
            } else {
                cost
            };
            total_tok += effective_tok;
            total_cost += effective_cost;
            let e = by_model.entry(model).or_insert((0, 0.0));
            e.0 += effective_tok;
            e.1 += effective_cost;
        }
    }
    (total_tok, total_cost, by_model)
}

pub fn parse_record_from_line(line: &str) -> Option<(String, u64, f64, bool)> {
    let v = serde_json::from_str::<serde_json::Value>(line).ok()?;
    let msg = v.get("message");
    let model = msg
        .and_then(|m| m.get("model"))
        .or_else(|| v.get("model"))
        .and_then(|x| x.as_str())
        .unwrap_or("default")
        .to_string();
    let usage = v
        .get("usage")
        .or_else(|| msg.and_then(|m| m.get("usage")))
        .or_else(|| {
            v.get("payload")
                .and_then(|p| p.get("info"))
                .and_then(|i| i.get("total_token_usage"))
        })?;

    let is_cumulative = v
        .get("payload")
        .and_then(|p| p.get("info"))
        .and_then(|i| i.get("total_token_usage"))
        .is_some();

    let (pi, po, pcr, pcw) = model_pricing_per_m(&model);
    let inp = usage
        .get("input_tokens")
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let out = usage
        .get("output_tokens")
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let cr = usage
        .get("cache_read_input_tokens")
        .or_else(|| usage.get("cached_input_tokens"))
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let cw = usage
        .get("cache_creation_input_tokens")
        .and_then(|x| x.as_u64())
        .unwrap_or(0);

    let sum_parts = inp + out + cr + cw;
    if sum_parts > 0 {
        let cost = (inp as f64 * pi + out as f64 * po + cr as f64 * pcr + cw as f64 * pcw)
            / 1_000_000.0;
        return Some((model, sum_parts, cost, is_cumulative));
    }
    if let Some(tot) = usage.get("total_tokens").and_then(|x| x.as_u64()) {
        if tot > 0 {
            let cost = tot as f64 * ((pi + po) * 0.35) / 1_000_000.0;
            return Some((model, tot, cost, is_cumulative));
        }
    }
    None
}

pub fn parse_tokens_from_line(line: &str) -> u64 {
    parse_record_from_line(line).map(|r| r.1).unwrap_or(0)
}

pub fn format_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.2}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{:.1}K", tokens as f64 / 1_000.0)
    } else {
        tokens.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_claude_sonnet_and_codex_token_records_with_pricing() {
        let claude = r#"{"message":{"model":"claude-sonnet-4","usage":{"input_tokens":100000,"output_tokens":10000,"cache_read_input_tokens":500000}}}"#;
        let (m, tok, cost, cum) = parse_record_from_line(claude).unwrap();
        assert_eq!(m, "claude-sonnet-4");
        assert_eq!(tok, 610_000);
        assert!(!cum);
        // 0.1*3 + 0.01*15 + 0.5*0.30 = 0.30 + 0.15 + 0.15 = 0.60 USD
        assert!((cost - 0.60).abs() < 0.01, "expected ~$0.60, got ${cost}");

        let codex = r#"{"usage":{"total_tokens":4200}}"#;
        assert_eq!(parse_tokens_from_line(codex), 4200);
        assert_eq!(parse_tokens_from_line("not json"), 0);
    }

    #[test]
    fn formats_tokens_compactly() {
        assert_eq!(format_tokens(850), "850");
        assert_eq!(format_tokens(12_400), "12.4K");
        assert_eq!(format_tokens(2_350_000), "2.35M");
    }
}
