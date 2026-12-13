//! NetEase Cloud Music full-control bridge via Chromium DevTools Protocol (CDP)
//! on loopback `127.0.0.1:19222`. Zero external crates, no DLL patching.
use super::MusicCommand;
use serde_json::Value;
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    time::{Duration, Instant},
};

pub const CDP_PORT: u16 = 19222;
const MAX_FRAME_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone)]
pub(super) struct NeteaseSnapshot {
    pub position_sec: f64,
    pub duration_sec: f64,
    pub playback_rate: f64,
    pub playing: bool,
    pub repeat: u8,
    pub shuffle: bool,
    pub updated_at: Instant,
}

pub(super) struct NeteaseBridge {
    enabled: Arc<AtomicBool>,
    connected: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    snapshot: Arc<Mutex<Option<NeteaseSnapshot>>>,
    commands: SyncSender<MusicCommand>,
}

impl NeteaseBridge {
    pub fn new() -> Self {
        let enabled = Arc::new(AtomicBool::new(false));
        let connected = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let snapshot = Arc::new(Mutex::new(None));
        let (commands, rx) = mpsc::sync_channel::<MusicCommand>(16);

        let (en, conn, end, slot) = (
            Arc::clone(&enabled),
            Arc::clone(&connected),
            Arc::clone(&stop),
            Arc::clone(&snapshot),
        );
        std::thread::spawn(move || {
            while !end.load(Ordering::Acquire) {
                while rx.try_recv().is_ok() {}
                if !en.load(Ordering::Acquire) {
                    conn.store(false, Ordering::Release);
                    if let Ok(mut g) = slot.lock() {
                        *g = None;
                    }
                    sleep_interruptible(&end, 300);
                    continue;
                }
                if let Some(ws_path) = discover_orpheus_ws_path(CDP_PORT) {
                    if let Some(mut ws) = CdpWs::connect(CDP_PORT, &ws_path) {
                        conn.store(true, Ordering::Release);
                        let mut tracker = RateTracker::default();
                        let mut next_id = 1u64;
                        let mut last_poll = Instant::now() - Duration::from_secs(1);
                        while !end.load(Ordering::Acquire) && en.load(Ordering::Acquire) {
                            let mut ok = true;
                            while let Ok(cmd) = rx.try_recv() {
                                if let Some(js) = command_js(cmd) {
                                    next_id += 1;
                                    if ws.eval(next_id, &js).is_none() {
                                        ok = false;
                                        break;
                                    }
                                    // Trigger immediate state re-read after seek/play/mode command
                                    last_poll = Instant::now() - Duration::from_secs(1);
                                }
                            }
                            if !ok {
                                break;
                            }
                            if last_poll.elapsed() >= Duration::from_millis(250) {
                                last_poll = Instant::now();
                                next_id += 1;
                                match ws.eval(next_id, POLL_JS) {
                                    Some(raw) => {
                                        if let Some(parsed) = parse_poll_json(&raw) {
                                            let snap = tracker.update(parsed, Instant::now());
                                            if let Ok(mut g) = slot.lock() {
                                                *g = Some(snap);
                                            }
                                        }
                                    }
                                    None => break,
                                }
                            }
                            std::thread::sleep(Duration::from_millis(40));
                        }
                    }
                }
                conn.store(false, Ordering::Release);
                if let Ok(mut g) = slot.lock() {
                    *g = None;
                }
                sleep_interruptible(&end, 1500);
            }
        });

        Self {
            enabled,
            connected,
            stop,
            snapshot,
            commands,
        }
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Release);
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }

    pub fn snapshot(&self) -> Option<NeteaseSnapshot> {
        if !self.enabled.load(Ordering::Acquire) || !self.connected.load(Ordering::Acquire) {
            return None;
        }
        let g = self.snapshot.lock().ok()?;
        let s = g.as_ref()?;
        if s.updated_at.elapsed() > Duration::from_secs(5) {
            return None;
        }
        Some(s.clone())
    }

    pub fn send(&self, cmd: MusicCommand) -> bool {
        self.is_connected() && self.commands.try_send(cmd).is_ok()
    }
}

