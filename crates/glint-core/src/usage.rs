use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;

use crate::agents::{mtime_epoch_sec, now_epoch_sec, user_home_dir};
use crate::config::GlintConfig;
use crate::models::{ModelUsageRow, ProviderUsage, UsageSnapshot};
use crate::theme::Color4;

/// Streams local AI session logs across Claude Code, Codex, Antigravity, Cursor, and DeepSeek
/// (plus read-only compatibility with BrimDeck's `usage-last-seen.json` quota & balance cache!).
pub fn scan_local_usage() -> UsageSnapshot {
    scan_local_usage_with_config(&GlintConfig::default())
}

pub fn scan_local_usage_with_config(cfg: &GlintConfig) -> UsageSnapshot {
    let now = now_epoch_sec();
    let day_cutoff = now.saturating_sub(24 * 3600);
    let week_cutoff = now.saturating_sub(7 * 24 * 3600);
    let month_cutoff = now.saturating_sub(30 * 24 * 3600);

    // Read-only enrichment from BrimDeck's live quota/balance cache if present on this machine
    let brimdeck_cache = load_brimdeck_usage_cache();

    let mut providers = Vec::new();
    if let Some(h) = user_home_dir() {
        if cfg.usage_show_antigravity {
            let mut agy = scan_antigravity_usage(
                &h.join(".gemini").join("antigravity").join("brain"),
                day_cutoff,
                week_cutoff,
                month_cutoff,
            );
            if let Some(cached) = brimdeck_cache.get("Antigravity") {
                merge_brimdeck_provider(&mut agy, cached);
            }
            providers.push(agy);
        }
        if cfg.usage_show_deepseek {
            if let Some(cached) = brimdeck_cache.get("Dsh").or_else(|| brimdeck_cache.get("DeepSeek")) {
                let mut ds = build_provider("DeepSeek", Color4::from_hex(0x6081DA, 1.0), Accum::default(), 4_000_000.0);
                merge_brimdeck_provider(&mut ds, cached);
                providers.push(ds);
            }
        }
        if cfg.usage_show_claude {
            let mut claude = scan_jsonl_provider(
                &h.join(".claude").join("projects"),
                "Claude",
                Color4::from_hex(0xE5A385, 1.0),
                day_cutoff,
                week_cutoff,
                month_cutoff,
                2,
            );
            if let Some(cached) = brimdeck_cache.get("Claude") {
                merge_brimdeck_provider(&mut claude, cached);
            }
            providers.push(claude);
        }
        if cfg.usage_show_codex {
            let mut codex = scan_jsonl_provider(
                &h.join(".codex").join("sessions"),
                "Codex",
                Color4::from_hex(0x98DBB0, 1.0),
                day_cutoff,
                week_cutoff,
                month_cutoff,
                3,
            );
            if let Some(cached) = brimdeck_cache.get("Codex") {
                merge_brimdeck_provider(&mut codex, cached);
            }
            providers.push(codex);
        }
        if cfg.usage_show_cursor {
            providers.push(scan_cursor_usage(&h, day_cutoff, week_cutoff, month_cutoff));
        }
    }

    // Prioritize providers with actual data / active quotas first so top 4 columns are always meaningful
    providers.sort_by(|a, b| {
        let a_score = (if !a.primary_value.is_empty() { 2 } else { 0 })
            + (if a.month_tokens > 0 || a.sessions_7d > 0 { 1 } else { 0 });
        let b_score = (if !b.primary_value.is_empty() { 2 } else { 0 })
            + (if b.month_tokens > 0 || b.sessions_7d > 0 { 1 } else { 0 });
        b_score.cmp(&a_score)
    });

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
        plan_badge: if acc.sessions_7d > 0 {
            "Local".to_string()
        } else {
            "Idle".to_string()
        },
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
        primary_label: String::new(),
        primary_value: String::new(),
        primary_sub: String::new(),
        primary_frac: None,
        secondary_label: String::new(),
        secondary_value: String::new(),
        secondary_sub: String::new(),
        secondary_frac: None,
        top_models,
    }
}

