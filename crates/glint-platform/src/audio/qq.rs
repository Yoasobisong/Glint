//! QQ Music's own newline-delimited transport, following BrimDeck QqMediaConnection.
//! Runs on one bounded worker; no player launch, patch, global keys, or account access.
use super::{MusicCommand, SmtcInfo};
use serde_json::Value;
use std::{
    fs::File,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{ERROR_IO_PENDING, HANDLE},
    Storage::FileSystem::{FILE_FLAG_OVERLAPPED, ReadFile, WriteFile},
    System::{
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        Pipes::GetNamedPipeServerProcessId,
        Threading::{CreateEventW, INFINITE, WaitForSingleObject},
    },
};
const PIPE: &str = r"\\.\pipe\y.qq.com\QQMusicTransportServer";
const MAX_MESSAGE: usize = 65_536;

pub(super) struct QqPipe {
    snapshot: Arc<Mutex<Option<SmtcInfo>>>,
    commands: SyncSender<MusicCommand>,
    ready: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}
impl QqPipe {
    pub fn new() -> Self {
        let snapshot = Arc::new(Mutex::new(None));
        let ready = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let (commands, rx) = mpsc::sync_channel(16);
        let (slot, active, end) = (snapshot.clone(), ready.clone(), stop.clone());
        std::thread::spawn(move || {
            while !end.load(Ordering::Acquire) {
                while rx.try_recv().is_ok() {} // never replay commands sent to an earlier connection
                let _ = (|| -> Option<()> {
                    let file = std::fs::OpenOptions::new()
                        .read(true)
                        .write(true)
                        .custom_flags(FILE_FLAG_OVERLAPPED.0)
                        .open(PIPE)
                        .ok()?;
                    if !valid_owner(&file) {
                        return None;
                    }
                    let mut login=b"{\"cmd\":\"login\",\"params\":{\"appName\":\"Glint\",\"appKey\":\"Glint\"}}\n".to_vec();
                    io(&file, &mut login, true, 800).ok()?;
                    let mut decoder = Decoder::default();
                    let mut info = None;
                    let handshake = Instant::now();
                    while !end.load(Ordering::Acquire) {
                        if !decoder.ready && handshake.elapsed() > Duration::from_millis(1500) {
                            return None;
                        }
                        while let Ok(cmd) = rx.try_recv() {
                            if !decoder.ready || !valid_owner(&file) {
                                continue;
                            }
                            if let Some(mut packet) = command_packet(cmd, info.as_ref()) {
                                io(&file, &mut packet, true, 800).ok()?;
                            }
                        }
                        let mut buf = [0u8; 8192];
                        match io(&file, &mut buf, false, 200) {
                            Ok(0) => return None,
                            Ok(n) => {
                                for event in decoder.push(&buf[..n]).ok()? {
                                    accept(&event, &mut info)?;
                                }
                                active.store(decoder.ready, Ordering::Release);
                                if let Ok(mut g) = slot.lock() {
                                    *g = info.clone();
                                }
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
                            Err(_) => return None,
                        }
                    }
                    Some(())
                })();
                active.store(false, Ordering::Release);
                if let Ok(mut g) = slot.lock() {
                    *g = None;
                }
                for _ in 0..50 {
                    if end.load(Ordering::Acquire) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });
        Self {
            snapshot,
            commands,
            ready,
            stop,
        }
    }
    pub fn snapshot(&self) -> Option<SmtcInfo> {
        if !self.ready.load(Ordering::Acquire) {
            return None;
        }
        self.snapshot.lock().ok()?.clone()
    }
    pub fn send(&self, cmd: MusicCommand) -> bool {
        self.ready.load(Ordering::Acquire) && self.commands.try_send(cmd).is_ok()
    }
}
impl Drop for QqPipe {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
fn valid_owner(file: &File) -> bool {
    let mut pid = 0;
    let handle = HANDLE(file.as_raw_handle());
    if unsafe { GetNamedPipeServerProcessId(handle, &mut pid) }.is_err() {
        return false;
    }
    let (id, _) = super::resolve_process_app_identity(pid);
    std::path::Path::new(&id)
        .file_name()
        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("QQMusic.exe"))
}
/// Cancellation always completes before the buffer/OVERLAPPED is released.
fn io(file: &File, buffer: &mut [u8], write: bool, timeout: u32) -> std::io::Result<usize> {
    unsafe {
        let event = CreateEventW(None, true, false, None).map_err(std::io::Error::other)?;
        let mut ov = OVERLAPPED::default();
        ov.hEvent = event;
        let handle = HANDLE(file.as_raw_handle());
        let mut count = 0;
        let result = if write {
            WriteFile(handle, Some(buffer), Some(&mut count), Some(&mut ov))
        } else {
            ReadFile(handle, Some(buffer), Some(&mut count), Some(&mut ov))
        };
        let output = match result {
            Ok(()) => GetOverlappedResult(handle, &ov, &mut count, false)
                .map(|_| count as usize)
                .map_err(std::io::Error::other),
            Err(e) if e.code() == windows::core::HRESULT::from_win32(ERROR_IO_PENDING.0) => {
                if WaitForSingleObject(event, timeout).0 == 0 {
                    GetOverlappedResult(handle, &ov, &mut count, false)
                        .map(|_| count as usize)
                        .map_err(std::io::Error::other)
                } else {
                    let _ = CancelIoEx(handle, Some(&ov));
                    let _ = WaitForSingleObject(event, INFINITE);
                    let _ = GetOverlappedResult(handle, &ov, &mut count, false);
                    Err(std::io::ErrorKind::TimedOut.into())
                }
            }
            Err(e) => Err(std::io::Error::other(e)),
        };
        let _ = windows::Win32::Foundation::CloseHandle(event);
        output
    }
}
#[derive(Default)]
struct Decoder {
    pending: Vec<u8>,
    ready: bool,
}
impl Decoder {
    fn push(&mut self, bytes: &[u8]) -> Result<Vec<Value>, ()> {
        let mut events = Vec::new();
        for b in bytes {
            if *b == b'\n' {
                if !self.pending.is_empty() {
                    let event: Value = serde_json::from_slice(&self.pending).map_err(|_| ())?;
                    if event.get("reply").and_then(Value::as_str) == Some("login") {
                        if event.get("code").and_then(Value::as_i64) != Some(0) {
                            return Err(());
                        }
                        self.ready = true;
                    } else if self.ready {
                        events.push(event);
                    }
                }
                self.pending.clear();
            } else {
                if self.pending.len() >= MAX_MESSAGE {
                    return Err(());
                }
                self.pending.push(*b);
            }
        }
        Ok(events)
    }
}
fn text(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .take(2000)
        .collect()
}
fn accept(root: &Value, slot: &mut Option<SmtcInfo>) -> Option<()> {
    let Some(data) = root.get("data") else {
        return Some(());
    };
    let Some(notify) = root.get("notify").and_then(Value::as_str) else {
        return Some(());
    };
    if notify == "song" {
        let title = text(data, "title");
        if title.is_empty() {
            return Some(());
        }
        let artist = text(data, "singer");
        let album = text(data, "album");
        let key = format!("{title}\0{artist}\0QQ 音乐");
        if slot.as_ref().is_none_or(|s| s.cover_key != key) {
            *slot = Some(SmtcInfo {
                has_session: true,
                title,
                artist,
                source_app: "QQ 音乐".into(),
                source_aumid: "QQMusic.exe".into(),
                cover_key: key,
                media: glint_core::music::MediaState {
                    source_id: "QQMusic.exe".into(),
                    album,
                    can_prev: true,
                    can_next: true,
                    can_play_pause: true,
                    ..Default::default()
                },
                ..Default::default()
            });
        }
        return Some(());
    }
    let Some(s) = slot.as_mut() else {
        return Some(());
    };
    match notify {
        "status" => {
            let Some(status) = data.get("value").and_then(Value::as_i64) else {
                return Some(());
            };
            if s.playing {
                let elapsed = s
                    .updated_at
                    .map(|t| t.elapsed().as_secs_f64())
                    .unwrap_or(0.0);
                s.media.position_sec = (s.media.position_sec + elapsed).min(s.media.duration_sec);
            }
            s.playing = status == 3;
            s.updated_at = Some(Instant::now());
        }
        "progress" => {
            let (Some(duration), Some(played)) = (
                data.get("duration").and_then(Value::as_u64),
                data.get("playtime").and_then(Value::as_u64),
            ) else {
                return Some(());
            };
            if duration > 604_800_000 || played > duration {
                return Some(());
            }
            s.media.duration_sec = duration as f64 / 1000.0;
            s.media.position_sec = played as f64 / 1000.0;
            s.media.can_seek = duration > 0;
            s.updated_at = Some(Instant::now());
        }
        "lyric" => {
            let line = text(data, "text").trim().to_string();
            if line.is_empty() {
                return Some(());
            }
            let words = data.get("karaoke").and_then(Value::as_array);
            let start = words
                .and_then(|w| w.first())
                .and_then(|w| w.get("start"))
                .and_then(Value::as_u64);
            if let Some(start) = start.filter(|t| *t <= 604_800_000) {
                let full = words
                    .map(|w| w.iter().map(|w| text(w, "text")).collect::<String>())
                    .unwrap_or_default();
                if full
                    .chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>()
                    == line
                        .chars()
                        .filter(|c| c.is_alphanumeric())
                        .collect::<String>()
                {
                    if !s
                        .media
                        .lyrics
                        .iter()
                        .any(|l| l.time_ms == start && l.text == line)
                    {
                        s.media.lyrics.push(glint_core::music::LyricLine {
                            time_ms: start,
                            text: line,
                        });
                        s.media.lyrics.sort_by_key(|l| l.time_ms);
                        s.media.lyrics.truncate(20_000);
                    }
                }
            }
        }
        _ => {}
    }
    Some(())
}
fn command_packet(cmd: MusicCommand, snapshot: Option<&SmtcInfo>) -> Option<Vec<u8>> {
    let value = match cmd {
        MusicCommand::Seek(s) => {
            let info = snapshot?;
            if !info.media.can_seek || !s.is_finite() {
                return None;
            }
            Some((s * 1000.0).clamp(0.0, (info.media.duration_sec * 1000.0 - 1.0).max(0.0)) as u64)
        }
        _ => None,
    };
    let name = match cmd {
        MusicCommand::TogglePlayPause => "playorpause",
        MusicCommand::Prev => "prev",
        MusicCommand::Next => "next",
        MusicCommand::Seek(_) => "seek",
        _ => return None,
    };
    let params = value
        .map(|v| serde_json::json!({"value":v}))
        .unwrap_or_else(|| serde_json::json!({}));
    let mut json = serde_json::to_vec(&serde_json::json!({"cmd":name,"params":params})).ok()?;
    json.push(b'\n');
    Some(json)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packets_are_fragment_safe_and_require_login() {
        let mut d = Decoder::default();
        assert!(d.push(b"{\"notify\":\"song\"}\n").unwrap().is_empty());
        assert!(d.push(b"{\"reply\":\"log").unwrap().is_empty());
        assert!(
            d.push(b"in\",\"code\":0}\n{\"notify\":\"song\"}\n")
                .unwrap()
                .len()
                == 1
        );
        assert!(d.ready);
        assert!(
            Decoder::default()
                .push(&vec![b'a'; MAX_MESSAGE + 1])
                .is_err()
        );
    }
    #[test]
    fn progress_reset_and_capability_follow_native_events() {
        let mut s = None;
        accept(
            &serde_json::json!({"notify":"song","data":{"title":"Song","singer":"Artist"}}),
            &mut s,
        );
        accept(
            &serde_json::json!({"notify":"progress","data":{"duration":200000,"playtime":42000}}),
            &mut s,
        );
        let m = &s.as_ref().unwrap().media;
        assert_eq!(m.position_sec, 42.0);
        assert!(m.can_seek);
        accept(
            &serde_json::json!({"notify":"song","data":{"title":"Next","singer":"Artist"}}),
            &mut s,
        );
        assert!(!s.unwrap().media.can_seek);
    }
    #[test]
    fn unknown_commands_and_timeline_are_not_faked() {
        assert!(command_packet(MusicCommand::CycleMode, None).is_none());
        assert!(command_packet(MusicCommand::Seek(10.0), None).is_none());
        let p = command_packet(MusicCommand::Next, None).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&p).unwrap()["cmd"], "next");
    }
}