impl Drop for NeteaseBridge {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

fn sleep_interruptible(stop: &AtomicBool, total_ms: u64) {
    let steps = (total_ms / 100).max(1);
    for _ in 0..steps {
        if stop.load(Ordering::Acquire) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[derive(Debug, Clone, Copy)]
struct RawPoll {
    pos_sec: f64,
    dur_sec: f64,
    playing: bool,
    repeat: u8,
    shuffle: bool,
    precise: bool,
}

#[derive(Debug)]
struct RateTracker {
    last_raw_pos: f64,
    last_raw_at: Option<Instant>,
    last_dur: f64,
    est_rate: f64,
    anchored_pos: f64,
    anchored_at: Option<Instant>,
}

impl Default for RateTracker {
    fn default() -> Self {
        Self {
            last_raw_pos: -1.0,
            last_raw_at: None,
            last_dur: 0.0,
            est_rate: 1.0,
            anchored_pos: 0.0,
            anchored_at: None,
        }
    }
}

impl RateTracker {
    fn update(&mut self, poll: RawPoll, now: Instant) -> NeteaseSnapshot {
        let dur_changed = (poll.dur_sec - self.last_dur).abs() > 1.5;
        if dur_changed || self.last_raw_at.is_none() {
            self.last_dur = poll.dur_sec;
            self.last_raw_pos = poll.pos_sec;
            self.last_raw_at = Some(now);
            self.est_rate = 1.0;
            self.anchored_pos = poll.pos_sec;
            self.anchored_at = Some(now);
        } else if !poll.playing {
            self.last_raw_pos = poll.pos_sec;
            self.last_raw_at = Some(now);
            self.anchored_pos = poll.pos_sec;
            self.anchored_at = Some(now);
        } else {
            let delta_pos = poll.pos_sec - self.last_raw_pos;
            let dt = self
                .last_raw_at
                .map(|t| now.saturating_duration_since(t).as_secs_f64())
                .unwrap_or(0.0);

            if poll.precise {
                // Sub-second slider fraction available: track exact position & speed directly.
                if delta_pos.abs() > 2.5 {
                    self.anchored_pos = poll.pos_sec;
                    self.anchored_at = Some(now);
                } else {
                    if dt >= 0.25 && delta_pos > 0.05 && delta_pos <= 3.0 {
                        let measured = (delta_pos / dt).clamp(0.4, 3.0);
                        self.est_rate = (self.est_rate * 0.6 + measured * 0.4).clamp(0.4, 3.0);
                    }
                    self.anchored_pos = poll.pos_sec;
                    self.anchored_at = Some(now);
                }
                self.last_raw_pos = poll.pos_sec;
                self.last_raw_at = Some(now);
            } else {
                // Integer mm:ss text: detect ticks and seeks cleanly.
                if delta_pos.abs() > 2.5 || delta_pos < -0.5 {
                    // Explicit seek or track restart
                    self.anchored_pos = poll.pos_sec;
                    self.anchored_at = Some(now);
                    self.last_raw_pos = poll.pos_sec;
                    self.last_raw_at = Some(now);
                } else if delta_pos >= 0.5 {
                    // Integer second ticked! Measure real playback speed.
                    if dt >= 0.20 && dt <= 3.5 {
                        let measured = (delta_pos / dt).clamp(0.4, 3.0);
                        self.est_rate = (self.est_rate * 0.55 + measured * 0.45).clamp(0.4, 3.0);
                    }
                    self.anchored_pos = poll.pos_sec;
                    self.anchored_at = Some(now);
                    self.last_raw_pos = poll.pos_sec;
                    self.last_raw_at = Some(now);
                }
                // If delta_pos == 0.0 (same integer second), keep previous anchor_at so
                // display_position() smoothly interpolates at est_rate without stuttering!
            }
        }

        let pos = if poll.playing {
            let elapsed = self
                .anchored_at
                .map(|t| now.saturating_duration_since(t).as_secs_f64())
                .unwrap_or(0.0)
                .clamp(0.0, 2.0);
            let p = (self.anchored_pos + elapsed * self.est_rate).max(0.0);
            if poll.dur_sec > 0.0 {
                p.min(poll.dur_sec)
            } else {
                p
            }
        } else {
            self.anchored_pos
        };

        NeteaseSnapshot {
            position_sec: pos,
            duration_sec: poll.dur_sec,
            playback_rate: if poll.playing { self.est_rate } else { 1.0 },
            playing: poll.playing,
            repeat: poll.repeat,
            shuffle: poll.shuffle,
            updated_at: now,
        }
    }
}

const POLL_JS: &str = r#"(() => {
  const parseTime = (s) => {
    const p = s.split(':').map(Number);
    if (p.some(isNaN)) return -1;
    if (p.length === 2) return p[0] * 60 + p[1];
    if (p.length === 3) return p[0] * 3600 + p[1] * 60 + p[2];
    return -1;
  };
  const f = document.querySelector('footer') || document.body;
  const slider = document.querySelector('[aria-label="播放进度调节"]');
  const text = (slider && slider.textContent) || (f && f.textContent) || '';
  const m = text.match(/(\d{1,2}:\d{2}(?::\d{2})?)\s*\/\s*(\d{1,2}:\d{2}(?::\d{2})?)/);
  let pos = m ? parseTime(m[1]) : -1;
  let dur = m ? parseTime(m[2]) : -1;
  let precise = false;
  if (slider && dur > 0) {
    const nowAttr = parseFloat(slider.getAttribute('aria-valuenow') || '');
    const maxAttr = parseFloat(slider.getAttribute('aria-valuemax') || '');
    if (isFinite(nowAttr) && isFinite(maxAttr) && maxAttr > 0 && nowAttr >= 0 && nowAttr <= maxAttr) {
      const frac = nowAttr / maxAttr;
      const calc = frac * dur;
      if (pos < 0 || Math.abs(calc - pos) <= 2.5) { pos = calc; precise = true; }
    }
    if (!precise) {
      const bars = slider.querySelectorAll('[style*="width"]');
      for (const b of bars) {
        const wm = (b.style.width || '').match(/^([0-9]+(?:\.[0-9]+)?)%$/);
        if (wm) {
          const pct = parseFloat(wm[1]);
          if (isFinite(pct) && pct >= 0 && pct <= 100) {
            const calc = (pct / 100) * dur;
            if (pos < 0 || Math.abs(calc - pos) <= 2.5) { pos = calc; precise = true; break; }
          }
        }
      }
    }
  }
  const playing = !!document.querySelector('footer .cmd-icon-pause, [aria-label="pause"], [title^="暂停"]');
  let repeat = 0, shuffle = false;
  if (document.querySelector('footer .cmd-icon-shuffle')) { shuffle = true; }
  else if (document.querySelector('footer .cmd-icon-single, footer [title*="单曲"]')) { repeat = 2; }
  else if (document.querySelector('footer .cmd-icon-loop, footer [title*="列表循环"]')) { repeat = 1; }
  return JSON.stringify({ pos, dur, playing, repeat, shuffle, precise });
})()"#;

fn command_js(cmd: MusicCommand) -> Option<String> {
    match cmd {
        MusicCommand::TogglePlayPause => Some(
            r#"(() => { const el = document.querySelector('footer .cmd-icon-pause, footer .cmd-icon-play'); const b = el && (el.closest('button') || el); if (b) b.click(); return 'ok'; })()"#.into(),
        ),
        MusicCommand::Prev => Some(
            r#"(() => { const el = document.querySelector('footer .cmd-icon-pre'); const b = el && (el.closest('button') || el); if (b) b.click(); return 'ok'; })()"#.into(),
        ),
        MusicCommand::Next => Some(
            r#"(() => { const el = document.querySelector('footer .cmd-icon-next'); const b = el && (el.closest('button') || el); if (b) b.click(); return 'ok'; })()"#.into(),
        ),
        MusicCommand::CycleMode => Some(
            r#"(() => { const el = document.querySelector('footer .cmd-icon-shuffle, footer .cmd-icon-loop, footer .cmd-icon-single, footer .cmd-icon-order'); const b = el && (el.closest('button') || el); if (b) b.click(); return 'ok'; })()"#.into(),
        ),
        MusicCommand::Seek(seconds) => Some(format!(
            r#"(() => {{
  const target = {seconds:.3};
  const slider = document.querySelector('[aria-label="播放进度调节"]');
  if (!slider) return 'no-slider';
  const m = (slider.textContent || '').match(/(\d{{1,2}}:\d{{2}})\s*\/\s*(\d{{1,2}}:\d{{2}})/);
  if (!m) return 'no-dur';
  const p = m[2].split(':').map(Number);
  const dur = p[0] * 60 + p[1];
  if (!(dur > 0)) return 'zero-dur';
  const frac = Math.max(0, Math.min(1, target / dur));
  const rect = slider.getBoundingClientRect();
  if (!(rect.width > 4)) return 'hidden';
  const x = rect.left + rect.width * frac;
  const y = rect.top + rect.height * 0.5;
  const opts = {{ bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0, buttons: 1 }};
  slider.dispatchEvent(new PointerEvent('pointerdown', opts));
  slider.dispatchEvent(new MouseEvent('mousedown', opts));
  slider.dispatchEvent(new PointerEvent('pointerup', {{ ...opts, buttons: 0 }}));
  slider.dispatchEvent(new MouseEvent('mouseup', {{ ...opts, buttons: 0 }}));
  slider.dispatchEvent(new MouseEvent('click', {{ ...opts, buttons: 0 }}));
  return 'ok';
}})()"#
        )),
    }
}

