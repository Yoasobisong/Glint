//! Event-driven paired Classic/LE Bluetooth monitor with low-latency connection detection
//! and stale-cache battery protection.
//!
//! - Watches both Classic/LE AssociationEndpoints and `BTH` PnP device nodes (`DEVPKEY_Bluetooth_Battery`).
//! - Uses zero-inquiry Win32 `BluetoothFindFirstDevice` (`<1ms`) to catch Classic connects/disconnects
//!   immediately when WinRT AEP `IsConnected` events lag.
//! - Suppresses stale Windows last-session cached battery values briefly on fresh reconnects until
//!   the device reports a fresh reading (or the grace window confirms the level is unchanged).
use std::collections::{BTreeMap, HashMap};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, SyncSender},
};
use std::time::{Duration, Instant};

use glint_core::DeviceBattery;
use windows::Devices::Bluetooth::{BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::{
    DeviceInformation, DeviceInformationKind, DeviceInformationUpdate, DeviceWatcher,
};
use windows::Foundation::Collections::{IIterable, IMapView};
use windows::Foundation::{IPropertyValue, TypedEventHandler};
use windows::core::{HSTRING, IInspectable, Interface};

const CONNECTED: &str = "System.Devices.Aep.IsConnected";
const ADDRESS: &str = "System.Devices.Aep.DeviceAddress";
const CATEGORY: &str = "System.Devices.Aep.Category";
const NAME: &str = "System.ItemNameDisplay";
const APPEARANCE: &str = "System.Devices.Aep.Bluetooth.Le.Appearance";
const BATTERY_KEY: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";
const BTH_DEVICE_AQS: &str = "System.Devices.DeviceInstanceId:~<\"BTH\"";

/// Fresh-reconnect stale-cache grace window: holds a battery value that matches the
/// pre-connect Windows PnP cache so HFP/GATT has time to deliver the real current level
/// before the connect notice starts sweeping the battery ring.
const STALE_GRACE_MS: u64 = 1150;
/// Rapid cache probe offsets (ms) after a fresh connect so real HFP/GATT updates land immediately.
const PROBE_OFFSETS_MS: [u64; 6] = [250, 600, 1000, 1250, 2000, 3200];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Endpoint {
    name: String,
    address: String,
    kind: String,
    connected: bool,
}

#[derive(Clone, Copy, Debug)]
struct ConnectProbe {
    connected_at: Instant,
    stale_hint: Option<u8>,
    confirmed: bool,
}

#[derive(Default)]
struct Roster {
    endpoints: BTreeMap<String, Endpoint>,
    sources: BTreeMap<String, usize>,
    /// Live published battery percentages per MAC.
    levels: HashMap<String, u8>,
    /// Last battery percentage known for a MAC while disconnected (or from dormant PnP nodes).
    stale_levels: HashMap<String, u8>,
    /// Per-device-node battery observations from the `BTH` PnP watcher (`node_id -> (mac, pct)`).
    pnp_nodes: HashMap<String, (String, Option<u8>)>,
    /// Active reconnect probes gating stale PnP cache values.
    probes: HashMap<String, ConnectProbe>,
    listed: [bool; 2],
    // Per-source AEP callback revision so unrelated PnP/Classic updates never discard BLE enumerations.
    aep_event_rev: [u64; 2],
    // Reject cache/enumeration results that straddle a connection change.
    generation: u64,
    revision: u64,
}

impl Roster {
    fn ready(&self) -> bool {
        self.listed.iter().all(|v| *v)
    }

    fn connected(&self) -> BTreeMap<String, Endpoint> {
        let mut out = BTreeMap::new();
        for e in self
            .endpoints
            .values()
            .filter(|e| e.connected && !e.address.is_empty() && !e.name.is_empty())
        {
            out.entry(e.address.clone()).or_insert_with(|| e.clone());
        }
        out
    }

    fn changed(&mut self, before: BTreeMap<String, Endpoint>, now: Instant) {
        let after = self.connected();
        if before.keys().ne(after.keys()) {
            self.generation = self.generation.wrapping_add(1);
            // Remember the last level of any newly disconnected device so the next reconnect
            // knows what Windows' stale PnP cache will still contain at T=0.
            for mac in before.keys() {
                if !after.contains_key(mac) {
                    if let Some(level) = self.levels.remove(mac) {
                        self.stale_levels.insert(mac.clone(), level);
                    }
                    self.probes.remove(mac);
                }
            }
            // Start a fresh-read probe for any newly connected device (after startup baseline).
            if self.ready() {
                for mac in after.keys() {
                    if !before.contains_key(mac) {
                        let stale_hint = self
                            .stale_levels
                            .get(mac)
                            .copied()
                            .or_else(|| self.pnp_level_for(mac));
                        self.levels.remove(mac);
                        self.probes.insert(
                            mac.clone(),
                            ConnectProbe {
                                connected_at: now,
                                stale_hint,
                                confirmed: false,
                            },
                        );
                    }
                }
            }
            self.levels
                .retain(|key, _| before.contains_key(key) && after.contains_key(key));
        }
        self.revision = self.revision.wrapping_add(1);
    }

    fn pnp_level_for(&self, mac: &str) -> Option<u8> {
        self.pnp_nodes
            .values()
            .find_map(|(m, pct)| (m == mac).then_some(*pct).flatten())
    }

    fn add(&mut self, id: String, e: Endpoint, now: Instant) {
        if self.endpoints.get(&id) == Some(&e) {
            return;
        }
        let before = self.connected();
        self.endpoints.insert(id, e);
        self.changed(before, now);
    }

    fn remove(&mut self, id: &str, now: Instant) {
        if !self.endpoints.contains_key(id) {
            return;
        }
        let before = self.connected();
        self.endpoints.remove(id);
        self.sources.remove(id);
        self.changed(before, now);
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            ready: self.ready(),
            devices: self
                .connected()
                .into_iter()
                .map(|(mac, e)| {
                    let percent = self.levels.get(&mac).copied().unwrap_or(255);
                    (
                        mac,
                        DeviceBattery {
                            name: e.name,
                            kind_label: e.kind,
                            percent,
                            charging: false,
                        },
                    )
                })
                .collect(),
        }
    }

    /// Filters a fresh PnP battery reading against any active reconnect stale-cache guard.
    fn accept_level(&mut self, mac: &str, level: u8, from_live_update: bool, now: Instant) -> bool {
        if let Some(probe) = self.probes.get_mut(mac) {
            if !probe.confirmed {
                let elapsed_ms = now.saturating_duration_since(probe.connected_at).as_millis() as u64;
                let changed_from_stale = probe.stale_hint.is_none_or(|old| old != level);
                let fresh_event = from_live_update && elapsed_ms >= 150;
                if changed_from_stale || fresh_event || elapsed_ms >= STALE_GRACE_MS {
                    probe.confirmed = true;
                } else {
                    return false;
                }
            }
        }
        true
    }

    fn apply_levels(&mut self, generation: u64, levels: HashMap<String, u8>, now: Instant) {
        if generation != self.generation {
            return;
        }
        let connected = self.connected();
        let mut next = HashMap::new();
        for (mac, level) in levels {
            if !connected.contains_key(&mac) {
                self.stale_levels.insert(mac, level);
                continue;
            }
            if self.accept_level(&mac, level, false, now) {
                next.insert(mac, level);
            }
        }
        // Preserve already-confirmed levels for devices whose PnP property momentarily omitted them.
        for (mac, &old) in &self.levels {
            if connected.contains_key(mac) && !next.contains_key(mac) {
                let holding = self.probes.get(mac).is_some_and(|p| !p.confirmed);
                if !holding {
                    next.insert(mac.clone(), old);
                }
            }
        }
        if self.levels != next {
            self.levels = next;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    fn apply_pnp_node(
        &mut self,
        node_id: String,
        mac: String,
        level: Option<u8>,
        is_update: bool,
        now: Instant,
    ) -> bool {
        let effective = if is_update && level.is_none() {
            self.pnp_nodes.get(&node_id).and_then(|(_, l)| *l)
        } else {
            level
        };
        let prev = self.pnp_nodes.insert(node_id, (mac.clone(), effective));
        let changed = prev.as_ref().map(|(_, l)| *l) != Some(effective);
        let Some(pct) = effective else {
            return changed;
        };
        let connected = self.connected();
        if !connected.contains_key(&mac) {
            self.stale_levels.insert(mac, pct);
            return false;
        }
        if self.accept_level(&mac, pct, is_update, now) && self.levels.get(&mac).copied() != Some(pct) {
            self.levels.insert(mac, pct);
            self.revision = self.revision.wrapping_add(1);
            return true;
        }
        false
    }

    fn remove_pnp_node(&mut self, node_id: &str) {
        self.pnp_nodes.remove(node_id);
    }

    /// Reconciles Classic Bluetooth connection states from zero-inquiry Win32 `BluetoothFindFirstDevice`
    /// without ever disturbing BLE-only (`source == 1`) endpoints.
    fn apply_classic_states(&mut self, states: &HashMap<String, (String, bool)>, now: Instant) -> bool {
        if states.is_empty() {
            return false;
        }
        let before = self.connected();
        let mut touched = false;
        for (mac, (name, is_conn)) in states {
            let mut matched_classic = false;
            for (id, ep) in &mut self.endpoints {
                let is_classic = self.sources.get(id).copied() == Some(0)
                    || id.starts_with("classic-win32:");
                if is_classic && ep.address == *mac {
                    matched_classic = true;
                    if ep.connected != *is_conn {
                        ep.connected = *is_conn;
                        touched = true;
                    }
                    if ep.name.is_empty() && !name.is_empty() {
                        ep.name = name.clone();
                        touched = true;
                    }
                }
            }
            if !matched_classic && *is_conn {
                let synthetic_id = format!("classic-win32:{mac}");
                let fallback_kind = kind("", None);
                let ep = Endpoint {
                    name: name.clone(),
                    address: mac.clone(),
                    kind: infer_kind_from_name(name, &fallback_kind),
                    connected: true,
                };
                self.sources.insert(synthetic_id.clone(), 0);
                self.endpoints.insert(synthetic_id, ep);
                touched = true;
            }
        }
        if touched {
            self.changed(before, now);
        }
        touched
    }

    fn replace_source(
        &mut self,
        index: usize,
        entries: Vec<(String, Endpoint)>,
        now: Instant,
    ) {
        let ids = entries
            .iter()
            .map(|(id, _)| id.clone())
            .collect::<std::collections::BTreeSet<_>>();
        let removed = self
            .sources
            .iter()
            .filter(|(id, source)| {
                **source == index && !id.starts_with("classic-win32:") && !ids.contains(*id)
            })
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        for id in removed {
            self.remove(&id, now);
        }
        // Drop any synthetic Win32 entry once the real Classic AEP entry for that MAC exists.
        if index == 0 {
            let macs: std::collections::HashSet<&str> = entries
                .iter()
                .filter(|(_, e)| !e.address.is_empty())
                .map(|(_, e)| e.address.as_str())
                .collect();
            let synth_remove: Vec<String> = self
                .endpoints
                .iter()
                .filter(|(id, e)| {
                    id.starts_with("classic-win32:") && macs.contains(e.address.as_str())
                })
                .map(|(id, _)| id.clone())
                .collect();
            for id in synth_remove {
                self.endpoints.remove(&id);
                self.sources.remove(&id);
            }
        }
        for (id, e) in entries {
            self.sources.insert(id.clone(), index);
            self.add(id, e, now);
        }
        if !self.listed[index] {
            self.listed[index] = true;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    fn has_paired_source(&self, index: usize) -> bool {
        self.sources.values().any(|&src| src == index)
    }

    fn has_active_probe(&self, now: Instant) -> bool {
        self.probes.values().any(|p| {
            now.saturating_duration_since(p.connected_at) < Duration::from_millis(3600)
        })
    }

    fn next_probe_due(&self, now: Instant, last_probe: Instant) -> Option<Duration> {
        let mut soonest: Option<Duration> = None;
        for probe in self.probes.values() {
            let elapsed = now.saturating_duration_since(probe.connected_at);
            for &offset_ms in &PROBE_OFFSETS_MS {
                let target = probe.connected_at + Duration::from_millis(offset_ms);
                if target > last_probe {
                    let wait = target.saturating_duration_since(now);
                    soonest = Some(match soonest {
                        Some(cur) => cur.min(wait),
                        None => wait,
                    });
                    break;
                }
            }
            if !probe.confirmed && elapsed < Duration::from_millis(STALE_GRACE_MS) {
                let grace_left = Duration::from_millis(STALE_GRACE_MS).saturating_sub(elapsed);
                soonest = Some(match soonest {
                    Some(cur) => cur.min(grace_left),
                    None => grace_left,
                });
            }
        }
        soonest
    }
}

#[derive(Default, Clone)]
pub(super) struct Snapshot {
    pub ready: bool,
    pub devices: Vec<(String, DeviceBattery)>,
}

pub(super) struct BluetoothMonitor {
    roster: Arc<Mutex<Roster>>,
    stop: Arc<AtomicBool>,
    wake: SyncSender<()>,
}

impl BluetoothMonitor {
    pub fn new() -> Self {
        let roster = Arc::new(Mutex::new(Roster::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (wake, wake_rx) = mpsc::sync_channel(1);
        let r = roster.clone();
        let s = stop.clone();
        let w = wake.clone();
        let _ = std::thread::Builder::new()
            .name("Glint Bluetooth connections".into())
            .spawn(move || run(r, s, w, wake_rx));
        Self { roster, stop, wake }
    }
    pub fn snapshot(&self) -> Snapshot {
        self.roster.lock().map(|r| r.snapshot()).unwrap_or_default()
    }
    pub fn revision(&self) -> u64 {
        self.roster.lock().map(|r| r.revision).unwrap_or(0)
    }
}

impl Drop for BluetoothMonitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.wake.try_send(());
    }
}

fn property(props: &IMapView<HSTRING, IInspectable>, key: &str) -> Option<IPropertyValue> {
    props.Lookup(&HSTRING::from(key)).ok()?.cast().ok()
}

fn battery_byte(props: &IMapView<HSTRING, IInspectable>) -> Option<u8> {
    let p = property(props, BATTERY_KEY)?;
    p.GetUInt8()
        .ok()
        .or_else(|| p.GetInt32().ok().and_then(|v| u8::try_from(v).ok()))
        .or_else(|| p.GetUInt32().ok().and_then(|v| u8::try_from(v).ok()))
        .filter(|&v| v <= 100)
}

fn text(props: &IMapView<HSTRING, IInspectable>, key: &str) -> Option<String> {
    let p = property(props, key)?;
    p.GetString().ok().map(|s| s.to_string()).or_else(|| {
        let mut a = windows::core::Array::new();
        p.GetStringArray(&mut a).ok()?;
        Some(
            a.iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .join(","),
        )
    })
}

fn infer_kind_from_name(name: &str, fallback: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.contains("airpods max") {
        return "耳机".into();
    }
    if lower.contains("airpods")
        || lower.contains("buds")
        || lower.contains("wf-")
        || lower.contains("earbud")
    {
        return "耳塞".into();
    }
    if lower.contains("wh-")
        || lower.contains("headphone")
        || lower.contains("headset")
        || lower.contains("耳机")
    {
        return "耳机".into();
    }
    if lower.contains("mouse") || lower.contains("鼠标") || lower.contains("mx master") {
        return "鼠标".into();
    }
    if lower.contains("keyboard") || lower.contains("键盘") || lower.contains("mx keys") {
        return "键盘".into();
    }
    if lower.contains("speaker") || lower.contains("音箱") || lower.contains("jbl") {
        return "音箱".into();
    }
    if lower.contains("xbox") || lower.contains("dualsense") || lower.contains("controller") {
        return "手柄".into();
    }
    fallback.into()
}

fn kind(category: &str, appearance: Option<u16>) -> String {
    let c = category.to_ascii_lowercase();
    if c.contains("communication.phone") {
        return "手机".into();
    }
    if c.contains("mouse") || c.contains("pointing") {
        "鼠标"
    } else if c.contains("keyboard") {
        "键盘"
    } else if c.contains("speaker") {
        "音箱"
    } else if c.contains("game") {
        "手柄"
    } else if c.contains("pen") || c.contains("digitizer") {
        "触控笔"
    } else if c.contains("head") || c.contains("audio") {
        "耳机"
    } else {
        match appearance {
            Some(0x03C1) => "键盘",
            Some(0x03C2) => "鼠标",
            Some(0x03C3 | 0x03C4) => "手柄",
            Some(0x03C5 | 0x03C7) => "触控笔",
            Some(0x0941) => "耳塞",
            Some(a) if a >> 6 == 0x025 => "耳机",
            Some(a) if a >> 6 == 0x021 => "音箱",
            Some(a) if a >> 6 == 0x001 => "手机",
            _ => "蓝牙",
        }
    }
    .into()
}

fn endpoint(info: &DeviceInformation) -> Option<(String, Endpoint)> {
    let id = info.Id().ok()?.to_string();
    let props = info.Properties().ok()?;
    let address = text(&props, ADDRESS)
        .and_then(|s| super::extract_bt_mac(&s))
        .or_else(|| super::extract_bt_mac(&id))
        .unwrap_or_default();
    let name: String = info.Name().ok()?.to_string().trim().into();
    let base_kind = kind(
        &text(&props, CATEGORY).unwrap_or_default(),
        property(&props, APPEARANCE).and_then(|p| p.GetUInt16().ok()),
    );
    let resolved_kind = if base_kind == "蓝牙" {
        infer_kind_from_name(&name, &base_kind)
    } else {
        base_kind
    };
    Some((
        id,
        Endpoint {
            name,
            address,
            connected: property(&props, CONNECTED)
                .and_then(|p| p.GetBoolean().ok())
                .unwrap_or(false),
            kind: resolved_kind,
        },
    ))
}

fn update(r: &mut Roster, update: &DeviceInformationUpdate, now: Instant) {
    let Ok(id) = update.Id() else {
        return;
    };
    let Ok(props) = update.Properties() else {
        return;
    };
    let before = r.connected();
    let Some(e) = r.endpoints.get_mut(&id.to_string()) else {
        return;
    };
    let previous = e.clone();
    if let Some(v) = property(&props, CONNECTED).and_then(|p| p.GetBoolean().ok()) {
        e.connected = v;
    }
    if let Some(v) = text(&props, ADDRESS).and_then(|s| super::extract_bt_mac(&s)) {
        e.address = v;
    }
    let appearance = property(&props, APPEARANCE).and_then(|p| p.GetUInt16().ok());
    if let Some(v) = text(&props, CATEGORY) {
        e.kind = kind(&v, appearance);
    } else if appearance.is_some() {
        e.kind = kind("", appearance);
    }
    if let Some(v) = text(&props, NAME).filter(|s| !s.trim().is_empty()) {
        e.name = v.trim().into();
    }
    if *e == previous {
        return;
    }
    r.changed(before, now);
}

fn properties() -> windows::core::Result<IIterable<HSTRING>> {
    vec![CONNECTED, ADDRESS, CATEGORY, NAME, APPEARANCE]
        .into_iter()
        .map(HSTRING::from)
        .collect::<Vec<_>>()
        .try_into()
}

fn battery_properties() -> windows::core::Result<IIterable<HSTRING>> {
    vec![HSTRING::from(BATTERY_KEY)].try_into()
}

// Tokens are explicitly removed on stop; event closures cannot keep the watcher
// alive. Callbacks only copy cached properties into the small roster mutex and nudge wake.
struct Watch {
    watcher: DeviceWatcher,
    tokens: [windows::Foundation::EventRegistrationToken; 4],
}
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.watcher.Stop();
        let _ = self.watcher.RemoveAdded(self.tokens[0]);
        let _ = self.watcher.RemoveUpdated(self.tokens[1]);
        let _ = self.watcher.RemoveRemoved(self.tokens[2]);
        let _ = self.watcher.RemoveEnumerationCompleted(self.tokens[3]);
    }
}

fn watch(
    aqs: &HSTRING,
    index: usize,
    roster: &Arc<Mutex<Roster>>,
    wake: &SyncSender<()>,
) -> windows::core::Result<Watch> {
    let watcher = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(
        aqs,
        &properties()?,
        DeviceInformationKind::AssociationEndpoint,
    )?;
    let (r, w) = (roster.clone(), wake.clone());
    let added = watcher.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(
        move |_, info| {
            if let Some(info) = info {
                if let Some((id, e)) = endpoint(info) {
                    if let Ok(mut r) = r.lock() {
                        r.aep_event_rev[index] = r.aep_event_rev[index].wrapping_add(1);
                        r.sources.insert(id.clone(), index);
                        r.add(id, e, Instant::now());
                    }
                    let _ = w.try_send(());
                }
            }
            Ok(())
        },
    ))?;
    let (r, w) = (roster.clone(), wake.clone());
    let updated = watcher.Updated(
        &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, info| {
            if let Some(info) = info {
                if let Ok(mut r) = r.lock() {
                    r.aep_event_rev[index] = r.aep_event_rev[index].wrapping_add(1);
                    update(&mut r, info, Instant::now());
                }
                let _ = w.try_send(());
            }
            Ok(())
        }),
    )?;
    let (r, w) = (roster.clone(), wake.clone());
    let removed = watcher.Removed(
        &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, info| {
            if let Some(info) = info {
                if let Ok(id) = info.Id() {
                    if let Ok(mut r) = r.lock() {
                        r.aep_event_rev[index] = r.aep_event_rev[index].wrapping_add(1);
                        r.remove(&id.to_string(), Instant::now());
                    }
                    let _ = w.try_send(());
                }
            }
            Ok(())
        }),
    )?;
    let (r, w) = (roster.clone(), wake.clone());
    let listed = watcher.EnumerationCompleted(
        &TypedEventHandler::<DeviceWatcher, IInspectable>::new(move |_, _| {
            if let Ok(mut r) = r.lock() {
                r.listed[index] = true;
                r.revision = r.revision.wrapping_add(1);
            }
            let _ = w.try_send(());
            Ok(())
        }),
    )?;
    let guard = Watch {
        watcher,
        tokens: [added, updated, removed, listed],
    };
    guard.watcher.Start()?;
    Ok(guard)
}

