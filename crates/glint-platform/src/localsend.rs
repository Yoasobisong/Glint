use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream, UdpSocket};
use std::os::windows::io::AsRawSocket;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use glint_core::{
    ActiveTransferSnapshot, IncomingTransferOffer, LocalSendPeerInfo, StagedFile, TransferPhase,
};
use schannel::cert_context::{CertContext, HashAlgorithm};
use schannel::cert_store::PfxImportOptions;
use schannel::schannel_cred::{Direction, SchannelCred};
use schannel::tls_stream;
use serde_json::{Map, Value, json};
use windows::Win32::Foundation::{HWND, LocalFree, SYSTEMTIME};
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_INCLUDE_PREFIX, GAA_FLAG_SKIP_ANYCAST,
    GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
    IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::Networking::WinSock::{
    AF_INET, FD_SET, FIONBIO, IN_ADDR, IN_ADDR_0, IP_MULTICAST_IF, IP_MULTICAST_TTL,
    IP_UNICAST_IF, IPPROTO_IP, IPPROTO_TCP, SO_ERROR, SO_REUSEADDR, SOCK_STREAM, SOCKADDR_IN,
    SOCKET, SOL_SOCKET, TIMEVAL, bind as ws_bind, closesocket, connect as ws_connect, getsockopt,
    ioctlsocket, select, setsockopt, socket as ws_socket,
};
use windows::Win32::Security::Cryptography::{
    ALG_ID, AT_KEYEXCHANGE, BCRYPT_SHA256_ALGORITHM, BCryptHash, CERT_CREATE_SELFSIGN_FLAGS,
    CERT_OPEN_STORE_FLAGS, CERT_STORE_ADD_REPLACE_EXISTING, CERT_STORE_PROV_MEMORY,
    CERT_X500_NAME_STR, CRYPT_ALGORITHM_IDENTIFIER, CRYPT_DELETEKEYSET, CRYPT_EXPORTABLE,
    CRYPT_INTEGER_BLOB, CRYPT_KEY_FLAGS, CRYPT_KEY_PROV_INFO, CRYPT_NEWKEYSET, CRYPT_SILENT,
    CRYPTPROTECT_UI_FORBIDDEN, CertAddCertificateContextToStore, CertCloseStore,
    CertCreateSelfSignCertificate, CertFreeCertificateContext, CertOpenStore, CertStrToNameW,
    CryptAcquireContextW, CryptDestroyKey, CryptGenKey, CryptProtectData, CryptReleaseContext,
    CryptUnprotectData, EXPORT_PRIVATE_KEYS, HCRYPTPROV_OR_NCRYPT_KEY_HANDLE,
    PFXExportCertStoreEx, PROV_RSA_AES, REPORT_NO_PRIVATE_KEY,
    REPORT_NOT_ABLE_TO_EXPORT_PRIVATE_KEY, X509_ASN_ENCODING,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, PWSTR, w};

pub const LOCALSEND_PORT: u16 = 53317;
pub const LOCALSEND_MULTICAST: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 167);
pub const LOCALSEND_VERSION: &str = "2.1";
const API_PREFIX: &str = "/api/localsend/v2/";
const MAX_FILES: usize = 2000;
const MAX_JSON: usize = 4 * 1024 * 1024;
const IDLE_TIMEOUT_MS: u64 = 30_000;
const END_LINGER_SEC: f32 = 2.6;

/// One item to send via LocalSend: either a file on disk or in-memory bytes (text message / PNG).
#[derive(Debug, Clone)]
pub struct LocalSendItem {
    pub id: String,
    pub file_name: String,
    pub size: u64,
    pub file_type: String,
    pub preview: Option<String>,
    pub path: Option<PathBuf>,
    pub bytes: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
struct PeerRecord {
    info: LocalSendPeerInfo,
    ip_v4: Ipv4Addr,
    seen: Instant,
}

#[derive(Debug, Clone)]
struct SelfIdentity {
    alias: String,
    fingerprint: String,
    port: u16,
    https: bool,
    device_model: String,
}

impl SelfIdentity {
    fn to_info_json(&self, announce: Option<bool>) -> Value {
        let mut obj = Map::new();
        obj.insert("alias".into(), json!(self.alias));
        obj.insert("version".into(), json!(LOCALSEND_VERSION));
        obj.insert("deviceModel".into(), json!(self.device_model));
        obj.insert("deviceType".into(), json!("desktop"));
        obj.insert("fingerprint".into(), json!(self.fingerprint));
        obj.insert("port".into(), json!(self.port));
        obj.insert(
            "protocol".into(),
            json!(if self.https { "https" } else { "http" }),
        );
        obj.insert("download".into(), json!(false));
        if let Some(a) = announce {
            obj.insert("announce".into(), json!(a));
        }
        Value::Object(obj)
    }
}

#[derive(Debug, Clone)]
struct IncomingFileSpec {
    id: String,
    file_name: String,
    size: u64,
    file_type: String,
    sha256: Option<String>,
    preview: Option<String>,
}

struct IncomingSlot {
    spec: IncomingFileSpec,
    token: String,
    path: PathBuf,
    top: PathBuf,
    state: u8, // 0 waiting, 1 arriving, 2 whole
}

struct PendingOfferGate {
    decision: Mutex<Option<bool>>,
    cv: Condvar,
}

impl PendingOfferGate {
    fn new() -> Self {
        Self {
            decision: Mutex::new(None),
            cv: Condvar::new(),
        }
    }

    fn set(&self, accept: bool) {
        if let Ok(mut g) = self.decision.lock() {
            if g.is_none() {
                *g = Some(accept);
                self.cv.notify_all();
            }
        }
    }

    fn wait_timeout(&self, timeout: Duration, stop: &AtomicBool, cancelled: &AtomicBool) -> Option<bool> {
        let deadline = Instant::now() + timeout;
        let Ok(mut g) = self.decision.lock() else {
            return None;
        };
        while g.is_none() {
            if stop.load(Ordering::Acquire) || cancelled.load(Ordering::Acquire) {
                return None;
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let wait = (deadline - now).min(Duration::from_millis(120));
            let Ok((guard, _)) = self.cv.wait_timeout(g, wait) else {
                return None;
            };
            g = guard;
        }
        *g
    }
}

struct IncomingSession {
    id: String,
    remote: Ipv4Addr,
    peer_alias: String,
    peer_fingerprint: String,
    accepted: bool,
    active_uploads: usize,
    touched: Instant,
    cancelled: Arc<AtomicBool>,
    gate: Arc<PendingOfferGate>,
    slots: HashMap<String, IncomingSlot>,
    batch_folder: Option<PathBuf>,
    total_bytes: u64,
    done_bytes: Arc<AtomicI64>,
}

struct OutgoingControl {
    cancel: Arc<AtomicBool>,
    session_id: Mutex<Option<String>>,
    stopped_by_peer: AtomicBool,
    stopped_here: AtomicBool,
}

#[derive(Default)]
struct SharedState {
    self_id: Option<SelfIdentity>,
    save_folder: String,
    peers: HashMap<String, PeerRecord>,
    search_started: Option<Instant>,
    searching: bool,
    error: String,
    active_transfer: Option<ActiveTransferSnapshot>,
    transfer_ended_at: Option<Instant>,
    incoming_offer: Option<IncomingTransferOffer>,
    incoming_session: Option<IncomingSession>,
    last_refused: Option<(Ipv4Addr, Instant)>,
    outgoing: Option<Arc<OutgoingControl>>,
    received_files: Vec<StagedFile>,
    received_texts: Vec<(String, String)>, // (text, from_alias)
}

/// Complete native Windows LocalSend v2.1 service faithfully ported from BrimDeck:
/// - DPAPI-persisted self-signed X.509 certificate + SHA-256 fingerprint
/// - Multi-NIC `SO_REUSEADDR` UDP multicast discovery (`224.0.0.167:53317`) + HTTP/S `/register`
/// - Dual-mode HTTPS (Schannel TLS 1.2/1.3) + plain HTTP auto-detecting server (`53317..=53319`)
/// - Full client upload with SHA-256 certificate pinning, streaming progress, cancel, folders & text messages
/// - Zero threads & zero sockets while turned OFF.
pub struct LocalSendDiscovery {
    active: bool,
    stop: Arc<AtomicBool>,
    shared: Arc<Mutex<SharedState>>,
    cert_pfx: Option<Vec<u8>>,
    cert_fingerprint: String,
    cert_path: PathBuf,
    custom_name: String,
    save_folder: String,
    machine_name: String,
    last_periodic_announce: Option<Instant>,
}

impl Default for LocalSendDiscovery {
    fn default() -> Self {
        let machine_name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Glint-PC".to_string());
        let cert_path = glint_core::GlintConfig::default_path()
            .parent()
            .map(|p| p.join("localsend.pfx"))
            .unwrap_or_else(|| PathBuf::from("localsend.pfx"));
        Self {
            active: false,
            stop: Arc::new(AtomicBool::new(true)),
            shared: Arc::new(Mutex::new(SharedState::default())),
            cert_pfx: None,
            cert_fingerprint: String::new(),
            cert_path,
            custom_name: String::new(),
            save_folder: String::new(),
            machine_name,
            last_periodic_announce: None,
        }
    }
}

impl Drop for LocalSendDiscovery {
    fn drop(&mut self) {
        self.set_active(false);
    }
}

impl LocalSendDiscovery {
    pub fn configure(&mut self, custom_name: &str, save_folder: &str) {
        let clean_name = clean_alias_choice(custom_name);
        let name_changed = clean_name != self.custom_name;
        self.custom_name = clean_name;
        self.save_folder = save_folder.trim().to_string();
        let new_alias = self.alias();
        if let Ok(mut g) = self.shared.lock() {
            g.save_folder = self.save_folder.clone();
            if let Some(id) = g.self_id.as_mut() {
                id.alias = new_alias;
            }
        }
        if name_changed && self.active {
            self.find_peers();
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn is_searching(&self) -> bool {
        self.shared.lock().map(|g| g.searching).unwrap_or(false)
    }

    pub fn alias(&self) -> String {
        resolve_alias(&self.custom_name, &self.machine_name)
    }

    pub fn port(&self) -> u16 {
        self.shared
            .lock()
            .ok()
            .and_then(|g| g.self_id.as_ref().map(|s| s.port))
            .unwrap_or(LOCALSEND_PORT)
    }

    pub fn error(&self) -> String {
        self.shared
            .lock()
            .map(|g| g.error.clone())
            .unwrap_or_default()
    }

    pub fn save_dir(&self) -> PathBuf {
        resolve_save_folder(&self.save_folder)
    }

    pub fn peers(&self) -> Vec<LocalSendPeerInfo> {
        let Ok(g) = self.shared.lock() else {
            return Vec::new();
        };
        let mut list: Vec<LocalSendPeerInfo> = g.peers.values().map(|r| r.info.clone()).collect();
        list.sort_by(|a, b| a.alias.to_lowercase().cmp(&b.alias.to_lowercase()));
        list
    }

    pub fn active_transfer(&self) -> Option<ActiveTransferSnapshot> {
        self.shared
            .lock()
            .ok()
            .and_then(|g| g.active_transfer.clone())
    }

    pub fn incoming_offer(&self) -> Option<IncomingTransferOffer> {
        self.shared
            .lock()
            .ok()
            .and_then(|g| g.incoming_offer.clone())
    }

    pub fn take_received_files(&self) -> Vec<StagedFile> {
        self.shared
            .lock()
            .map(|mut g| std::mem::take(&mut g.received_files))
            .unwrap_or_default()
    }

    pub fn take_received_texts(&self) -> Vec<(String, String)> {
        self.shared
            .lock()
            .map(|mut g| std::mem::take(&mut g.received_texts))
            .unwrap_or_default()
    }

    pub fn transfer_status(&self) -> (Option<f32>, String) {
        let Ok(g) = self.shared.lock() else {
            return (None, String::new());
        };
        if let Some(tr) = g.active_transfer.as_ref() {
            if matches!(tr.phase, TransferPhase::Waiting | TransferPhase::Running) {
                return (Some(tr.fraction), tr.label.clone());
            }
        }
        (None, String::new())
    }

    pub fn set_active(&mut self, enable: bool) {
        if self.active == enable {
            return;
        }
        if !enable {
            self.active = false;
            self.stop.store(true, Ordering::Release);
            self.last_periodic_announce = None;
            if let Ok(mut g) = self.shared.lock() {
                if let Some(sess) = g.incoming_session.as_ref() {
                    sess.cancelled.store(true, Ordering::Release);
                    sess.gate.set(false);
                }
                if let Some(out) = g.outgoing.as_ref() {
                    out.stopped_here.store(true, Ordering::Release);
                    out.cancel.store(true, Ordering::Release);
                }
                g.peers.clear();
                g.searching = false;
                g.search_started = None;
                g.error.clear();
                g.incoming_offer = None;
                g.incoming_session = None;
                g.outgoing = None;
                g.active_transfer = None;
                g.transfer_ended_at = None;
                g.self_id = None;
            }
            return;
        }

        // Load or create self-signed X.509 certificate (DPAPI protected, BrimDeck parity)
        if self.cert_pfx.is_none() {
            match load_or_create_cert(&self.cert_path) {
                Ok((pfx, fp)) => {
                    self.cert_pfx = Some(pfx);
                    self.cert_fingerprint = fp;
                }
                Err(_) => {
                    // Fallback to HTTP-only identity if CryptoAPI is unavailable
                    let fallback_fp = sha256_hex(
                        format!("glint-{}-{}", self.machine_name, now_millis()).as_bytes(),
                    );
                    self.cert_pfx = None;
                    self.cert_fingerprint = fallback_fp;
                }
            }
        }

        // Bind TCP listener on 53317, falling back to 53318/53319 when official LocalSend holds 53317
        let mut bound_listener = None;
        let mut bound_port = LOCALSEND_PORT;
        for port in [LOCALSEND_PORT, LOCALSEND_PORT + 1, LOCALSEND_PORT + 2] {
            if let Ok(listener) = TcpListener::bind(("0.0.0.0", port)) {
                let _ = listener.set_nonblocking(true);
                bound_port = port;
                bound_listener = Some(listener);
                break;
            }
        }
        let Some(listener) = bound_listener else {
            if let Ok(mut g) = self.shared.lock() {
                g.error = "端口 53317 被占用，无法接收。请先退出 LocalSend。".to_string();
            }
            return;
        };

        let https = self.cert_pfx.is_some();
        let self_id = SelfIdentity {
            alias: self.alias(),
            fingerprint: self.cert_fingerprint.clone(),
            port: bound_port,
            https,
            device_model: "Windows".to_string(),
        };

        self.stop = Arc::new(AtomicBool::new(false));
        self.active = true;
        if let Ok(mut g) = self.shared.lock() {
            g.self_id = Some(self_id.clone());
            g.save_folder = self.save_folder.clone();
            g.error.clear();
            g.peers.clear();
            g.incoming_offer = None;
            g.active_transfer = None;
        }

        // Spawn TCP server thread (handles both HTTPS TLS 1.2/1.3 & plain HTTP automatically)
        let stop_tcp = Arc::clone(&self.stop);
        let shared_tcp = Arc::clone(&self.shared);
        let pfx_tcp = self.cert_pfx.clone();
        std::thread::Builder::new()
            .name("glint-localsend-tcp".into())
            .spawn(move || run_tcp_server(listener, stop_tcp, shared_tcp, pfx_tcp))
            .ok();

        // Spawn UDP multicast listener thread on port 53317 with SO_REUSEADDR
        let stop_udp = Arc::clone(&self.stop);
        let shared_udp = Arc::clone(&self.shared);
        let pfx_udp = self.cert_pfx.clone();
        std::thread::Builder::new()
            .name("glint-localsend-udp".into())
            .spawn(move || run_udp_discovery(stop_udp, shared_udp, pfx_udp))
            .ok();

        self.find_peers();
    }

    /// Triggers BrimDeck-style 3-burst multicast announcement `[0ms, 400ms, 1500ms]` across all local NICs.
    pub fn find_peers(&mut self) {
        if !self.active {
            return;
        }
        self.last_periodic_announce = Some(Instant::now());
        let self_id = {
            let Ok(mut g) = self.shared.lock() else {
                return;
            };
            g.search_started = Some(Instant::now());
            g.searching = true;
            g.self_id.clone()
        };
        let Some(id) = self_id else {
            return;
        };
        let stop = Arc::clone(&self.stop);
        std::thread::spawn(move || {
            let bytes = id.to_info_json(Some(true)).to_string().into_bytes();
            for delay in [0u64, 400, 1500] {
                if delay > 0 {
                    sleep_interruptible(Duration::from_millis(delay), &stop);
                }
                if stop.load(Ordering::Acquire) {
                    return;
                }
                send_multicast_all_nics(&bytes);
            }
        });
    }

    pub fn poll(&mut self) {
        if !self.active {
            return;
        }
        // Periodic background announce every 12s so newly opened phones discover us quickly
        if self
            .last_periodic_announce
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(12))
        {
            self.last_periodic_announce = Some(Instant::now());
            if let Ok(g) = self.shared.lock() {
                if let Some(id) = g.self_id.clone() {
                    std::thread::spawn(move || {
                        let bytes = id.to_info_json(Some(true)).to_string().into_bytes();
                        send_multicast_all_nics(&bytes);
                    });
                }
            }
        }

        let Ok(mut g) = self.shared.lock() else {
            return;
        };
        // Finish search window after 3s (matching BrimDeck `LocalSendService._search`)
        if let Some(started) = g.search_started {
            if started.elapsed() >= Duration::from_secs(3) {
                g.searching = false;
                g.search_started = None;
            }
        }
        // Drop stale peers not seen for 45s (unless currently transferring with them)
        let active_fp = g
            .active_transfer
            .as_ref()
            .map(|t| t.peer_fingerprint.to_ascii_lowercase());
        g.peers.retain(|fp, p| {
            p.seen.elapsed() < Duration::from_secs(45) || active_fp.as_deref() == Some(fp.as_str())
        });

        // Clear ended transfer badge after linger duration
        if let Some(ended) = g.transfer_ended_at {
            if ended.elapsed() >= Duration::from_secs_f32(END_LINGER_SEC) {
                g.active_transfer = None;
                g.transfer_ended_at = None;
            }
        }

        // Expire idle incoming sessions (> 30s without upload activity)
        let timed_out = g.incoming_session.as_ref().is_some_and(|s| {
            s.accepted && s.active_uploads == 0 && s.touched.elapsed().as_millis() as u64 > IDLE_TIMEOUT_MS
        });
        if timed_out {
            if let Some(sess) = g.incoming_session.take() {
                sess.cancelled.store(true, Ordering::Release);
                finalize_incoming_locked(&mut g, sess, false, "传输中断");
            }
        }
    }

    pub fn accept_incoming(&self) {
        if let Ok(mut g) = self.shared.lock() {
            if let Some(sess) = g.incoming_session.as_ref() {
                sess.gate.set(true);
            }
            g.incoming_offer = None;
        }
    }

    pub fn refuse_incoming(&self) {
        if let Ok(mut g) = self.shared.lock() {
            if let Some(sess) = g.incoming_session.as_ref() {
                sess.gate.set(false);
            }
            g.incoming_offer = None;
        }
    }

    pub fn cancel_transfer(&self) {
        if let Ok(mut g) = self.shared.lock() {
            if let Some(out) = g.outgoing.as_ref() {
                out.stopped_here.store(true, Ordering::Release);
                out.cancel.store(true, Ordering::Release);
            }
            if let Some(sess) = g.incoming_session.as_ref() {
                sess.cancelled.store(true, Ordering::Release);
                sess.gate.set(false);
            }
            g.incoming_offer = None;
        }
    }

    /// Sends one or more files/folders or clipboard items to the specified discovered peer.
    pub fn send_items_to_peer(&self, peer_fingerprint: &str, items: Vec<LocalSendItem>) -> Result<(), &'static str> {
        if !self.active {
            return Err("LocalSend 未开启");
        }
        if items.is_empty() {
            return Err("没有可发送的内容");
        }
        let (peer, self_id, ctrl) = {
            let Ok(mut g) = self.shared.lock() else {
                return Err("内部状态忙");
            };
            if g.outgoing.is_some()
                || g.incoming_session.is_some()
                || g.active_transfer
                    .as_ref()
                    .is_some_and(|t| matches!(t.phase, TransferPhase::Waiting | TransferPhase::Running))
            {
                return Err("一次只能进行一个传输");
            }
            let key = peer_fingerprint.to_ascii_lowercase();
            let Some(peer) = g.peers.get(&key).cloned() else {
                return Err("找不到目标设备");
            };
            let Some(self_id) = g.self_id.clone() else {
                return Err("LocalSend 未就绪");
            };
            let label = describe_items(&items);
            let ctrl = Arc::new(OutgoingControl {
                cancel: Arc::new(AtomicBool::new(false)),
                session_id: Mutex::new(None),
                stopped_by_peer: AtomicBool::new(false),
                stopped_here: AtomicBool::new(false),
            });
            g.outgoing = Some(Arc::clone(&ctrl));
            g.transfer_ended_at = None;
            g.active_transfer = Some(ActiveTransferSnapshot {
                peer_fingerprint: peer.info.fingerprint.clone(),
                peer_alias: peer.info.alias.clone(),
                incoming: false,
                phase: TransferPhase::Waiting,
                fraction: 0.0,
                label,
                outcome: "等待接受".to_string(),
            });
            (peer, self_id, ctrl)
        };

        let shared = Arc::clone(&self.shared);
        let pfx = self.cert_pfx.clone();
        std::thread::Builder::new()
            .name("glint-localsend-send".into())
            .spawn(move || run_send_worker(peer, self_id, pfx, items, ctrl, shared))
            .ok();
        Ok(())
    }

