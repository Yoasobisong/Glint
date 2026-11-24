use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use glint_core::StagedFile;
use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

const LOCALSEND_MULTICAST: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 167);
const LOCALSEND_PORT: u16 = 53317;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Announcement {
    alias: String,
    version: String,
    #[serde(rename = "deviceModel")]
    device_model: String,
    #[serde(rename = "deviceType")]
    device_type: String,
    fingerprint: String,
    port: u16,
    protocol: String,
    announce: bool,
}

#[derive(Default)]
struct SharedTransfer {
    received_files: Vec<StagedFile>,
    progress: Option<f32>,
    label: String,
}

#[derive(Debug, Clone)]
struct LocalSendPeer {
    label: String,
    ip: Ipv4Addr,
    port: u16,
    seen: Instant,
}

/// Real LocalSend v2 LAN service:
/// - UDP multicast discovery (`224.0.0.167:53317`)
/// - Lightweight HTTP v2 receiver & sender (`GET /api/localsend/v2/info`, `POST /api/localsend/v2/prepare-upload`, `POST /api/localsend/v2/upload`)
/// - Zero sockets & zero threads when toggled OFF!
pub struct LocalSendDiscovery {
    active: bool,
    socket: Option<UdpSocket>,
    stop_flag: Arc<AtomicBool>,
    shared: Arc<Mutex<SharedTransfer>>,
    alias: String,
    fingerprint: String,
    peers: Vec<LocalSendPeer>,
    last_announce: Option<Instant>,
}

impl Default for LocalSendDiscovery {
    fn default() -> Self {
        let host = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Glint-PC".to_string());
        Self {
            active: false,
            socket: None,
            stop_flag: Arc::new(AtomicBool::new(true)),
            shared: Arc::new(Mutex::new(SharedTransfer::default())),
            alias: format!("Glint · {host}"),
            fingerprint: format!("glint-{}", host.to_lowercase()),
            peers: Vec::new(),
            last_announce: None,
        }
    }
}

impl Drop for LocalSendDiscovery {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
    }
}

impl LocalSendDiscovery {
    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn alias(&self) -> &str {
        &self.alias
    }

    pub fn port(&self) -> u16 {
        LOCALSEND_PORT
    }

    pub fn peers(&self) -> Vec<String> {
        self.peers.iter().map(|p| p.label.clone()).collect()
    }

    pub fn send_file_to_first_peer(&self, path: PathBuf) -> bool {
        let Some(peer) = self.peers.first().cloned() else {
            return false;
        };
        let alias = self.alias.clone();
        let fp = self.fingerprint.clone();
        let shared = Arc::clone(&self.shared);
        std::thread::spawn(move || {
            send_file_http_v2(&peer, &path, &alias, &fp, &shared);
        });
        true
    }

    pub fn take_received_files(&self) -> Vec<StagedFile> {
        self.shared
            .lock()
            .map(|mut g| std::mem::take(&mut g.received_files))
            .unwrap_or_default()
    }

    pub fn transfer_status(&self) -> (Option<f32>, String) {
        self.shared
            .lock()
            .map(|g| (g.progress, g.label.clone()))
            .unwrap_or((None, String::new()))
    }

