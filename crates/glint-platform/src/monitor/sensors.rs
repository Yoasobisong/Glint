//! Optional read-only sources already used by BrimDeck. No driver is installed here.
use glint_core::{
    GpuAdapterSample, GpuKind, MachineBattery, MonitorSnapshot, PowerPart, PowerSource,
    ReadingState, plausible_temperature, plausible_watts,
};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;
use windows::Devices::Power::Battery;
use windows::System::Power::BatteryStatus;
use windows::Win32::Foundation::{CloseHandle, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile, WriteFile,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Memory::{
    FILE_MAP_READ, MEMORY_BASIC_INFORMATION, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile,
    VirtualQuery,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Threading::{
    CreateEventW, MUTEX_MODIFY_STATE, OpenMutexW, ReleaseMutex, WaitForSingleObject,
};
use windows::core::{PCWSTR, w};

#[derive(Debug, Clone, Default)]
pub struct SensorValues {
    pub cpu_temperature: Option<f32>,
    pub cpu_watts: Option<f32>,
    pub memory_watts: Option<f32>,
    pub platform_watts: Option<f32>,
    pub source: String,
    pub bridge: Vec<BridgeSensor>,
}
#[derive(Debug, Clone)]
pub struct BridgeSensor {
    pub device: String,
    pub name: String,
    pub temperature: bool,
    pub value: f32,
}
#[derive(Default)]
pub struct SensorReader {
    pipe_next: f64,
    pipe_failures: u32,
    bridge_next: f64,
    bridge_found: bool,
    thermal: super::counters::Counters,
    zones: HashMap<String, (f32, f64, bool)>,
}
impl SensorReader {
    pub fn rest(&mut self) {
        self.thermal.close();
        self.zones.clear();
    }
    pub fn read(
        &mut self,
        now: f64,
        temperature: bool,
        power: bool,
        extra_bridge: bool,
    ) -> SensorValues {
        if !temperature && !power && !extra_bridge {
            return SensorValues::default();
        }
        let mut values = SensorValues::default();
        if (temperature || power) && now >= self.pipe_next {
            if let Some(report) = pipe_report() {
                values = report;
                self.pipe_failures = 0;
            } else {
                let started = start_installed_service();
                self.pipe_failures = self.pipe_failures.saturating_add(1);
                self.pipe_next = now
                    + if started && self.pipe_failures == 1 {
                        2.0
                    } else {
                        (15.0 * 2.0_f64.powi(self.pipe_failures.min(6) as i32 - 1)).min(600.0)
                    };
            }
        }
        if (temperature && values.cpu_temperature.is_none()
            || power && values.cpu_watts.is_none()
            || extra_bridge)
            && (self.bridge_found || now >= self.bridge_next)
        {
            let mut sensors = hwinfo();
            let source = if sensors.is_empty() {
                sensors = libre();
                "LibreHardwareMonitor"
            } else {
                "HWiNFO"
            };
            self.bridge_found = !sensors.is_empty();
            if !self.bridge_found {
                self.bridge_next = now + 30.0;
            }
            let (temp, watts) = cpu_values(&sensors);
            if values.cpu_temperature.is_none() {
                values.cpu_temperature = temp;
                if temp.is_some() {
                    values.source = source.into();
                }
            }
            if values.cpu_watts.is_none() {
                values.cpu_watts = watts;
            }
            values.bridge = sensors;
        }
        if temperature && values.cpu_temperature.is_none() {
            if let Some((v, name)) = self.thermal_temperature(now) {
                values.cpu_temperature = Some(v);
                values.source = format!("ACPI 热区 · {name}");
            }
        } else {
            self.thermal.close();
        }
        if !temperature {
            values.cpu_temperature = None;
        }
        values
    }
    fn thermal_temperature(&mut self, now: f64) -> Option<(f32, String)> {
        const PRECISE: &str = "\\Thermal Zone Information(*)\\High Precision Temperature";
        const WHOLE: &str = "\\Thermal Zone Information(*)\\Temperature";
        self.thermal.set(&[PRECISE, WHOLE]);
        let valid = self.thermal.collect();
        let mut current = HashMap::new();
        for (name, value) in self.thermal.read(PRECISE, valid) {
            let c = (value / 10.0 - 273.15) as f32;
            if plausible_temperature(c) {
                current.insert(name, c);
            }
        }
        for (name, value) in self.thermal.read(WHOLE, valid) {
            let c = (value - 273.15) as f32;
            if plausible_temperature(c) {
                current.entry(name).or_insert(c);
            }
        }
        self.zones.retain(|k, _| current.contains_key(k));
        let mut moving = Vec::new();
        for (name, v) in current {
            let known = self.zones.entry(name.clone()).or_insert((v, now, false));
            if known.0 != v {
                *known = (v, now, true);
            }
            if known.2 && now - known.1 < 600.0 {
                moving.push((v, name));
            }
        }
        moving.into_iter().max_by(|a, b| a.0.total_cmp(&b.0))
    }
}
fn start_installed_service() -> bool {
    unsafe {
        use windows::Win32::System::Services::*;
        let Ok(manager) = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) else {
            return false;
        };
        let result = (|| {
            let service = OpenServiceW(
                manager,
                w!("BrimDeckSensors"),
                SERVICE_QUERY_STATUS | SERVICE_START,
            )
            .ok()?;
            let mut status = SERVICE_STATUS::default();
            let stopped = QueryServiceStatus(service, &mut status).is_ok()
                && status.dwCurrentState == SERVICE_STOPPED;
            let started = stopped && StartServiceW(service, None).is_ok();
            let _ = CloseServiceHandle(service);
            Some(started)
        })();
        let _ = CloseServiceHandle(manager);
        result.unwrap_or(false)
    }
}
pub fn parse_report(text: &str) -> Option<SensorValues> {
    let pairs: HashMap<_, _> = text
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(k, v)| (k.trim(), v.trim()))
        .collect();
    if pairs.get("version") != Some(&"1") || pairs.get("status") != Some(&"Ok") {
        return None;
    }
    let get = |key: &str| pairs.get(key).and_then(|v| v.parse::<f32>().ok());
    Some(SensorValues {
        cpu_temperature: get("package").filter(|v| plausible_temperature(*v)),
        cpu_watts: get("packageWatts").filter(|v| plausible_watts(*v)),
        memory_watts: get("memoryWatts").filter(|v| plausible_watts(*v)),
        platform_watts: get("platformWatts").filter(|v| plausible_watts(*v)),
        source: "增强传感器".into(),
        bridge: Vec::new(),
    })
}
fn pipe_report() -> Option<SensorValues> {
    unsafe {
        // Identification only: a pipe server must never impersonate this user.
        let handle = CreateFileW(
            w!("\\\\.\\pipe\\BrimDeck.Sensors"),
            0xc0000000,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_OVERLAPPED.0 | 0x00100000 | 0x00010000),
            None,
        )
        .ok()?;
        let result = (|| {
            let event = CreateEventW(None, true, false, None).ok()?;
            let result = (|| {
                let mut ov = OVERLAPPED {
                    hEvent: event,
                    ..Default::default()
                };
                let mut written = 0;
                let sent = WriteFile(handle, Some(b"read\n"), Some(&mut written), Some(&mut ov));
                if let Err(e) = sent {
                    if e.code().0 as u32 != 0x800703e5 {
                        return None;
                    }
                    if WaitForSingleObject(event, 250) != WAIT_OBJECT_0 {
                        let _ = CancelIoEx(handle, Some(&ov));
                        let _ = GetOverlappedResult(handle, &ov, &mut written, true);
                        return None;
                    }
                    GetOverlappedResult(handle, &ov, &mut written, false).ok()?;
                }
                let mut bytes = vec![0u8; 8192];
                let mut used = 0;
                let deadline = std::time::Instant::now() + Duration::from_secs(2);
                while used < bytes.len() {
                    let event = CreateEventW(None, true, false, None).ok()?;
                    let mut ov = OVERLAPPED {
                        hEvent: event,
                        ..Default::default()
                    };
                    let mut count = 0;
                    let read = ReadFile(
                        handle,
                        Some(&mut bytes[used..]),
                        Some(&mut count),
                        Some(&mut ov),
                    );
                    if let Err(e) = read {
                        if e.code().0 as u32 != 0x800703e5 {
                            let _ = CloseHandle(event);
                            break;
                        }
                        let wait = deadline
                            .saturating_duration_since(std::time::Instant::now())
                            .as_millis()
                            .min(500) as u32;
                        if WaitForSingleObject(event, wait) != WAIT_OBJECT_0 {
                            let _ = CancelIoEx(handle, Some(&ov));
                            let _ = GetOverlappedResult(handle, &ov, &mut count, true);
                            let _ = CloseHandle(event);
                            return None;
                        }
                        if GetOverlappedResult(handle, &ov, &mut count, false).is_err() {
                            let _ = CloseHandle(event);
                            break;
                        }
                    }
                    let _ = CloseHandle(event);
                    if count == 0 || count as usize > bytes.len() - used {
                        break;
                    }
                    used += count as usize;
                }
                parse_report(std::str::from_utf8(&bytes[..used]).ok()?)
            })();
            let _ = CloseHandle(event);
            result
        })();
        let _ = CloseHandle(handle);
        result
    }
}
fn cpu_values(sensors: &[BridgeSensor]) -> (Option<f32>, Option<f32>) {
    let cpu = |s: &BridgeSensor| {
        let d = s.device.to_ascii_lowercase();
        d.starts_with("cpu [") || d.starts_with("/intelcpu/") || d.starts_with("/amdcpu/")
    };
    let pick = |labels: &[&str], temp: bool| {
        labels.iter().find_map(|label| {
            sensors
                .iter()
                .find(|s| {
                    cpu(s)
                        && s.temperature == temp
                        && s.name.eq_ignore_ascii_case(label)
                        && if temp {
                            plausible_temperature(s.value) && s.value > 0.0
                        } else {
                            plausible_watts(s.value)
                        }
                })
                .map(|s| s.value)
        })
    };
    (
        pick(
            &[
                "CPU Package",
                "CPU (Tctl/Tdie)",
                "Core (Tctl/Tdie)",
                "CPU Die (average)",
                "Core (Tctl)",
                "CPU (Tctl)",
                "Core Max",
                "Core Average",
            ],
            true,
        ),
        pick(
            &["CPU Package Power", "CPU Package", "Package", "CPU PPT"],
            false,
        ),
    )
}
fn hwinfo() -> Vec<BridgeSensor> {
    unsafe {
        let Ok(map) = OpenFileMappingW(FILE_MAP_READ.0, false, w!("Global\\HWiNFO_SENS_SM2"))
        else {
            return Vec::new();
        };
        let view = MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0);
        if view.Value.is_null() {
            let _ = CloseHandle(map);
            return Vec::new();
        }
        let mutex = OpenMutexW(
            windows::Win32::System::Threading::SYNCHRONIZATION_ACCESS_RIGHTS(0x100000)
                | MUTEX_MODIFY_STATE,
            false,
            w!("Global\\HWiNFO_SM2_MUTEX"),
        )
        .ok();
        let held = mutex
            .is_some_and(|h| matches!(WaitForSingleObject(h, 50), WAIT_OBJECT_0 | WAIT_ABANDONED));
        let result = (|| {
            if mutex.is_some() && !held {
                return Vec::new();
            }
            let mut info = MEMORY_BASIC_INFORMATION::default();
            if VirtualQuery(Some(view.Value), &mut info, std::mem::size_of_val(&info)) == 0
                || info.RegionSize < 44
            {
                return Vec::new();
            }
            let header = std::slice::from_raw_parts(view.Value as *const u8, 44);
            let u32at = |at| u32::from_le_bytes(header[at..at + 4].try_into().unwrap()) as usize;
            let length = u32at(20)
                .checked_add(u32at(24).checked_mul(u32at(28)).unwrap_or(usize::MAX))
                .and_then(|s| {
                    u32at(32)
                        .checked_add(u32at(36).checked_mul(u32at(40))?)
                        .map(|r| s.max(r).max(44))
                });
            let Some(length) = length else {
                return Vec::new();
            };
            if length > info.RegionSize || length > 16 * 1024 * 1024 {
                return Vec::new();
            }
            // Copy under the producer's mutex, then release it before parsing.
            let bytes = std::slice::from_raw_parts(view.Value as *const u8, length).to_vec();
            parse_hwinfo(&bytes)
        })();
        if held {
            if let Some(h) = mutex {
                let _ = ReleaseMutex(h);
            }
        }
        if let Some(h) = mutex {
            let _ = CloseHandle(h);
        }
        let _ = UnmapViewOfFile(view);
        let _ = CloseHandle(map);
        result
    }
}
pub fn parse_hwinfo(b: &[u8]) -> Vec<BridgeSensor> {
    if b.len() < 44 || !matches!(&b[..4], b"SiWH" | b"HWiS") {
        return Vec::new();
    }
    let read = |at| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
    let (sa, ss, sc, ra, rs, rc) = (read(20), read(24), read(28), read(32), read(36), read(40));
    if ss < 136 || rs < 292 || sc > 65536 || rc > 65536 {
        return Vec::new();
    }
    let string = |at: usize, len: usize| {
        b.get(at..at + len)
            .map(|v| {
                String::from_utf8_lossy(&v[..v.iter().position(|v| *v == 0).unwrap_or(v.len())])
                    .into_owned()
            })
            .unwrap_or_default()
    };
    let mut out = Vec::new();
    for i in 0..rc {
        let Some(at) = i.checked_mul(rs).and_then(|v| ra.checked_add(v)) else {
            break;
        };
        let Some(row) = b.get(at..at + 292) else {
            break;
        };
        let kind = u32::from_le_bytes(row[..4].try_into().unwrap());
        if kind != 1 && kind != 5 {
            continue;
        }
        let sensor = u32::from_le_bytes(row[4..8].try_into().unwrap()) as usize;
        if sensor >= sc {
            continue;
        }
        let Some(pos) = sensor.checked_mul(ss).and_then(|v| sa.checked_add(v)) else {
            continue;
        };
        if b.get(pos..pos + 136).is_none() {
            continue;
        }
        let mut value = f64::from_le_bytes(row[284..292].try_into().unwrap()) as f32;
        let temperature = kind == 1;
        if temperature && string(at + 268, 16).ends_with('F') {
            value = (value - 32.0) * 5.0 / 9.0;
        }
        if if temperature {
            plausible_temperature(value)
        } else {
            plausible_watts(value)
        } {
            out.push(BridgeSensor {
                device: string(pos + 8, 128),
                name: string(at + 12, 128),
                temperature,
                value,
            });
        }
    }
    out
}
fn libre() -> Vec<BridgeSensor> {
    let addr: SocketAddr = "127.0.0.1:8085".parse().unwrap();
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(200)) else {
        return Vec::new();
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));
    if stream
        .write_all(b"GET /data.json HTTP/1.1\r\nHost: localhost:8085\r\nConnection: close\r\n\r\n")
        .is_err()
    {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    if stream
        .take(2 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return Vec::new();
    }
    let Some(at) = bytes.windows(4).position(|v| v == b"\r\n\r\n") else {
        return Vec::new();
    };
    let head = String::from_utf8_lossy(&bytes[..at]);
    if !head.lines().next().is_some_and(|h| h.contains(" 200 ")) {
        return Vec::new();
    }
    let body = if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        let Some(body) = decode_chunks(&bytes[at + 4..]) else {
            return Vec::new();
        };
        body
    } else {
        bytes[at + 4..].to_vec()
    };
    let Ok(root) = serde_json::from_slice::<serde_json::Value>(&body) else {
        return Vec::new();
    };
    parse_libre(&root)
}
fn decode_chunks(b: &[u8]) -> Option<Vec<u8>> {
    let mut at = 0;
    let mut out = Vec::new();
    loop {
        let end = at + b.get(at..)?.windows(2).position(|v| v == b"\r\n")?;
        let n = usize::from_str_radix(
            std::str::from_utf8(&b[at..end]).ok()?.split(';').next()?,
            16,
        )
        .ok()?;
        if n == 0 {
            return Some(out);
        }
        let start = end + 2;
        let end = start.checked_add(n)?;
        if out.len() + n > 2 * 1024 * 1024 {
            return None;
        }
        out.extend(b.get(start..end)?);
        if b.get(end..end + 2)? != b"\r\n" {
            return None;
        }
        at = end + 2;
    }
}
pub fn parse_libre(root: &serde_json::Value) -> Vec<BridgeSensor> {
    fn walk(node: &serde_json::Value, out: &mut Vec<BridgeSensor>, depth: u8) {
        if depth > 32 || out.len() > 65536 {
            return;
        }
        if let (Some(id), Some(kind), Some(value), Some(name)) = (
            node.get("SensorId").and_then(|v| v.as_str()),
            node.get("Type").and_then(|v| v.as_str()),
            node.get("RawValue").and_then(|v| v.as_f64()),
            node.get("Text").and_then(|v| v.as_str()),
        ) {
            let v = value as f32;
            if kind == "Temperature" && plausible_temperature(v)
                || kind == "Power" && plausible_watts(v)
            {
                out.push(BridgeSensor {
                    device: id.into(),
                    name: name.into(),
                    temperature: kind == "Temperature",
                    value: v,
                });
            }
        }
        if let Some(children) = node.get("Children").and_then(|v| v.as_array()) {
            for child in children {
                walk(child, out, depth + 1);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, &mut out, 0);
    out
}
pub fn battery() -> Option<MachineBattery> {
    let mut status = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut status) }.is_err()
        || status.BatteryFlag & 128 != 0
        || status.BatteryLifePercent == 255
    {
        return None;
    }
    let mut sample = MachineBattery {
        percent: status.BatteryLifePercent as f32,
        charging: status.BatteryFlag & 8 != 0,
        on_ac: status.ACLineStatus == 1,
        remaining_minutes: (status.BatteryLifeTime != u32::MAX)
            .then_some(status.BatteryLifeTime / 60),
        discharge_watts: None,
    };
    if let Ok(report) = Battery::AggregateBattery().and_then(|b| b.GetReport()) {
        if let (Ok(capacity), Ok(full)) = (
            report
                .RemainingCapacityInMilliwattHours()
                .and_then(|v| v.Value()),
            report
                .FullChargeCapacityInMilliwattHours()
                .and_then(|v| v.Value()),
        ) {
            if full > 0 {
                sample.percent = (capacity as f32 / full as f32 * 100.0).clamp(0.0, 100.0);
            }
        }
        if report.Status().ok() == Some(BatteryStatus::Discharging) {
            sample.discharge_watts = report
                .ChargeRateInMilliwatts()
                .ok()
                .and_then(|r| r.Value().ok())
                .map(|v| -(v as f32) / 1000.0)
                .filter(|v| plausible_watts(*v));
        }
    }
    Some(sample)
}
pub fn apply_bridge_gpus(values: &SensorValues, gpus: &mut [GpuAdapterSample]) {
    let normalize = |s: &str| {
        s.to_ascii_lowercase()
            .replace([' ', '(', ')', '[', ']', '-'], "")
    };
    let models: Vec<_> = gpus.iter().map(|gpu| normalize(&gpu.name)).collect();
    let matches = |device: &str, name: &str| {
        !name.is_empty()
            && (device.contains(name)
                || (device.starts_with("/gpunvidia/") && name.contains("nvidia")
                    || device.starts_with("/gpuamd/") && name.contains("amd")
                    || device.starts_with("/gpuintel/") && name.contains("intel")))
    };
    for gpu in gpus.iter_mut() {
        let name = normalize(&gpu.name);
        let matching = |s: &BridgeSensor| matches(&normalize(&s.device), &name);
        let exact: Vec<_> = values.bridge.iter().filter(|s| matching(s)).collect();
        // With multiple unlabelled adapters of a vendor, an index alone is not
        // enough to safely attach a sensor to this DXGI adapter.
        let devices: std::collections::HashSet<_> = exact.iter().map(|s| &s.device).collect();
        if devices.len() != 1 {
            continue;
        }
        // Require uniqueness in BOTH directions. One bridge device matching two
        // identical DXGI objects must not duplicate a board's watts or temperature.
        let device = normalize(devices.into_iter().next().unwrap());
        if models.iter().filter(|name| matches(&device, name)).count() != 1 {
            continue;
        }
        if gpu.temperature.is_none() {
            gpu.temperature = exact
                .iter()
                .find(|s| {
                    s.temperature
                        && plausible_temperature(s.value)
                        && ["GPU Temperature", "GPU Core", "GPU"]
                            .iter()
                            .any(|n| s.name.eq_ignore_ascii_case(n))
                })
                .map(|s| s.value);
        }
        if gpu.board_watts.is_none() {
            gpu.board_watts = exact
                .iter()
                .find(|s| {
                    !s.temperature
                        && plausible_watts(s.value)
                        && [
                            "GPU Power",
                            "GPU Total Board Power",
                            "GPU Board Power",
                            "GPU Package",
                        ]
                        .iter()
                        .any(|n| s.name.eq_ignore_ascii_case(n))
                })
                .map(|s| s.value);
        }
    }
}
pub fn power_counters(
    energy: &[(String, f64)],
    meter: &[(String, f64)],
) -> (Option<f32>, Option<f32>, Option<f32>) {
    let (mut system, mut cpu, mut memory) = (None, None, None);
    let add = |slot: &mut Option<f32>, v: f64| {
        let w = (v / 1000.0) as f32;
        if plausible_watts(w) {
            *slot = Some(slot.unwrap_or(0.0) + w);
        }
    };
    for (name, value) in energy {
        if !value.is_finite() || *value < 0.0 || name.eq_ignore_ascii_case("_Total") {
            continue;
        }
        let name = name.to_ascii_uppercase();
        if name.ends_with("_PSYS") {
            add(&mut system, *value);
        } else if name.starts_with("RAPL_") {
            if name.ends_with("_PKG") {
                add(&mut cpu, *value);
            } else if name.ends_with("_DRAM") {
                add(&mut memory, *value);
            }
        } else {
            add(&mut system, *value);
        }
    }
    let mut acpi = None;
    for (name, value) in meter {
        if *value >= 0.0 && value.is_finite() && !name.eq_ignore_ascii_case("_Total") {
            add(&mut acpi, *value);
        }
    }
    if acpi.is_some() {
        system = acpi;
    }
    (
        system.filter(|w| plausible_watts(*w)),
        cpu.filter(|w| plausible_watts(*w)),
        memory.filter(|w| plausible_watts(*w)),
    )
}
pub fn resolve_power(
    s: &mut MonitorSnapshot,
    values: &SensorValues,
    energy: &[(String, f64)],
    meter: &[(String, f64)],
) {
    let (system, cpu, memory) = power_counters(energy, meter);
    let mut parts = Vec::new();
    let cpu = values.cpu_watts.or(cpu);
    let memory = values.memory_watts.or(memory);
    if let Some(watts) = cpu {
        parts.push(PowerPart {
            key: "cpu".into(),
            name: "CPU".into(),
            watts,
            source: if values.cpu_watts.is_some() {
                values.source.clone()
            } else {
                "Windows RAPL".into()
            },
        });
    }
    if let Some(watts) = memory {
        parts.push(PowerPart {
            key: "memory".into(),
            name: "内存".into(),
            watts,
            source: "RAPL / 增强传感器".into(),
        });
    }
    for g in s.gpus.iter().filter(|g| g.kind == GpuKind::Discrete) {
        if let Some(watts) = g.board_watts.filter(|v| plausible_watts(*v)) {
            parts.push(PowerPart {
                key: "gpu".into(),
                name: g.short_name.clone(),
                watts,
                source: g.source.clone(),
            });
        }
    }
    let meter = values.platform_watts.or(system).filter(|v| *v >= 1.0);
    let battery = s
        .battery
        .as_ref()
        .and_then(|b| b.discharge_watts)
        .filter(|v| *v >= 0.5);
    let reading = if let Some(w) = meter {
        Some((w, PowerSource::SystemMeter, false))
    } else if let Some(w) = battery {
        Some((w, PowerSource::Battery, false))
    } else if !parts.is_empty() {
        let total = parts.iter().map(|p| p.watts).sum::<f32>();
        plausible_watts(total).then_some((total, PowerSource::Components, true))
    } else {
        None
    };
    let p = &mut s.power;
    if let Some((watts, source, estimated)) = reading {
        if p.state.ready() && (p.source != source || p.estimated != estimated) {
            p.history.clear();
            p.cpu_history.clear();
            p.gpu_history.clear();
        }
        p.watts = watts;
        p.source = source;
        p.estimated = estimated;
        p.state = ReadingState::Ready;
    } else {
        p.state =
            ReadingState::Unavailable("无可读的功率来源（功率计、电池放电、CPU / GPU）".into());
    }
    p.parts = parts;
    p.history.push(s.sampled_at, reading.map(|r| r.0));
    p.cpu_history.push(s.sampled_at, cpu);
    let gpu_parts: Vec<_> = p.parts.iter().filter(|p| p.key == "gpu").collect();
    p.gpu_history.push(
        s.sampled_at,
        (!gpu_parts.is_empty()).then(|| gpu_parts.iter().map(|p| p.watts).sum()),
    );
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bridge_vendor_index_is_usable_only_for_one_unambiguous_adapter() {
        let values = SensorValues {
            bridge: vec![
                BridgeSensor {
                    device: "/gpu-nvidia/0".into(),
                    name: "GPU Core".into(),
                    temperature: true,
                    value: 53.0,
                },
                BridgeSensor {
                    device: "/gpu-nvidia/0".into(),
                    name: "GPU Power".into(),
                    temperature: false,
                    value: 75.0,
                },
            ],
            ..Default::default()
        };
        let one = GpuAdapterSample {
            name: "NVIDIA GeForce RTX 5060 Ti".into(),
            ..Default::default()
        };
        let mut gpus = vec![one.clone()];
        apply_bridge_gpus(&values, &mut gpus);
        assert_eq!(
            (gpus[0].temperature, gpus[0].board_watts),
            (Some(53.0), Some(75.0))
        );
        let mut gpus = vec![
            one.clone(),
            GpuAdapterSample {
                name: "NVIDIA GeForce RTX 4070".into(),
                ..Default::default()
            },
        ];
        apply_bridge_gpus(&values, &mut gpus);
        assert!(
            gpus.iter()
                .all(|g| g.temperature.is_none() && g.board_watts.is_none())
        );
    }
    #[test]
    fn duplicated_dxgi_names_do_not_duplicate_the_bridge_board_power() {
        let name = "NVIDIA GeForce RTX 5060 Ti";
        let values = SensorValues {
            bridge: vec![BridgeSensor {
                device: format!("GPU [#0]: {name}"),
                name: "GPU Total Board Power".into(),
                temperature: false,
                value: 75.0,
            }],
            ..Default::default()
        };
        let mut gpus = vec![
            GpuAdapterSample {
                key: "pci-real".into(),
                name: name.into(),
                kind: GpuKind::Discrete,
                board_watts: Some(75.0),
                ..Default::default()
            },
            GpuAdapterSample {
                key: "dxgi-mirror".into(),
                name: name.into(),
                kind: GpuKind::Discrete,
                ..Default::default()
            },
        ];
        apply_bridge_gpus(&values, &mut gpus);
        assert_eq!(gpus[0].board_watts, Some(75.0));
        assert!(gpus[1].board_watts.is_none());
        let mut snapshot = MonitorSnapshot {
            gpus,
            sampled_at: 1.0,
            ..Default::default()
        };
        resolve_power(&mut snapshot, &values, &[], &[]);
        assert_eq!(snapshot.power.watts, 75.0);
    }
    #[test]
    fn labelled_bridge_models_stay_distinct_and_implausible_values_are_rejected() {
        let values = SensorValues {
            bridge: vec![
                BridgeSensor {
                    device: "GPU [#0]: NVIDIA RTX 5060".into(),
                    name: "GPU Core".into(),
                    temperature: true,
                    value: 53.0,
                },
                BridgeSensor {
                    device: "GPU [#1]: NVIDIA RTX 4070".into(),
                    name: "GPU Core".into(),
                    temperature: true,
                    value: 63.0,
                },
                BridgeSensor {
                    device: "GPU [#0]: NVIDIA RTX 5060".into(),
                    name: "GPU Power".into(),
                    temperature: false,
                    value: f32::NAN,
                },
            ],
            ..Default::default()
        };
        let mut gpus = vec![
            GpuAdapterSample {
                name: "NVIDIA RTX 5060".into(),
                ..Default::default()
            },
            GpuAdapterSample {
                name: "NVIDIA RTX 4070".into(),
                ..Default::default()
            },
        ];
        apply_bridge_gpus(&values, &mut gpus);
        assert_eq!(
            (gpus[0].temperature, gpus[1].temperature),
            (Some(53.0), Some(63.0))
        );
        assert!(gpus[0].board_watts.is_none());
    }
    #[test]
    fn sensor_protocol_has_no_guessed_values() {
        let v = parse_report("version=1\nstatus=Ok\npackage=55.5\npackageWatts=18.2\n").unwrap();
        assert_eq!(v.cpu_watts, Some(18.2));
        assert!(v.platform_watts.is_none());
        assert!(parse_report("version=100\nstatus=Ok").is_none());
        assert!(parse_report("version=1\nstatus=Failed").is_none());
    }
    #[test]
    fn malformed_shared_memory_and_implausible_reports_are_bounded() {
        assert!(parse_hwinfo(&[0; 44]).is_empty());
        let v = parse_report("version=1\nstatus=Ok\npackage=nan\npackageWatts=999999").unwrap();
        assert!(v.cpu_temperature.is_none() && v.cpu_watts.is_none());
    }
    #[test]
    fn libre_uses_cpu_package_not_wrong_board_or_gpu() {
        let root = serde_json::json!({"Children":[{"SensorId":"/intelcpu/0/temperature/0","Type":"Temperature","Text":"CPU Package","RawValue":53.0},{"SensorId":"/gpu-nvidia/0/temperature/0","Type":"Temperature","Text":"CPU Package","RawValue":70.0}]});
        assert_eq!(cpu_values(&parse_libre(&root)).0, Some(53.0));
    }
    #[test]
    fn rapl_subdomains_are_not_double_counted_and_acpi_replaces_platform() {
        let e = vec![
            ("RAPL_Package0_PKG".into(), 20_000.0),
            ("RAPL_Package0_PP0".into(), 10_000.0),
            ("RAPL_Package0_DRAM".into(), 2_000.0),
            ("RAPL_Package0_PSYS".into(), 30_000.0),
            ("_Total".into(), 62_000.0),
        ];
        assert_eq!(
            power_counters(&e, &[("Board".into(), 35_000.0)]),
            (Some(35.0), Some(20.0), Some(2.0))
        );
    }
    #[test]
    fn measured_source_wins_and_source_change_resets_statistics() {
        let mut s = MonitorSnapshot {
            sampled_at: 1.0,
            ..Default::default()
        };
        let v = SensorValues {
            cpu_watts: Some(20.0),
            ..Default::default()
        };
        resolve_power(&mut s, &v, &[], &[]);
        assert!(s.power.estimated);
        assert_eq!(s.power.watts, 20.0);
        s.sampled_at = 2.0;
        resolve_power(&mut s, &v, &[], &[("Board".into(), 40_000.0)]);
        assert!(!s.power.estimated);
        assert_eq!(s.power.history.points.len(), 1);
        assert_eq!(s.power.watts, 40.0);
    }
}