fn parse_poll_json(raw: &str) -> Option<RawPoll> {
    let v: Value = serde_json::from_str(raw).ok()?;
    let pos_sec = v.get("pos")?.as_f64()?;
    let dur_sec = v.get("dur")?.as_f64()?;
    if !pos_sec.is_finite() || !dur_sec.is_finite() || pos_sec < 0.0 || dur_sec <= 0.0 {
        return None;
    }
    Some(RawPoll {
        pos_sec: pos_sec.min(dur_sec),
        dur_sec,
        playing: v.get("playing").and_then(Value::as_bool).unwrap_or(false),
        repeat: v.get("repeat").and_then(Value::as_u64).unwrap_or(0).min(2) as u8,
        shuffle: v.get("shuffle").and_then(Value::as_bool).unwrap_or(false),
        precise: v.get("precise").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn discover_orpheus_ws_path(port: u16) -> Option<String> {
    let body = http_get_loopback(port, "/json")?;
    let pages: Value = serde_json::from_slice(&body).ok()?;
    let arr = pages.as_array()?;
    let page = arr
        .iter()
        .find(|p| {
            p.get("url")
                .and_then(Value::as_str)
                .is_some_and(|u| u.contains("orpheus"))
        })
        .or_else(|| {
            arr.iter()
                .find(|p| p.get("type").and_then(Value::as_str) == Some("page"))
        })?;
    let ws = page.get("webSocketDebuggerUrl")?.as_str()?;
    let prefix = format!("ws://127.0.0.1:{port}");
    ws.strip_prefix(&prefix).map(str::to_owned)
}

fn http_get_loopback(port: u16, path: &str) -> Option<Vec<u8>> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(500)).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_millis(800)))
        .ok()?;
    stream
        .set_write_timeout(Some(Duration::from_millis(800)))
        .ok()?;
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).ok()?;
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() > MAX_FRAME_BYTES {
                    return None;
                }
            }
            Err(_) => break,
        }
    }
    let sep = buf.windows(4).position(|w| w == b"\r\n\r\n")?;
    Some(buf[sep + 4..].to_vec())
}

