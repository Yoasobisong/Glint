//! Read-only Claude interactive registry, adapted from BrimDeck ClaudeRuntime (Pacer MIT).
//! Registry activity and transcript endings remain separate evidence channels.
use glint_core::{AgentPhase as Phase, AgentProvider, AgentSession, agent_tasks::valid_uuid};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Process {
    Live,
    Gone,
    Unknown,
}
#[derive(Debug, Clone)]
struct Signal {
    id: String,
    pid: u32,
    start: u64,
    started: u64,
    at: u64,
    phase: Phase,
    cwd: String,
    domain: String,
}
fn number(v: &Value, k: &str) -> Option<u64> {
    v[k].as_u64().or_else(|| v[k].as_str()?.parse().ok())
}
fn parse(bytes: &[u8], path: &Path, now: u64) -> Option<Signal> {
    if bytes.is_empty() || bytes.len() > 16384 {
        return None;
    }
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let pid: u32 = number(&v, "pid")?.try_into().ok()?;
    let id = v["sessionId"].as_str()?;
    let start = number(&v, "procStart")?;
    let started = number(&v, "startedAt")? / 1000;
    let at = number(
        &v,
        if v.get("statusUpdatedAt").is_some() {
            "statusUpdatedAt"
        } else {
            "updatedAt"
        },
    )? / 1000;
    if v["kind"] != "interactive"
        || pid <= 1
        || path.file_stem()?.to_str()?.parse::<u32>().ok()? != pid
        || !valid_uuid(id)
        || start == 0
        || started > at
        || at > now + 300
    {
        return None;
    }
    let phase = match v["status"].as_str()? {
        "busy" => Phase::Thinking,
        "idle" => Phase::Idle,
        "waiting" if v["waitingFor"] == "input needed" => Phase::WaitingInput,
        "waiting" => Phase::Approval,
        _ => return None,
    };
    Some(Signal {
        id: id.to_ascii_lowercase(),
        pid,
        start,
        started,
        at,
        phase,
        cwd: v["cwd"]
            .as_str()
            .unwrap_or("")
            .chars()
            .filter(|c| !c.is_control())
            .take(4096)
            .collect(),
        domain: v["pidDomain"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(512)
            .collect(),
    })
}
fn verify(s: &Signal) -> Process {
    use windows::Win32::{
        Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, FILETIME, GetLastError},
        System::Threading::{
            GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    };
    let domain = format!(
        "win32:{}",
        std::env::var("COMPUTERNAME").unwrap_or_default()
    );
    if !s.domain.is_empty() && !s.domain.eq_ignore_ascii_case(&domain) {
        return Process::Unknown;
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, s.pid) else {
            return if GetLastError() == ERROR_INVALID_PARAMETER {
                Process::Gone
            } else {
                Process::Unknown
            };
        };
        let mut code = 0;
        let mut creation = FILETIME::default();
        let mut exit = creation;
        let mut kernel = creation;
        let mut user = creation;
        let result = if GetExitCodeProcess(handle, &mut code).is_err()
            || GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).is_err()
        {
            Process::Unknown
        } else if code == 259
            && ((creation.dwHighDateTime as u64) << 32 | creation.dwLowDateTime as u64) == s.start
        {
            Process::Live
        } else {
            Process::Gone
        };
        let _ = CloseHandle(handle);
        result
    }
}
struct Cached {
    length: u64,
    modified: Option<SystemTime>,
    signal: Signal,
}
struct Prior {
    signal: Signal,
    task: AgentSession,
    seen: u64,
}
#[derive(Default)]
pub(super) struct ClaudeRuntime {
    cache: HashMap<PathBuf, Cached>,
    prior: HashMap<String, Prior>,
    pub bytes_read: u64,
}
impl ClaudeRuntime {
    pub fn clear(&mut self) {
        self.cache.clear();
        self.prior.clear();
    }
    pub fn project(&mut self, tasks: &mut Vec<AgentSession>, root: &Path, now: u64) {
        let mut signals = vec![];
        let mut files: Vec<_> = fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .take(256)
            .filter(|e| {
                e.file_type().is_ok_and(|t| t.is_file() && !t.is_symlink())
                    && e.path().extension().is_some_and(|e| e == "json")
            })
            .filter_map(|e| Some((e.path(), e.metadata().ok()?)))
            .collect();
        files.sort_by_key(|(_, m)| std::cmp::Reverse(m.modified().ok()));
        files.truncate(64);
        let seen: std::collections::HashSet<_> = files.iter().map(|(p, _)| p.clone()).collect();
        for (path, meta) in files {
            if meta.len() == 0 || meta.len() > 16384 {
                self.cache.remove(&path);
                continue;
            }
            let modified = meta.modified().ok();
            if self
                .cache
                .get(&path)
                .is_none_or(|c| c.length != meta.len() || c.modified != modified)
            {
                let mut bytes = vec![];
                let ok = fs::File::open(&path)
                    .and_then(|f| f.take(16385).read_to_end(&mut bytes))
                    .is_ok();
                self.bytes_read += bytes.len() as u64;
                let parsed = ok.then(|| parse(&bytes, &path, now)).flatten();
                if let Some(signal) = parsed {
                    self.cache.insert(
                        path.clone(),
                        Cached {
                            length: meta.len(),
                            modified,
                            signal,
                        },
                    );
                } else {
                    self.cache.remove(&path);
                    continue;
                }
            }
            if let Some(c) = self.cache.get(&path) {
                signals.push((c.signal.clone(), verify(&c.signal)));
            }
        }
        self.cache.retain(|p, _| seen.contains(p));
        self.project_signals(tasks, signals, now);
    }
    fn project_signals(
        &mut self,
        tasks: &mut Vec<AgentSession>,
        signals: Vec<(Signal, Process)>,
        now: u64,
    ) {
        let mut seen = std::collections::HashSet::new();
        for (mut signal, process) in signals {
            if !seen.insert(signal.id.clone()) {
                continue;
            }
            let prior = self
                .prior
                .get(&signal.id)
                .filter(|p| p.signal.pid == signal.pid && p.signal.start == signal.start);
            if let Some(p) = prior {
                if process == Process::Live && signal.at < p.signal.at {
                    signal = p.signal.clone();
                }
            }
            let position = tasks
                .iter()
                .position(|s| s.provider == AgentProvider::Claude && s.id == signal.id);
            let mut task = position
                .map(|i| tasks[i].clone())
                .or_else(|| prior.map(|p| p.task.clone()))
                .unwrap_or_else(|| placeholder(&signal));
            if task.directory.is_empty() {
                task.directory = signal.cwd.clone();
                task.title = task.project();
            }
            if process == Process::Gone && (task.phase.is_active() || task.provisional_end) {
                unknown(&mut task);
            }
            if process == Process::Live {
                if signal.phase == Phase::Idle {
                    if task.started_epoch_sec.is_some_and(|s| signal.at >= s)
                        && signal.at >= task.updated_epoch_sec
                    {
                        if task.provisional_end {
                            task.phase = Phase::Done;
                            task.provisional_end = false;
                            task.ended_epoch_sec = Some(signal.at);
                            task.updated_epoch_sec = signal.at;
                        } else if task.phase.is_active() {
                            unknown(&mut task);
                            task.ended_epoch_sec = Some(signal.at);
                            task.updated_epoch_sec = signal.at;
                        }
                    }
                } else {
                    let waiting = signal.phase.needs_attention();
                    let menu = waiting
                        && (task.started_epoch_sec.is_none()
                            || task.phase.is_ending()
                            || prior.is_some_and(|p| {
                                p.signal.phase == Phase::Idle
                                    && task.updated_epoch_sec <= p.signal.at
                            }));
                    if !menu {
                        if task.updated_epoch_sec < signal.started
                            || task.started_epoch_sec.is_some_and(|s| s < signal.started)
                            || task.phase.is_ending()
                                && !task.provisional_end
                                && signal.at
                                    > task.ended_epoch_sec.unwrap_or(task.updated_epoch_sec)
                        {
                            task = placeholder(&signal);
                        }
                        if task.ended_epoch_sec.is_none() || task.provisional_end {
                            if !waiting || signal.at >= task.updated_epoch_sec {
                                if task.started_epoch_sec.is_none() {
                                    task.started_epoch_sec = Some(signal.at);
                                    task.turn_id =
                                        Some(format!("runtime-{}-{}", signal.pid, signal.at));
                                }
                                if task.phase != Phase::Tool || waiting || task.provisional_end {
                                    task.phase = signal.phase;
                                }
                                task.status_detail = task.phase.label().into();
                                task.provisional_end = false;
                                task.ended_epoch_sec = None;
                                task.updated_epoch_sec = task.updated_epoch_sec.max(signal.at);
                            }
                        }
                    }
                }
            }
            // Menus must not replace the last real Idle signal and become approvals on the next poll.
            let stored = if signal.phase.needs_attention() && !task.phase.is_active() {
                prior.map(|p| p.signal.clone()).unwrap_or(signal.clone())
            } else {
                signal.clone()
            };
            if let Some(i) = position {
                tasks[i] = task.clone();
            } else if task.phase.is_active() || task.started_epoch_sec.is_some() {
                tasks.push(task.clone());
            }
            self.prior.insert(
                signal.id.clone(),
                Prior {
                    signal: stored,
                    task,
                    seen: now,
                },
            );
        }
        for (id, p) in &self.prior {
            if seen.contains(id) {
                continue;
            }
            if let Some(task) = tasks
                .iter_mut()
                .find(|s| s.provider == AgentProvider::Claude && s.id == *id)
            {
                if task.turn_id == p.task.turn_id
                    && task.updated_epoch_sec <= p.task.updated_epoch_sec
                {
                    *task = p.task.clone();
                    if now.saturating_sub(p.seen) > 2 && task.phase.is_active() {
                        unknown(task);
                    }
                }
            } else if p.task.started_epoch_sec.is_some() {
                let mut task = p.task.clone();
                if now.saturating_sub(p.seen) > 2 && task.phase.is_active() {
                    unknown(&mut task);
                }
                tasks.push(task);
            }
        }
        if self.prior.len() > 256 {
            self.prior.retain(|_, p| now.saturating_sub(p.seen) < 86400);
        }
    }
}
fn placeholder(s: &Signal) -> AgentSession {
    let mut task = AgentSession {
        provider: AgentProvider::Claude,
        id: s.id.clone(),
        key: format!("Claude:{}", s.id),
        directory: s.cwd.clone(),
        updated_epoch_sec: s.at,
        runtime_only: true,
        ..Default::default()
    };
    task.title = task.project();
    task.resume_command =
        glint_core::agent_tasks::resume_command(task.provider, &task.id).unwrap_or_default();
    task
}
fn unknown(s: &mut AgentSession) {
    s.phase = Phase::Idle;
    s.provisional_end = false;
    s.reported_progress = None;
    s.output_tokens_per_sec = None;
    s.oldest_tool_epoch_sec = None;
    s.status_detail = s.phase.label().into();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn signal(phase: Phase, at: u64) -> Signal {
        Signal {
            id: "00000000-0000-0000-0000-000000000001".into(),
            pid: 123,
            start: 456,
            started: 100,
            at,
            phase,
            cwd: "fixture".into(),
            domain: String::new(),
        }
    }
    #[test]
    fn validates_registry_identity_without_retaining_dialogs() {
        let v = json!({"kind":"interactive","pid":123,"procStart":456,"sessionId":signal(Phase::Approval,101).id,"startedAt":100000,"statusUpdatedAt":101000,"status":"waiting","dialogText":"private"});
        let s = parse(v.to_string().as_bytes(), Path::new("123.json"), 200).unwrap();
        assert_eq!(s.phase, Phase::Approval);
        assert!(parse(v.to_string().as_bytes(), Path::new("124.json"), 200).is_none());
    }
    #[test]
    fn cold_waiting_and_idle_to_waiting_menus_are_not_tasks() {
        let mut r = ClaudeRuntime::default();
        let mut tasks = vec![];
        r.project_signals(
            &mut tasks,
            vec![(signal(Phase::Approval, 101), Process::Live)],
            200,
        );
        assert!(tasks.is_empty());
        r.project_signals(
            &mut tasks,
            vec![(signal(Phase::Idle, 102), Process::Live)],
            201,
        );
        r.project_signals(
            &mut tasks,
            vec![(signal(Phase::Approval, 103), Process::Live)],
            202,
        );
        assert!(tasks.is_empty());
    }
    #[test]
    fn live_registry_overrides_provisional_end_but_idle_is_not_success() {
        let mut r = ClaudeRuntime::default();
        let mut tasks = vec![];
        r.project_signals(
            &mut tasks,
            vec![(signal(Phase::Thinking, 101), Process::Live)],
            200,
        );
        assert!(tasks[0].phase.is_active());
        tasks[0].phase = Phase::Done;
        tasks[0].provisional_end = true;
        tasks[0].ended_epoch_sec = Some(102);
        tasks[0].updated_epoch_sec = 102;
        r.project_signals(
            &mut tasks,
            vec![(signal(Phase::Thinking, 101), Process::Live)],
            201,
        );
        assert!(tasks[0].phase.is_active());
        r.project_signals(
            &mut tasks,
            vec![(signal(Phase::Idle, 103), Process::Live)],
            202,
        );
        assert_eq!(tasks[0].phase, Phase::Idle);
        r.project_signals(
            &mut tasks,
            vec![(signal(Phase::Approval, 104), Process::Live)],
            203,
        );
        assert!(!tasks[0].phase.is_active());
    }
    #[test]
    fn unknown_process_does_not_invent_work_and_gone_does_not_mean_done() {
        let mut r = ClaudeRuntime::default();
        let mut tasks = vec![];
        r.project_signals(
            &mut tasks,
            vec![(signal(Phase::Thinking, 101), Process::Unknown)],
            200,
        );
        assert!(tasks.is_empty());
        r.project_signals(
            &mut tasks,
            vec![(signal(Phase::Thinking, 101), Process::Live)],
            201,
        );
        r.project_signals(
            &mut tasks,
            vec![(signal(Phase::Thinking, 101), Process::Gone)],
            202,
        );
        assert_eq!(tasks[0].phase, Phase::Idle);
    }
}
