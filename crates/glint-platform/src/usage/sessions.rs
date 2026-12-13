//! Incremental, bounded local session parsing. Keeps token records, never message bodies.
use glint_core::{TokenEntry, UsageProviderId};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_LINE: usize = 4 * 1024 * 1024;
const MAX_FRAME_TAIL: u64 = 256 * 1024 * 1024;

#[derive(Default)]
struct CachedFile {
    cutoff: i64,
    length: u64,
    modified: Option<SystemTime>,
    offset: u64,
    boundary: Vec<u8>,
    pending: Vec<u8>,
    skipping: bool,
    skipped_usage: bool,
    skipping_candidate: bool,
    errors: usize,
    model: String,
    last_total: Option<Value>,
    entries: BTreeMap<String, TokenEntry>,
    incomplete_frame: bool,
}
#[derive(Default)]
struct Scanner {
    files: HashMap<(PathBuf, String), CachedFile>,
}
pub(super) struct Scan {
    pub entries: Vec<TokenEntry>,
    pub found: bool,
    pub complete: bool,
}

pub(super) fn scan(root: &Path, prefix: &str, provider: UsageProviderId, cutoff: i64) -> Scan {
    static SCANNER: OnceLock<Mutex<Scanner>> = OnceLock::new();
    match SCANNER.get_or_init(Default::default).lock() {
        Ok(mut scanner) => scanner.scan(root, prefix, provider, cutoff),
        Err(_) => Scan {
            entries: vec![],
            found: root.is_dir(),
            complete: false,
        },
    }
}

fn generation(name: &str) -> Option<u64> {
    let name = name
        .strip_suffix(".zstd")
        .unwrap_or(name)
        .strip_suffix(".jsonl")?;
    if name == "session" {
        Some(0)
    } else {
        name.strip_prefix("session.v")?.parse().ok()
    }
}
fn walk(root: &Path, depth: usize, paths: &mut Vec<PathBuf>, complete: &mut bool) {
    if depth == 0 {
        *complete = false;
        return;
    }
    let Ok(dir) = fs::read_dir(root) else {
        *complete = false;
        return;
    };
    for entry in dir {
        let Ok(entry) = entry else {
            *complete = false;
            continue;
        };
        let Ok(kind) = entry.file_type() else {
            *complete = false;
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            walk(&entry.path(), depth - 1, paths, complete);
        } else if kind.is_file() {
            paths.push(entry.path());
        }
    }
}
fn timestamp(v: &Value) -> Option<i64> {
    v.as_str().and_then(super::parse_iso_epoch).or_else(|| {
        v.as_i64()
            .map(|n| if n > 100_000_000_000 { n / 1000 } else { n })
    })
}
fn count(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(Value::as_u64).unwrap_or(0)
}
fn usage_line(line: &[u8]) -> bool {
    [
        b"\"usage\"".as_slice(),
        b"token_count",
        b"assistant/message",
    ]
    .iter()
    .any(|needle| line.windows(needle.len()).any(|s| s == *needle))
}
// Read only a top-level header field, without retaining/decode-parsing a huge
// tool response. Text mentioning "token_count" is not itself a usage record.
fn header_type(line: &[u8]) -> Option<String> {
    let mut depth = 0;
    let mut start = None;
    let mut escaped = false;
    for (i, &b) in line.iter().take(4096).enumerate() {
        if let Some(begin) = start {
            if escaped {
                escaped = false;
                continue;
            }
            if b == b'\\' {
                escaped = true;
                continue;
            }
            if b == b'"' {
                if depth == 1 && &line[begin..i] == b"type" {
                    let rest = &line[i + 1..];
                    let colon = rest.iter().position(|b| !b.is_ascii_whitespace())?;
                    if rest[colon] == b':' {
                        return serde_json::Deserializer::from_slice(&rest[colon + 1..])
                            .into_iter::<String>()
                            .next()?
                            .ok();
                    }
                }
                start = None;
            }
        } else {
            match b {
                b'"' => start = Some(i + 1),
                b'{' | b'[' => depth += 1,
                b'}' | b']' => depth -= 1,
                _ => {}
            }
        }
    }
    None
}
fn usage_candidate(line: &[u8], provider: UsageProviderId) -> bool {
    match (provider, header_type(line).as_deref()) {
        (UsageProviderId::Codex, Some(kind)) => kind == "event_msg",
        (UsageProviderId::Dsh, Some(kind)) => kind == "assistant/message",
        (UsageProviderId::Claude, Some(kind)) => kind == "assistant",
        _ => true,
    }
}

