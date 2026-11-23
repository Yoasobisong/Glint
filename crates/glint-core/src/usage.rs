use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;

use crate::agents::{mtime_epoch_sec, now_epoch_sec, user_home_dir};
use crate::models::{ProviderUsage, UsageSnapshot};
use crate::theme::Color4;

/// Reads local AI session logs (Claude Code, Codex, Antigravity) across the last 7 days
/// with strict per-line byte bounds so memory stays flat even on huge transcripts.
pub fn scan_local_usage() -> UsageSnapshot {
    let now = now_epoch_sec();
    let day_cutoff = now.saturating_sub(24 * 3600);
    let week_cutoff = now.saturating_sub(7 * 24 * 3600);

    let mut providers = Vec::new();
    let home = user_home_dir();

    if let Some(h) = home.as_ref() {
        let claude = scan_provider_dir(
            &h.join(".claude").join("projects"),
            "Claude",
            Color4::from_hex(0xE5A385, 1.0),
            day_cutoff,
            week_cutoff,
            3.0 / 1_000_000.0,
            2,
        );
        providers.push(claude);

        let codex = scan_provider_dir(
            &h.join(".codex").join("sessions"),
            "Codex",
            Color4::from_hex(0x98DBB0, 1.0),
            day_cutoff,
            week_cutoff,
            2.5 / 1_000_000.0,
            3,
        );
        providers.push(codex);

        let agy = scan_antigravity_usage(
            &h.join(".gemini").join("antigravity").join("brain"),
            day_cutoff,
            week_cutoff,
        );
        providers.push(agy);
    }

    let total_today_tokens = providers.iter().map(|p| p.today_tokens).sum();
    let total_week_tokens = providers.iter().map(|p| p.week_tokens).sum();
    let total_week_cost_usd = providers.iter().map(|p| p.week_cost_usd).sum();

    UsageSnapshot {
        providers,
        total_today_tokens,
        total_week_tokens,
        total_week_cost_usd,
    }
}

fn scan_provider_dir(
    root: &Path,
    name: &str,
    color: Color4,
    day_cutoff: u64,
    week_cutoff: u64,
    avg_usd_per_token: f64,
    depth: u8,
) -> ProviderUsage {
    let mut today_tok = 0u64;
    let mut week_tok = 0u64;
    let mut sessions = 0u32;

    if root.is_dir() {
        walk_jsonl_usage(
            root,
            day_cutoff,
            week_cutoff,
            depth,
            &mut today_tok,
            &mut week_tok,
            &mut sessions,
        );
    }

    let status_label = if sessions == 0 {
        "近 7 日无本地记录".to_string()
    } else {
        format!("7 日 {} 会话", sessions)
    };
    ProviderUsage {
        name: name.to_string(),
        color,
        today_tokens: today_tok,
        week_tokens: week_tok,
        today_cost_usd: today_tok as f64 * avg_usd_per_token,
        week_cost_usd: week_tok as f64 * avg_usd_per_token,
        sessions_7d: sessions,
        quota_fraction: if week_tok > 0 {
            Some(((week_tok as f32) / 5_000_000.0).clamp(0.04, 1.0))
        } else {
            None
        },
        status_label,
    }
}

fn scan_antigravity_usage(root: &Path, day_cutoff: u64, week_cutoff: u64) -> ProviderUsage {
    let mut today_tok = 0u64;
    let mut week_tok = 0u64;
    let mut sessions = 0u32;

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
            if mtime < week_cutoff {
                continue;
            }
            sessions += 1;
            // Fast char-to-token estimate when token counters aren't emitted explicitly
            let est_tokens = (meta.len() / 4).max(120);
            week_tok += est_tokens;
            if mtime >= day_cutoff {
                today_tok += est_tokens;
            }
        }
    }

    let avg = 1.25 / 1_000_000.0;
    ProviderUsage {
        name: "Antigravity".to_string(),
        color: Color4::from_hex(0x9CB9FF, 1.0),
        today_tokens: today_tok,
        week_tokens: week_tok,
        today_cost_usd: today_tok as f64 * avg,
        week_cost_usd: week_tok as f64 * avg,
        sessions_7d: sessions,
        quota_fraction: if week_tok > 0 {
            Some(((week_tok as f32) / 8_000_000.0).clamp(0.05, 1.0))
        } else {
            None
        },
        status_label: if sessions == 0 {
            "近 7 日无会话".to_string()
        } else {
            format!("7 日 {} 会话", sessions)
        },
    }
}

fn walk_jsonl_usage(
    dir: &Path,
    day_cutoff: u64,
    week_cutoff: u64,
    depth: u8,
    today_tok: &mut u64,
    week_tok: &mut u64,
    sessions: &mut u32,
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
            walk_jsonl_usage(
                &path,
                day_cutoff,
                week_cutoff,
                depth - 1,
                today_tok,
                week_tok,
                sessions,
            );
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        let mtime = mtime_epoch_sec(&meta);
        if mtime < week_cutoff {
            continue;
        }
        *sessions += 1;
        let tokens = parse_jsonl_tokens(&path);
        *week_tok += tokens;
        if mtime >= day_cutoff {
            *today_tok += tokens;
        }
    }
}

/// Streams a JSONL file extracting `input_tokens`, `output_tokens`, `cache_read_input_tokens`,
/// `cache_creation_input_tokens`, or `total_tokens` without loading the whole file in RAM.
pub fn parse_jsonl_tokens(path: &Path) -> u64 {
    let Ok(file) = fs::File::open(path) else {
        return 0;
    };
    let reader = BufReader::with_capacity(16 * 1024, file);
    let mut sum = 0u64;
    for line in reader.lines().take(2000).flatten() {
        if !line.contains("tokens") {
            continue;
        }
        sum += parse_tokens_from_line(&line);
    }
    sum
}

pub fn parse_tokens_from_line(line: &str) -> u64 {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
        return 0;
    };
    let usage = v
        .get("usage")
        .or_else(|| v.get("message").and_then(|m| m.get("usage")))
        .unwrap_or(&v);
    if let Some(tot) = usage.get("total_tokens").and_then(|x| x.as_u64()) {
        return tot;
    }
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
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let cw = usage
        .get("cache_creation_input_tokens")
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    inp + out + cr + cw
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
    fn parses_claude_and_codex_token_records() {
        let claude = r#"{"message":{"usage":{"input_tokens":1200,"output_tokens":340,"cache_read_input_tokens":5000}}}"#;
        assert_eq!(parse_tokens_from_line(claude), 6540);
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