    pub fn set_active(&mut self, enable: bool) {
        if self.active == enable {
            return;
        }
        self.active = enable;
        if enable {
            if let Ok(sock) = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)) {
                let _ = sock.set_nonblocking(true);
                let _ = sock.join_multicast_v4(&LOCALSEND_MULTICAST, &Ipv4Addr::UNSPECIFIED);
                self.socket = Some(sock);
                self.announce_now();
            }
            self.stop_flag = Arc::new(AtomicBool::new(false));
            let stop = Arc::clone(&self.stop_flag);
            let shared = Arc::clone(&self.shared);
            let alias = self.alias.clone();
            let fp = self.fingerprint.clone();
            std::thread::spawn(move || run_http_receiver(stop, shared, alias, fp));
        } else {
            self.stop_flag.store(true, Ordering::Release);
            self.socket = None;
            self.peers.clear();
            self.last_announce = None;
            if let Ok(mut g) = self.shared.lock() {
                g.progress = None;
                g.label.clear();
            }
        }
    }

    pub fn poll(&mut self) {
        if !self.active {
            return;
        }
        if self
            .last_announce
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(5))
        {
            self.announce_now();
        }
        let Some(sock) = self.socket.as_ref() else {
            return;
        };
        let mut buf = [0u8; 2048];
        for _ in 0..8 {
            let Ok((n, addr)) = sock.recv_from(&mut buf) else {
                break;
            };
            if let Ok(ann) = serde_json::from_slice::<Announcement>(&buf[..n]) {
                if ann.fingerprint == self.fingerprint {
                    continue;
                }
                let ip = match addr.ip() {
                    std::net::IpAddr::V4(v4) => v4,
                    std::net::IpAddr::V6(_) => continue,
                };
                let label = format!("{} ({})", ann.alias, ann.device_model);
                let port = if ann.port > 0 { ann.port } else { LOCALSEND_PORT };
                if let Some(existing) = self.peers.iter_mut().find(|p| p.label == label) {
                    existing.ip = ip;
                    existing.port = port;
                    existing.seen = Instant::now();
                } else {
                    self.peers.push(LocalSendPeer {
                        label,
                        ip,
                        port,
                        seen: Instant::now(),
                    });
                }
            }
        }
        self.peers
            .retain(|p| p.seen.elapsed() < Duration::from_secs(30));
    }

    fn announce_now(&mut self) {
        self.last_announce = Some(Instant::now());
        let Some(sock) = self.socket.as_ref() else {
            return;
        };
        let msg = Announcement {
            alias: self.alias.clone(),
            version: "2.0".to_string(),
            device_model: "Windows".to_string(),
            device_type: "desktop".to_string(),
            fingerprint: self.fingerprint.clone(),
            port: LOCALSEND_PORT,
            protocol: "http".to_string(),
            announce: true,
        };
        if let Ok(bytes) = serde_json::to_vec(&msg) {
            let dest = SocketAddrV4::new(LOCALSEND_MULTICAST, LOCALSEND_PORT);
            let _ = sock.send_to(&bytes, dest);
        }
    }

    pub fn open_file(path: &Path) {
        let mut wide: Vec<u16> = path.to_string_lossy().encode_utf16().collect();
        wide.push(0);
        unsafe {
            ShellExecuteW(
                HWND::default(),
                w!("open"),
                PCWSTR(wide.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}

fn run_http_receiver(
    stop: Arc<AtomicBool>,
    shared: Arc<Mutex<SharedTransfer>>,
    alias: String,
    fingerprint: String,
) {
    let Ok(listener) = TcpListener::bind(("0.0.0.0", LOCALSEND_PORT)) else {
        return;
    };
    let _ = listener.set_nonblocking(true);
    let mut pending_names: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();

    while !stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                handle_http_client(&mut stream, &shared, &alias, &fingerprint, &mut pending_names);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(80));
            }
            Err(_) => break,
        }
    }
}

fn handle_http_client(
    stream: &mut TcpStream,
    shared: &Arc<Mutex<SharedTransfer>>,
    alias: &str,
    fingerprint: &str,
    pending_names: &mut std::collections::HashMap<String, String>,
) {
    let mut header_buf = Vec::with_capacity(4096);
    let mut byte = [0u8; 1];
    while header_buf.len() < 16384 {
        match stream.read(&mut byte) {
            Ok(1) => {
                header_buf.push(byte[0]);
                if header_buf.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            _ => return,
        }
    }
    let header_str = String::from_utf8_lossy(&header_buf);
    let first_line = header_str.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path_and_q = parts.next().unwrap_or("");

    let content_len: usize = header_str
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            if k.eq_ignore_ascii_case("content-length") {
                v.trim().parse().ok()
            } else {
                None
            }
        })
        .unwrap_or(0);

    if method == "GET" && path_and_q.starts_with("/api/localsend/v2/info") {
        let body = format!(
            r#"{{"alias":"{alias}","version":"2.0","deviceModel":"Windows","deviceType":"desktop","fingerprint":"{fingerprint}","download":false}}"#
        );
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    if method == "POST" && path_and_q.starts_with("/api/localsend/v2/prepare-upload") {
        let mut body = vec![0u8; content_len.min(256 * 1024)];
        if stream.read_exact(&mut body).is_ok() {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&body) {
                let mut files_map = serde_json::Map::new();
                if let Some(files) = v.get("files").and_then(|f| f.as_object()) {
                    for (fid, meta) in files {
                        let fname = meta
                            .get("fileName")
                            .and_then(|s| s.as_str())
                            .unwrap_or("received.bin")
                            .to_string();
                        pending_names.insert(fid.clone(), fname);
                        files_map.insert(
                            fid.clone(),
                            serde_json::Value::String(format!("tok-{fid}")),
                        );
                    }
                }
                let resp_json = serde_json::json!({
                    "sessionId": "glint-session",
                    "files": files_map
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    resp_json.len(),
                    resp_json
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        }
        return;
    }

    if method == "POST" && path_and_q.starts_with("/api/localsend/v2/upload") {
        let file_id = query_param(path_and_q, "fileId").unwrap_or_else(|| "file".to_string());
        let raw_name = pending_names
            .remove(&file_id)
            .unwrap_or_else(|| format!("{file_id}.bin"));
        let safe_name: String = raw_name
            .chars()
            .filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
            .collect();
        let save_dir = downloads_glint_dir();
        let _ = std::fs::create_dir_all(&save_dir);
        let dest = save_dir.join(if safe_name.is_empty() {
            "received.bin"
        } else {
            &safe_name
        });

        if let Ok(mut out_file) = std::fs::File::create(&dest) {
            let mut remaining = content_len;
            let mut buf = [0u8; 32 * 1024];
            let mut received = 0usize;
            while remaining > 0 {
                let to_read = remaining.min(buf.len());
                match stream.read(&mut buf[..to_read]) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let _ = out_file.write_all(&buf[..n]);
                        remaining -= n;
                        received += n;
                        if let Ok(mut g) = shared.lock() {
                            g.progress = Some(
                                (received as f32 / content_len.max(1) as f32).clamp(0.0, 1.0),
                            );
                            g.label = format!("接收 {}", safe_name);
                        }
                    }
                }
            }
            if let Ok(mut g) = shared.lock() {
                g.progress = None;
                g.label.clear();
                g.received_files.push(StagedFile {
                    name: safe_name,
                    path: dest,
                    size_bytes: received as u64,
                });
            }
        }
        let resp = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(resp.as_bytes());
    }
}