    pub fn send_file_to_first_peer(&self, path: PathBuf) -> bool {
        let Some(first) = self.peers().into_iter().next() else {
            return false;
        };
        let items = build_file_items(&[path]);
        self.send_items_to_peer(&first.fingerprint, items).is_ok()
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

    pub fn reveal_in_explorer(path: &Path) {
        let arg = format!("/select,\"{}\"", path.display());
        let mut wide: Vec<u16> = arg.encode_utf16().collect();
        wide.push(0);
        unsafe {
            ShellExecuteW(
                HWND::default(),
                w!("open"),
                w!("explorer.exe"),
                PCWSTR(wide.as_ptr()),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}

/// Builds LocalSend upload items from files & directories (recursive `folder/sub/file`, BrimDeck parity).
pub fn build_file_items(paths: &[PathBuf]) -> Vec<LocalSendItem> {
    let mut items = Vec::new();
    for path in paths {
        if items.len() >= MAX_FILES {
            break;
        }
        if path.is_file() {
            if let Ok(meta) = fs::metadata(path) {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "file.bin".into());
                items.push(LocalSendItem {
                    id: new_uid(),
                    file_type: mime_for_name(&name).to_string(),
                    file_name: name,
                    size: meta.len(),
                    preview: None,
                    path: Some(path.clone()),
                    bytes: None,
                });
            }
        } else if path.is_dir() {
            let top = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "folder".into());
            collect_dir_items(path, path, &top, &mut items);
        }
    }
    items
}

fn collect_dir_items(root: &Path, dir: &Path, top: &str, out: &mut Vec<LocalSendItem>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        if out.len() >= MAX_FILES {
            break;
        }
        let p = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            collect_dir_items(root, &p, top, out);
        } else if ft.is_file() {
            if let Ok(meta) = entry.metadata() {
                if let Ok(rel) = p.strip_prefix(root) {
                    let rel_str = rel.to_string_lossy().replace('\\', "/");
                    let name = format!("{top}/{rel_str}");
                    out.push(LocalSendItem {
                        id: new_uid(),
                        file_type: mime_for_name(&name).to_string(),
                        file_name: name,
                        size: meta.len(),
                        preview: None,
                        path: Some(p),
                        bytes: None,
                    });
                }
            }
        }
    }
}

/// Builds LocalSend items for clipboard entries (single text <= 256 KB as message `preview`;
/// multi-text as `.txt` files; images as `.png` bytes — BrimDeck `ClipItems` parity).
pub fn build_clip_items(clips: &[(String, Option<Vec<u8>>)]) -> Vec<LocalSendItem> {
    let mut items = Vec::new();
    if clips.len() == 1 && clips[0].1.is_none() {
        let text = &clips[0].0;
        let bytes = text.as_bytes().to_vec();
        let is_msg = bytes.len() <= 256 * 1024;
        let id = new_uid();
        items.push(LocalSendItem {
            file_name: if is_msg {
                format!("{id}.txt")
            } else {
                "文字.txt".to_string()
            },
            size: bytes.len() as u64,
            file_type: "text/plain".to_string(),
            preview: is_msg.then(|| text.clone()),
            id,
            path: None,
            bytes: Some(bytes),
        });
        return items;
    }
    let stamp = local_stamp_compact();
    for (i, (text, png)) in clips.iter().enumerate() {
        let suffix = if i == 0 {
            String::new()
        } else {
            format!(" ({})", i + 1)
        };
        if let Some(png_bytes) = png {
            items.push(LocalSendItem {
                id: new_uid(),
                file_name: format!("图片 {stamp}{suffix}.png"),
                size: png_bytes.len() as u64,
                file_type: "image/png".to_string(),
                preview: None,
                path: None,
                bytes: Some(png_bytes.clone()),
            });
        } else if !text.is_empty() {
            let bytes = text.as_bytes().to_vec();
            items.push(LocalSendItem {
                id: new_uid(),
                file_name: format!("文字 {stamp}{suffix}.txt"),
                size: bytes.len() as u64,
                file_type: "text/plain".to_string(),
                preview: None,
                path: None,
                bytes: Some(bytes),
            });
        }
    }
    items
}

// ============================================================================
// UDP Multicast Discovery (224.0.0.167:53317, SO_REUSEADDR, Multi-NIC)
// ============================================================================

fn run_udp_discovery(
    stop: Arc<AtomicBool>,
    shared: Arc<Mutex<SharedState>>,
    pfx: Option<Vec<u8>>,
) {
    let Some(sock) = bind_reusable_udp(LOCALSEND_PORT) else {
        if let Ok(mut g) = shared.lock() {
            if g.error.is_empty() {
                g.error = "无法加入局域网发现（端口 53317 被占用）。".to_string();
            }
        }
        return;
    };
    let mut joined: HashSet<Ipv4Addr> = HashSet::new();
    join_multicast_all_nics(&sock, &mut joined);

    let mut answered: HashMap<Ipv4Addr, Instant> = HashMap::new();
    let mut last_rejoin = Instant::now();
    let mut buf = [0u8; 8192];

    while !stop.load(Ordering::Acquire) {
        if last_rejoin.elapsed() >= Duration::from_secs(10) {
            last_rejoin = Instant::now();
            join_multicast_all_nics(&sock, &mut joined);
        }
        match sock.recv_from(&mut buf) {
            Ok((n, SocketAddr::V4(from))) => {
                let ip = *from.ip();
                if !is_local_ipv4(ip) {
                    continue;
                }
                let Ok(val) = serde_json::from_slice::<Value>(&buf[..n]) else {
                    continue;
                };
                let self_id = shared.lock().ok().and_then(|g| g.self_id.clone());
                let Some(self_id) = self_id else {
                    continue;
                };
                let Some(peer) = parse_peer(&val, ip, None, None) else {
                    continue;
                };
                if peer.fingerprint.eq_ignore_ascii_case(&self_id.fingerprint) {
                    continue;
                }
                record_peer(&shared, peer.clone(), ip);

                let asks = val
                    .get("announce")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                    || val
                        .get("announcement")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                if !asks {
                    continue;
                }
                if answered
                    .get(&ip)
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(2500))
                {
                    continue;
                }
                if answered.len() > 256 {
                    answered.clear();
                }
                answered.insert(ip, Instant::now());

                // Reply via POST /api/localsend/v2/register (with multicast fallback)
                let shared_c = Arc::clone(&shared);
                let pfx_c = pfx.clone();
                std::thread::spawn(move || {
                    if let Some(updated) = register_with_peer(&peer, ip, &self_id, pfx_c.as_deref()) {
                        record_peer(&shared_c, updated, ip);
                    } else {
                        let reply = self_id.to_info_json(Some(false)).to_string().into_bytes();
                        send_multicast_all_nics(&reply);
                    }
                });
            }
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                std::thread::sleep(Duration::from_millis(60));
            }
            Err(_) => {
                std::thread::sleep(Duration::from_millis(80));
            }
        }
    }
}

fn bind_reusable_udp(port: u16) -> Option<UdpSocket> {
    use windows::Win32::Networking::WinSock::{
        IPPROTO_UDP, SOCK_DGRAM, bind, closesocket, socket,
    };
    unsafe {
        let Ok(s) = socket(AF_INET.0 as i32, SOCK_DGRAM, IPPROTO_UDP.0) else {
            return None;
        };
        let yes: i32 = 1;
        let _ = setsockopt(
            s,
            SOL_SOCKET,
            SO_REUSEADDR,
            Some(std::slice::from_raw_parts(
                &yes as *const i32 as *const u8,
                std::mem::size_of::<i32>(),
            )),
        );
        let addr = SOCKADDR_IN {
            sin_family: AF_INET,
            sin_port: port.to_be(),
            sin_addr: windows::Win32::Networking::WinSock::IN_ADDR {
                S_un: windows::Win32::Networking::WinSock::IN_ADDR_0 { S_addr: 0 },
            },
            sin_zero: [0; 8],
        };
        if bind(
            s,
            &addr as *const SOCKADDR_IN as *const _,
            std::mem::size_of::<SOCKADDR_IN>() as i32,
        ) != 0
        {
            let _ = closesocket(s);
            return None;
        }
        use std::os::windows::io::FromRawSocket;
        let udp = UdpSocket::from_raw_socket(s.0 as u64);
        let _ = udp.set_nonblocking(true);
        Some(udp)
    }
}