struct CdpWs {
    stream: TcpStream,
    mask_seq: u32,
}

impl CdpWs {
    fn connect(port: u16, path: &str) -> Option<Self> {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(800)).ok()?;
        stream
            .set_read_timeout(Some(Duration::from_millis(1200)))
            .ok()?;
        stream
            .set_write_timeout(Some(Duration::from_millis(800)))
            .ok()?;
        let req = format!(
            "GET {path} HTTP/1.1\r\n\
             Host: 127.0.0.1:{port}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: R2xpbnROZXRFYXNlQ0RQMQ==\r\n\
             Sec-WebSocket-Version: 13\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).ok()?;

        let mut hdr = Vec::with_capacity(512);
        let mut b = [0u8; 1];
        while hdr.len() < 4096 {
            stream.read_exact(&mut b).ok()?;
            hdr.push(b[0]);
            if hdr.ends_with(b"\r\n\r\n") {
                break;
            }
        }
        let status_line = std::str::from_utf8(&hdr).ok()?.lines().next()?;
        if !status_line.contains("101") {
            return None;
        }
        Some(Self {
            stream,
            mask_seq: 0x5A3C_19E7,
        })
    }

    fn eval(&mut self, id: u64, expression: &str) -> Option<String> {
        let req = serde_json::json!({
            "id": id,
            "method": "Runtime.evaluate",
            "params": {
                "expression": expression,
                "returnByValue": true
            }
        });
        let text = serde_json::to_string(&req).ok()?;
        self.send_text(&text)?;
        for _ in 0..16 {
            let reply = self.recv_text()?;
            let v: Value = serde_json::from_str(&reply).ok()?;
            if v.get("id").and_then(Value::as_u64) == Some(id) {
                return v
                    .pointer("/result/result/value")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
            }
        }
        None
    }

