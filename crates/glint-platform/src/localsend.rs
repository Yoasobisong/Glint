use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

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

/// Real LocalSend v2 UDP multicast discovery service (`224.0.0.167:53317`).
/// Zero sockets and zero memory when toggled OFF.
pub struct LocalSendDiscovery {
    active: bool,
    socket: Option<UdpSocket>,
    alias: String,
    fingerprint: String,
    peers: Vec<(String, Instant)>,
    last_announce: Option<Instant>,
}

impl Default for LocalSendDiscovery {
    fn default() -> Self {
        let host = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Glint-PC".to_string());
        Self {
            active: false,
            socket: None,
            alias: format!("Glint · {host}"),
            fingerprint: format!("glint-{}", host.to_lowercase()),
            peers: Vec::new(),
            last_announce: None,
        }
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
        self.peers.iter().map(|(n, _)| n.clone()).collect()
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
        } else {
            self.socket = None;
            self.peers.clear();
            self.last_announce = None;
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
            let Ok((n, _addr)) = sock.recv_from(&mut buf) else {
                break;
            };
            if let Ok(ann) = serde_json::from_slice::<Announcement>(&buf[..n]) {
                if ann.fingerprint == self.fingerprint {
                    continue;
                }
                let label = format!("{} ({})", ann.alias, ann.device_model);
                if let Some(existing) = self.peers.iter_mut().find(|(p, _)| *p == label) {
                    existing.1 = Instant::now();
                } else {
                    self.peers.push((label, Instant::now()));
                }
            }
        }
        self.peers
            .retain(|(_, seen)| seen.elapsed() < Duration::from_secs(30));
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
}