fn join_multicast_all_nics(sock: &UdpSocket, joined: &mut HashSet<Ipv4Addr>) {
    let mut nics = local_lan_ipv4_addrs();
    if nics.is_empty() {
        nics.push(Ipv4Addr::UNSPECIFIED);
    }
    for ip in nics {
        if joined.contains(&ip) {
            continue;
        }
        if sock.join_multicast_v4(&LOCALSEND_MULTICAST, &ip).is_ok() {
            joined.insert(ip);
        }
    }
}

fn send_multicast_all_nics(payload: &[u8]) {
    let dest = SocketAddrV4::new(LOCALSEND_MULTICAST, LOCALSEND_PORT);
    let ifaces = local_lan_interfaces();
    let targets: Vec<(Ipv4Addr, u32)> = {
        let physical: Vec<(Ipv4Addr, u32)> = ifaces
            .iter()
            .filter(|i| !i.is_tun_or_vpn)
            .map(|i| (i.ip, i.if_index))
            .collect();
        if !physical.is_empty() {
            physical
        } else {
            vec![(Ipv4Addr::UNSPECIFIED, 0)]
        }
    };
    for (ip, if_index) in targets.into_iter().take(16) {
        if let Ok(sender) = UdpSocket::bind(SocketAddrV4::new(ip, 0)) {
            let raw = SOCKET(sender.as_raw_socket() as usize);
            unsafe {
                let ttl: u32 = 2;
                let _ = setsockopt(
                    raw,
                    IPPROTO_IP.0,
                    IP_MULTICAST_TTL,
                    Some(std::slice::from_raw_parts(
                        &ttl as *const u32 as *const u8,
                        std::mem::size_of::<u32>(),
                    )),
                );
                if ip != Ipv4Addr::UNSPECIFIED {
                    let octets = ip.octets();
                    let _ = setsockopt(raw, IPPROTO_IP.0, IP_MULTICAST_IF, Some(&octets));
                }
                if if_index > 0 {
                    // Network byte order interface index pins egress to the physical NIC,
                    // bypassing Clash/Wintun lower-metric 224.0.0.0/4 routes.
                    let idx_be = if_index.to_be_bytes();
                    let _ = setsockopt(raw, IPPROTO_IP.0, IP_UNICAST_IF, Some(&idx_be));
                }
            }
            let _ = sender.send_to(payload, dest);
        }
    }
}

#[derive(Debug, Clone)]
struct LanInterface {
    ip: Ipv4Addr,
    prefix_len: u8,
    if_index: u32,
    has_gateway: bool,
    is_tun_or_vpn: bool,
    #[allow(dead_code)]
    name: String,
}

fn is_tun_or_vpn_adapter(if_type: u32, ip: Ipv4Addr, friendly: &str, desc: &str) -> bool {
    // Fake-IP / Clash TUN RFC2544 range (198.18.0.0/15) or non-LAN adapter types (e.g. Wintun=53)
    let [a, b, _, _] = ip.octets();
    if a == 198 && (b == 18 || b == 19) {
        return true;
    }
    if !matches!(if_type, 6 | 71 | 62 | 69 | 117) {
        return true;
    }
    let hay = format!("{} {}", friendly.to_ascii_lowercase(), desc.to_ascii_lowercase());
    const NEEDLES: &[&str] = &[
        "wintun",
        "meta tunnel",
        "clash",
        "mihomo",
        "sing-box",
        "singbox",
        "wireguard",
        "openvpn",
        "tap-windows",
        "tailscale",
        "zerotier",
        "vethernet",
        "hyper-v",
        "vmware",
        "virtualbox",
        "radmin",
        "bluetooth",
        "loopback",
        "pseudo",
        "vpn",
        "tun adapter",
        "tunnel",
    ];
    if NEEDLES.iter().any(|k| hay.contains(k)) {
        return true;
    }
    // Exact token check for short names like "meta", "tun", "utun", "wg"
    hay.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|tok| matches!(tok, "meta" | "tun" | "utun" | "tap" | "wg" | "wg0" | "mihomo"))
}

fn same_subnet(local: Ipv4Addr, peer: Ipv4Addr, prefix_len: u8) -> bool {
    if prefix_len == 0 || prefix_len > 32 {
        return false;
    }
    let mask: u32 = if prefix_len == 32 {
        u32::MAX
    } else {
        u32::MAX << (32 - prefix_len)
    };
    (u32::from(local) & mask) == (u32::from(peer) & mask)
}

/// Orders candidate LAN interfaces for reaching `peer_ip` while bypassing Clash/VPN TUN adapters:
/// 1. Physical LAN interface on the exact same subnet (longest prefix first)
/// 2. Physical LAN interface with an IPv4 default gateway (routes cross-subnet LAN via router, bypassing TUN 0.0.0.0/0!)
/// 3. Exact on-subnet virtual/VPN interface (in case peer genuinely lives on Tailscale/VMware)
/// 4. Any remaining physical LAN interface
fn candidate_lan_routes(peer_ip: Ipv4Addr, ifaces: &[LanInterface]) -> Vec<LanInterface> {
    let mut out: Vec<LanInterface> = Vec::new();
    let mut push_unique = |cand: &LanInterface| {
        if !out
            .iter()
            .any(|e| e.ip == cand.ip && e.if_index == cand.if_index)
        {
            out.push(cand.clone());
        }
    };

    // Tier 1: Physical on-subnet (longest prefix first)
    let mut on_subnet: Vec<&LanInterface> = ifaces
        .iter()
        .filter(|i| !i.is_tun_or_vpn && same_subnet(i.ip, peer_ip, i.prefix_len))
        .collect();
    on_subnet.sort_by(|a, b| b.prefix_len.cmp(&a.prefix_len));
    for i in on_subnet {
        push_unique(i);
    }

    // Tier 2: Physical with default gateway (critical for cross-subnet LAN when Clash TUN owns 0.0.0.0/0 metric 0!)
    for i in ifaces.iter().filter(|i| !i.is_tun_or_vpn && i.has_gateway) {
        push_unique(i);
    }

    // Tier 3: Virtual/VPN exact on-subnet match (e.g. Tailscale 100.64.x.x or VMware)
    let mut virt_sub: Vec<&LanInterface> = ifaces
        .iter()
        .filter(|i| i.is_tun_or_vpn && same_subnet(i.ip, peer_ip, i.prefix_len))
        .collect();
    virt_sub.sort_by(|a, b| b.prefix_len.cmp(&a.prefix_len));
    for i in virt_sub {
        push_unique(i);
    }

    // Tier 4: Remaining physical LAN adapters
    for i in ifaces.iter().filter(|i| !i.is_tun_or_vpn) {
        push_unique(i);
    }
    out
}

/// Enumerates all active private IPv4 LAN interfaces with prefix length, Win32 `ifIndex`,
/// gateway presence, and TUN/VPN classification.
fn local_lan_interfaces() -> Vec<LanInterface> {
    let mut out = Vec::new();
    let mut buf_len: u32 = 32 * 1024;
    let mut buf = vec![0u8; buf_len as usize];
    let flags = GAA_FLAG_SKIP_ANYCAST
        | GAA_FLAG_SKIP_MULTICAST
        | GAA_FLAG_SKIP_DNS_SERVER
        | GAA_FLAG_INCLUDE_PREFIX
        | GAA_FLAG_INCLUDE_GATEWAYS;
    let rc = unsafe {
        GetAdaptersAddresses(
            AF_INET.0 as u32,
            flags,
            None,
            Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
            &mut buf_len,
        )
    };
    if rc == 111 {
        // ERROR_BUFFER_OVERFLOW
        buf.resize(buf_len as usize, 0);
        let rc2 = unsafe {
            GetAdaptersAddresses(
                AF_INET.0 as u32,
                flags,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut buf_len,
            )
        };
        if rc2 != 0 {
            return out;
        }
    } else if rc != 0 {
        return out;
    }

    let mut ptr = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !ptr.is_null() {
        unsafe {
            let adapter = &*ptr;
            // IfOperStatusUp == 1
            if adapter.OperStatus.0 == 1 {
                let if_index = adapter.Anonymous1.Anonymous.IfIndex;
                let has_gateway = !adapter.FirstGatewayAddress.is_null();
                let friendly = if !adapter.FriendlyName.is_null() {
                    adapter.FriendlyName.to_string().unwrap_or_default()
                } else {
                    String::new()
                };
                let desc = if !adapter.Description.is_null() {
                    adapter.Description.to_string().unwrap_or_default()
                } else {
                    String::new()
                };
                let mut u = adapter.FirstUnicastAddress;
                while !u.is_null() {
                    let ua = &*u;
                    let sa = ua.Address.lpSockaddr;
                    if !sa.is_null() && (*sa).sa_family == AF_INET {
                        let sin = &*(sa as *const SOCKADDR_IN);
                        let bytes = sin.sin_addr.S_un.S_addr.to_ne_bytes();
                        let ip = Ipv4Addr::from(bytes);
                        let prefix_len = if ua.OnLinkPrefixLength > 0 && ua.OnLinkPrefixLength <= 32 {
                            ua.OnLinkPrefixLength
                        } else {
                            24
                        };
                        if is_private_ipv4(ip) && !out.iter().any(|e: &LanInterface| e.ip == ip) {
                            let is_tun = is_tun_or_vpn_adapter(adapter.IfType, ip, &friendly, &desc);
                            out.push(LanInterface {
                                ip,
                                prefix_len,
                                if_index,
                                has_gateway,
                                is_tun_or_vpn: is_tun,
                                name: friendly.clone(),
                            });
                        }
                    }
                    u = ua.Next;
                }
            }
            ptr = adapter.Next;
        }
    }
    out
}

/// Enumerates all active physical private IPv4 LAN addresses (port of BrimDeck `LanNetwork.Interfaces()`).
fn local_lan_ipv4_addrs() -> Vec<Ipv4Addr> {
    let ifaces = local_lan_interfaces();
    let physical: Vec<Ipv4Addr> = ifaces
        .iter()
        .filter(|i| !i.is_tun_or_vpn)
        .map(|i| i.ip)
        .collect();
    if !physical.is_empty() {
        physical
    } else {
        ifaces.into_iter().map(|i| i.ip).collect()
    }
}

// ============================================================================
// Dual-Mode TCP Server (Auto-detects TLS 1.2/1.3 HTTPS vs Plain HTTP)
// ============================================================================

enum Transport {
    Plain(TcpStream),
    Tls(Box<tls_stream::TlsStream<TcpStream>>),
}

impl Read for Transport {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Transport::Plain(s) => s.read(buf),
            Transport::Tls(s) => s.read(buf),
        }
    }
}

impl Write for Transport {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Transport::Plain(s) => s.write(buf),
            Transport::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Transport::Plain(s) => s.flush(),
            Transport::Tls(s) => s.flush(),
        }
    }
}

fn run_tcp_server(
    listener: TcpListener,
    stop: Arc<AtomicBool>,
    shared: Arc<Mutex<SharedState>>,
    pfx: Option<Vec<u8>>,
) {
    let active_conns = Arc::new(AtomicU64::new(0));
    while !stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, SocketAddr::V4(remote))) => {
                let ip = *remote.ip();
                if !is_local_ipv4(ip) || active_conns.fetch_add(1, Ordering::AcqRel) >= 64 {
                    if is_local_ipv4(ip) {
                        active_conns.fetch_sub(1, Ordering::AcqRel);
                    }
                    continue;
                }
                let stop_c = Arc::clone(&stop);
                let shared_c = Arc::clone(&shared);
                let pfx_c = pfx.clone();
                let conns_c = Arc::clone(&active_conns);
                std::thread::spawn(move || {
                    serve_connection(stream, ip, stop_c, shared_c, pfx_c.as_deref());
                    conns_c.fetch_sub(1, Ordering::AcqRel);
                });
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(45));
            }
            Err(_) => break,
        }
    }
}

fn serve_connection(
    stream: TcpStream,
    remote: Ipv4Addr,
    stop: Arc<AtomicBool>,
    shared: Arc<Mutex<SharedState>>,
    pfx: Option<&[u8]>,
) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));

    // Peek first byte: 0x16 == TLS ClientHello; anything else == plain HTTP!
    let mut first = [0u8; 1];
    let is_tls = stream.peek(&mut first).is_ok_and(|n| n == 1 && first[0] == 0x16);

    let (transport, peer_cert_fp) = if is_tls {
        let Some(pfx_bytes) = pfx else {
            return;
        };
        let Ok((_store, cert)) = import_pfx_cert(pfx_bytes) else {
            return;
        };
        let Ok(cred) = SchannelCred::builder()
            .cert(cert)
            .acquire(Direction::Inbound)
        else {
            return;
        };
        let Ok(tls) = tls_stream::Builder::new().accept(cred, stream) else {
            return;
        };
        let fp = tls
            .peer_certificate()
            .ok()
            .and_then(|c| cert_fingerprint_hex(&c));
        (Transport::Tls(Box::new(tls)), fp)
    } else {
        (Transport::Plain(stream), None)
    };

    let mut conn = HttpConn::new(transport);
    while !stop.load(Ordering::Acquire) {
        let Ok(Some(head)) = conn.read_head() else {
            break;
        };
        let keep = handle_http_request(
            &mut conn,
            &head,
            remote,
            peer_cert_fp.as_deref(),
            &stop,
            &shared,
        );
        if !keep || head.close {
            break;
        }
    }
}