fn query_param(path_and_q: &str, key: &str) -> Option<String> {
    let q = path_and_q.split_once('?')?.1;
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(v.to_string());
            }
        }
    }
    None
}

fn downloads_glint_dir() -> PathBuf {
    if let Ok(home) = std::env::var("USERPROFILE") {
        PathBuf::from(home).join("Downloads").join("Glint")
    } else {
        PathBuf::from("GlintDownloads")
    }
}

/// Sends a staged file to a discovered LocalSend v2 peer via plain HTTP (`prepare-upload` -> `upload`).
fn send_file_http_v2(
    peer: &LocalSendPeer,
    path: &Path,
    alias: &str,
    fingerprint: &str,
    shared: &Arc<Mutex<SharedTransfer>>,
) {
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };
    let fname = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file.bin".to_string());
    let addr = SocketAddrV4::new(peer.ip, peer.port);
    if let Ok(mut g) = shared.lock() {
        g.progress = Some(0.05);
        g.label = format!("连接 {}", peer.label);
    }

    // 1. POST /api/localsend/v2/prepare-upload
    let prep_body = serde_json::json!({
        "info": {
            "alias": alias,
            "version": "2.0",
            "deviceModel": "Windows",
            "deviceType": "desktop",
            "fingerprint": fingerprint,
            "port": LOCALSEND_PORT,
            "protocol": "http"
        },
        "files": {
            "f1": {
                "id": "f1",
                "fileName": fname,
                "size": bytes.len(),
                "fileType": "application/octet-stream"
            }
        }
    })
    .to_string();

    let Ok(mut stream) = TcpStream::connect_timeout(&addr.into(), Duration::from_secs(4)) else {
        if let Ok(mut g) = shared.lock() {
            g.progress = None;
            g.label.clear();
        }
        return;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let req = format!(
        "POST /api/localsend/v2/prepare-upload HTTP/1.1\r\nHost: {}:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        peer.ip, peer.port, prep_body.len(), prep_body
    );
    if stream.write_all(req.as_bytes()).is_err() {
        if let Ok(mut g) = shared.lock() {
            g.progress = None;
            g.label.clear();
        }
        return;
    }
    let mut resp_raw = Vec::new();
    let _ = stream.read_to_end(&mut resp_raw);
    let resp_str = String::from_utf8_lossy(&resp_raw);
    let Some((_, body_json)) = resp_str.split_once("\r\n\r\n") else {
        if let Ok(mut g) = shared.lock() {
            g.progress = None;
            g.label.clear();
        }
        return;
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body_json) else {
        if let Ok(mut g) = shared.lock() {
            g.progress = None;
            g.label.clear();
        }
        return;
    };
    let Some(session_id) = v.get("sessionId").and_then(|s| s.as_str()) else {
        if let Ok(mut g) = shared.lock() {
            g.progress = None;
            g.label.clear();
        }
        return;
    };
    let Some(token) = v
        .get("files")
        .and_then(|f| f.get("f1"))
        .and_then(|t| t.as_str())
    else {
        if let Ok(mut g) = shared.lock() {
            g.progress = None;
            g.label.clear();
        }
        return;
    };

    // 2. POST /api/localsend/v2/upload?sessionId=...&fileId=f1&token=...
    if let Ok(mut up) = TcpStream::connect_timeout(&addr.into(), Duration::from_secs(4)) {
        let _ = up.set_write_timeout(Some(Duration::from_secs(30)));
        let hdr = format!(
            "POST /api/localsend/v2/upload?sessionId={session_id}&fileId=f1&token={token} HTTP/1.1\r\nHost: {}:{}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            peer.ip, peer.port, bytes.len()
        );
        if up.write_all(hdr.as_bytes()).is_ok() {
            let chunk_sz = 32768usize;
            let mut sent = 0usize;
            for chunk in bytes.chunks(chunk_sz) {
                if up.write_all(chunk).is_err() {
                    break;
                }
                sent += chunk.len();
                if let Ok(mut g) = shared.lock() {
                    g.progress = Some((sent as f32 / bytes.len().max(1) as f32).clamp(0.05, 1.0));
                    g.label = format!("发送 {fname}");
                }
            }
        }
    }
    if let Ok(mut g) = shared.lock() {
        g.progress = None;
        g.label.clear();
    }
}