impl Scanner {
    fn scan(&mut self, root: &Path, prefix: &str, provider: UsageProviderId, cutoff: i64) -> Scan {
        let found = root.is_dir();
        let mut complete = found;
        let mut paths = Vec::new();
        if found {
            walk(root, 16, &mut paths, &mut complete);
        }
        if provider == UsageProviderId::Dsh {
            let mut newest: HashMap<PathBuf, (u64, SystemTime, PathBuf)> = HashMap::new();
            for path in paths {
                let Some(version) = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .and_then(generation)
                else {
                    continue;
                };
                let modified = fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .unwrap_or(UNIX_EPOCH);
                let parent = path.parent().unwrap_or(root).to_path_buf();
                let replace = newest
                    .get(&parent)
                    .is_none_or(|(v, m, _)| (version, modified) > (*v, *m));
                if replace {
                    newest.insert(parent, (version, modified, path));
                }
            }
            paths = newest.into_values().map(|(_, _, p)| p).collect();
        } else {
            paths.retain(|p| p.extension().is_some_and(|e| e == "jsonl"));
        }
        let now = super::now_epoch();
        let mut visited = HashSet::new();
        let mut merged: BTreeMap<String, TokenEntry> = BTreeMap::new();
        for path in paths {
            let Ok(meta) = fs::metadata(&path) else {
                complete = false;
                continue;
            };
            if meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .is_some_and(|t| (t.as_secs() as i64) < cutoff)
            {
                continue;
            }
            let key = (path.clone(), prefix.to_string());
            visited.insert(key.clone());
            let item = self.files.entry(key).or_default();
            if item.cutoff == 0
                || cutoff < item.cutoff
                || meta.len() < item.length
                || (meta.len() == item.length && meta.modified().ok() != item.modified)
            {
                *item = CachedFile {
                    cutoff,
                    ..Default::default()
                };
            }
            if meta.len() != item.length || meta.modified().ok() != item.modified {
                if item
                    .read(&path, provider, prefix, meta.len(), meta.modified().ok())
                    .is_err()
                {
                    complete = false;
                }
            }
            let pending_usage = if item.skipping {
                item.skipped_usage || item.skipping_candidate && usage_line(&item.pending)
            } else {
                usage_candidate(&item.pending, provider) && usage_line(&item.pending)
            };
            complete &= item.errors == 0 && !item.incomplete_frame && !pending_usage;
            item.entries.retain(|_, e| e.timestamp_sec >= cutoff);
            for entry in item
                .entries
                .values()
                .filter(|e| e.timestamp_sec <= now && e.total() > 0)
            {
                // Streaming snapshots and copied/forked history keep the largest actual request.
                if merged
                    .get(&entry.key)
                    .is_none_or(|old| old.total() < entry.total())
                {
                    merged.insert(entry.key.clone(), entry.clone());
                }
            }
        }
        self.files.retain(|(p, tag), _| {
            tag != prefix || !p.starts_with(root) || visited.contains(&(p.clone(), tag.clone()))
        });
        Scan {
            entries: merged.into_values().collect(),
            found,
            complete,
        }
    }
}