fn handle_http_request(
    conn: &mut HttpConn,
    head: &HttpHead,
    remote: Ipv4Addr,
    cert_fp: Option<&str>,
    stop: &AtomicBool,
    shared: &Arc<Mutex<SharedState>>,
) -> bool {
    if head
        .headers
        .get("expect")
        .is_some_and(|v| v.to_ascii_lowercase().contains("100-continue"))
    {
        if conn.write_continue().is_err() {
            return false;
        }
    }
    let route = head
        .path
        .strip_prefix(API_PREFIX)
        .or_else(|| {
            if head.path.to_ascii_lowercase().starts_with(API_PREFIX) {
                Some(&head.path[API_PREFIX.len()..])
            } else {
                None
            }
        })
        .unwrap_or("")
        .trim_end_matches('/')
        .to_ascii_lowercase();

    match (head.method.as_str(), route.as_str()) {
        ("GET", "info") => {
            let body = shared
                .lock()
                .ok()
                .and_then(|g| g.self_id.as_ref().map(|s| s.to_info_json(None).to_string()))
                .unwrap_or_else(|| "{}".into());
            let _ = conn.respond(200, Some(body.as_bytes()), !conn.body_done());
            conn.body_done()
        }
        ("POST", "register") => {
            let Ok(raw) = conn.read_all_body(64 * 1024) else {
                return false;
            };
            let peer = serde_json::from_slice::<Value>(&raw)
                .ok()
                .and_then(|v| parse_peer(&v, remote, None, None));
            let Some(mut peer) = peer else {
                let _ = conn.respond(400, None, false);
                return true;
            };
            if let Some(fp) = cert_fp {
                if peer.https {
                    peer.fingerprint = fp.to_string();
                }
            }
            let self_info = {
                let Ok(mut g) = shared.lock() else {
                    return false;
                };
                let same = g
                    .self_id
                    .as_ref()
                    .is_some_and(|s| s.fingerprint.eq_ignore_ascii_case(&peer.fingerprint));
                if !same {
                    g.peers.insert(
                        peer.fingerprint.to_ascii_lowercase(),
                        PeerRecord {
                            info: peer,
                            ip_v4: remote,
                            seen: Instant::now(),
                        },
                    );
                }
                g.self_id
                    .as_ref()
                    .map(|s| s.to_info_json(None).to_string())
                    .unwrap_or_else(|| "{}".into())
            };
            let _ = conn.respond(200, Some(self_info.as_bytes()), false);
            true
        }
        ("POST", "prepare-upload") => handle_prepare_upload(conn, remote, cert_fp, stop, shared),
        ("POST", "upload") => handle_upload(conn, head, remote, shared),
        ("POST", "cancel") => {
            let sid = head.query.get("sessionId").cloned().unwrap_or_default();
            if let Ok(mut g) = shared.lock() {
                let match_in = g.incoming_session.as_ref().is_some_and(|s| {
                    s.remote == remote && (sid.is_empty() || s.id == sid)
                });
                if match_in {
                    if let Some(sess) = g.incoming_session.take() {
                        sess.cancelled.store(true, Ordering::Release);
                        sess.gate.set(false);
                        finalize_incoming_locked(&mut g, sess, false, "对方已取消");
                    }
                } else if !sid.is_empty() {
                    if let Some(out) = g.outgoing.as_ref() {
                        if out.session_id.lock().ok().as_deref() == Some(&Some(sid)) {
                            out.stopped_by_peer.store(true, Ordering::Release);
                            out.cancel.store(true, Ordering::Release);
                        }
                    }
                }
            }
            let _ = conn.respond(200, None, !conn.body_done());
            conn.body_done()
        }
        _ => {
            let _ = conn.respond(404, None, true);
            false
        }
    }
}

fn handle_prepare_upload(
    conn: &mut HttpConn,
    remote: Ipv4Addr,
    cert_fp: Option<&str>,
    stop: &AtomicBool,
    shared: &Arc<Mutex<SharedState>>,
) -> bool {
    let Ok(raw) = conn.read_all_body(MAX_JSON) else {
        return false;
    };
    let Ok(val) = serde_json::from_slice::<Value>(&raw) else {
        let _ = conn.respond(400, None, false);
        return true;
    };
    let Some(mut peer) = val
        .get("info")
        .and_then(|v| parse_peer(v, remote, None, None))
    else {
        let _ = conn.respond(400, None, false);
        return true;
    };
    if let Some(fp) = cert_fp {
        if peer.https {
            peer.fingerprint = fp.to_string();
        }
    }
    let Some(files) = val.get("files").and_then(parse_incoming_files) else {
        let _ = conn.respond(400, None, false);
        return true;
    };
    let text_msg = extract_text_message(&files);
    let total_bytes: u64 = files.iter().map(|f| f.size).sum();
    let summary = if let Some(txt) = text_msg.as_deref() {
        quote_short(txt)
    } else {
        describe_incoming_files(&files)
    };

    let sess_id = new_uid();
    let gate = Arc::new(PendingOfferGate::new());
    let cancelled = Arc::new(AtomicBool::new(false));
    let done_bytes = Arc::new(AtomicI64::new(0));

    let busy_status = {
        let Ok(mut g) = shared.lock() else {
            return false;
        };
        let same_self = g
            .self_id
            .as_ref()
            .is_some_and(|s| s.fingerprint.eq_ignore_ascii_case(&peer.fingerprint));
        if !same_self {
            g.peers.insert(
                peer.fingerprint.to_ascii_lowercase(),
                PeerRecord {
                    info: peer.clone(),
                    ip_v4: remote,
                    seen: Instant::now(),
                },
            );
        }
        if g.incoming_session.is_some() || g.outgoing.is_some() {
            Some(409)
        } else if g
            .last_refused
            .is_some_and(|(ip, at)| ip == remote && at.elapsed() < Duration::from_secs(3))
        {
            Some(429)
        } else {
            g.incoming_offer = Some(IncomingTransferOffer {
                peer_fingerprint: peer.fingerprint.clone(),
                peer_alias: peer.alias.clone(),
                mobile: peer.mobile,
                summary: summary.clone(),
                is_text: text_msg.is_some(),
                file_count: files.len(),
                total_bytes,
            });
            g.incoming_session = Some(IncomingSession {
                id: sess_id.clone(),
                remote,
                peer_alias: peer.alias.clone(),
                peer_fingerprint: peer.fingerprint.clone(),
                accepted: false,
                active_uploads: 0,
                touched: Instant::now(),
                cancelled: Arc::clone(&cancelled),
                gate: Arc::clone(&gate),
                slots: HashMap::new(),
                batch_folder: None,
                total_bytes,
                done_bytes: Arc::clone(&done_bytes),
            });
            None
        }
    };

    if let Some(code) = busy_status {
        let _ = conn.respond(code, None, false);
        return true;
    }

    // Wait up to 90 seconds for user accept / refuse (matching BrimDeck `LocalSendServer.PrepareAsync`)
    let decision = gate.wait_timeout(Duration::from_secs(90), stop, &cancelled);
    let accepted = decision == Some(true);

    if !accepted {
        if let Ok(mut g) = shared.lock() {
            if g.incoming_session.as_ref().is_some_and(|s| s.id == sess_id) {
                g.incoming_session = None;
                g.incoming_offer = None;
                g.last_refused = Some((remote, Instant::now()));
                g.active_transfer = Some(ActiveTransferSnapshot {
                    peer_fingerprint: peer.fingerprint.clone(),
                    peer_alias: peer.alias.clone(),
                    incoming: true,
                    phase: TransferPhase::Failed,
                    fraction: 0.0,
                    label: summary,
                    outcome: if decision == Some(false) {
                        "已拒绝".into()
                    } else {
                        "对方已取消".into()
                    },
                });
                g.transfer_ended_at = Some(Instant::now());
            }
        }
        let _ = conn.respond(403, None, false);
        return true;
    }

    // Plain text message: accepted directly -> 204 No Content & deliver to clipboard!
    if let Some(txt) = text_msg {
        if let Ok(mut g) = shared.lock() {
            if g.incoming_session.as_ref().is_some_and(|s| s.id == sess_id) {
                g.incoming_session = None;
                g.incoming_offer = None;
                g.received_texts.push((txt, peer.alias.clone()));
                g.active_transfer = Some(ActiveTransferSnapshot {
                    peer_fingerprint: peer.fingerprint.clone(),
                    peer_alias: peer.alias.clone(),
                    incoming: true,
                    phase: TransferPhase::Done,
                    fraction: 1.0,
                    label: summary,
                    outcome: "已复制".into(),
                });
                g.transfer_ended_at = Some(Instant::now());
            }
        }
        let _ = conn.respond(204, None, false);
        return true;
    }

    // Plan destination paths (single file -> save_folder directly; >=2 top-level items -> yyyyMMdd-HHmmss batch folder)
    let save_root = shared
        .lock()
        .map(|g| resolve_save_folder(&g.save_folder))
        .unwrap_or_else(|_| resolve_save_folder(""));
    let (target_dir, batch_folder) = plan_batch_folder(&save_root, &files);
    let Ok(slots) = plan_incoming_slots(&target_dir, &files) else {
        if let Ok(mut g) = shared.lock() {
            if g.incoming_session.as_ref().is_some_and(|s| s.id == sess_id) {
                g.incoming_session = None;
                g.incoming_offer = None;
            }
        }
        let _ = conn.respond(500, None, false);
        return true;
    };

    let mut tokens_map = Map::new();
    for (fid, slot) in &slots {
        tokens_map.insert(fid.clone(), json!(slot.token));
    }

    let ok_active = {
        let Ok(mut g) = shared.lock() else {
            return false;
        };
        if let Some(sess) = g.incoming_session.as_mut() {
            if sess.id == sess_id {
                sess.accepted = true;
                sess.touched = Instant::now();
                sess.slots = slots;
                sess.batch_folder = batch_folder;
                g.incoming_offer = None;
                g.transfer_ended_at = None;
                g.active_transfer = Some(ActiveTransferSnapshot {
                    peer_fingerprint: peer.fingerprint.clone(),
                    peer_alias: peer.alias.clone(),
                    incoming: true,
                    phase: TransferPhase::Running,
                    fraction: 0.0,
                    label: format!("接收 {}", summary),
                    outcome: "正在接收".into(),
                });
                true
            } else {
                false
            }
        } else {
            false
        }
    };
    if !ok_active {
        let _ = conn.respond(403, None, false);
        return true;
    }

    let resp = json!({
        "sessionId": sess_id,
        "files": Value::Object(tokens_map),
    })
    .to_string();
    let _ = conn.respond(200, Some(resp.as_bytes()), false);
    true
}

fn handle_upload(
    conn: &mut HttpConn,
    head: &HttpHead,
    remote: Ipv4Addr,
    shared: &Arc<Mutex<SharedState>>,
) -> bool {
    let sid = head.query.get("sessionId").cloned().unwrap_or_default();
    let fid = head.query.get("fileId").cloned().unwrap_or_default();
    let tok = head.query.get("token").cloned().unwrap_or_default();
    if sid.is_empty() || fid.is_empty() || tok.is_empty() {
        let _ = conn.respond(400, None, true);
        return false;
    }

    let (dest_path, expected_sha, total_bytes, done_bytes, cancelled) = {
        let Ok(mut g) = shared.lock() else {
            return false;
        };
        let Some(sess) = g.incoming_session.as_mut() else {
            let _ = conn.respond(403, None, true);
            return false;
        };
        if !sess.accepted || sess.remote != remote {
            let _ = conn.respond(403, None, true);
            return false;
        }
        if sess.id != sid {
            let _ = conn.respond(409, None, true);
            return false;
        }
        let Some(slot) = sess.slots.get_mut(&fid) else {
            let _ = conn.respond(403, None, true);
            return false;
        };
        if !constant_time_eq(slot.token.as_bytes(), tok.as_bytes()) {
            let _ = conn.respond(403, None, true);
            return false;
        }
        if slot.state != 0 {
            let _ = conn.respond(409, None, true);
            return false;
        }
        slot.state = 1;
        sess.active_uploads += 1;
        sess.touched = Instant::now();
        (
            slot.path.clone(),
            slot.spec.sha256.clone(),
            sess.total_bytes,
            Arc::clone(&sess.done_bytes),
            Arc::clone(&sess.cancelled),
        )
    };

    // Write atomically to `.part` beside destination, verify SHA-256 if given, rename on completion
    let mut part_os = dest_path.as_os_str().to_os_string();
    part_os.push(".part");
    let part_path = PathBuf::from(part_os);
    if let Some(parent) = dest_path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    let mut whole = false;
    let mut status_code = 500u16;
    let mut got: i64 = 0;

    if let Ok(mut file) = File::create(&part_path) {
        let mut buf = vec![0u8; 64 * 1024];
        let mut ok_read = true;
        while !cancelled.load(Ordering::Acquire) {
            match conn.read_body(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if file.write_all(&buf[..n]).is_err() {
                        ok_read = false;
                        break;
                    }
                    got += n as i64;
                    let total_done = done_bytes.fetch_add(n as i64, Ordering::AcqRel) + n as i64;
                    let frac = if total_bytes > 0 {
                        (total_done as f64 / total_bytes as f64).clamp(0.0, 1.0) as f32
                    } else {
                        0.0
                    };
                    if let Ok(mut g) = shared.lock() {
                        if let Some(s) = g.incoming_session.as_mut() {
                            s.touched = Instant::now();
                        }
                        if let Some(tr) = g.active_transfer.as_mut() {
                            tr.fraction = frac;
                        }
                    }
                }
                Err(_) => {
                    ok_read = false;
                    break;
                }
            }
        }
        let _ = file.flush();
        drop(file);

        if ok_read && !cancelled.load(Ordering::Acquire) {
            let hash_ok = match expected_sha.as_deref() {
                Some(exp) => file_sha256_hex(&part_path)
                    .is_some_and(|actual| actual.eq_ignore_ascii_case(exp)),
                None => true,
            };
            if !hash_ok {
                status_code = 422;
            } else if fs::rename(&part_path, &dest_path).is_ok() {
                whole = true;
            }
        }
    }

    if !whole {
        let _ = fs::remove_file(&part_path);
        done_bytes.fetch_sub(got, Ordering::AcqRel);
    }

    if let Ok(mut g) = shared.lock() {
        let finish_all = if let Some(sess) = g.incoming_session.as_mut() {
            if sess.id == sid {
                sess.active_uploads = sess.active_uploads.saturating_sub(1);
                if let Some(slot) = sess.slots.get_mut(&fid) {
                    slot.state = if whole { 2 } else { 0 };
                }
                sess.touched = Instant::now();
                sess.slots.values().all(|s| s.state == 2)
            } else {
                false
            }
        } else {
            false
        };
        if finish_all {
            if let Some(sess) = g.incoming_session.take() {
                finalize_incoming_locked(&mut g, sess, true, "已接收");
            }
        }
    }

    if !whole {
        let _ = conn.respond(status_code, None, true);
        return false;
    }
    let _ = conn.respond(200, None, false);
    true
}

fn finalize_incoming_locked(
    g: &mut SharedState,
    sess: IncomingSession,
    success: bool,
    outcome: &str,
) {
    let mut arrived: Vec<PathBuf> = Vec::new();
    for slot in sess.slots.values() {
        if slot.state == 2 && !arrived.iter().any(|p| p == &slot.top) {
            arrived.push(slot.top.clone());
        }
    }
    if let Some(batch) = sess.batch_folder {
        if !arrived.is_empty() {
            arrived = vec![batch];
        } else {
            let _ = fs::remove_dir_all(&batch);
        }
    }
    let date = local_date_ymd();
    let fresh = format!("刚收到 · 来自 {}", sess.peer_alias);
    for p in arrived {
        let id = now_millis() ^ (g.received_files.len() as u64 + 1);
        g.received_files
            .push(StagedFile::from_path(id, p, date.clone(), Some(fresh.clone())));
    }
    g.incoming_offer = None;
    g.active_transfer = Some(ActiveTransferSnapshot {
        peer_fingerprint: sess.peer_fingerprint,
        peer_alias: sess.peer_alias,
        incoming: true,
        phase: if success {
            TransferPhase::Done
        } else {
            TransferPhase::Failed
        },
        fraction: if success { 1.0 } else { 0.0 },
        label: outcome.to_string(),
        outcome: outcome.to_string(),
    });
    g.transfer_ended_at = Some(Instant::now());
}

// ============================================================================
// Outgoing LocalSend v2.1 Client (HTTPS Pinning + HTTP)
// ============================================================================