    fn next_mask(&mut self) -> [u8; 4] {
        self.mask_seq = self
            .mask_seq
            .wrapping_mul(1664525)
            .wrapping_add(1013904223);
        self.mask_seq.to_le_bytes()
    }

    fn send_frame(&mut self, opcode: u8, payload: &[u8]) -> Option<()> {
        let mask = self.next_mask();
        let len = payload.len();
        let mut out = Vec::with_capacity(14 + len);
        out.push(0x80 | (opcode & 0x0F));
        if len < 126 {
            out.push(0x80 | (len as u8));
        } else if len <= 65535 {
            out.push(0x80 | 126);
            out.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            out.push(0x80 | 127);
            out.extend_from_slice(&(len as u64).to_be_bytes());
        }
        out.extend_from_slice(&mask);
        for (i, &byte) in payload.iter().enumerate() {
            out.push(byte ^ mask[i & 3]);
        }
        self.stream.write_all(&out).ok()
    }

    fn send_text(&mut self, msg: &str) -> Option<()> {
        self.send_frame(0x01, msg.as_bytes())
    }

    fn recv_text(&mut self) -> Option<String> {
        let mut message = Vec::new();
        loop {
            let mut h = [0u8; 2];
            self.stream.read_exact(&mut h).ok()?;
            let fin = (h[0] & 0x80) != 0;
            let opcode = h[0] & 0x0F;
            let masked = (h[1] & 0x80) != 0;
            let mut len = (h[1] & 0x7F) as usize;
            if len == 126 {
                let mut ext = [0u8; 2];
                self.stream.read_exact(&mut ext).ok()?;
                len = u16::from_be_bytes(ext) as usize;
            } else if len == 127 {
                let mut ext = [0u8; 8];
                self.stream.read_exact(&mut ext).ok()?;
                len = u64::from_be_bytes(ext) as usize;
            }
            if len > MAX_FRAME_BYTES || message.len() + len > MAX_FRAME_BYTES {
                return None;
            }
            let mut mask = [0u8; 4];
            if masked {
                self.stream.read_exact(&mut mask).ok()?;
            }
            let mut payload = vec![0u8; len];
            if len > 0 {
                self.stream.read_exact(&mut payload).ok()?;
                if masked {
                    for (i, b) in payload.iter_mut().enumerate() {
                        *b ^= mask[i & 3];
                    }
                }
            }
            match opcode {
                0x08 => return None, // Close
                0x09 => {
                    let _ = self.send_frame(0x0A, &payload);
                }
                0x0A => {} // Pong
                0x01 | 0x00 => {
                    message.extend_from_slice(&payload);
                    if fin {
                        return String::from_utf8(message).ok();
                    }
                }
                _ => return None,
            }
        }
    }
}

