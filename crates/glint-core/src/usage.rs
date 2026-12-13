use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;

use crate::agents::{mtime_epoch_sec, now_epoch_sec, user_home_dir};
use crate::config::GlintConfig;
use crate::models::{ModelUsageRow, ProviderUsage, UsageSnapshot};
use crate::theme::Color4;

/// Streams the AI applications' own local session logs, without depending on another dashboard.
pub fn scan_local_usage() -> UsageSnapshot {
    scan_local_usage_with_config(&GlintConfig::default())
}

pub fn scan_local_usage_with_config(cfg: &GlintConfig) -> UsageSnapshot {
    let now = now_epoch_sec();
    let day_cutoff = now.saturating_sub(24 * 3600);
    let week_cutoff = now.saturating_sub(7 * 24 * 3600);
    let month_cutoff = now.saturating_sub(30 * 24 * 3600);

    let mut providers = Vec::new();
    if let Some(h) = user_home_dir() {
        if cfg.usage_show_antigravity {
            let agy = scan_antigravity_usage(
                &h.join(".gemini").join("antigravity").join("brain"),
                day_cutoff,
                week_cutoff,
                month_cutoff,
            );
            providers.push(agy);
        }
        if cfg.usage_show_deepseek {
            // Account quotas are read by the platform engine; this legacy scanner only reads logs.
            let dsh_home = std::env::var_os("DSH_HOME").filter(|p| !p.is_empty())
                .map(std::path::PathBuf::from).unwrap_or_else(|| h.join(".dsh"));
            providers.push(scan_jsonl_provider(&dsh_home.join("sessions"), "DeepSeek Harness",
                Color4::from_hex(0x6081DA, 1.0), day_cutoff, week_cutoff, month_cutoff, 3));
        }
        if cfg.usage_show_claude {
            let claude = scan_jsonl_provider(
                &h.join(".claude").join("projects"),
                "Claude",
                Color4::from_hex(0xE5A385, 1.0),
                day_cutoff,
                week_cutoff,
                month_cutoff,
                2,
            );
            providers.push(claude);
        }
        if cfg.usage_show_codex {
            let codex = scan_jsonl_provider(
                &h.join(".codex").join("sessions"),
                "Codex",
                Color4::from_hex(0x98DBB0, 1.0),
                day_cutoff,
                week_cutoff,
                month_cutoff,
                3,
            );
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

    let providers_v2 = build_v2_snapshots_from_local(now);
    UsageSnapshot {
        providers,
        total_today_tokens,
        total_week_tokens,
        total_month_tokens,
        total_week_cost_usd,
        providers_v2,
        first_read_ended: true,
        syncing: false,
        sync_cycle_start: None,
        sync_interval_sec: 0,
        pricing: crate::usage_spec::PricingTable::with_builtin_defaults(),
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

/// Caches from before this independent reader may contain imported readings and are ignored.
pub const GLINT_USAGE_CACHE_ORIGIN: &str = "glint-direct-v2";
pub const GLINT_USAGE_CACHE_FILE: &str = "usage-last-seen-v2.json";

pub fn parse_glint_usage_cache_at(raw: &str, now: i64) -> Vec<crate::usage_spec::ProviderSnapshot> {
    let Ok(root) = serde_json::from_str::<serde_json::Value>(raw) else { return Vec::new(); };
    if root.get("version").and_then(|v| v.as_u64()) != Some(2)
        || root.get("origin").and_then(|v| v.as_str()) != Some(GLINT_USAGE_CACHE_ORIGIN) {
        return Vec::new();
    }
    let Some(value) = root.get("snapshots") else { return Vec::new(); };
    let Ok(snapshots) = serde_json::from_value::<Vec<crate::usage_spec::ProviderSnapshot>>(value.clone()) else { return Vec::new(); };
    snapshots.into_iter().filter_map(|mut s| {
        let at = s.quota_time_epoch.or(s.last_seen_at_epoch)?;
        if at <= 0 || at > now + 300 || now - at > 86_400 { return None; }
        s.quota_time_epoch = Some(at);
        s.last_seen_at_epoch = Some(at);
        s.live_quota = false;
        s.is_stale = true;
        Some(s)
    }).collect()
}

pub fn parse_iso_epoch(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.len() < 10 || s.as_bytes().get(4) != Some(&b'-') || s.as_bytes().get(7) != Some(&b'-') {
        return None;
    }
    let y: i64 = s.get(0..4)?.parse().ok()?;
    let mo: i64 = s.get(5..7)?.parse().ok()?;
    let d: i64 = s.get(8..10)?.parse().ok()?;
    let (h, mi, se) = if s.len() >= 19 {
        (
            s.get(11..13)?.parse::<i64>().ok()?,
            s.get(14..16)?.parse::<i64>().ok()?,
            s.get(17..19)?.parse::<i64>().ok()?,
        )
    } else {
        (12, 0, 0)
    };
    let tz_offset_sec = parse_tz_offset(s.get(19..).unwrap_or(""));
    let days = days_from_civil(y, mo, d);
    Some(days * 86_400 + h * 3600 + mi * 60 + se - tz_offset_sec)
}

fn parse_tz_offset(tail: &str) -> i64 {
    let tail = tail.trim();
    if tail.is_empty() || tail.ends_with('Z') || tail.ends_with('z') {
        return 0;
    }
    // Find last '+' or '-'
    let Some(pos) = tail.rfind(['+', '-']) else {
        return 0;
    };
    let sign = if tail.as_bytes()[pos] == b'-' { -1 } else { 1 };
    let rest = &tail[pos + 1..];
    let (h, m) = if let Some((hs, ms)) = rest.split_once(':') {
        (hs.parse::<i64>().unwrap_or(0), ms.parse::<i64>().unwrap_or(0))
    } else if rest.len() >= 4 {
        (rest[..2].parse::<i64>().unwrap_or(0), rest[2..4].parse::<i64>().unwrap_or(0))
    } else {
        (0, 0)
    };
    sign * (h * 3600 + m * 60)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = m + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn build_v2_snapshots_from_local(now: u64) -> Vec<crate::usage_spec::ProviderSnapshot> {
    let path = GlintConfig::data_dir().join(GLINT_USAGE_CACHE_FILE);
    fs::read_to_string(path).map(|raw| parse_glint_usage_cache_at(&raw, now as i64)).unwrap_or_default()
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
    fn own_cache_preserves_timestamps_and_marks_previous_readings() {
        use crate::usage_spec::*;
        let now = 1_790_000_000;
        let mut snap = ProviderSnapshot::new(UsageProviderId::Antigravity);
        snap.live_quota = true;
        snap.quota_time_epoch = Some(now - 3600);
        let mut expired = snap.clone(); expired.quota_time_epoch = Some(now - 86401);
        let mut undated = snap.clone(); undated.quota_time_epoch = None;
        let raw = serde_json::json!({"version":2,"origin":GLINT_USAGE_CACHE_ORIGIN,"snapshots":[snap,expired,undated]}).to_string();
        let parsed = parse_glint_usage_cache_at(&raw, now);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].quota_time_epoch, Some(now - 3600));
        assert_eq!(parsed[0].last_seen_at_epoch, Some(now - 3600));
        assert!(!parsed[0].live_quota && parsed[0].is_stale);
    }

    #[test]
    fn old_or_foreign_cache_formats_are_never_imported() {
        use crate::usage_spec::*;
        let now = 1_790_000_000;
        let mut snap = ProviderSnapshot::new(UsageProviderId::Dsh);
        snap.quota_time_epoch = Some(now);
        for raw in [serde_json::json!([snap]).to_string(),
            r#"{"Version":1,"Providers":[]}"#.into(),
            serde_json::json!({"version":2,"origin":"foreign","snapshots":[snap]}).to_string(),
            serde_json::json!({"version":1,"origin":GLINT_USAGE_CACHE_ORIGIN,"snapshots":[snap]}).to_string()] {
            assert!(parse_glint_usage_cache_at(&raw, now).is_empty());
        }
    }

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