fn watch_battery_nodes(
    roster: &Arc<Mutex<Roster>>,
    wake: &SyncSender<()>,
    ble_nudge: &Arc<AtomicBool>,
) -> windows::core::Result<Watch> {
    let aqs = HSTRING::from(BTH_DEVICE_AQS);
    let watcher = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(
        &aqs,
        &battery_properties()?,
        DeviceInformationKind::Device,
    )?;
    let (r, w, bn) = (roster.clone(), wake.clone(), ble_nudge.clone());
    let added = watcher.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(
        move |_, info| {
            if let Some(info) = info {
                if let Ok(id) = info.Id() {
                    let id = id.to_string();
                    if id.to_ascii_uppercase().contains("BTHLE") {
                        bn.store(true, Ordering::Release);
                    }
                    if let Some(mac) = super::extract_bt_mac(&id) {
                        let pct = info.Properties().ok().and_then(|p| battery_byte(&p));
                        if let Ok(mut r) = r.lock() {
                            r.apply_pnp_node(id, mac, pct, false, Instant::now());
                        }
                        let _ = w.try_send(());
                    }
                }
            }
            Ok(())
        },
    ))?;
    let (r, w, bn) = (roster.clone(), wake.clone(), ble_nudge.clone());
    let updated = watcher.Updated(
        &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, info| {
            if let Some(info) = info {
                if let Ok(id) = info.Id() {
                    let id = id.to_string();
                    if id.to_ascii_uppercase().contains("BTHLE") {
                        bn.store(true, Ordering::Release);
                    }
                    if let Some(mac) = super::extract_bt_mac(&id) {
                        let pct = info.Properties().ok().and_then(|p| battery_byte(&p));
                        if let Ok(mut r) = r.lock() {
                            r.apply_pnp_node(id, mac, pct, true, Instant::now());
                        }
                        let _ = w.try_send(());
                    }
                }
            }
            Ok(())
        }),
    )?;
    let (r, w, bn) = (roster.clone(), wake.clone(), ble_nudge.clone());
    let removed = watcher.Removed(
        &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, info| {
            if let Some(info) = info {
                if let Ok(id) = info.Id() {
                    let id = id.to_string();
                    if id.to_ascii_uppercase().contains("BTHLE") {
                        bn.store(true, Ordering::Release);
                    }
                    if let Ok(mut r) = r.lock() {
                        r.remove_pnp_node(&id);
                    }
                    let _ = w.try_send(());
                }
            }
            Ok(())
        }),
    )?;
    let w = wake.clone();
    let listed = watcher.EnumerationCompleted(
        &TypedEventHandler::<DeviceWatcher, IInspectable>::new(move |_, _| {
            let _ = w.try_send(());
            Ok(())
        }),
    )?;
    let guard = Watch {
        watcher,
        tokens: [added, updated, removed, listed],
    };
    guard.watcher.Start()?;
    Ok(guard)
}