/// Read-only parser for `%LOCALAPPDATA%\BrimDeck\usage-last-seen.json` (BrimDeck live quota & balance cache).
fn load_brimdeck_usage_cache() -> HashMap<String, serde_json::Value> {
    let mut out = HashMap::new();
    let Ok(local) = std::env::var("LOCALAPPDATA") else {
        return out;
    };
    let path = Path::new(&local).join("BrimDeck").join("usage-last-seen.json");
    let Ok(raw) = fs::read_to_string(&path) else {
        return out;
    };
    let Ok(root) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return out;
    };
    if let Some(arr) = root.get("Providers").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(id) = item.get("Id").and_then(|v| v.as_str()) {
                out.insert(id.to_string(), item.clone());
            }
        }
    }
    out
}

fn merge_brimdeck_provider(dst: &mut ProviderUsage, src: &serde_json::Value) {
    if let Some(plan) = src.get("Plan").and_then(|v| v.as_str()) {
        if !plan.trim().is_empty() {
            dst.plan_badge = plan.trim().to_string();
        }
    }
    if let Some(metrics) = src.get("Metrics").and_then(|v| v.as_array()) {
        // Find Percent metrics (prefer 5-hour then weekly) OR Balance + Spend metrics
        let percent_metrics: Vec<&serde_json::Value> = metrics
            .iter()
            .filter(|m| m.get("Kind").and_then(|k| k.as_str()) == Some("Percent"))
            .collect();
        let balance = metrics
            .iter()
            .find(|m| m.get("Kind").and_then(|k| k.as_str()) == Some("Balance"));
        let spend = metrics
            .iter()
            .find(|m| m.get("Kind").and_then(|k| k.as_str()) == Some("Spend"));

        if let Some(bal) = balance {
            let amt = bal.get("Amount").and_then(|a| a.as_f64()).unwrap_or(0.0);
            let cur = bal.get("Currency").and_then(|c| c.as_str()).unwrap_or("CNY");
            let sym = if cur == "CNY" { "¥" } else { "$" };
            dst.plan_badge = if dst.plan_badge == "Idle" || dst.plan_badge == "Local" {
                "API".to_string()
            } else {
                dst.plan_badge.clone()
            };
            dst.primary_label = bal
                .get("Label")
                .and_then(|l| l.as_str())
                .unwrap_or("账户余额")
                .to_string();
            dst.primary_value = format!("{sym}{amt:.2}");
            dst.primary_sub = cur.to_string();
            dst.primary_frac = Some((amt as f32 / 100.0).clamp(0.05, 1.0));
            dst.quota_fraction = dst.primary_frac;
            if let Some(sp) = spend {
                let sp_amt = sp.get("Amount").and_then(|a| a.as_f64()).unwrap_or(0.0);
                dst.secondary_label = sp
                    .get("Label")
                    .and_then(|l| l.as_str())
                    .unwrap_or("累计消费")
                    .to_string();
                dst.secondary_value = format!("{sym}{sp_amt:.2}");
                dst.secondary_sub = "历史累计".to_string();
                dst.secondary_frac = Some((sp_amt as f32 / (sp_amt as f32 + amt as f32).max(1.0)).clamp(0.08, 1.0));
            }
            dst.status_label = "实时余额".to_string();
        } else if !percent_metrics.is_empty() {
            // Pick short-window (5h) as primary if present, weekly as secondary
            let m1 = percent_metrics
                .iter()
                .find(|m| m.get("Window").and_then(|w| w.as_i64()) == Some(300))
                .or_else(|| percent_metrics.first())
                .copied();
            let m2 = percent_metrics
                .iter()
                .find(|m| m.get("Window").and_then(|w| w.as_i64()) == Some(10080))
                .or_else(|| percent_metrics.get(1))
                .copied();
            if let Some(m) = m1 {
                let pct = m.get("Percent").and_then(|p| p.as_f64()).unwrap_or(0.0).clamp(0.0, 100.0);
                dst.primary_label = m
                    .get("Label")
                    .and_then(|l| l.as_str())
                    .unwrap_or("5 小时窗口")
                    .to_string();
                dst.primary_value = format!("{pct:.0}%");
                dst.primary_sub = format!("剩余 {:.0}%", (100.0 - pct).max(0.0));
                dst.primary_frac = Some((pct / 100.0) as f32);
                dst.quota_fraction = Some((pct / 100.0) as f32);
                dst.status_label = "实时配额".to_string();
            }
            if let Some(m) = m2 {
                let pct = m.get("Percent").and_then(|p| p.as_f64()).unwrap_or(0.0).clamp(0.0, 100.0);
                dst.secondary_label = m
                    .get("Label")
                    .and_then(|l| l.as_str())
                    .unwrap_or("每周配额")
                    .to_string();
                dst.secondary_value = format!("{pct:.0}%");
                dst.secondary_sub = format!("剩余 {:.0}%", (100.0 - pct).max(0.0));
                dst.secondary_frac = Some((pct / 100.0) as f32);
            }
        }
    }

    // Merge real daily per-model token usage from Days[]
    if let Some(days) = src.get("Days").and_then(|d| d.as_array()) {
        if !days.is_empty() {
            let mut today_tok = 0u64;
            let mut week_tok = 0u64;
            let mut month_tok = 0u64;
            let mut today_cost = 0.0f64;
            let mut week_cost = 0.0f64;
            let mut month_cost = 0.0f64;
            let mut by_model: HashMap<String, (u64, f64)> = HashMap::new();
            let newest_day = days
                .iter()
                .filter_map(|d| d.get("Day").and_then(|s| s.as_str()))
                .max()
                .unwrap_or("");
            let newest_prefix = newest_day.get(..10).unwrap_or("");

            for (idx, d) in days.iter().enumerate() {
                let inp = d.get("Input").and_then(|x| x.as_u64()).unwrap_or(0);
                let out_t = d.get("Output").and_then(|x| x.as_u64()).unwrap_or(0);
                let cr = d.get("CacheRead").and_then(|x| x.as_u64()).unwrap_or(0);
                let cw = d.get("CacheWrite").and_then(|x| x.as_u64()).unwrap_or(0);
                let tot = inp + out_t + cr + cw;
                let model = d
                    .get("Model")
                    .and_then(|m| m.as_str())
                    .unwrap_or("Unknown")
                    .to_string();
                let (pi, po, pcr, pcw) = model_pricing_per_m(&model);
                let cost = d.get("Cost").and_then(|c| c.as_f64()).unwrap_or_else(|| {
                    (inp as f64 * pi + out_t as f64 * po + cr as f64 * pcr + cw as f64 * pcw)
                        / 1_000_000.0
                });
                month_tok += tot;
                month_cost += cost;
                if idx < 7 {
                    week_tok += tot;
                    week_cost += cost;
                }
                if d.get("Day")
                    .and_then(|s| s.as_str())
                    .is_some_and(|s| !newest_prefix.is_empty() && s.starts_with(newest_prefix))
                {
                    today_tok += tot;
                    today_cost += cost;
                }
                let e = by_model.entry(model).or_insert((0, 0.0));
                e.0 += tot;
                e.1 += cost;
            }
            if month_tok > dst.month_tokens {
                dst.today_tokens = today_tok;
                dst.week_tokens = week_tok;
                dst.month_tokens = month_tok;
                dst.today_cost_usd = today_cost;
                dst.week_cost_usd = week_cost;
                dst.month_cost_usd = month_cost;
                dst.sessions_7d = dst.sessions_7d.max(days.len().min(30) as u32);
                let mut rows: Vec<ModelUsageRow> = by_model
                    .into_iter()
                    .map(|(model, (tokens, cost_usd))| ModelUsageRow {
                        model,
                        tokens,
                        cost_usd,
                    })
                    .collect();
                rows.sort_by(|a, b| b.tokens.cmp(&a.tokens));
                rows.truncate(4);
                dst.top_models = rows;
            }
        }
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
