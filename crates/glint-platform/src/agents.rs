//! One bounded, read-only native collector. BrimDeck AgentLogReader policy port.
use glint_core::{
    AgentProvider as Provider, AgentSnapshot, GlintConfig, agent_records::AgentReducer,
};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, BufReader, Cursor, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::SystemTime,
};
const INITIAL: u64 = 512 * 1024;
const APPEND: u64 = 128 * 1024;
const LINE: usize = 512 * 1024;
const RETAINED_LINE: usize = 16 * 1024;
type Decoder = zstd::stream::read::Decoder<'static, BufReader<Cursor<Vec<u8>>>>;
struct Frame {
    bytes: u64,
    decoder: Decoder,
}
struct LogCursor {
    reducer: AgentReducer,
    offset: u64,
    length: u64,
    modified: Option<SystemTime>,
    pending: Vec<u8>,
    skip: bool,
    initialized: bool,
    attaching: bool,
    failed: bool,
    waiting_frame: bool,
    incomplete_length: Option<u64>,
    boundary: Vec<u8>,
    frame: Option<Frame>,
}
impl LogCursor {
    fn new(p: Provider, id: String) -> Self {
        Self {
            reducer: AgentReducer::new(p, id),
            offset: 0,
            length: 0,
            modified: None,
            pending: vec![],
            skip: false,
            initialized: false,
            attaching: true,
            failed: false,
            waiting_frame: false,
            incomplete_length: None,
            boundary: vec![],
            frame: None,
        }
    }
    fn feed(&mut self, bytes: &[u8], now: u64) {
        for fragment in bytes.split_inclusive(|b| *b == b'\n') {
            let newline = fragment.last() == Some(&b'\n');
            let data = if newline {
                &fragment[..fragment.len() - 1]
            } else {
                fragment
            };
            if !self.skip {
                if self.pending.len() + data.len() <= LINE {
                    self.pending.extend_from_slice(data);
                } else {
                    self.reducer.consume_prefix(&self.pending, now);
                    self.skip = true;
                    self.pending.clear();
                }
            }
            if newline {
                if !self.skip {
                    self.reducer.consume(&self.pending, now);
                }
                self.pending.clear();
                self.skip = false;
            }
        }
        // A rare large record must not pin a half-megabyte buffer in every idle cursor.
        // Preserve partial records; only return excess capacity once the tail is small.
        if self.pending.capacity()>64*1024 && self.pending.len()<=RETAINED_LINE {
            self.pending.shrink_to(RETAINED_LINE);
        }
    }
    fn read(&mut self, path: &Path, now: u64, budget: u64) -> io::Result<u64> {
        let mut file = File::open(path)?;
        let meta = file.metadata()?;
        let len = meta.len();
        let modified = meta.modified().ok();
        let mut changed = len < self.length || len == self.length && modified != self.modified;
        if self.offset > 0 && !self.boundary.is_empty() {
            file.seek(SeekFrom::Start(self.offset - self.boundary.len() as u64))?;
            let mut bytes = vec![0; self.boundary.len()];
            changed |= file.read_exact(&mut bytes).is_err() || bytes != self.boundary;
        }
        if changed {
            let p = self.reducer.session.provider;
            let id = self.reducer.session.id.clone();
            *self = Self::new(p, id);
        }
        let zstd = path.extension().is_some_and(|s| s == "zstd");
        let mut used = 0;
        self.waiting_frame = false;
        if !zstd {
            if !self.initialized {
                self.initialized = true;
                if len > INITIAL {
                    let mut head = vec![];
                    file.seek(SeekFrom::Start(0))?;
                    file.by_ref().take(64 * 1024).read_to_end(&mut head)?;
                    self.reducer.consume_prefix(&head, now);
                    for line in head.split(|b| *b == b'\n').take(1) {
                        if line.len() < head.len() {
                            self.reducer.consume(line, now);
                        }
                    }
                    self.offset = len.saturating_sub(INITIAL);
                    self.skip = self.offset > 0;
                    used += head.len() as u64;
                }
            }
            if len.saturating_sub(self.offset) > 8 * 1024 * 1024 {
                self.reducer.discontinuity();
                self.pending.clear();
                self.offset = len.saturating_sub(INITIAL);
                self.skip = true;
            }
            file.seek(SeekFrom::Start(self.offset))?;
            let mut data = vec![];
            let cap = if self.attaching { INITIAL } else { APPEND };
            file.by_ref()
                .take(cap.min(budget.saturating_sub(used)))
                .read_to_end(&mut data)?;
            self.feed(&data, now);
            self.offset += data.len() as u64;
            used += data.len() as u64;
        } else {
            self.initialized = true;
            if self.frame.is_none() && self.offset < len && self.incomplete_length != Some(len) {
                file.seek(SeekFrom::Start(self.offset))?;
                let mut compressed = vec![];
                file.by_ref()
                    .take((len - self.offset).min(8 * 1024 * 1024))
                    .read_to_end(&mut compressed)?;
                if let Ok(size) = zstd::zstd_safe::find_frame_compressed_size(&compressed) {
                    compressed.truncate(size);
                    // The read may include many frames; the decoder owns only this one.
                    compressed.shrink_to_fit();
                    self.frame = Some(Frame {
                        bytes: size as u64,
                        decoder: zstd::stream::read::Decoder::new(Cursor::new(compressed))?,
                    });
                } else {
                    self.waiting_frame = true;
                    self.incomplete_length = Some(len);
                }
            }
            if self.frame.is_none() && self.offset < len && self.incomplete_length == Some(len) {
                self.waiting_frame = true;
            }
            if let Some(frame) = self.frame.as_mut() {
                let mut data = vec![];
                frame
                    .decoder
                    .by_ref()
                    .take(INITIAL.min(budget))
                    .read_to_end(&mut data)?;
                used += data.len() as u64;
                let finished = (data.len() as u64) < INITIAL.min(budget);
                self.feed(&data, now);
                if finished {
                    self.offset += self.frame.take().unwrap().bytes;
                }
            }
        }
        self.boundary.clear();
        if self.offset > 0 {
            let n = self.offset.min(32) as usize;
            file.seek(SeekFrom::Start(self.offset - n as u64))?;
            self.boundary.resize(n, 0);
            file.read_exact(&mut self.boundary)?;
        }
        self.length = len;
        self.modified = modified;
        Ok(used)
    }
    fn caught_up(&self) -> bool {
        self.initialized
            && (self.offset == self.length || self.waiting_frame)
            && self.frame.is_none()
    }
}
#[derive(Default)]
pub struct AgentLogReader {
    cursors: HashMap<PathBuf, LogCursor>,
    round: usize,
    pub bytes_read: u64,
    claude: crate::agents_claude::ClaudeRuntime,
}
fn walk(root: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0
        || out.len() >= 4096
        || fs::symlink_metadata(root).is_ok_and(|m| m.file_type().is_symlink())
    {
        return;
    }
    let Ok(dir) = fs::read_dir(root) else {
        return;
    };
    let mut entries: Vec<_> = dir.flatten().take(4096).collect();
    entries.sort_by_key(|e| std::cmp::Reverse(e.metadata().and_then(|m| m.modified()).ok()));
    for e in entries {
        if out.len() >= 4096 {
            return;
        }
        let Ok(kind) = e.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            walk(&e.path(), depth - 1, out);
        } else if kind.is_file() {
            out.push(e.path());
        }
    }
}
fn generation(path: &Path) -> Option<u64> {
    let s = path
        .file_name()?
        .to_str()?
        .strip_suffix(".zstd")
        .unwrap_or(path.file_name()?.to_str()?)
        .strip_suffix(".jsonl")?;
    if s == "session" {
        Some(0)
    } else {
        s.strip_prefix("session.v")?.parse().ok()
    }
}
fn identity(path: &Path, p: Provider) -> Option<String> {
    if matches!(p, Provider::Dsh | Provider::Antigravity) {
        if p == Provider::Dsh {
            return path.parent()?.file_name()?.to_str().map(str::to_string);
        }
        return path
            .ancestors()
            .nth(3)?
            .file_name()?
            .to_str()
            .map(str::to_string);
    }
    let stem = path.file_stem()?.to_str()?;
    if p == Provider::Claude && stem.starts_with("agent-") {
        return None;
    }
    Some(
        stem.get(stem.len().saturating_sub(36)..)
            .filter(|s| glint_core::agent_tasks::valid_uuid(s))
            .unwrap_or(stem)
            .into(),
    )
}
impl AgentLogReader {
    pub fn read(
        &mut self,
        cfg: &GlintConfig,
        roots: &[(Provider, PathBuf)],
        now: u64,
    ) -> AgentSnapshot {
        let mut available = vec![];
        let mut candidates = vec![];
        for (p, root) in roots {
            if !cfg.watches_agent(*p) {
                continue;
            }
            let runtime_root = (*p == Provider::Claude
                && root.file_name().is_some_and(|n| n == "projects"))
            .then(|| root.parent().unwrap().join("sessions"));
            if !root.is_dir() && !runtime_root.is_some_and(|r| r.is_dir()) {
                continue;
            }
            available.push(*p);
            let mut paths = vec![];
            walk(root, 8, &mut paths);
            if *p == Provider::Dsh {
                let mut newest: HashMap<PathBuf, (u64, SystemTime, PathBuf)> = HashMap::new();
                for path in paths {
                    let Some(g) = generation(&path) else {
                        continue;
                    };
                    let parent = path.parent().unwrap().to_path_buf();
                    let m = fs::metadata(&path)
                        .and_then(|m| m.modified())
                        .unwrap_or(SystemTime::UNIX_EPOCH);
                    if newest
                        .get(&parent)
                        .is_none_or(|(old, old_m, _)| (g, m) > (*old, *old_m))
                    {
                        newest.insert(parent, (g, m, path));
                    }
                }
                paths = newest.into_values().map(|(_, _, p)| p).collect();
            } else if *p == Provider::Antigravity {
                paths.retain(|p| {
                    p.file_name().is_some_and(|n| n == "transcript.jsonl")
                        && p.parent()
                            .is_some_and(|p| p.file_name().is_some_and(|n| n == "logs"))
                });
            } else {
                paths.retain(|p| p.extension().is_some_and(|s| s == "jsonl"));
            }
            for path in paths {
                let Ok(meta) = fs::metadata(&path) else {
                    continue;
                };
                let modified = glint_core::agents::mtime_epoch_sec(&meta);
                if now.saturating_sub(modified) > 86400
                    && !self
                        .cursors
                        .get(&path)
                        .is_some_and(|c| c.reducer.session.phase.is_active())
                {
                    continue;
                }
                let Some(id) = identity(&path, *p) else {
                    continue;
                };
                candidates.push((modified, path, *p, id));
            }
        }
        candidates.sort_by_key(|(mtime, _, _, _)| std::cmp::Reverse(*mtime));
        candidates.truncate(32);
        let visited: HashSet<_> = candidates.iter().map(|(_, p, _, _)| p.clone()).collect();
        self.cursors.retain(|p, _| visited.contains(p));
        for (_, path, p, id) in &candidates {
            self.cursors
                .entry(path.clone())
                .or_insert_with(|| LogCursor::new(*p, id.clone()));
        }
        let mut budget = 4 * 1024 * 1024;
        let count = candidates.len();
        for i in 0..count {
            if budget < INITIAL + 65536 {
                break;
            }
            let path = &candidates[(i + self.round) % count].1;
            let cursor = self.cursors.get_mut(path).unwrap();
            match cursor.read(path, now, budget) {
                Ok(used) => {
                    cursor.failed = false;
                    self.bytes_read += used;
                    budget = budget.saturating_sub(used);
                }
                Err(_) => {
                    cursor.failed = true;
                    cursor.reducer.discontinuity();
                    cursor.frame = None;
                }
            }
        }
        if count > 0 {
            self.round = (self.round + 7) % count;
        }
        let reading = self.cursors.values().any(|c| !c.failed && !c.caught_up());
        let mut merged: HashMap<String, glint_core::AgentSession> = HashMap::new();
        for cursor in self.cursors.values_mut() {
            if cursor.attaching && cursor.caught_up() {
                cursor.reducer.attach(now);
                cursor.attaching = false;
            }
            if let Some(s) = cursor.reducer.snapshot(now, cursor.attaching) {
                if s.phase.is_active() || now.saturating_sub(s.updated_epoch_sec) <= 86400 {
                    let replace = merged.get(&s.key).is_none_or(|old| {
                        (s.started_epoch_sec, s.updated_epoch_sec, s.ended_epoch_sec)
                            > (
                                old.started_epoch_sec,
                                old.updated_epoch_sec,
                                old.ended_epoch_sec,
                            )
                    });
                    if replace {
                        merged.insert(s.key.clone(), s);
                    }
                }
            }
        }
        let mut sessions: Vec<_> = merged.into_values().collect();
        if cfg.agent_watch_claude {
            if let Some((_, root)) = roots.iter().find(|(p, r)| {
                *p == Provider::Claude && r.file_name().is_some_and(|n| n == "projects")
            }) {
                let before = self.claude.bytes_read;
                self.claude
                    .project(&mut sessions, &root.parent().unwrap().join("sessions"), now);
                self.bytes_read += self.claude.bytes_read - before;
            }
        } else {
            self.claude.clear();
        }
        sessions.sort_by_key(|s| {
            (
                !s.phase.needs_attention(),
                !s.phase.is_active(),
                std::cmp::Reverse(s.updated_epoch_sec),
            )
        });
        sessions.truncate(32);
        AgentSnapshot {
            sessions,
            reading,
            available,
            observed_epoch_sec: now,
            ..Default::default()
        }
    }
}
pub fn scan_local_agents_with_config(cfg: &GlintConfig) -> AgentSnapshot {
    static READER: OnceLock<Mutex<AgentLogReader>> = OnceLock::new();
    let Some(home) = glint_core::agents::user_home_dir() else {
        return AgentSnapshot::default();
    };
    let root = |env: &str, dir: &str| {
        std::env::var_os(env)
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(dir))
    };
    let roots = [
        (
            Provider::Codex,
            root("CODEX_HOME", ".codex").join("sessions"),
        ),
        (
            Provider::Claude,
            root("CLAUDE_CONFIG_DIR", ".claude").join("projects"),
        ),
        (Provider::Dsh, root("DSH_HOME", ".dsh").join("sessions")),
        (
            Provider::Antigravity,
            home.join(".gemini/antigravity/brain"),
        ),
    ];
    READER
        .get_or_init(Default::default)
        .lock()
        .map(|mut r| r.read(cfg, &roots, glint_core::agents::now_epoch_sec()))
        .unwrap_or_else(|_| AgentSnapshot {
            reading: true,
            ..Default::default()
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicU64, Ordering};
    fn temp() -> PathBuf {
        static N: AtomicU64 = AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!(
            "glint_agent_{}_{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }
    fn start() -> String {
        json!({"timestamp":100,"type":"event_msg","payload":{"type":"task_started","turn_id":"turn1"}}).to_string()+"\n"
    }
    #[test]
    fn oversized_record_capacity_is_released_without_losing_partial_tail() {
        let mut cursor=LogCursor::new(Provider::Codex,"fixture".into());
        cursor.feed(&vec![b' ';LINE-1],1000);
        assert_eq!(cursor.pending.len(),LINE-1);
        cursor.feed(b"\n{\"type\":",1001);
        assert_eq!(cursor.pending,b"{\"type\":");
        assert!(cursor.pending.capacity()<=RETAINED_LINE);
        cursor.feed(b"\"unknown\"}\n",1002);
        assert!(cursor.pending.is_empty());
        println!("Retained line buffer after large record: {} bytes (previously up to {} per cursor)",cursor.pending.capacity(),LINE);
    }
    #[test]
    fn append_partial_lines_rewrite_and_deletion_are_safe() {
        let p = temp();
        let f = p.join("fixture.jsonl");
        fs::write(&f, start()).unwrap();
        let mut reader = AgentLogReader::default();
        let roots = [(Provider::Codex, p.clone())];
        let cfg = GlintConfig::default();
        let first = reader.read(&cfg, &roots, 1000);
        assert!(first.sessions[0].phase.is_active());
        let bytes = reader.bytes_read;
        reader.read(&cfg, &roots, 1001);
        assert_eq!(reader.bytes_read, bytes);
        let end=json!({"timestamp":101,"type":"event_msg","payload":{"type":"task_complete","turn_id":"turn1"}}).to_string();
        fs::write(&f, start() + &end).unwrap();
        assert!(
            reader.read(&cfg, &roots, 1002).sessions[0]
                .phase
                .is_active()
        );
        fs::write(&f, start() + &end + "\n").unwrap();
        assert!(
            reader.read(&cfg, &roots, 1003).sessions[0]
                .phase
                .is_ending()
        );
        fs::write(&f, start()).unwrap();
        assert_eq!(
            reader.read(&cfg, &roots, 1004).sessions[0].phase,
            glint_core::AgentPhase::Idle
        );
        fs::remove_file(&f).unwrap();
        assert!(reader.read(&cfg, &roots, 1005).sessions.is_empty());
        fs::remove_dir(p).unwrap();
    }
    #[test]
    fn dsh_highest_generation_zstd_frames_are_collected() {
        let p = temp();
        let dir = p.join("fixture");
        fs::create_dir_all(&dir).unwrap();
        let line = json!({"type":"turn/start","time":100000,"data":{"turn":1}}).to_string() + "\n";
        let bytes = zstd::stream::encode_all(line.as_bytes(), 1).unwrap();
        fs::write(dir.join("session.v2.jsonl.zstd"), bytes).unwrap();
        fs::write(dir.join("session.v1.jsonl"), "").unwrap();
        let mut r = AgentLogReader::default();
        let snap = r.read(&GlintConfig::default(), &[(Provider::Dsh, p.clone())], 1000);
        assert_eq!(snap.sessions.len(), 1);
        assert!(snap.sessions[0].phase.is_active());
        fs::remove_dir_all(p).unwrap();
    }
    #[test]
    #[ignore = "Read-only local Agent discovery; no hooks/configuration/login changes"]
    fn live_local_agents_read_only() {
        let snap = scan_local_agents_with_config(&GlintConfig::default());
        println!(
            "Local agent sources={}, tasks={}, reading={}",
            snap.available.len(),
            snap.sessions.len(),
            snap.reading
        );
        assert!(!snap.available.is_empty());
        assert!(
            snap.sessions
                .iter()
                .all(|s| s.resume_command.is_empty() || glint_core::agent_tasks::valid_uuid(&s.id))
        );
    }
}

#[cfg(test)]
mod reader_edges {
    use super::*;
    use glint_core::AgentPhase as Phase;
    use serde_json::json;
    fn temp() -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "glint_agent_edges_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }
    fn line(at: u64, kind: &str) -> String {
        json!({"timestamp":at,"type":"event_msg","payload":{"type":kind,"turn_id":"t"}}).to_string()
            + "\n"
    }
    #[test]
    fn unicode_filenames_and_oversized_result_lines_are_safe() {
        let p = temp();
        let file = p.join("中文中文中文中文中文中文中文中文中文中文中文中文.jsonl");
        let giant=json!({"timestamp":201,"type":"response_item","payload":{"type":"function_call_output","call_id":"unused","output":"x".repeat(600000)}}).to_string();
        fs::write(
            &file,
            line(200, "task_started") + &giant + "\n" + &line(202, "task_complete"),
        )
        .unwrap();
        let mut r = AgentLogReader::default();
        let s = r.read(
            &GlintConfig::default(),
            &[(Provider::Codex, p.clone())],
            1000,
        );
        assert!(s.sessions.iter().all(|s| s.resume_command.is_empty()));
        assert_eq!(s.sessions[0].phase, Phase::Done);
        fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn incomplete_zstd_frame_is_retried_without_double_feeding() {
        let p = temp();
        let d = p.join("fixture");
        fs::create_dir_all(&d).unwrap();
        let f = d.join("session.jsonl.zstd");
        let start = json!({"type":"turn/start","time":200000,"data":{"turn":1}}).to_string() + "\n";
        let end =
            json!({"type":"turn/end","time":201000,"data":{"turn":1,"reason":{"kind":"completed"}}})
                .to_string() + "\n";
        let a = zstd::stream::encode_all(start.as_bytes(), 1).unwrap();
        let b = zstd::stream::encode_all(end.as_bytes(), 1).unwrap();
        let mut bytes = a.clone();
        bytes.extend_from_slice(&b[..b.len() - 2]);
        fs::write(&f, &bytes).unwrap();
        let mut r = AgentLogReader::default();
        let roots = [(Provider::Dsh, p.clone())];
        assert_eq!(
            r.read(&GlintConfig::default(), &roots, 1000).sessions[0].phase,
            Phase::Thinking
        );
        assert_eq!(
            r.read(&GlintConfig::default(), &roots, 1001).sessions[0].phase,
            Phase::Thinking
        );
        let read = r.bytes_read;
        bytes = a;
        bytes.extend(b);
        fs::write(&f, bytes).unwrap();
        assert_eq!(
            r.read(&GlintConfig::default(), &roots, 1002).sessions[0].phase,
            Phase::Done
        );
        assert!(r.bytes_read > read);
        fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn scanner_is_native_and_has_no_dashboard_runtime_file_imports() {
        let code = include_str!("agents.rs");
        let runtime = code.split("#[cfg(test)]").next().unwrap();
        assert!(!runtime.contains("BrimDeck\\"));
        assert!(!runtime.contains("BrimDesk\\"));
        assert!(!runtime.contains("config.json"));
    }
}