/// Finds `cloudmusic.exe` from a running process or standard install locations,
/// closes existing instances, and relaunches with `--remote-debugging-port=19222`.
pub fn restart_netease_with_debug_port() -> Result<(), String> {
    let exe = find_cloudmusic_exe().ok_or_else(|| "未找到网易云音乐安装路径".to_string())?;
    let _ = Command::new("taskkill")
        .args(["/F", "/IM", "cloudmusic.exe"])
        .output();
    std::thread::sleep(Duration::from_millis(650));
    Command::new(&exe)
        .arg(format!("--remote-debugging-port={CDP_PORT}"))
        .spawn()
        .map_err(|e| format!("无法启动网易云音乐：{e}"))?;
    Ok(())
}

fn find_cloudmusic_exe() -> Option<PathBuf> {
    if let Some(running) = find_running_cloudmusic_exe() {
        return Some(running);
    }
    let mut candidates: Vec<PathBuf> = vec![
        PathBuf::from(r"C:\Program Files\NetEase\CloudMusic\cloudmusic.exe"),
        PathBuf::from(r"C:\Program Files (x86)\NetEase\CloudMusic\cloudmusic.exe"),
        PathBuf::from(r"D:\Program Files\NetEase\CloudMusic\cloudmusic.exe"),
        PathBuf::from(r"D:\APPLICATION\CloudMusic\cloudmusic.exe"),
        PathBuf::from(r"D:\CloudMusic\cloudmusic.exe"),
    ];
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        candidates.push(PathBuf::from(&local).join(r"NetEase\CloudMusic\cloudmusic.exe"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn find_running_cloudmusic_exe() -> Option<PathBuf> {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
        },
    };
    use windows::core::PWSTR;

    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = None;
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                if name.eq_ignore_ascii_case("cloudmusic.exe") {
                    if let Ok(h) =
                        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, entry.th32ProcessID)
                    {
                        let mut buf = [0u16; 1024];
                        let mut sz = buf.len() as u32;
                        if QueryFullProcessImageNameW(
                            h,
                            PROCESS_NAME_WIN32,
                            PWSTR(buf.as_mut_ptr()),
                            &mut sz,
                        )
                        .is_ok()
                        {
                            let path = PathBuf::from(String::from_utf16_lossy(&buf[..sz as usize]));
                            if path.is_file() {
                                found = Some(path);
                            }
                        }
                        let _ = CloseHandle(h);
                        if found.is_some() {
                            break;
                        }
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_tracker_follows_double_speed_and_instant_seeks() {
        let mut t = RateTracker::default();
        let t0 = Instant::now();
        let s0 = t.update(
            RawPoll {
                pos_sec: 10.0,
                dur_sec: 200.0,
                playing: true,
                repeat: 0,
                shuffle: false,
                precise: false,
            },
            t0,
        );
        assert_eq!(s0.position_sec, 10.0);

        // 0.5s real elapsed, 1.0s song elapsed -> ~2.0x speed
        let t1 = t0 + Duration::from_millis(500);
        let s1 = t.update(
            RawPoll {
                pos_sec: 11.0,
                dur_sec: 200.0,
                playing: true,
                repeat: 0,
                shuffle: false,
                precise: false,
            },
            t1,
        );
        assert!(s1.playback_rate > 1.35);
        assert_eq!(s1.position_sec, 11.0);

        // User drags slider to 95.0s -> instant snap
        let t2 = t1 + Duration::from_millis(250);
        let s2 = t.update(
            RawPoll {
                pos_sec: 95.0,
                dur_sec: 200.0,
                playing: true,
                repeat: 0,
                shuffle: false,
                precise: false,
            },
            t2,
        );
        assert_eq!(s2.position_sec, 95.0);
    }

    #[test]
    fn parse_poll_json_rejects_invalid_and_clamps_position() {
        assert!(parse_poll_json(r#"{"pos":-1,"dur":100,"playing":true}"#).is_none());
        let p = parse_poll_json(
            r#"{"pos":132.4,"dur":151,"playing":true,"repeat":2,"shuffle":false,"precise":true}"#,
        )
        .unwrap();
        assert_eq!(p.pos_sec, 132.4);
        assert_eq!(p.dur_sec, 151.0);
        assert_eq!(p.repeat, 2);
        assert!(p.precise);
    }
}