/// Connects a TCP socket pinned to a specific local LAN IPv4 address & Win32 `ifIndex`
/// using `IP_UNICAST_IF` (network byte order) + `bind(local_ip, 0)` so Windows transmits
/// strictly out the physical LAN NIC, bypassing Clash / Mihomo / Wintun TUN adapters.
fn connect_tcp_bound_if(
    local_ip: Ipv4Addr,
    if_index: u32,
    remote_ip: Ipv4Addr,
    remote_port: u16,
    timeout: Duration,
) -> io::Result<TcpStream> {
    use std::os::windows::io::FromRawSocket;
    unsafe {
        let s = ws_socket(AF_INET.0 as i32, SOCK_STREAM, IPPROTO_TCP.0)
            .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("socket failed: {e}")))?;

        // 1. Pin egress interface via IP_UNICAST_IF (4-byte interface index in network byte order).
        // This forces Windows TCP/IP to route through the physical NIC even when Clash TUN owns 0.0.0.0/0 metric 0.
        if if_index > 0 {
            let idx_be = if_index.to_be_bytes();
            let _ = setsockopt(s, IPPROTO_IP.0, IP_UNICAST_IF, Some(&idx_be));
        }

        // 2. Bind source IP to the physical LAN IP so packets never carry the TUN IP (e.g. 198.18.0.1).
        let local_sa = SOCKADDR_IN {
            sin_family: AF_INET,
            sin_port: 0,
            sin_addr: IN_ADDR {
                S_un: IN_ADDR_0 {
                    S_addr: u32::from_ne_bytes(local_ip.octets()),
                },
            },
            sin_zero: [0; 8],
        };
        if ws_bind(
            s,
            &local_sa as *const SOCKADDR_IN as *const _,
            std::mem::size_of::<SOCKADDR_IN>() as i32,
        ) != 0
        {
            let err = io::Error::last_os_error();
            let _ = closesocket(s);
            return Err(err);
        }

        // 3. Non-blocking connect + select with timeout
        let mut nonblock: u32 = 1;
        let _ = ioctlsocket(s, FIONBIO, &mut nonblock);

        let remote_sa = SOCKADDR_IN {
            sin_family: AF_INET,
            sin_port: remote_port.to_be(),
            sin_addr: IN_ADDR {
                S_un: IN_ADDR_0 {
                    S_addr: u32::from_ne_bytes(remote_ip.octets()),
                },
            },
            sin_zero: [0; 8],
        };
        let rc = ws_connect(
            s,
            &remote_sa as *const SOCKADDR_IN as *const _,
            std::mem::size_of::<SOCKADDR_IN>() as i32,
        );
        if rc != 0 {
            let wsa_err = io::Error::last_os_error().raw_os_error().unwrap_or(0);
            // WSAEWOULDBLOCK = 10035, WSAEINPROGRESS = 10036
            if wsa_err != 10035 && wsa_err != 10036 {
                let _ = closesocket(s);
                return Err(io::Error::from_raw_os_error(wsa_err));
            }
            let mut wfds = FD_SET {
                fd_count: 1,
                fd_array: [SOCKET(0); 64],
            };
            wfds.fd_array[0] = s;
            let mut efds = FD_SET {
                fd_count: 1,
                fd_array: [SOCKET(0); 64],
            };
            efds.fd_array[0] = s;
            let tv = TIMEVAL {
                tv_sec: timeout.as_secs() as i32,
                tv_usec: timeout.subsec_micros() as i32,
            };
            let sel = select(0, None, Some(&mut wfds), Some(&mut efds), Some(&tv));
            if sel <= 0 {
                let _ = closesocket(s);
                return Err(io::Error::new(io::ErrorKind::TimedOut, "LAN TCP connect timed out"));
            }
            let mut so_err: i32 = 0;
            let mut opt_len: i32 = std::mem::size_of::<i32>() as i32;
            let gres = getsockopt(
                s,
                SOL_SOCKET,
                SO_ERROR,
                windows::core::PSTR(&mut so_err as *mut i32 as *mut u8),
                &mut opt_len,
            );
            if gres != 0 || so_err != 0 {
                let _ = closesocket(s);
                return Err(if so_err != 0 {
                    io::Error::from_raw_os_error(so_err)
                } else {
                    io::Error::last_os_error()
                });
            }
        }

        // Restore blocking mode before handing to Rust TcpStream / Schannel
        let mut blocking: u32 = 0;
        let _ = ioctlsocket(s, FIONBIO, &mut blocking);
        Ok(TcpStream::from_raw_socket(s.0 as u64))
    }
}

/// Opens a TCP connection to `ip:port` preferring physical LAN interfaces via `IP_UNICAST_IF`
/// + `bind(local_ip, 0)` so Clash/Mihomo TUN mode cannot hijack LAN file transfers.
fn connect_tcp_lan_bypass(ip: Ipv4Addr, port: u16, timeout: Duration) -> io::Result<TcpStream> {
    let addr = SocketAddr::V4(SocketAddrV4::new(ip, port));
    if ip.is_loopback() {
        return TcpStream::connect_timeout(&addr, timeout);
    }

    let ifaces = local_lan_interfaces();
    let candidates = candidate_lan_routes(ip, &ifaces);
    let mut last_err: Option<io::Error> = None;

    for (idx, cand) in candidates.iter().take(4).enumerate() {
        // Give the primary on-subnet / gateway candidate more time, secondary candidates shorter timeout
        let step_timeout = if idx == 0 {
            timeout.min(Duration::from_secs(4))
        } else {
            Duration::from_millis(1800)
        };
        match connect_tcp_bound_if(cand.ip, cand.if_index, ip, port, step_timeout) {
            Ok(stream) => return Ok(stream),
            Err(e) => last_err = Some(e),
        }
    }

    // Final fallback to OS routing table (handles custom routes / non-standard adapters)
    match TcpStream::connect_timeout(&addr, Duration::from_secs(3)) {
        Ok(stream) => Ok(stream),
        Err(e) => Err(last_err.unwrap_or(e)),
    }
}

fn handshake_outbound_tls(
    stream: TcpStream,
    peer: &LocalSendPeerInfo,
    own_pfx: Option<&[u8]>,
    pin_cert: bool,
    untrusted_flag: &Arc<AtomicBool>,
) -> io::Result<Transport> {
    let mut cred_builder = SchannelCred::builder();
    let _own_store = own_pfx.and_then(|pfx| {
        let (store, cert) = import_pfx_cert(pfx).ok()?;
        cred_builder.cert(cert);
        Some(store)
    });
    let cred = cred_builder.acquire(Direction::Outbound)?;

    let expected_fp = peer.fingerprint.clone();
    let pin =
        pin_cert && expected_fp.len() == 64 && expected_fp.chars().all(|c| c.is_ascii_hexdigit());
    let untrusted = Arc::clone(untrusted_flag);

    let tls = tls_stream::Builder::new()
        .use_sni(false)
        .accept_invalid_hostnames(true)
        .verify_callback(move |res| {
            if !pin {
                return Ok(());
            }
            // Prefer the leaf server certificate (chain[0]) before falling back to failed_certificate
            let matched = res
                .chain()
                .and_then(|c| c.get(0))
                .or_else(|| res.failed_certificate())
                .and_then(|cert| cert_fingerprint_hex(&cert))
                .is_some_and(|fp| fp.eq_ignore_ascii_case(&expected_fp));
            if matched {
                Ok(())
            } else {
                untrusted.store(true, Ordering::Release);
                Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "certificate fingerprint mismatch",
                ))
            }
        })
        .connect(cred, stream)
        .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("TLS handshake failed: {e}")))?;

    Ok(Transport::Tls(Box::new(tls)))
}

fn connect_peer_transport(
    peer: &LocalSendPeerInfo,
    ip: Ipv4Addr,
    own_pfx: Option<&[u8]>,
    pin_cert: bool,
    untrusted_flag: &Arc<AtomicBool>,
) -> io::Result<Transport> {
    let stream = connect_tcp_lan_bypass(ip, peer.port, Duration::from_secs(5))?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(95)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));

    if !peer.https {
        return Ok(Transport::Plain(stream));
    }

    match handshake_outbound_tls(stream, peer, own_pfx, pin_cert, untrusted_flag) {
        Ok(tr) => Ok(tr),
        Err(first_err) => {
            // If TLS failed (not cert mismatch) when presenting a client cert, retry once without client cert
            if own_pfx.is_some() && !untrusted_flag.load(Ordering::Acquire) {
                if let Ok(retry_stream) =
                    connect_tcp_lan_bypass(ip, peer.port, Duration::from_secs(4))
                {
                    let _ = retry_stream.set_nodelay(true);
                    let _ = retry_stream.set_read_timeout(Some(Duration::from_secs(95)));
                    let _ = retry_stream.set_write_timeout(Some(Duration::from_secs(30)));
                    if let Ok(tr) =
                        handshake_outbound_tls(retry_stream, peer, None, pin_cert, untrusted_flag)
                    {
                        return Ok(tr);
                    }
                }
            }
            Err(first_err)
        }
    }
}

fn log_localsend_error(msg: &str) {
    let dir = glint_core::GlintConfig::data_dir();
    let _ = fs::create_dir_all(&dir);
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("glint.log"))
    {
        let _ = writeln!(f, "[LocalSend] {msg}");
    }
}

fn register_with_peer(
    peer: &LocalSendPeerInfo,
    ip: Ipv4Addr,
    self_id: &SelfIdentity,
    own_pfx: Option<&[u8]>,
) -> Option<LocalSendPeerInfo> {
    let untrusted = Arc::new(AtomicBool::new(false));
    let mut tr = connect_peer_transport(peer, ip, own_pfx, false, &untrusted).ok()?;
    let body = self_id.to_info_json(None).to_string();
    let (status, resp_body) = http_post_json(
        &mut tr,
        &format!("{}:{}" , ip, peer.port),
        &format!("{API_PREFIX}register"),
        body.as_bytes(),
    )
    .ok()?;
    if status != 200 {
        return None;
    }
    let val = serde_json::from_slice::<Value>(&resp_body).ok()?;
    let mut updated = parse_peer(&val, ip, Some(peer.port), Some(peer.https))?;
    updated.port = peer.port;
    updated.https = peer.https;
    if peer.https {
        updated.fingerprint = peer.fingerprint.clone();
    }
    Some(updated)
}

fn run_send_worker(
    peer: PeerRecord,
    self_id: SelfIdentity,
    own_pfx: Option<Vec<u8>>,
    items: Vec<LocalSendItem>,
    ctrl: Arc<OutgoingControl>,
    shared: Arc<Mutex<SharedState>>,
) {
    let untrusted = Arc::new(AtomicBool::new(false));
    let total_bytes: u64 = items.iter().map(|i| i.size).sum();
    let mut sent_bytes: u64 = 0;

    let mut files_obj = Map::new();
    for item in &items {
        let mut f = Map::new();
        f.insert("id".into(), json!(item.id));
        f.insert("fileName".into(), json!(item.file_name));
        f.insert("size".into(), json!(item.size));
        f.insert("fileType".into(), json!(item.file_type));
        if let Some(prev) = &item.preview {
            f.insert("preview".into(), json!(prev));
        }
        files_obj.insert(item.id.clone(), Value::Object(f));
    }
    let prep_payload = json!({
        "info": self_id.to_info_json(None),
        "files": Value::Object(files_obj),
    })
    .to_string();

    let host_hdr = format!("{}:{}", peer.ip_v4, peer.info.port);
    let mut outcome_ok = false;
    let mut outcome_text = "发送失败";
    let mut unreachable = false;
    let mut active_session: Option<String> = None;

    'send: {
        let mut tr = match connect_peer_transport(
            &peer.info,
            peer.ip_v4,
            own_pfx.as_deref(),
            true,
            &untrusted,
        ) {
            Ok(t) => t,
            Err(e) => {
                log_localsend_error(&format!(
                    "prepare-upload connect {}:{} (https={}) failed: {e}",
                    peer.ip_v4, peer.info.port, peer.info.https
                ));
                if untrusted.load(Ordering::Acquire) {
                    outcome_text = "设备不符";
                } else {
                    unreachable = true;
                    outcome_text = "找不到设备";
                }
                break 'send;
            }
        };

        let (status, resp_body) = match http_post_json(
            &mut tr,
            &host_hdr,
            &format!("{API_PREFIX}prepare-upload"),
            prep_payload.as_bytes(),
        ) {
            Ok(r) => r,
            Err(e) => {
                log_localsend_error(&format!(
                    "prepare-upload HTTP {}:{} failed: {e}",
                    peer.ip_v4, peer.info.port
                ));
                outcome_text = if ctrl.cancel.load(Ordering::Acquire) {
                    "已取消"
                } else {
                    "找不到设备"
                };
                break 'send;
            }
        };

        if ctrl.cancel.load(Ordering::Acquire) {
            outcome_text = if ctrl.stopped_by_peer.load(Ordering::Acquire) {
                "对方已取消"
            } else {
                "已取消"
            };
            break 'send;
        }

        match status {
            204 => {
                // Text accepted directly in prepare-upload
                outcome_ok = true;
                outcome_text = "已发送";
                break 'send;
            }
            401 => {
                outcome_text = "需要 PIN";
                break 'send;
            }
            403 => {
                outcome_text = "对方已拒绝";
                break 'send;
            }
            409 | 429 => {
                outcome_text = "对方正忙";
                break 'send;
            }
            200 => {}
            _ => {
                outcome_text = "发送失败";
                break 'send;
            }
        }

        let Ok(ans) = serde_json::from_slice::<Value>(&resp_body) else {
            break 'send;
        };
        let Some(sid) = ans.get("sessionId").and_then(|v| v.as_str()).map(str::to_string) else {
            break 'send;
        };
        let Some(tokens) = ans.get("files").and_then(|v| v.as_object()) else {
            break 'send;
        };
        active_session = Some(sid.clone());
        if let Ok(mut s) = ctrl.session_id.lock() {
            *s = Some(sid.clone());
        }
        if let Ok(mut g) = shared.lock() {
            if let Some(t) = g.active_transfer.as_mut() {
                t.phase = TransferPhase::Running;
                t.outcome = "0%".into();
            }
        }

        // Upload each accepted file sequentially with streaming byte progress
        for item in &items {
            if ctrl.cancel.load(Ordering::Acquire) {
                outcome_text = if ctrl.stopped_by_peer.load(Ordering::Acquire) {
                    "对方已取消"
                } else {
                    "已取消"
                };
                break 'send;
            }
            let Some(token) = tokens.get(&item.id).and_then(|v| v.as_str()) else {
                continue;
            };
            let path_q = format!(
                "{API_PREFIX}upload?sessionId={}&fileId={}&token={}",
                url_encode(&sid),
                url_encode(&item.id),
                url_encode(token)
            );
            let mut upload_tr = match connect_peer_transport(
                &peer.info,
                peer.ip_v4,
                own_pfx.as_deref(),
                true,
                &untrusted,
            ) {
                Ok(t) => t,
                Err(e) => {
                    log_localsend_error(&format!(
                        "upload connect {}:{} failed: {e}",
                        peer.ip_v4, peer.info.port
                    ));
                    break 'send;
                }
            };

            let res = if let Some(bytes) = item.bytes.as_deref() {
                http_post_stream(
                    &mut upload_tr,
                    &host_hdr,
                    &path_q,
                    bytes.len() as u64,
                    &mut io::Cursor::new(bytes),
                    &ctrl.cancel,
                    |delta| {
                        sent_bytes += delta;
                        update_send_progress(&shared, sent_bytes, total_bytes);
                    },
                )
            } else if let Some(path) = item.path.as_ref() {
                let Ok(mut f) = File::open(path) else {
                    break 'send;
                };
                let len = f.metadata().map(|m| m.len()).unwrap_or(item.size);
                http_post_stream(
                    &mut upload_tr,
                    &host_hdr,
                    &path_q,
                    len,
                    &mut f,
                    &ctrl.cancel,
                    |delta| {
                        sent_bytes += delta;
                        update_send_progress(&shared, sent_bytes, total_bytes);
                    },
                )
            } else {
                continue;
            };

            match res {
                Ok(code) if (200..300).contains(&code) => {}
                other => {
                    if let Err(e) = &other {
                        log_localsend_error(&format!(
                            "upload stream {}:{} failed: {e}",
                            peer.ip_v4, peer.info.port
                        ));
                    } else if let Ok(code) = &other {
                        log_localsend_error(&format!(
                            "upload HTTP status {code} from {}:{}",
                            peer.ip_v4, peer.info.port
                        ));
                    }
                    if ctrl.cancel.load(Ordering::Acquire) {
                        outcome_text = if ctrl.stopped_by_peer.load(Ordering::Acquire) {
                            "对方已取消"
                        } else {
                            "已取消"
                        };
                    }
                    break 'send;
                }
            }
        }
        outcome_ok = true;
        outcome_text = "已发送";
    }

    // Notify receiver if aborted after session started
    if !outcome_ok {
        if let Some(sid) = active_session {
            if let Ok(mut cancel_tr) = connect_peer_transport(
                &peer.info,
                peer.ip_v4,
                own_pfx.as_deref(),
                false,
                &untrusted,
            ) {
                let path = format!("{API_PREFIX}cancel?sessionId={}", url_encode(&sid));
                let _ = http_post_json(&mut cancel_tr, &host_hdr, &path, b"");
            }
        }
    }

    if let Ok(mut g) = shared.lock() {
        if unreachable {
            g.peers.remove(&peer.info.fingerprint.to_ascii_lowercase());
        }
        g.outgoing = None;
        g.active_transfer = Some(ActiveTransferSnapshot {
            peer_fingerprint: peer.info.fingerprint,
            peer_alias: peer.info.alias,
            incoming: false,
            phase: if outcome_ok {
                TransferPhase::Done
            } else {
                TransferPhase::Failed
            },
            fraction: if outcome_ok { 1.0 } else { 0.0 },
            label: outcome_text.to_string(),
            outcome: outcome_text.to_string(),
        });
        g.transfer_ended_at = Some(Instant::now());
    }
}