impl CachedFile {
    fn read(
        &mut self,
        path: &Path,
        provider: UsageProviderId,
        prefix: &str,
        length: u64,
        modified: Option<SystemTime>,
    ) -> io::Result<()> {
        let mut file = File::open(path)?;
        // Detect a rewritten file even if it grew again before the next refresh.
        if self.offset > 0 && !self.boundary.is_empty() {
            file.seek(SeekFrom::Start(self.offset - self.boundary.len() as u64))?;
            let mut actual = vec![0; self.boundary.len()];
            if file.read_exact(&mut actual).is_err() || actual != self.boundary {
                *self = Self {
                    cutoff: self.cutoff,
                    ..Default::default()
                };
            }
        }
        file.seek(SeekFrom::Start(self.offset))?;
        if path.extension().is_some_and(|e| e == "zstd") {
            let unread = length.saturating_sub(self.offset);
            if unread > MAX_FRAME_TAIL {
                return Err(io::Error::other("session frame tail too large"));
            }
            let mut tail = Vec::new();
            file.by_ref().take(unread).read_to_end(&mut tail)?;
            let mut at = 0;
            self.incomplete_frame = false;
            while at < tail.len() {
                let remaining = &tail[at..];
                if remaining.len() < 4 {
                    self.incomplete_frame = true;
                    break;
                }
                let magic = u32::from_le_bytes(remaining[..4].try_into().unwrap());
                if magic != 0xfd2fb528 && magic & 0xfffffff0 != 0x184d2a50 {
                    return Err(io::Error::other("invalid zstandard frame"));
                }
                let Ok(size) = zstd::zstd_safe::find_frame_compressed_size(remaining) else {
                    self.incomplete_frame = true;
                    break;
                };
                let mut decoder = zstd::stream::read::Decoder::new(&remaining[..size])?;
                self.consume(&mut decoder, provider, prefix, path)?;
                at += size;
            }
            self.offset += at as u64;
        } else {
            let read = self.consume(
                &mut file.take(length.saturating_sub(self.offset)),
                provider,
                prefix,
                path,
            )?;
            self.offset += read;
        }
        let mut file = File::open(path)?;
        let n = self.offset.min(32) as usize;
        file.seek(SeekFrom::Start(self.offset - n as u64))?;
        self.boundary.resize(n, 0);
        file.read_exact(&mut self.boundary)?;
        self.length = length;
        self.modified = modified;
        Ok(())
    }
    fn consume(
        &mut self,
        reader: &mut impl Read,
        provider: UsageProviderId,
        prefix: &str,
        path: &Path,
    ) -> io::Result<u64> {
        let mut buffer = [0u8; 32 * 1024];
        let mut total = 0;
        loop {
            let n = reader.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            total += n as u64;
            for fragment in buffer[..n].split_inclusive(|b| *b == b'\n') {
                let newline = fragment.last() == Some(&b'\n');
                let mut piece = if newline {
                    &fragment[..fragment.len() - 1]
                } else {
                    fragment
                };
                while !piece.is_empty() {
                    if self.pending.len() == MAX_LINE {
                        if !self.skipping {
                            self.skipping_candidate = usage_candidate(&self.pending, provider);
                        }
                        self.skipped_usage |= self.skipping_candidate && usage_line(&self.pending);
                        self.skipping = true;
                        let end = self.pending[self.pending.len() - 24..].to_vec();
                        self.pending = end;
                    }
                    let take = piece.len().min(MAX_LINE - self.pending.len());
                    self.pending.extend_from_slice(&piece[..take]);
                    piece = &piece[take..];
                }
                if newline {
                    if self.skipping {
                        if self.skipped_usage
                            || self.skipping_candidate && usage_line(&self.pending)
                        {
                            self.errors += 1;
                        }
                    } else {
                        let line = std::mem::take(&mut self.pending);
                        self.parse(&line, provider, prefix, path);
                        self.pending = line;
                    }
                    self.pending.clear();
                    self.skipping = false;
                    self.skipped_usage = false;
                    self.skipping_candidate = false;
                    if self.pending.capacity() > 64 * 1024 {
                        self.pending.shrink_to(32 * 1024);
                    }
                }
            }
        }
        Ok(total)
    }
    fn parse(&mut self, line: &[u8], provider: UsageProviderId, prefix: &str, path: &Path) {
        match (provider, header_type(line).as_deref()) {
            (UsageProviderId::Codex, Some(kind))
                if kind != "event_msg" && kind != "turn_context" =>
            {
                return;
            }
            (UsageProviderId::Dsh, Some(kind)) if kind != "assistant/message" => return,
            (UsageProviderId::Claude, Some(kind)) if kind != "assistant" => return,
            _ => {}
        }
        // Model-context records have no usage but govern subsequent Codex requests.
        let relevant = usage_line(line);
        if !relevant && !line.windows(5).any(|s| s == b"model") {
            return;
        }
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            if relevant {
                self.errors += 1;
            }
            return;
        };
        if let Some(model) = v
            .pointer("/payload/model")
            .or(v.pointer("/message/model"))
            .or(v.get("model"))
            .and_then(Value::as_str)
        {
            if !model.is_empty() {
                self.model = model.to_string();
            }
        }
        if provider == UsageProviderId::Dsh && v["type"] != "assistant/message" {
            return;
        }
        if provider == UsageProviderId::Codex
            && (v["type"] != "event_msg" || v["payload"]["type"] != "token_count")
        {
            return;
        }
        let at = if provider == UsageProviderId::Dsh {
            v.get("time")
                .and_then(|t| t.as_i64().map(|n| n / 1000).or_else(|| timestamp(t)))
        } else {
            v.get("timestamp")
                .or(v.get("createdAt"))
                .and_then(timestamp)
        };
        let Some(at) = at else {
            if relevant {
                self.errors += 1;
            }
            return;
        };
        let (usage, key, model, cached_in_input) = if provider == UsageProviderId::Dsh {
            if v["type"] != "assistant/message" {
                return;
            }
            let Some(usage) = v.pointer("/data/usage").filter(|u| u.is_object()) else {
                return;
            };
            let key = v
                .pointer("/data/message/id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("{}:{}", path.display(), v["seq"]));
            let model = v
                .pointer("/data/message/source/model")
                .and_then(Value::as_str)
                .unwrap_or("default")
                .to_string();
            (usage, format!("{prefix}:{key}"), model, false)
        } else if provider == UsageProviderId::Codex {
            if v["type"] != "event_msg" || v["payload"]["type"] != "token_count" {
                return;
            }
            let info = &v["payload"]["info"];
            let total = info.get("total_token_usage").filter(|u| u.is_object());
            if let Some(total) = total {
                if self.last_total.as_ref() == Some(total) {
                    return;
                }
                self.last_total = Some(total.clone());
            }
            let Some(usage) = info.get("last_token_usage").filter(|u| u.is_object()) else {
                self.errors += 1;
                return;
            };
            (
                usage,
                format!(
                    "{prefix}:{}:{}:{usage}",
                    v["timestamp"],
                    total.unwrap_or(&Value::Null)
                ),
                self.model.clone(),
                true,
            )
        } else {
            let Some(usage) = v
                .pointer("/message/usage")
                .or(v.get("usage"))
                .filter(|u| u.is_object())
            else {
                return;
            };
            let key = v
                .pointer("/message/id")
                .or(v.get("uuid"))
                .or(v.get("message_id"))
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("{at}:{usage}"));
            (usage, format!("{prefix}:{key}"), self.model.clone(), false)
        };
        if at < self.cutoff {
            return;
        }
        let dsh = provider == UsageProviderId::Dsh;
        let input = count(usage, if dsh { "inputTokens" } else { "input_tokens" });
        let cache_read = if dsh {
            count(usage, "cacheReadTokens")
        } else {
            usage
                .get("cache_read_input_tokens")
                .or(usage.get("cached_input_tokens"))
                .and_then(Value::as_u64)
                .unwrap_or(0)
        };
        let cache_read = if cached_in_input {
            cache_read.min(input)
        } else {
            cache_read
        };
        let creation = if dsh {
            count(usage, "cacheWriteTokens")
        } else {
            usage
                .get("cache_creation_input_tokens")
                .or(usage.get("cache_write_input_tokens"))
                .and_then(Value::as_u64)
                .unwrap_or(0)
        };
        let hour = if dsh {
            0
        } else {
            count(&usage["cache_creation"], "ephemeral_1h_input_tokens").min(creation)
        };
        let entry = TokenEntry {
            key: key.clone(),
            timestamp_sec: at,
            model: if model.is_empty() {
                "default".into()
            } else {
                model
            },
            price_model: None,
            input: if cached_in_input {
                input.saturating_sub(cache_read)
            } else {
                input
            },
            cache_read,
            cache_write: creation - hour,
            cache_write_hour: hour,
            output: count(usage, if dsh { "outputTokens" } else { "output_tokens" }),
            reported_cost_usd: v
                .get("costUSD")
                .or(v.get("cost_usd"))
                .or(usage.get("cost"))
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite() && *v >= 0.0),
        };
        if entry.total() > 0
            && self
                .entries
                .get(&key)
                .is_none_or(|old| old.total() <= entry.total())
        {
            self.entries.insert(key, entry);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicU64, Ordering};
    fn temp() -> PathBuf {
        static N: AtomicU64 = AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!(
            "glint_sessions_{}_{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }
    fn codex(at: i64, cumulative: u64, last: u64) -> String {
        format!(
            "{}\n",
            json!({"timestamp":at,"type":"event_msg","payload":{"type":"token_count","info":{
            "total_token_usage":{"input_tokens":cumulative},"last_token_usage":{"input_tokens":last,"cached_input_tokens":60,"output_tokens":10}}}})
        )
    }
    #[test]
    fn codex_cache_cutoff_model_and_fork_dedup_are_exact() {
        let p = temp();
        let body = format!(
            "{}{}{}{}",
            json!({"type":"turn_context","timestamp":100,"payload":{"model":"gpt-test"}})
                .to_string()
                + "\n",
            codex(100, 1000, 100),
            codex(200, 1200, 100),
            codex(200, 1200, 100)
        );
        fs::write(p.join("a.jsonl"), &body).unwrap();
        fs::write(p.join("fork.jsonl"), body).unwrap();
        let scan = Scanner::default().scan(&p, "codex", UsageProviderId::Codex, 150);
        assert!(scan.complete);
        assert_eq!(scan.entries.len(), 1);
        let e = &scan.entries[0];
        assert_eq!(
            (e.input, e.cache_read, e.output, e.total()),
            (40, 60, 10, 110)
        );
        assert_eq!(e.model, "gpt-test");
        fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn long_logs_incremental_append_and_rewrite_do_not_lose_usage() {
        let p = temp();
        let f = p.join("a.jsonl");
        let mut body = "{}\n".repeat(6100);
        body.push_str(&codex(200, 1000, 100));
        fs::write(&f, &body).unwrap();
        let mut s = Scanner::default();
        let a = s.scan(&p, "codex", UsageProviderId::Codex, 1);
        assert_eq!(a.entries.len(), 1);
        let offset = s.files.values().next().unwrap().offset;
        assert_eq!(
            s.scan(&p, "codex", UsageProviderId::Codex, 1).entries,
            a.entries
        );
        assert_eq!(s.files.values().next().unwrap().offset, offset);
        body.push_str(&codex(300, 1200, 100));
        fs::write(&f, body).unwrap();
        assert_eq!(
            s.scan(&p, "codex", UsageProviderId::Codex, 1).entries.len(),
            2
        );
        fs::write(&f, codex(400, 1300, 200)).unwrap();
        let b = s.scan(&p, "codex", UsageProviderId::Codex, 1);
        assert_eq!(b.entries.len(), 1);
        assert_eq!(b.entries[0].timestamp_sec, 400);
        fs::remove_dir_all(p).unwrap();
    }
    fn dsh(id: &str, at: i64) -> Vec<u8> {
        format!("{}\n",json!({"time":at*1000,"type":"assistant/message","data":{"message":{"id":id,"source":{"model":"deepseek-test"}},"usage":{"inputTokens":50,"cacheReadTokens":20,"cacheWriteTokens":10,"outputTokens":5}}})).into_bytes()
    }
    #[test]
    fn dsh_highest_generation_complete_frames_and_partial_append() {
        let p = temp();
        let f = p.join("session.v2.jsonl.zstd");
        fs::write(p.join("session.v1.jsonl"), dsh("old", 100)).unwrap();
        let first = zstd::stream::encode_all(dsh("a", 200).as_slice(), 1).unwrap();
        let second = zstd::stream::encode_all(dsh("b", 300).as_slice(), 1).unwrap();
        let mut data = first.clone();
        data.extend(&second[..second.len() - 2]);
        fs::write(&f, &data).unwrap();
        let mut s = Scanner::default();
        let a = s.scan(&p, "dsh", UsageProviderId::Dsh, 1);
        assert!(!a.complete);
        assert_eq!(a.entries.len(), 1);
        assert_eq!(a.entries[0].total(), 85);
        data.extend(&second[second.len() - 2..]);
        fs::write(&f, data).unwrap();
        let b = s.scan(&p, "dsh", UsageProviderId::Dsh, 1);
        assert!(b.complete);
        assert_eq!(b.entries.len(), 2);
        assert_eq!(
            s.scan(&p, "dsh", UsageProviderId::Dsh, 250).entries.len(),
            1
        );
        fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn malformed_usage_is_incomplete_and_unfinished_plain_line_is_retried() {
        let p = temp();
        let f = p.join("session.jsonl");
        let data = dsh("a", 200);
        fs::write(&f, &data[..data.len() - 1]).unwrap();
        let mut s = Scanner::default();
        assert!(!s.scan(&p, "dsh", UsageProviderId::Dsh, 1).complete);
        fs::write(&f, &data).unwrap();
        assert_eq!(s.scan(&p, "dsh", UsageProviderId::Dsh, 1).entries.len(), 1);
        fs::write(&f, b"{\"usage\": invalid}\n").unwrap();
        assert!(!s.scan(&p, "dsh", UsageProviderId::Dsh, 1).complete);
        fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn oversized_tool_results_mentioning_usage_do_not_make_statistics_incomplete() {
        let p = temp();
        let mut line =
            b"{\"timestamp\":100,\"type\":\"response_item\",\"payload\":{\"output\":\"token_count "
                .to_vec();
        line.extend(vec![b'x'; MAX_LINE + 100]);
        line.extend(b"\"}}\n");
        line.extend(codex(200, 1000, 100).as_bytes());
        fs::write(p.join("a.jsonl"), line).unwrap();
        let scan = Scanner::default().scan(&p, "codex", UsageProviderId::Codex, 1);
        assert!(scan.complete);
        assert_eq!(scan.entries.len(), 1);
        fs::remove_dir_all(p).unwrap();
    }
    #[test]
    #[ignore = "Read-only scan of real local DSH and Codex session logs"]
    fn live_local_sessions_without_external_cache() {
        for (provider, env, dir, prefix) in [
            (UsageProviderId::Dsh, "DSH_HOME", ".dsh", "dsh"),
            (UsageProviderId::Codex, "CODEX_HOME", ".codex", "codex"),
        ] {
            let home = std::env::var_os(env).map(PathBuf::from).unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("USERPROFILE").unwrap()).join(dir)
            });
            let mut scanner = Scanner::default();
            let cutoff = super::super::local_midnight_epoch() - 29 * 86_400;
            let start = std::time::Instant::now();
            let scan = scanner.scan(&home.join("sessions"), prefix, provider, cutoff);
            println!(
                "{prefix}: found={}; complete={}; entries={}; initial_ms={}",
                scan.found,
                scan.complete,
                scan.entries.len(),
                start.elapsed().as_millis()
            );
            assert!(scan.found);
            assert!(!scan.entries.is_empty());
            assert!(scan.complete);
            let start = std::time::Instant::now();
            let second = scanner.scan(&home.join("sessions"), prefix, provider, cutoff);
            println!(
                "{prefix}: cached_ms={}; entries={}",
                start.elapsed().as_millis(),
                second.entries.len()
            );
            assert!(second.entries.len() >= scan.entries.len());
        }
    }
}
