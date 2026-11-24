use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::config::GlintConfig;
use crate::models::{AgentPhase, AgentProvider, AgentSession, AgentSnapshot};

/// Scans local Claude Code, Codex, and Antigravity session directories (matching BrimDeck's
/// `AgentMonitorService` paths) in pure Rust with bounded tail reads (zero full-file loads!).
pub fn scan_local_agents() -> AgentSnapshot {
    scan_local_agents_with_config(&GlintConfig::default())
}

pub fn scan_local_agents_with_config(cfg: &GlintConfig) -> AgentSnapshot {
    let mut sessions = Vec::new();
    let now = now_epoch_sec();
    let Some(home) = user_home_dir() else {
        return AgentSnapshot::default();
    };

    // 1. Antigravity brain transcripts: ~/.gemini/antigravity/brain/<id>/.system_generated/logs/transcript.jsonl
    if cfg.agent_watch_antigravity {
        let agy_brain = home.join(".gemini").join("antigravity").join("brain");
        scan_antigravity_brain(&agy_brain, now, &mut sessions);
    }

    // 2. Claude Code sessions: ~/.claude/projects/**/*.jsonl
    if cfg.agent_watch_claude {
        let claude_projects = home.join(".claude").join("projects");
        scan_jsonl_dir(&claude_projects, AgentProvider::Claude, now, &mut sessions, 2);
    }

    // 3. Codex sessions: ~/.codex/sessions/**/*.jsonl
    if cfg.agent_watch_codex {
        let codex_sessions = home.join(".codex").join("sessions");
        scan_jsonl_dir(&codex_sessions, AgentProvider::Codex, now, &mut sessions, 3);
    }

    // Sort newest first, active sessions prioritized
    sessions.sort_by(|a, b| {
        b.phase
            .is_active()
            .cmp(&a.phase.is_active())
            .then_with(|| b.updated_epoch_sec.cmp(&a.updated_epoch_sec))
    });
    sessions.truncate(12);
    AgentSnapshot { sessions }
}

fn scan_antigravity_brain(root: &Path, now: u64, out: &mut Vec<AgentSession>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let log = dir
            .join(".system_generated")
            .join("logs")
            .join("transcript.jsonl");
        let Ok(meta) = fs::metadata(&log) else {
            continue;
        };
        let modified = mtime_epoch_sec(&meta);
        // Only show sessions touched within the last 6 hours
        if now.saturating_sub(modified) > 6 * 3600 {
            continue;
        }
        let age = now.saturating_sub(modified);
        let tail = read_tail_utf8(&log, 6144);
        let phase = infer_phase_from_tail(&tail, age);
        let id = entry.file_name().to_string_lossy().to_string();
        let short_id = if id.len() > 8 { &id[..8] } else { &id };
        let created = meta
            .created()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(modified);
        let duration_sec = modified.saturating_sub(created).max(1);
        out.push(AgentSession {
            key: format!("agy:{id}"),
            provider: AgentProvider::Antigravity,
            phase,
            title: extract_title_hint(&tail)
                .unwrap_or_else(|| format!("Antigravity · {short_id}")),
            directory: "Antigravity".to_string(),
            model: "Gemini".to_string(),
            effort: String::new(),
            status_detail: phase.label().to_string(),
            resume_command: format!("agy open {id}"),
            duration_sec,
            age_sec: age,
            updated_epoch_sec: modified,
        });
    }
}

fn scan_jsonl_dir(
    dir: &Path,
    provider: AgentProvider,
    now: u64,
    out: &mut Vec<AgentSession>,
    depth: u8,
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
            scan_jsonl_dir(&path, provider, now, out, depth - 1);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        let modified = mtime_epoch_sec(&meta);
        if now.saturating_sub(modified) > 6 * 3600 {
            continue;
        }
        let age = now.saturating_sub(modified);
        let tail = read_tail_utf8(&path, 4096);
        let phase = infer_phase_from_tail(&tail, age);
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| provider.name().to_string());
        let short = if stem.len() > 14 { &stem[..14] } else { &stem };
        let folder = path
            .parent()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let created = meta
            .created()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(modified);
        let duration_sec = modified.saturating_sub(created).max(1);
        let resume_command = match provider {
            AgentProvider::Claude => format!("claude --resume {stem}"),
            AgentProvider::Codex => format!("codex resume {stem}"),
            AgentProvider::Antigravity => format!("agy open {stem}"),
            AgentProvider::Dsh => format!("dsh resume {stem}"),
        };
        out.push(AgentSession {
            key: format!("{}:{}", provider.name(), path.display()),
            provider,
            phase,
            title: extract_title_hint(&tail).unwrap_or_else(|| format!("{} · {short}", provider.name())),
            directory: folder,
            model: provider.name().to_string(),
            effort: String::new(),
            status_detail: phase.label().to_string(),
            resume_command,
            duration_sec,
            age_sec: age,
            updated_epoch_sec: modified,
        });
    }
}

pub fn infer_phase_from_tail(tail: &str, age_sec: u64) -> AgentPhase {
    if age_sec > 180 {
        if tail.contains("\"ERROR\"") || tail.contains("\"status\":\"failed\"") {
            return AgentPhase::Failed;
        }
        return AgentPhase::Done;
    }
    if tail.contains("approval") || tail.contains("RequestFeedback\":true") {
        return AgentPhase::Approval;
    }
    if tail.contains("tool_calls") || tail.contains("tool_use") || tail.contains("function_call") {
        if age_sec < 25 {
            return AgentPhase::Tool;
        }
    }
    if age_sec < 12 {
        return AgentPhase::Thinking;
    }
    if age_sec < 45 {
        return AgentPhase::Replying;
    }
    AgentPhase::Done
}

fn extract_title_hint(tail: &str) -> Option<String> {
    for line in tail.lines().rev().take(20) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
            if let Some(s) = v
                .get("summary")
                .or_else(|| v.get("title"))
                .and_then(|x| x.as_str())
            {
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.chars().take(28).collect());
                }
            }
        }
    }
    None
}

pub fn read_tail_utf8(path: &Path, max_bytes: u64) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = fs::File::open(path) else {
        return String::new();
    };
    let Ok(len) = f.metadata().map(|m| m.len()) else {
        return String::new();
    };
    let start = len.saturating_sub(max_bytes);
    if f.seek(SeekFrom::Start(start)).is_err() {
        return String::new();
    }
    let mut buf = Vec::with_capacity((len - start) as usize);
    let _ = f.read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}

pub fn user_home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

pub fn now_epoch_sec() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn mtime_epoch_sec(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_inference_distinguishes_active_tool_approval_and_done() {
        assert_eq!(
            infer_phase_from_tail("{\"tool_calls\":[{}]}", 4),
            AgentPhase::Tool
        );
        assert_eq!(
            infer_phase_from_tail("{\"RequestFeedback\":true}", 5),
            AgentPhase::Approval
        );
        assert_eq!(infer_phase_from_tail("{\"status\":\"ok\"}", 5), AgentPhase::Thinking);
        assert_eq!(infer_phase_from_tail("{\"status\":\"ok\"}", 300), AgentPhase::Done);
    }
}