fn update_send_progress(shared: &Arc<Mutex<SharedState>>, sent: u64, total: u64) {
    let frac = if total > 0 {
        (sent as f64 / total as f64).clamp(0.0, 1.0) as f32
    } else {
        1.0
    };
    if let Ok(mut g) = shared.lock() {
        if let Some(t) = g.active_transfer.as_mut() {
            t.fraction = frac;
            t.outcome = format!("{}%", (frac * 100.0).round() as u32);
        }
    }
}

// ============================================================================
// Lightweight HTTP/1.1 Parser & Client (Content-Length + Chunked + 100-Continue)
// ============================================================================

struct HttpHead {
    method: String,
    path: String,
    query: HashMap<String, String>,
    headers: HashMap<String, String>,
    close: bool,
}

struct HttpConn {
    stream: Transport,
    buf: Vec<u8>,
    start: usize,
    end: usize,
    chunked: bool,
    left: u64,
    body_done: bool,
}

impl HttpConn {
    fn new(stream: Transport) -> Self {
        Self {
            stream,
            buf: vec![0u8; 32 * 1024],
            start: 0,
            end: 0,
            chunked: false,
            left: 0,
            body_done: true,
        }
    }

    fn body_done(&self) -> bool {
        self.body_done
    }

    fn fill(&mut self) -> io::Result<bool> {
        if self.start == self.end {
            self.start = 0;
            self.end = 0;
        } else if self.end == self.buf.len() {
            if self.start == 0 {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "line too long"));
            }
            self.buf.copy_within(self.start..self.end, 0);
            self.end -= self.start;
            self.start = 0;
        }
        let n = self.stream.read(&mut self.buf[self.end..])?;
        if n == 0 {
            return Ok(false);
        }
        self.end += n;
        Ok(true)
    }

    fn read_line(&mut self) -> io::Result<Option<String>> {
        let mut scanned = 0usize;
        loop {
            let slice = &self.buf[self.start + scanned..self.end];
            if let Some(rel) = slice.iter().position(|&b| b == b'\n') {
                let abs = self.start + scanned + rel;
                let mut len = abs - self.start;
                if len > 0 && self.buf[abs - 1] == b'\r' {
                    len -= 1;
                }
                let line = String::from_utf8_lossy(&self.buf[self.start..self.start + len]).into_owned();
                self.start = abs + 1;
                return Ok(Some(line));
            }
            scanned = self.end - self.start;
            if scanned >= 16 * 1024 {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "header too long"));
            }
            if !self.fill()? {
                return if scanned == 0 {
                    Ok(None)
                } else {
                    Err(io::Error::new(io::ErrorKind::UnexpectedEof, "eof"))
                };
            }
        }
    }

    fn read_head(&mut self) -> io::Result<Option<HttpHead>> {
        let first = loop {
            match self.read_line()? {
                None => return Ok(None),
                Some(l) if l.is_empty() => continue,
                Some(l) => break l,
            }
        };
        let parts: Vec<&str> = first.split(' ').collect();
        if parts.len() != 3 || !parts[2].starts_with("HTTP/1.") {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "bad http"));
        }
        let method = parts[0].to_ascii_uppercase();
        let mut close = parts[2] == "HTTP/1.0";
        let (path, query) = if let Some((p, q)) = parts[1].split_once('?') {
            let mut map = HashMap::new();
            for pair in q.split('&').filter(|s| !s.is_empty()) {
                let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
                map.insert(url_decode(k), url_decode(v));
            }
            (p.to_string(), map)
        } else {
            (parts[1].to_string(), HashMap::new())
        };

        let mut headers = HashMap::new();
        for count in 0..=100 {
            let line = self
                .read_line()?
                .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "eof"))?;
            if line.is_empty() {
                break;
            }
            let Some((k, v)) = line.split_once(':') else {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "bad header"));
            };
            if count >= 100 {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "too many headers"));
            }
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }

        let chunked = headers
            .get("transfer-encoding")
            .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
        let length = if chunked {
            0
        } else {
            headers
                .get("content-length")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0)
        };
        if headers
            .get("connection")
            .is_some_and(|v| v.to_ascii_lowercase().contains("close"))
        {
            close = true;
        }
        self.chunked = chunked;
        self.left = length;
        self.body_done = !chunked && length == 0;
        Ok(Some(HttpHead {
            method,
            path,
            query,
            headers,
            close,
        }))
    }

    fn read_body(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.body_done || into.is_empty() {
            return Ok(0);
        }
        if self.chunked && self.left == 0 {
            let mut size_line = self
                .read_line()?
                .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "chunk eof"))?;
            if let Some((s, _)) = size_line.split_once(';') {
                size_line = s.to_string();
            }
            self.left = u64::from_str_radix(size_line.trim(), 16)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad chunk"))?;
            if self.left == 0 {
                loop {
                    let trailer = self
                        .read_line()?
                        .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "eof"))?;
                    if trailer.is_empty() {
                        break;
                    }
                }
                self.body_done = true;
                return Ok(0);
            }
        }
        let want = (into.len() as u64).min(self.left) as usize;
        let read = if self.end > self.start {
            let avail = want.min(self.end - self.start);
            into[..avail].copy_from_slice(&self.buf[self.start..self.start + avail]);
            self.start += avail;
            avail
        } else {
            let n = self.stream.read(&mut into[..want])?;
            if n == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "body eof"));
            }
            n
        };
        self.left -= read as u64;
        if self.left == 0 {
            if !self.chunked {
                self.body_done = true;
            } else {
                let crlf = self
                    .read_line()?
                    .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "chunk end"))?;
                if !crlf.is_empty() {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "bad chunk end"));
                }
            }
        }
        Ok(read)
    }

    fn read_all_body(&mut self, limit: usize) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        let mut tmp = [0u8; 16 * 1024];
        loop {
            let n = self.read_body(&mut tmp)?;
            if n == 0 {
                break;
            }
            if out.len() + n > limit {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "body too large"));
            }
            out.extend_from_slice(&tmp[..n]);
        }
        Ok(out)
    }

    fn write_continue(&mut self) -> io::Result<()> {
        self.stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
        self.stream.flush()
    }

    fn respond(&mut self, status: u16, json: Option<&[u8]>, close: bool) -> io::Result<()> {
        let reason = match status {
            200 => "OK",
            204 => "No Content",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            409 => "Conflict",
            422 => "Unprocessable Entity",
            429 => "Too Many Requests",
            _ => "Internal Server Error",
        };
        let mut hdr = format!("HTTP/1.1 {status} {reason}\r\n");
        if json.is_some() {
            hdr.push_str("Content-Type: application/json\r\n");
        }
        if status != 204 {
            hdr.push_str(&format!(
                "Content-Length: {}\r\n",
                json.map_or(0, |b| b.len())
            ));
        }
        hdr.push_str(if close {
            "Connection: close\r\n\r\n"
        } else {
            "Connection: keep-alive\r\n\r\n"
        });
        self.stream.write_all(hdr.as_bytes())?;
        if status != 204 {
            if let Some(b) = json {
                if !b.is_empty() {
                    self.stream.write_all(b)?;
                }
            }
        }
        self.stream.flush()
    }
}

fn http_post_json(
    tr: &mut Transport,
    host: &str,
    path: &str,
    body: &[u8],
) -> io::Result<(u16, Vec<u8>)> {
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    tr.write_all(req.as_bytes())?;
    if !body.is_empty() {
        tr.write_all(body)?;
    }
    tr.flush()?;
    read_http_response(tr)
}

fn http_post_stream<R: Read, F: FnMut(u64)>(
    tr: &mut Transport,
    host: &str,
    path: &str,
    len: u64,
    src: &mut R,
    cancel: &AtomicBool,
    mut on_chunk: F,
) -> io::Result<u16> {
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/octet-stream\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n"
    );
    tr.write_all(req.as_bytes())?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut left = len;
    while left > 0 {
        if cancel.load(Ordering::Acquire) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        let want = (buf.len() as u64).min(left) as usize;
        let n = src.read(&mut buf[..want])?;
        if n == 0 {
            break;
        }
        tr.write_all(&buf[..n])?;
        left -= n as u64;
        on_chunk(n as u64);
    }
    tr.flush()?;
    let (code, _) = read_http_response(tr)?;
    Ok(code)
}

fn read_http_response(tr: &mut Transport) -> io::Result<(u16, Vec<u8>)> {
    let mut raw = Vec::with_capacity(4096);
    let mut buf = [0u8; 4096];

    // Loop to skip any 1xx interim response (e.g. HTTP/1.1 100 Continue)
    let (status, content_len, chunked) = loop {
        let header_end = loop {
            if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos + 4;
            }
            let n = tr.read(&mut buf)?;
            if n == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "no response"));
            }
            raw.extend_from_slice(&buf[..n]);
            if raw.len() > 32 * 1024 {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "resp too big"));
            }
        };
        let head_str = String::from_utf8_lossy(&raw[..header_end - 4]).into_owned();
        let status: u16 = head_str
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse().ok())
            .unwrap_or(500);
        raw.drain(..header_end);
        if (100..200).contains(&status) {
            continue;
        }
        let chunked = head_str.lines().any(|l| {
            l.split_once(':').is_some_and(|(k, v)| {
                k.trim().eq_ignore_ascii_case("transfer-encoding")
                    && v.to_ascii_lowercase().contains("chunked")
            })
        });
        let content_len: Option<usize> = head_str.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            if k.trim().eq_ignore_ascii_case("content-length") {
                v.trim().parse().ok()
            } else {
                None
            }
        });
        break (status, content_len, chunked);
    };

    if status == 204 || status == 304 {
        return Ok((status, Vec::new()));
    }

    if chunked {
        let mut decoded = Vec::new();
        let mut cursor = 0usize;
        loop {
            // Read chunk size line up to \r\n
            let line_end = loop {
                if let Some(rel) = raw[cursor..].windows(2).position(|w| w == b"\r\n") {
                    break cursor + rel;
                }
                let n = tr.read(&mut buf)?;
                if n == 0 {
                    return Ok((status, decoded));
                }
                raw.extend_from_slice(&buf[..n]);
                if raw.len() > MAX_JSON {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "chunk too big"));
                }
            };
            let size_str = String::from_utf8_lossy(&raw[cursor..line_end]);
            let hex_part = size_str.split(';').next().unwrap_or("").trim();
            let chunk_size = usize::from_str_radix(hex_part, 16)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad chunk size"))?;
            cursor = line_end + 2;
            if chunk_size == 0 {
                break;
            }
            if decoded.len() + chunk_size > MAX_JSON {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "body too big"));
            }
            // Ensure chunk_size + trailing \r\n bytes are available
            let need_end = cursor + chunk_size + 2;
            while raw.len() < need_end {
                let n = tr.read(&mut buf)?;
                if n == 0 {
                    let avail = (raw.len().saturating_sub(cursor)).min(chunk_size);
                    decoded.extend_from_slice(&raw[cursor..cursor + avail]);
                    return Ok((status, decoded));
                }
                raw.extend_from_slice(&buf[..n]);
            }
            decoded.extend_from_slice(&raw[cursor..cursor + chunk_size]);
            cursor += chunk_size + 2;
        }
        return Ok((status, decoded));
    }

    let mut body = raw;
    if let Some(need) = content_len {
        let cap = need.min(MAX_JSON);
        while body.len() < cap {
            let n = tr.read(&mut buf)?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&buf[..n]);
        }
        body.truncate(cap);
    } else {
        while body.len() < 512 * 1024 {
            match tr.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => body.extend_from_slice(&buf[..n]),
            }
        }
    }
    Ok((status, body))
}

// ============================================================================
// Certificate Generation, DPAPI Storage & SHA-256 Fingerprints
// ============================================================================