fn run(
    roster: Arc<Mutex<Roster>>,
    stop: Arc<AtomicBool>,
    wake: SyncSender<()>,
    wake_rx: mpsc::Receiver<()>,
) {
    let initialized = unsafe {
        windows::Win32::System::WinRT::RoInitialize(
            windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
        )
    }
    .is_ok();
    let selectors = [
        BluetoothDevice::GetDeviceSelectorFromPairingState(true).ok(),
        BluetoothLEDevice::GetDeviceSelectorFromPairingState(true).ok(),
    ];
    let mut watchers = Vec::new();
    for (index, aqs) in selectors.iter().enumerate() {
        if let Some(aqs) = aqs {
            if let Ok(w) = watch(aqs, index, &roster, &wake) {
                watchers.push(w);
                continue;
            }
        }
        // A failed watcher gets a startup baseline from the cached enumeration,
        // not an empty "ready" roster that falsely announces existing devices.
        if aqs.is_none() {
            if let Ok(mut r) = roster.lock() {
                r.listed[index] = true;
                r.revision = r.revision.wrapping_add(1);
            }
        }
    }
    let ble_nudge = Arc::new(AtomicBool::new(false));
    if let Ok(w) = watch_battery_nodes(&roster, &wake, &ble_nudge) {
        watchers.push(w);
    }
    let old = Instant::now() - Duration::from_secs(6);
    let mut last_cache = old;
    let mut last_classic = old;
    let mut last_ble_enum = old;
    let mut last_enumeration = old;
    let mut last_generation = u64::MAX;

    let reconcile_source = |index: usize, aqs: &HSTRING, roster: &Arc<Mutex<Roster>>| {
        let aep_rev = roster.lock().map(|r| r.aep_event_rev[index]).unwrap_or(0);
        let list = properties()
            .ok()
            .and_then(|p| {
                DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
                    aqs,
                    &p,
                    DeviceInformationKind::AssociationEndpoint,
                )
                .ok()
            })
            .and_then(|op| op.get().ok());
        if let Some(list) = list {
            let entries = (0..list.Size().unwrap_or(0))
                .filter_map(|i| list.GetAt(i).ok().and_then(|d| endpoint(&d)))
                .collect::<Vec<_>>();
            if let Ok(mut r) = roster.lock() {
                if r.aep_event_rev[index] == aep_rev {
                    r.replace_source(index, entries, Instant::now());
                }
            }
        }
    };

    while !stop.load(Ordering::Acquire) {
        let now = Instant::now();

        // 1. Fast zero-inquiry Classic Bluetooth kernel-table check (<1ms) every 500ms
        //    or immediately when woken by a PnP/AEP event.
        if last_classic.elapsed() >= Duration::from_millis(500) {
            last_classic = now;
            let classic_states = super::query_classic_bluetooth_states();
            if let Ok(mut r) = roster.lock() {
                r.apply_classic_states(&classic_states, now);
            }
        }

        // 1b. Fast BLE mouse/peripheral reconciliation when a BTHLE PnP node changes,
        //     or every 1.8s when paired BLE endpoints exist (catches lagging AEP IsConnected).
        if let Some(ble_aqs) = selectors[1].as_ref() {
            let nudged = ble_nudge.swap(false, Ordering::AcqRel);
            let has_paired_ble = roster
                .lock()
                .map(|r| r.has_paired_source(1))
                .unwrap_or(false);
            if nudged || (has_paired_ble && last_ble_enum.elapsed() >= Duration::from_millis(1800))
            {
                last_ble_enum = now;
                reconcile_source(1, ble_aqs, &roster);
            }
        }

        // 2. Read Windows cached PnP battery levels on connection change, rapid post-connect
        //    probes (250ms..3200ms), or every 5s steady-state.
        let (generation, connected, probe_due) = roster
            .lock()
            .map(|r| {
                let due = r
                    .next_probe_due(now, last_cache)
                    .is_some_and(|w| w.is_zero());
                let conn = r
                    .connected()
                    .into_iter()
                    .map(|(mac, e)| (mac, e.name))
                    .collect::<HashMap<_, _>>();
                (r.generation, conn, due)
            })
            .unwrap_or_default();

        if generation != last_generation
            || probe_due
            || last_cache.elapsed() >= Duration::from_secs(5)
        {
            last_generation = generation;
            last_cache = now;
            let levels = super::read_bluetooth_cached_levels(&connected);
            if let Ok(mut r) = roster.lock() {
                r.apply_levels(generation, levels, Instant::now());
            }
        }

        // 3. Periodic WinRT paired-endpoint reconciliation (handles sleep/resume & BLE catch-up).
        if last_enumeration.elapsed() >= Duration::from_secs(5) {
            last_enumeration = now;
            last_ble_enum = now;
            for (index, aqs) in selectors
                .iter()
                .enumerate()
                .filter_map(|(i, a)| a.as_ref().map(|a| (i, a)))
            {
                reconcile_source(index, aqs, &roster);
            }
            if watchers.is_empty() {
                let connected = super::query_connected_bluetooth_devices();
                if let Ok(mut r) = roster.lock() {
                    let before = r.connected();
                    r.endpoints = connected
                        .into_iter()
                        .map(|(mac, name)| {
                            (
                                mac.clone(),
                                Endpoint {
                                    kind: infer_kind_from_name(&name, "蓝牙"),
                                    name,
                                    address: mac,
                                    connected: true,
                                },
                            )
                        })
                        .collect();
                    r.changed(before, Instant::now());
                }
            }
        }

        // Compute exact next wakeup: rapid during active connect probes, 500ms steady-state,
        // and immediately interrupted (<1ms) whenever any watcher callback fires.
        let wait = roster
            .lock()
            .ok()
            .and_then(|r| {
                let probe_wait = r.next_probe_due(Instant::now(), last_cache);
                if r.has_active_probe(Instant::now()) {
                    Some(
                        probe_wait
                            .unwrap_or(Duration::from_millis(120))
                            .clamp(Duration::from_millis(40), Duration::from_millis(250)),
                    )
                } else {
                    probe_wait
                }
            })
            .unwrap_or(Duration::from_millis(500))
            .min(Duration::from_millis(500));

        match wake_rx.recv_timeout(wait) {
            Ok(()) => {
                // Coalesce burst of watcher events before running classic check.
                last_classic = Instant::now() - Duration::from_millis(500);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    drop(watchers);
    if initialized {
        unsafe {
            windows::Win32::System::WinRT::RoUninitialize();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn e(mac: &str, connected: bool) -> Endpoint {
        Endpoint {
            name: "Headphones".into(),
            address: mac.into(),
            kind: "耳机".into(),
            connected,
        }
    }
    #[test]
    fn connections_publish_before_charge_and_disconnect_rejects_late_results() {
        let now = Instant::now();
        let mut r = Roster::default();
        r.add("classic".into(), e("AABBCCDDEEFF", true), now);
        assert_eq!(r.snapshot().devices[0].1.percent, 255);
        let old = r.generation;
        r.remove("classic", now);
        r.apply_levels(old, HashMap::from([("AABBCCDDEEFF".into(), 80)]), now);
        assert!(r.snapshot().devices.is_empty());
        assert!(r.levels.is_empty());
        r.add("classic".into(), e("AABBCCDDEEFF", true), now);
        assert_eq!(r.snapshot().devices[0].1.percent, 255);
    }
    #[test]
    fn classic_and_le_share_one_device_and_one_disconnect_is_not_enough() {
        let now = Instant::now();
        let mut r = Roster::default();
        r.add("classic".into(), e("AABBCCDDEEFF", true), now);
        r.add("le".into(), e("AABBCCDDEEFF", true), now);
        assert_eq!(r.snapshot().devices.len(), 1);
        let g = r.generation;
        r.remove("le", now);
        assert_eq!(r.generation, g);
        assert_eq!(r.snapshot().devices.len(), 1);
        r.remove("classic", now);
        assert!(r.snapshot().devices.is_empty());
    }
    #[test]
    fn startup_is_ready_only_after_both_enumerations() {
        let mut r = Roster::default();
        assert!(!r.snapshot().ready);
        r.listed[0] = true;
        assert!(!r.snapshot().ready);
        r.listed[1] = true;
        assert!(r.snapshot().ready);
    }
    #[test]
    fn cached_level_updates_do_not_change_connection_generation() {
        let now = Instant::now();
        let mut r = Roster::default();
        r.add("classic".into(), e("AABBCCDDEEFF", true), now);
        let g = r.generation;
        r.apply_levels(g, HashMap::from([("AABBCCDDEEFF".into(), 80)]), now);
        assert_eq!(r.snapshot().devices[0].1.percent, 80);
        assert_eq!(r.generation, g);
    }
    #[test]
    fn stale_cache_is_held_briefly_on_reconnect_until_fresh_level_or_grace_expires() {
        let t0 = Instant::now();
        let mut r = Roster::default();
        r.listed = [true, true];
        // Dormant PnP node already holds stale 65% while device is disconnected.
        r.apply_pnp_node("bth-node".into(), "AABBCCDDEEFF".into(), Some(65), false, t0);
        // Device connects.
        r.add("classic".into(), e("AABBCCDDEEFF", true), t0);
        let g = r.generation;
        // At +200ms Windows SetupDi still returns stale 65%: must stay pending (255)!
        r.apply_levels(
            g,
            HashMap::from([("AABBCCDDEEFF".into(), 65)]),
            t0 + Duration::from_millis(200),
        );
        assert_eq!(r.snapshot().devices[0].1.percent, 255);
        // At +500ms headset reports real 95%: accepted immediately!
        r.apply_levels(
            g,
            HashMap::from([("AABBCCDDEEFF".into(), 95)]),
            t0 + Duration::from_millis(500),
        );
        assert_eq!(r.snapshot().devices[0].1.percent, 95);

        // Second reconnect where battery really IS still 95%: accepted once grace window passes.
        let t1 = t0 + Duration::from_secs(10);
        r.remove("classic", t1);
        r.add("classic".into(), e("AABBCCDDEEFF", true), t1);
        let g2 = r.generation;
        r.apply_levels(
            g2,
            HashMap::from([("AABBCCDDEEFF".into(), 95)]),
            t1 + Duration::from_millis(400),
        );
        assert_eq!(r.snapshot().devices[0].1.percent, 255);
        r.apply_levels(
            g2,
            HashMap::from([("AABBCCDDEEFF".into(), 95)]),
            t1 + Duration::from_millis(STALE_GRACE_MS + 50),
        );
        assert_eq!(r.snapshot().devices[0].1.percent, 95);
    }
    #[test]
    fn classic_win32_states_connect_and_disconnect_without_disturbing_ble() {
        let now = Instant::now();
        let mut r = Roster::default();
        r.listed = [true, true];
        r.replace_source(0, vec![("c1".into(), e("AABBCCDDEEFF", false))], now);
        r.replace_source(1, vec![("le1".into(), e("112233445566", true))], now);
        assert_eq!(r.snapshot().devices.len(), 1);
        // Win32 kernel table reports Classic device connected while BLE device is absent from Classic table.
        let states = HashMap::from([("AABBCCDDEEFF".into(), ("Headphones".into(), true))]);
        assert!(r.apply_classic_states(&states, now));
        assert_eq!(r.snapshot().devices.len(), 2);
        // Classic disconnects; BLE stays connected!
        let states_off = HashMap::from([("AABBCCDDEEFF".into(), ("Headphones".into(), false))]);
        assert!(r.apply_classic_states(&states_off, now + Duration::from_secs(1)));
        assert_eq!(r.snapshot().devices.len(), 1);
        assert_eq!(r.snapshot().devices[0].0, "112233445566");
    }
    #[test]
    fn missing_cached_endpoints_remove_only_their_source() {
        let now = Instant::now();
        let mut r = Roster::default();
        r.replace_source(0, vec![("classic".into(), e("AABBCCDDEEFF", true))], now);
        r.replace_source(1, vec![("le".into(), e("112233445566", true))], now);
        r.replace_source(0, vec![], now);
        assert_eq!(r.snapshot().devices.len(), 1);
        assert_eq!(r.snapshot().devices[0].0, "112233445566");
    }
    #[test]
    fn unchanged_enumeration_does_not_cause_continuous_redraw() {
        let now = Instant::now();
        let mut r = Roster::default();
        r.replace_source(0, vec![("classic".into(), e("AABBCCDDEEFF", true))], now);
        let revision = r.revision;
        r.replace_source(0, vec![("classic".into(), e("AABBCCDDEEFF", true))], now);
        assert_eq!(r.revision, revision);
    }
    #[test]
    fn category_and_ble_appearance_match_brimdeck() {
        assert_eq!(kind("Audio.Headphones", None), "耳机");
        assert_eq!(kind("Communication.Phone", None), "手机");
        for (a, label) in [
            (0x03c1, "键盘"),
            (0x03c2, "鼠标"),
            (0x03c3, "手柄"),
            (0x03c5, "触控笔"),
            (0x0941, "耳塞"),
            (0x0942, "耳机"),
            (0x0841, "音箱"),
        ] {
            assert_eq!(kind("", Some(a)), label);
        }
    }
    #[test]
    #[ignore = "Read-only live watcher verification; does not switch or pair devices"]
    fn live_watchers_list_without_waiting_for_hid() {
        let monitor = BluetoothMonitor::new();
        let start = Instant::now();
        loop {
            let s = monitor.snapshot();
            if s.ready {
                println!(
                    "Bluetooth watcher baseline ready after {} ms: {:?}",
                    start.elapsed().as_millis(),
                    s.devices
                );
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "Bluetooth endpoint baseline did not complete"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