fn load_or_create_cert(path: &Path) -> io::Result<(Vec<u8>, String)> {
    if let Ok(encrypted) = fs::read(path) {
        if let Ok(pfx) = dpapi_unprotect(&encrypted) {
            if let Ok((_store, cert)) = import_pfx_cert(&pfx) {
                if let Some(fp) = cert_fingerprint_hex(&cert) {
                    return Ok((pfx, fp));
                }
            }
        }
    }
    let pfx = generate_self_signed_pfx()?;
    let (_store, cert) = import_pfx_cert(&pfx)?;
    let fp = cert_fingerprint_hex(&cert)
        .ok_or_else(|| io::Error::new(io::ErrorKind::Other, "fingerprint failed"))?;
    if let Ok(encrypted) = dpapi_protect(&pfx) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, encrypted);
    }
    Ok((pfx, fp))
}

fn import_pfx_cert(pfx: &[u8]) -> io::Result<(schannel::cert_store::CertStore, CertContext)> {
    let store = PfxImportOptions::new()
        .password("")
        .import(pfx)?;
    let cert = store
        .certs()
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "empty pfx"))?;
    Ok((store, cert))
}

fn cert_fingerprint_hex(cert: &CertContext) -> Option<String> {
    let digest = cert.fingerprint(HashAlgorithm::sha256()).ok()?;
    Some(hex_upper(&digest))
}

fn generate_self_signed_pfx() -> io::Result<Vec<u8>> {
    unsafe {
        let container_name = format!("GlintLocalSend_{}", now_millis());
        let mut container_w: Vec<u16> = container_name.encode_utf16().chain(Some(0)).collect();

        let mut prov = 0usize;
        CryptAcquireContextW(
            &mut prov,
            PCWSTR(container_w.as_ptr()),
            PCWSTR::null(),
            PROV_RSA_AES,
            CRYPT_NEWKEYSET | CRYPT_SILENT,
        )
        .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("CryptAcquireContext: {e}")))?;

        let mut hkey = 0usize;
        let gen_res = CryptGenKey(
            prov,
            ALG_ID(AT_KEYEXCHANGE.0),
            CRYPT_KEY_FLAGS((2048u32 << 16) | CRYPT_EXPORTABLE.0),
            &mut hkey,
        );
        if gen_res.is_err() {
            let _ = CryptReleaseContext(prov, 0);
            let _ = CryptAcquireContextW(
                &mut prov,
                PCWSTR(container_w.as_ptr()),
                PCWSTR::null(),
                PROV_RSA_AES,
                CRYPT_DELETEKEYSET | CRYPT_SILENT,
            );
            return Err(io::Error::new(io::ErrorKind::Other, "CryptGenKey failed"));
        }
        let _ = CryptDestroyKey(hkey);
        let _ = CryptReleaseContext(prov, 0);

        let mut subj_len = 0u32;
        let _ = CertStrToNameW(
            X509_ASN_ENCODING,
            w!("CN=Glint"),
            CERT_X500_NAME_STR,
            None,
            None,
            &mut subj_len,
            None,
        );
        let mut subj_buf = vec![0u8; subj_len as usize];
        CertStrToNameW(
            X509_ASN_ENCODING,
            w!("CN=Glint"),
            CERT_X500_NAME_STR,
            None,
            Some(subj_buf.as_mut_ptr()),
            &mut subj_len,
            None,
        )
        .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("CertStrToName: {e}")))?;

        let subj_blob = CRYPT_INTEGER_BLOB {
            cbData: subj_len,
            pbData: subj_buf.as_mut_ptr(),
        };
        let key_info = CRYPT_KEY_PROV_INFO {
            pwszContainerName: PWSTR(container_w.as_mut_ptr()),
            pwszProvName: PWSTR::null(),
            dwProvType: PROV_RSA_AES,
            dwFlags: CRYPT_KEY_FLAGS(CRYPT_SILENT),
            cProvParam: 0,
            rgProvParam: std::ptr::null_mut(),
            dwKeySpec: AT_KEYEXCHANGE.0,
        };
        let oid = b"1.2.840.113549.1.1.11\0"; // sha256RSA
        let sig_alg = CRYPT_ALGORITHM_IDENTIFIER {
            pszObjId: windows::core::PSTR(oid.as_ptr() as *mut u8),
            Parameters: CRYPT_INTEGER_BLOB::default(),
        };
        let mut end = GetSystemTime();
        end.wYear = end.wYear.saturating_add(10);

        let cert_ptr = CertCreateSelfSignCertificate(
            HCRYPTPROV_OR_NCRYPT_KEY_HANDLE(0),
            &subj_blob,
            CERT_CREATE_SELFSIGN_FLAGS(0),
            Some(&key_info),
            Some(&sig_alg),
            None,
            Some(&end),
            None,
        );

        let mut pfx_out: io::Result<Vec<u8>> = Err(io::Error::new(
            io::ErrorKind::Other,
            "CertCreateSelfSignCertificate failed",
        ));

        if !cert_ptr.is_null() {
            if let Ok(store) = CertOpenStore(
                CERT_STORE_PROV_MEMORY,
                Default::default(),
                None,
                CERT_OPEN_STORE_FLAGS(0),
                None,
            ) {
                let _ = CertAddCertificateContextToStore(
                    store,
                    cert_ptr,
                    CERT_STORE_ADD_REPLACE_EXISTING,
                    None,
                );
                let mut blob = CRYPT_INTEGER_BLOB::default();
                let flags = EXPORT_PRIVATE_KEYS
                    | REPORT_NO_PRIVATE_KEY
                    | REPORT_NOT_ABLE_TO_EXPORT_PRIVATE_KEY;
                if PFXExportCertStoreEx(store, &mut blob, w!(""), std::ptr::null(), flags).is_ok()
                    && blob.cbData > 0
                {
                    let mut pfx = vec![0u8; blob.cbData as usize];
                    blob.pbData = pfx.as_mut_ptr();
                    if PFXExportCertStoreEx(store, &mut blob, w!(""), std::ptr::null(), flags).is_ok() {
                        pfx.truncate(blob.cbData as usize);
                        pfx_out = Ok(pfx);
                    }
                }
                let _ = CertCloseStore(store, 0);
            }
            let _ = CertFreeCertificateContext(Some(cert_ptr));
        }

        // Delete temporary key container cleanly now that PFX holds the key
        let mut del_prov = 0usize;
        let _ = CryptAcquireContextW(
            &mut del_prov,
            PCWSTR(container_w.as_ptr()),
            PCWSTR::null(),
            PROV_RSA_AES,
            CRYPT_DELETEKEYSET | CRYPT_SILENT,
        );
        pfx_out
    }
}

fn dpapi_protect(plain: &[u8]) -> io::Result<Vec<u8>> {
    unsafe {
        let mut in_blob = CRYPT_INTEGER_BLOB {
            cbData: plain.len() as u32,
            pbData: plain.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(
            &mut in_blob,
            PCWSTR::null(),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("CryptProtectData: {e}")))?;
        let out = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec();
        let _ = LocalFree(windows::Win32::Foundation::HLOCAL(out_blob.pbData as *mut _));
        Ok(out)
    }
}

fn dpapi_unprotect(cipher: &[u8]) -> io::Result<Vec<u8>> {
    unsafe {
        let mut in_blob = CRYPT_INTEGER_BLOB {
            cbData: cipher.len() as u32,
            pbData: cipher.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(
            &mut in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("CryptUnprotectData: {e}")))?;
        let out = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec();
        let _ = LocalFree(windows::Win32::Foundation::HLOCAL(out_blob.pbData as *mut _));
        Ok(out)
    }
}

pub(crate) fn sha256_hex(data: &[u8]) -> String {
    let mut hash = [0u8; 32];
    unsafe {
        let mut alg = windows::Win32::Security::Cryptography::BCRYPT_ALG_HANDLE::default();
        if windows::Win32::Security::Cryptography::BCryptOpenAlgorithmProvider(
            &mut alg,
            BCRYPT_SHA256_ALGORITHM,
            None,
            Default::default(),
        )
        .is_ok()
        {
            let _ = BCryptHash(alg, None, data, &mut hash);
            let _ = windows::Win32::Security::Cryptography::BCryptCloseAlgorithmProvider(alg, 0);
        }
    }
    hex_upper(&hash)
}

fn file_sha256_hex(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    Some(sha256_hex(&bytes))
}

fn hex_upper(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut s, "{b:02X}");
    }
    s
}

// ============================================================================
// Protocol Helpers (BrimDeck `LocalSendProtocol` Parity)
// ============================================================================

fn parse_peer(
    val: &Value,
    ip: Ipv4Addr,
    default_port: Option<u16>,
    default_https: Option<bool>,
) -> Option<LocalSendPeerInfo> {
    let obj = val.as_object()?;
    let alias = clean_text(obj.get("alias")?.as_str()?, 64);
    let fp = obj.get("fingerprint")?.as_str()?.trim().to_string();
    if alias.is_empty() || fp.is_empty() || fp.len() > 256 {
        return None;
    }
    let port = obj
        .get("port")
        .and_then(|v| v.as_u64())
        .and_then(|p| u16::try_from(p).ok())
        .or(default_port)
        .unwrap_or(LOCALSEND_PORT);
    if port == 0 {
        return None;
    }
    let proto = obj
        .get("protocol")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let https = if !proto.is_empty() {
        proto.eq_ignore_ascii_case("https")
    } else {
        default_https.unwrap_or(true)
    };
    let model = clean_text(
        obj.get("deviceModel")
            .and_then(|v| v.as_str())
            .unwrap_or(""),
        64,
    );
    let dtype = obj
        .get("deviceType")
        .and_then(|v| v.as_str())
        .unwrap_or("desktop")
        .to_ascii_lowercase();
    Some(LocalSendPeerInfo {
        fingerprint: fp,
        alias,
        device_model: model,
        mobile: dtype == "mobile",
        ip: ip.to_string(),
        port,
        https,
    })
}

fn parse_incoming_files(val: &Value) -> Option<Vec<IncomingFileSpec>> {
    let obj = val.as_object()?;
    if obj.is_empty() || obj.len() > MAX_FILES {
        return None;
    }
    let mut out = Vec::with_capacity(obj.len());
    for (key, item) in obj {
        if key.is_empty() || key.len() > 256 {
            return None;
        }
        let f = item.as_object()?;
        let name = f.get("fileName")?.as_str()?.to_string();
        let size = f.get("size")?.as_u64()?;
        if name.is_empty() || name.len() > 2048 {
            return None;
        }
        let file_type = f
            .get("fileType")
            .and_then(|v| v.as_str())
            .unwrap_or("application/octet-stream")
            .to_string();
        let sha256 = f
            .get("sha256")
            .and_then(|v| v.as_str())
            .filter(|h| h.len() == 64)
            .map(str::to_string);
        let preview = f
            .get("preview")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        out.push(IncomingFileSpec {
            id: key.clone(),
            file_name: name,
            size,
            file_type,
            sha256,
            preview,
        });
    }
    Some(out)
}

fn extract_text_message(files: &[IncomingFileSpec]) -> Option<String> {
    if files.len() == 1 && files[0].file_type.to_ascii_lowercase().starts_with("text/") {
        return files[0].preview.clone();
    }
    None
}

/// Port of BrimDeck `LocalSendProtocol.SafeName`: strips traversal, invalid chars, and Windows reserved names.
pub fn safe_relative_path(name: &str) -> PathBuf {
    let mut parts: Vec<String> = Vec::new();
    for raw in name.split(['/', '\\']) {
        let mut part: String = raw
            .chars()
            .map(|c| {
                if (c as u32) < 32 || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        part = part.trim().trim_end_matches(['.', ' ']).to_string();
        if part.is_empty() || part == ".." {
            continue;
        }
        if part.chars().count() > 150 {
            let p = Path::new(&part);
            let ext = p
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .filter(|e| e.len() <= 20)
                .unwrap_or_default();
            let keep = 150usize.saturating_sub(ext.len());
            let head: String = part.chars().take(keep).collect();
            part = format!("{head}{ext}");
        }
        let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
        let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.as_bytes()[3].is_ascii_digit());
        if reserved {
            part.insert(0, '_');
        }
        parts.push(part);
    }
    if parts.len() > 16 {
        parts = parts.split_off(parts.len() - 16);
    }
    if parts.is_empty() {
        return PathBuf::from("file");
    }
    let mut pb = PathBuf::new();
    for p in parts {
        pb.push(p);
    }
    pb
}

/// Port of BrimDeck `LocalSendProtocol.FreePath`: appends ` (2)`, ` (3)` when path exists or is taken.
pub fn free_path(folder: &Path, relative: &Path, taken: &HashSet<PathBuf>) -> PathBuf {
    let mut path = folder.join(relative);
    if !path.exists() && !taken.contains(&path) {
        return path;
    }
    let parent = path.parent().unwrap_or(folder).to_path_buf();
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    for n in 2..10_000 {
        path = parent.join(format!("{stem} ({n}){ext}"));
        if !path.exists() && !taken.contains(&path) {
            return path;
        }
    }
    path
}

fn plan_batch_folder(save_root: &Path, files: &[IncomingFileSpec]) -> (PathBuf, Option<PathBuf>) {
    let mut tops: HashSet<String> = HashSet::new();
    for f in files {
        let rel = safe_relative_path(&f.file_name);
        if let Some(first) = rel.components().next() {
            tops.insert(first.as_os_str().to_string_lossy().to_ascii_lowercase());
        }
    }
    if tops.len() < 2 {
        return (save_root.to_path_buf(), None);
    }
    let stamp = local_batch_stamp();
    let batch = free_path(save_root, Path::new(&stamp), &HashSet::new());
    (batch.clone(), Some(batch))
}

fn plan_incoming_slots(
    folder: &Path,
    files: &[IncomingFileSpec],
) -> io::Result<HashMap<String, IncomingSlot>> {
    fs::create_dir_all(folder)?;
    let mut taken: HashSet<PathBuf> = HashSet::new();
    let mut tops: HashMap<String, PathBuf> = HashMap::new();
    let mut slots = HashMap::new();
    for f in files {
        let rel = safe_relative_path(&f.file_name);
        let mut comps = rel.components();
        let first = comps.next();
        let rest: PathBuf = comps.collect();
        let (path, top) = if rest.as_os_str().is_empty() {
            let p = free_path(folder, &rel, &taken);
            (p.clone(), p)
        } else {
            let top_name = first
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .unwrap_or_else(|| "folder".into());
            let key = top_name.to_ascii_lowercase();
            let top_dir = if let Some(existing) = tops.get(&key) {
                existing.clone()
            } else {
                let d = free_path(folder, Path::new(&top_name), &taken);
                taken.insert(d.clone());
                tops.insert(key, d.clone());
                d
            };
            let p = free_path(&top_dir, &rest, &taken);
            (p, top_dir)
        };
        taken.insert(path.clone());
        slots.insert(
            f.id.clone(),
            IncomingSlot {
                spec: f.clone(),
                token: new_uid(),
                path,
                top,
                state: 0,
            },
        );
    }
    Ok(slots)
}

pub fn default_downloads_dir() -> PathBuf {
    unsafe {
        if let Ok(pwstr) = SHGetKnownFolderPath(&FOLDERID_Downloads, Default::default(), None) {
            if !pwstr.0.is_null() {
                let s = pwstr.to_string().unwrap_or_default();
                CoTaskMemFree(Some(pwstr.0 as *const _));
                if !s.is_empty() {
                    return PathBuf::from(s);
                }
            }
        }
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        PathBuf::from(home).join("Downloads")
    } else {
        PathBuf::from("Downloads")
    }
}

pub fn resolve_save_folder(chosen: &str) -> PathBuf {
    let trimmed = chosen.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.is_absolute() {
            return p;
        }
    }
    default_downloads_dir()
}

pub fn clean_alias_choice(chosen: &str) -> String {
    clean_text(chosen, 32)
}

pub fn resolve_alias(chosen: &str, machine: &str) -> String {
    let c = clean_alias_choice(chosen);
    if !c.is_empty() {
        return c;
    }
    let m = clean_text(machine, 32);
    if !m.is_empty() {
        m
    } else {
        "Glint".to_string()
    }
}

fn clean_text(s: &str, max_chars: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(max_chars)
        .collect()
}

pub fn mime_for_name(name: &str) -> &'static str {
    let ext = Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "heic" => "image/heic",
        "svg" => "image/svg+xml",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "avi" => "video/x-msvideo",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "ogg" => "audio/ogg",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "apk" => "application/vnd.android.package-archive",
        "txt" | "log" | "md" => "text/plain",
        "html" | "htm" => "text/html",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

pub fn is_local_ipv4(ip: Ipv4Addr) -> bool {
    ip.is_loopback() || is_private_ipv4(ip)
}

fn is_private_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    a == 10
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 168)
        || (a == 169 && b == 254)
        || (a == 100 && (64..=127).contains(&b))
}

fn record_peer(shared: &Arc<Mutex<SharedState>>, peer: LocalSendPeerInfo, ip: Ipv4Addr) {
    if let Ok(mut g) = shared.lock() {
        g.peers.insert(
            peer.fingerprint.to_ascii_lowercase(),
            PeerRecord {
                info: peer,
                ip_v4: ip,
                seen: Instant::now(),
            },
        );
    }
}

fn describe_items(items: &[LocalSendItem]) -> String {
    if items.len() == 1 {
        if let Some(prev) = &items[0].preview {
            return quote_short(prev);
        }
        return format!(
            "{} · {}",
            items[0]
                .file_name
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(&items[0].file_name),
            format_bytes(items[0].size)
        );
    }
    let total: u64 = items.iter().map(|i| i.size).sum();
    format!("{} 个文件 · {}", items.len(), format_bytes(total))
}

fn describe_incoming_files(files: &[IncomingFileSpec]) -> String {
    let total: u64 = files.iter().map(|f| f.size).sum();
    if files.len() == 1 {
        let name = files[0]
            .file_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&files[0].file_name);
        return format!("{name} · {}", format_bytes(total));
    }
    format!("{} 个文件 · {}", files.len(), format_bytes(total))
}

fn quote_short(text: &str) -> String {
    let clean: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if clean.is_empty() {
        return "文字".into();
    }
    let truncated: String = clean.chars().take(48).collect();
    if clean.chars().count() > 48 {
        format!("“{truncated}…”")
    } else {
        format!("“{truncated}”")
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

static UID_SEQ: AtomicU64 = AtomicU64::new(1);

fn new_uid() -> String {
    let seq = UID_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{:016x}{:016x}", now_millis(), seq.wrapping_mul(0x9E37_79B9_7F4A_7C15))
}

fn local_time_now() -> SYSTEMTIME {
    unsafe { GetLocalTime() }
}

fn local_date_ymd() -> String {
    let st = local_time_now();
    format!("{:04}-{:02}-{:02}", st.wYear, st.wMonth, st.wDay)
}

fn local_batch_stamp() -> String {
    let st = local_time_now();
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    )
}

fn local_stamp_compact() -> String {
    let st = local_time_now();
    format!(
        "{:04}-{:02}-{:02} {:02}{:02}{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    )
}

fn sleep_interruptible(dur: Duration, stop: &AtomicBool) {
    let end = Instant::now() + dur;
    while Instant::now() < end && !stop.load(Ordering::Acquire) {
        std::thread::sleep(Duration::from_millis(40).min(end.saturating_duration_since(Instant::now())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_relative_path_sanitizes_traversal_and_reserved_names() {
        assert_eq!(safe_relative_path("../../etc/passwd"), PathBuf::from("etc\\passwd"));
        assert_eq!(safe_relative_path("CON.txt"), PathBuf::from("_CON.txt"));
        assert_eq!(safe_relative_path("a:b*c?d.png"), PathBuf::from("a_b_c_d.png"));
        assert_eq!(safe_relative_path("folder/sub/photo.jpg"), PathBuf::from("folder\\sub\\photo.jpg"));
    }

    #[test]
    fn self_signed_certificate_generates_valid_sha256_fingerprint_and_tls_roundtrip() {
        let pfx = generate_self_signed_pfx().expect("self-signed pfx");
        let (_store, cert) = import_pfx_cert(&pfx).expect("import pfx");
        let fp = cert_fingerprint_hex(&cert).expect("sha256 fingerprint");
        assert_eq!(fp.len(), 64);
        assert!(fp.chars().all(|c| c.is_ascii_hexdigit()));

        // Spin up a loopback HTTPS LocalSend v2.1 server and verify register + text + file upload!
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind loopback");
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();

        let tmp = std::env::temp_dir().join(format!("glint_ls_test_{}", now_millis()));
        let _ = fs::create_dir_all(&tmp);

        let stop = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Mutex::new(SharedState {
            self_id: Some(SelfIdentity {
                alias: "ReceiverPC".into(),
                fingerprint: fp.clone(),
                port,
                https: true,
                device_model: "Windows".into(),
            }),
            save_folder: tmp.to_string_lossy().into_owned(),
            ..Default::default()
        }));

        let s_stop = Arc::clone(&stop);
        let s_shared = Arc::clone(&shared);
        let s_pfx = Some(pfx.clone());
        let srv_thread = std::thread::spawn(move || run_tcp_server(listener, s_stop, s_shared, s_pfx));

        let peer = LocalSendPeerInfo {
            fingerprint: fp.clone(),
            alias: "ReceiverPC".into(),
            device_model: "Windows".into(),
            mobile: false,
            ip: "127.0.0.1".into(),
            port,
            https: true,
        };
        let sender_id = SelfIdentity {
            alias: "SenderPhone".into(),
            fingerprint: sha256_hex(b"sender-phone"),
            port: 53317,
            https: true,
            device_model: "Phone".into(),
        };

        // 1. Register over real HTTPS TLS
        let reg = register_with_peer(&peer, Ipv4Addr::LOCALHOST, &sender_id, Some(&pfx))
            .expect("HTTPS register should succeed");
        assert_eq!(reg.alias, "ReceiverPC");

        // 2. Send a file over real HTTPS with SHA-256 certificate pinning + auto-accept
        let auto_accept_shared = Arc::clone(&shared);
        let acceptor = std::thread::spawn(move || {
            for _ in 0..80 {
                if let Ok(g) = auto_accept_shared.lock() {
                    if let Some(sess) = g.incoming_session.as_ref() {
                        sess.gate.set(true);
                        return;
                    }
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        });

        let payload = b"Hello LocalSend v2.1 over real Windows Schannel HTTPS!".to_vec();
        let items = vec![LocalSendItem {
            id: "f1".into(),
            file_name: "greeting.txt".into(),
            size: payload.len() as u64,
            file_type: "text/plain".into(),
            preview: None, // force binary file upload
            path: None,
            bytes: Some(payload.clone()),
        }];
        let ctrl = Arc::new(OutgoingControl {
            cancel: Arc::new(AtomicBool::new(false)),
            session_id: Mutex::new(None),
            stopped_by_peer: AtomicBool::new(false),
            stopped_here: AtomicBool::new(false),
        });
        let client_shared = Arc::new(Mutex::new(SharedState::default()));
        run_send_worker(
            PeerRecord {
                info: peer,
                ip_v4: Ipv4Addr::LOCALHOST,
                seen: Instant::now(),
            },
            sender_id,
            Some(pfx),
            items,
            ctrl,
            Arc::clone(&client_shared),
        );
        let _ = acceptor.join();

        let status = client_shared.lock().unwrap().active_transfer.clone().unwrap();
        assert_eq!(status.phase, TransferPhase::Done, "send outcome: {}", status.outcome);
        let saved = tmp.join("greeting.txt");
        assert_eq!(fs::read(&saved).expect("saved file"), payload);

        stop.store(true, Ordering::Release);
        let _ = srv_thread.join();
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn lan_route_selection_bypasses_clash_tun_for_same_and_cross_subnet() {
        assert!(is_tun_or_vpn_adapter(53, Ipv4Addr::new(198, 18, 0, 1), "Meta", "Meta Tunnel"));
        assert!(is_tun_or_vpn_adapter(6, Ipv4Addr::new(198, 18, 0, 1), "Clash", "Wintun Userspace Tunnel"));
        assert!(is_tun_or_vpn_adapter(6, Ipv4Addr::new(172, 24, 0, 1), "vEthernet (WSL)", "Hyper-V Virtual Ethernet Adapter"));
        assert!(!is_tun_or_vpn_adapter(71, Ipv4Addr::new(192, 168, 1, 2), "WLAN", "Intel(R) Wi-Fi 6E AX211 160MHz"));

        let ifaces = vec![
            LanInterface {
                ip: Ipv4Addr::new(198, 18, 0, 1),
                prefix_len: 30,
                if_index: 29,
                has_gateway: true,
                is_tun_or_vpn: true,
                name: "Meta".into(),
            },
            LanInterface {
                ip: Ipv4Addr::new(192, 168, 1, 2),
                prefix_len: 24,
                if_index: 13,
                has_gateway: true,
                is_tun_or_vpn: false,
                name: "WLAN".into(),
            },
        ];

        // Same-subnet peer picks physical WLAN first and never picks Meta TUN
        let same = candidate_lan_routes(Ipv4Addr::new(192, 168, 1, 102), &ifaces);
        assert_eq!(same.len(), 1);
        assert_eq!(same[0].if_index, 13);
        assert_eq!(same[0].ip, Ipv4Addr::new(192, 168, 1, 2));

        // Cross-subnet LAN peer (where OS default route points to Meta TUN 0.0.0.0/0!)
        // ALSO picks physical WLAN with gateway via IP_UNICAST_IF!
        let cross = candidate_lan_routes(Ipv4Addr::new(192, 168, 0, 50), &ifaces);
        assert_eq!(cross.len(), 1);
        assert_eq!(cross[0].if_index, 13);
        assert_eq!(cross[0].ip, Ipv4Addr::new(192, 168, 1, 2));
    }

    #[test]
    fn send_items_to_peer_matches_uppercase_and_lowercase_fingerprints() {
        let mut ls = LocalSendDiscovery::default();
        ls.active = true;
        let upper_fp = "A1B2C3D4E5F60718293A4B5C6D7E8F90A1B2C3D4E5F60718293A4B5C6D7E8F90".to_string();
        {
            let mut g = ls.shared.lock().unwrap();
            g.self_id = Some(SelfIdentity {
                alias: "PC".into(),
                fingerprint: sha256_hex(b"self"),
                port: 53317,
                https: false,
                device_model: "Windows".into(),
            });
            g.peers.insert(
                upper_fp.to_ascii_lowercase(),
                PeerRecord {
                    info: LocalSendPeerInfo {
                        fingerprint: upper_fp.clone(),
                        alias: "Phone".into(),
                        device_model: "Xiaomi".into(),
                        mobile: true,
                        ip: "127.0.0.1".into(),
                        port: 1, // unreachable port, but lookup MUST succeed before spawning worker
                        https: false,
                    },
                    ip_v4: Ipv4Addr::LOCALHOST,
                    seen: Instant::now(),
                },
            );
        }
        let items = vec![LocalSendItem {
            id: "1".into(),
            file_name: "a.txt".into(),
            size: 2,
            file_type: "text/plain".into(),
            preview: Some("hi".into()),
            path: None,
            bytes: Some(b"hi".to_vec()),
        }];
        assert!(
            ls.send_items_to_peer(&upper_fp, items).is_ok(),
            "uppercase peer fingerprint must match lowercase peers map key"
        );
        ls.cancel_transfer();
    }

    #[test]
    fn read_http_response_decodes_chunked_encoding_without_eof_wait() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut req = [0u8; 512];
            let _ = s.read(&mut req);
            // Send chunked response and deliberately KEEP socket open (keep-alive) to verify no EOF hang!
            let resp = concat!(
                "HTTP/1.1 200 OK\r\n",
                "Content-Type: application/json\r\n",
                "Transfer-Encoding: chunked\r\n",
                "Connection: keep-alive\r\n\r\n",
                "10\r\n{\"sessionId\":\"ab\r\n",
                "15\r\nc\",\"files\":{\"1\":\"t\"}}\r\n",
                "0\r\n\r\n"
            );
            s.write_all(resp.as_bytes()).unwrap();
            s.flush().unwrap();
            std::thread::sleep(Duration::from_millis(600));
        });

        let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut tr = Transport::Plain(stream);
        let t0 = Instant::now();
        let (code, body) = http_post_json(&mut tr, "127.0.0.1", "/test", b"{}").unwrap();
        assert_eq!(code, 200);
        assert_eq!(
            String::from_utf8(body).unwrap(),
            "{\"sessionId\":\"abc\",\"files\":{\"1\":\"t\"}}"
        );
        assert!(
            t0.elapsed() < Duration::from_millis(400),
            "chunked reader must finish at 0-chunk without waiting for EOF"
        );
        let _ = server.join();
    }

    #[test]
    fn live_ip_unicast_if_connects_on_local_lan_while_tun_active() {
        let ifaces = local_lan_interfaces();
        // Verify Meta/Clash TUN (198.18.x.x) is never misclassified as a physical LAN NIC
        assert!(
            !ifaces.iter().any(|i| !i.is_tun_or_vpn && i.ip.octets()[0] == 198 && i.ip.octets()[1] == 18),
            "Clash/Meta TUN 198.18.x.x must be filtered out of physical LAN interfaces"
        );
        if let Some(lan) = ifaces.iter().find(|i| !i.is_tun_or_vpn) {
            let listener = TcpListener::bind(SocketAddrV4::new(lan.ip, 0)).expect("bind LAN IP");
            let port = listener.local_addr().unwrap().port();
            let srv = std::thread::spawn(move || {
                let (mut s, peer_addr) = listener.accept().expect("accept");
                let _ = s.write_all(b"OK");
                peer_addr
            });
            let mut client = connect_tcp_lan_bypass(lan.ip, port, Duration::from_secs(3))
                .expect("IP_UNICAST_IF LAN bypass connect should succeed");
            let mut buf = [0u8; 2];
            client.read_exact(&mut buf).unwrap();
            assert_eq!(&buf, b"OK");
            let seen_remote = srv.join().unwrap();
            assert_eq!(seen_remote.ip(), std::net::IpAddr::V4(lan.ip));
        }
    }
}
