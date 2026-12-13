//! Native Logitech HID++ 2.0 / 1.0 battery reader over Windows HID (`hid.dll` + `setupapi.dll`).
//!
//! Uses `SOFTWARE_ID = 0x0C` (unused by G HUB `0x0D`, BrimDeck `0x0E`, Solaar `0x0B`, OpenRGB `0x07`)
//! so concurrent HID++ listeners never steal each other's replies.
//! Every query is strictly read-only and executes on a background polling thread.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::c_void;
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

use glint_core::DeviceBattery;
use windows::Devices::Enumeration::{
    DeviceInformation, DeviceInformationKind, DeviceInformationUpdate, DeviceWatcher,
};
use windows::Foundation::TypedEventHandler;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces,
    SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData, HidD_GetAttributes,
    HidD_GetHidGuid, HidD_GetPreparsedData, HidD_GetProductString, HidP_GetCaps,
};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
    WriteFile,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{
    CreateEventW, ResetEvent, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};
use windows::core::{HSTRING, PCWSTR};

const LOGITECH_VID: u16 = 0x046D;
const REPORT_SHORT: u8 = 0x10;
const REPORT_LONG: u8 = 0x11;
const SHORT_LEN: usize = 7;
const LONG_LEN: usize = 20;
const SOFTWARE_ID: u8 = 0x0C; // Distinct from BrimDeck (0x0E), G HUB (0x0D), Solaar (0x0B).

const REG_NOTIFICATION_FLAGS: u8 = 0x00;
const FLAG_WIRELESS_NOTIFICATIONS: u8 = 0x01;
const SUBID_CONNECTION_EVENT: u8 = 0x41;

const FEAT_DEVICE_NAME: u16 = 0x0005;
const FEAT_BATTERY_STATUS: u16 = 0x1000;
const FEAT_BATTERY_VOLTAGE: u16 = 0x1001;
const FEAT_UNIFIED_BATTERY: u16 = 0x1004;
const FEAT_ADC_MEASUREMENT: u16 = 0x1F20;
const HIDPP10_INVALID_SUBID: u8 = 0x01;

const HID_LOGITECH_AQS: &str =
    "System.Devices.InterfaceClassGuid:=\"{4D1E55B2-F16F-11CF-88CB-001111000030}\" AND System.Devices.InterfaceEnabled:=System.StructuredQueryType.Boolean#True";
const ASLEEP_CACHE_TTL: Duration = Duration::from_secs(60);
const STEADY_REFRESH_INTERVAL: Duration = Duration::from_secs(15);
const PING_TIMEOUT_MS: u32 = 300;
const QUERY_TIMEOUT_MS: u32 = 260;

#[derive(Clone)]
struct CachedSlot {
    name: String,
    kind_label: String,
    features: HashMap<u16, u8>,
    unified_caps: Option<Vec<u8>>,
    last: Option<DeviceBattery>,
    last_at: Instant,
    legacy: bool,
    explicitly_disconnected: bool,
}

static SLOT_CACHE: OnceLock<Mutex<HashMap<String, CachedSlot>>> = OnceLock::new();

fn slot_cache() -> &'static Mutex<HashMap<String, CachedSlot>> {
    SLOT_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Clone)]
struct HidCollectionInfo {
    path: String,
    group: String,
    product: u16,
    usage_page: u16,
    usage: u16,
    input_len: u16,
    output_len: u16,
    product_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BatteryReading {
    percent: u8,
    charging: bool,
}

#[derive(Debug)]
enum HidppErr {
    Timeout,
    Protocol(u8),
    Io,
}

/// Polls all connected Logitech USB receivers and cabled HID++ devices and returns live battery levels.
pub fn poll_logitech_batteries(disabled_names: &[String]) -> Vec<DeviceBattery> {
    let collections = enumerate_logitech_collections();
    if collections.is_empty() {
        return Vec::new();
    }

    let mut shorts: HashMap<String, HidCollectionInfo> = HashMap::new();
    for info in &collections {
        if info.usage_page == 0xFF00 && info.usage == 0x0001 && info.input_len >= SHORT_LEN as u16 {
            shorts.entry(info.group.clone()).or_insert_with(|| info.clone());
        }
    }

    let mut found: Vec<DeviceBattery> = Vec::new();
    for long_info in &collections {
        let is_long_vendor = long_info.usage_page == 0xFF00
            && long_info.usage == 0x0002
            && long_info.input_len >= LONG_LEN as u16
            && long_info.output_len >= LONG_LEN as u16;
        let is_headset = (long_info.usage_page == 0xFF43 || long_info.usage_page == 0x43FF)
            && long_info.usage == 0x0202
            && long_info.input_len >= LONG_LEN as u16
            && long_info.output_len >= LONG_LEN as u16;
        if !is_long_vendor && !is_headset {
            continue;
        }

        let short_info = if is_long_vendor {
            shorts.get(&long_info.group)
        } else {
            None
        };
        let Some(mut channel) = HidChannel::open(long_info, short_info) else {
            continue;
        };

        let is_receiver = is_long_vendor && is_logitech_receiver(long_info.product, &long_info.product_name);
        let indices: &[u8] = if is_receiver {
            &[1, 2, 3, 4, 5, 6]
        } else {
            &[0xFF]
        };

        for &index in indices {
            if let Some(bat) = poll_slot(&mut channel, long_info, index) {
                if disabled_names.iter().any(|d| d.eq_ignore_ascii_case(&bat.name)) {
                    continue;
                }
                if let Some(existing) = found.iter_mut().find(|b| b.name.eq_ignore_ascii_case(&bat.name)) {
                    if bat.charging && !existing.charging {
                        *existing = bat;
                    }
                } else {
                    found.push(bat);
                }
            }
        }
    }

    found
}

fn is_logitech_receiver(product: u16, product_name: &str) -> bool {
    (0xC500..=0xC5FF).contains(&product)
        || product_name.to_ascii_lowercase().contains("receiver")
}

fn poll_slot(channel: &mut HidChannel, info: &HidCollectionInfo, index: u8) -> Option<DeviceBattery> {
    let slot_key = format!("{}|{}", info.group, index);
    let cached = slot_cache().lock().ok().and_then(|m| m.get(&slot_key).cloned());

    // Step 1: Root ping (feature 0x00, fn 1, ping data 0x5A)
    match channel.request_long(index, 0x00, 1, &[0, 0, 0x5A], PING_TIMEOUT_MS) {
        Ok(ver) => {
            if ver.first().copied().unwrap_or(0) < 2 {
                return None;
            }
        }
        Err(HidppErr::Protocol(HIDPP10_INVALID_SUBID)) => {
            // HID++ 1.0 legacy register fallback
            if let Some(reading) = read_hidpp10_battery(channel, index) {
                let name = if index == 0xFF && !info.product_name.is_empty() {
                    info.product_name.clone()
                } else {
                    format!("Logitech #{index}")
                };
                let bat = DeviceBattery {
                    name: name.clone(),
                    percent: reading.percent,
                    charging: reading.charging,
                    kind_label: if reading.charging {
                        "充电中".to_string()
                    } else {
                        "无线".to_string()
                    },
                };
                if let Ok(mut map) = slot_cache().lock() {
                    map.insert(
                        slot_key,
                        CachedSlot {
                            name,
                            kind_label: "无线".to_string(),
                            features: HashMap::new(),
                            unified_caps: None,
                            last: Some(bat.clone()),
                            last_at: Instant::now(),
                            legacy: true,
                            explicitly_disconnected: false,
                        },
                    );
                }
                return Some(bat);
            }
            return remembered_asleep(cached.as_ref());
        }
        Err(HidppErr::Timeout) | Err(HidppErr::Protocol(_)) | Err(HidppErr::Io) => {
            return remembered_asleep(cached.as_ref());
        }
    }

    let mut slot = match cached {
        Some(mut c) if !c.legacy => {
            c.explicitly_disconnected = false;
            c
        }
        _ => CachedSlot {
            name: String::new(),
            kind_label: "无线".to_string(),
            features: HashMap::new(),
            unified_caps: None,
            last: None,
            last_at: Instant::now(),
            legacy: false,
            explicitly_disconnected: false,
        },
    };

    if slot.name.is_empty() {
        let queried_name = read_device_name(channel, index, &mut slot);
        slot.name = if !queried_name.is_empty() {
            queried_name
        } else if !info.product_name.is_empty() && index == 0xFF {
            info.product_name.clone()
        } else {
            format!("Logitech #{index}")
        };
        slot.kind_label = read_device_kind_label(channel, index, &mut slot);
    }

    match read_hidpp20_battery(channel, index, &mut slot) {
        Ok(Some(reading)) => {
            let bat = DeviceBattery {
                name: slot.name.clone(),
                percent: reading.percent,
                charging: reading.charging,
                kind_label: if reading.charging {
                    "充电中".to_string()
                } else {
                    slot.kind_label.clone()
                },
            };
            slot.last = Some(bat.clone());
            slot.last_at = Instant::now();
            if let Ok(mut map) = slot_cache().lock() {
                map.insert(slot_key, slot);
            }
            Some(bat)
        }
        Ok(None) => None,
        Err(_) => {
            slot.features.clear();
            let fallback = remembered_asleep(Some(&slot));
            if let Ok(mut map) = slot_cache().lock() {
                map.insert(slot_key, slot);
            }
            fallback
        }
    }
}

fn remembered_asleep(slot: Option<&CachedSlot>) -> Option<DeviceBattery> {
    let s = slot?;
    if s.explicitly_disconnected || s.last_at.elapsed() >= ASLEEP_CACHE_TTL {
        return None;
    }
    let mut bat = s.last.clone()?;
    bat.charging = false;
    Some(bat)
}

fn resolve_feature(
    channel: &mut HidChannel,
    index: u8,
    slot: &mut CachedSlot,
    feature_id: u16,
) -> Result<u8, HidppErr> {
    if let Some(&idx) = slot.features.get(&feature_id) {
        return Ok(idx);
    }
    let params = [(feature_id >> 8) as u8, (feature_id & 0xFF) as u8];
    let reply = channel.request_long(index, 0x00, 0, &params, QUERY_TIMEOUT_MS)?;
    let feat_idx = reply.first().copied().unwrap_or(0);
    slot.features.insert(feature_id, feat_idx);
    Ok(feat_idx)
}

fn call_feature(
    channel: &mut HidChannel,
    index: u8,
    slot: &mut CachedSlot,
    feature_id: u16,
    function: u8,
    params: &[u8],
) -> Result<Option<Vec<u8>>, HidppErr> {
    let feat_idx = resolve_feature(channel, index, slot, feature_id)?;
    if feat_idx == 0 {
        return Ok(None);
    }
    let reply = channel.request_long(index, feat_idx, function, params, QUERY_TIMEOUT_MS)?;
    Ok(Some(reply))
}

fn read_device_name(channel: &mut HidChannel, index: u8, slot: &mut CachedSlot) -> String {
    let Ok(Some(len_reply)) = call_feature(channel, index, slot, FEAT_DEVICE_NAME, 0, &[]) else {
        return String::new();
    };
    let total_len = len_reply.first().copied().unwrap_or(0) as usize;
    if total_len == 0 || total_len > 64 {
        return String::new();
    }
    let mut bytes = Vec::with_capacity(total_len);
    while bytes.len() < total_len {
        let offset = bytes.len() as u8;
        let Ok(Some(chunk)) = call_feature(channel, index, slot, FEAT_DEVICE_NAME, 1, &[offset])
        else {
            break;
        };
        let remaining = total_len - bytes.len();
        let before = bytes.len();
        for &b in chunk.iter().take(remaining) {
            if b == 0 {
                break;
            }
            bytes.push(b);
        }
        if bytes.len() == before {
            break;
        }
    }
    String::from_utf8_lossy(&bytes).trim().to_string()
}

fn read_device_kind_label(channel: &mut HidChannel, index: u8, slot: &mut CachedSlot) -> String {
    if let Ok(Some(reply)) = call_feature(channel, index, slot, FEAT_DEVICE_NAME, 2, &[]) {
        return match reply.first().copied().unwrap_or(255) {
            0 | 2 => "键盘".to_string(),
            3..=5 => "鼠标".to_string(),
            8 => "耳机".to_string(),
            11 | 12 => "手柄".to_string(),
            _ => "罗技无线".to_string(),
        };
    }
    "罗技无线".to_string()
}

fn read_hidpp20_battery(
    channel: &mut HidChannel,
    index: u8,
    slot: &mut CachedSlot,
) -> Result<Option<BatteryReading>, HidppErr> {
    if let Some(status) = call_feature(channel, index, slot, FEAT_UNIFIED_BATTERY, 1, &[])? {
        if slot.unified_caps.is_none() {
            slot.unified_caps =
                call_feature(channel, index, slot, FEAT_UNIFIED_BATTERY, 0, &[]).ok().flatten();
        }
        return Ok(parse_unified_battery(&status, slot.unified_caps.as_deref()));
    }
    if let Some(reply) = call_feature(channel, index, slot, FEAT_BATTERY_STATUS, 0, &[])? {
        return Ok(parse_battery_status(&reply));
    }
    if let Some(reply) = call_feature(channel, index, slot, FEAT_BATTERY_VOLTAGE, 0, &[])? {
        return Ok(parse_battery_voltage(&reply));
    }
    if let Some(reply) = call_feature(channel, index, slot, FEAT_ADC_MEASUREMENT, 0, &[])? {
        return Ok(parse_adc_measurement(&reply));
    }
    Ok(None)
}

fn read_hidpp10_battery(channel: &mut HidChannel, index: u8) -> Option<BatteryReading> {
    if let Ok(reply) = channel.read_short_register(index, 0x0D, QUERY_TIMEOUT_MS)
        && reply.len() >= 3
    {
        let pct = reply[0].min(100);
        let charging = matches!(reply[2] >> 6, 1 | 2);
        return Some(BatteryReading { percent: pct, charging });
    }
    if let Ok(reply) = channel.read_short_register(index, 0x07, QUERY_TIMEOUT_MS)
        && reply.len() >= 2
    {
        let pct = match reply[0] {
            1 => 5,
            2 => 10,
            3 => 20,
            4 => 35,
            5 => 50,
            6 => 75,
            7 => 100,
            _ => 0,
        };
        let charging = matches!(reply[1], 0x21 | 0x22 | 0x24 | 0x25 | 0x26);
        let final_pct = if matches!(reply[1], 0x22 | 0x26) { 100 } else { pct };
        if final_pct > 0 {
            return Some(BatteryReading {
                percent: final_pct,
                charging,
            });
        }
    }
    None
}

fn parse_unified_battery(status: &[u8], caps: Option<&[u8]>) -> Option<BatteryReading> {
    if status.len() < 3 {
        return None;
    }
    let mut soc = status[0];
    let bits = status[1];
    let state = status[2];
    let uses_steps = caps.is_some_and(|c| c.len() > 1 && (c[1] & 0x02) == 0);
    if uses_steps {
        soc = if (bits & 8) != 0 {
            100
        } else if (bits & 4) != 0 {
            50
        } else if (bits & 2) != 0 {
            20
        } else {
            5
        };
    }
    Some(BatteryReading {
        percent: soc.min(100),
        charging: (1..=3).contains(&state),
    })
}

fn parse_battery_status(reply: &[u8]) -> Option<BatteryReading> {
    if reply.len() < 3 {
        return None;
    }
    let state = reply[2];
    let pct = if state == 3 {
        Some(100)
    } else if reply[0] > 0 {
        Some(reply[0].min(100))
    } else {
        None
    }?;
    Some(BatteryReading {
        percent: pct,
        charging: (1..=4).contains(&state),
    })
}

fn voltage_to_percent(mv: u16) -> u8 {
    const CURVE: [(u16, u8); 13] = [
        (4186, 100),
        (4067, 90),
        (3989, 80),
        (3922, 70),
        (3859, 60),
        (3811, 50),
        (3778, 40),
        (3751, 30),
        (3717, 20),
        (3671, 10),
        (3646, 5),
        (3579, 2),
        (3500, 0),
    ];
    if mv >= CURVE[0].0 {
        return 100;
    }
    for w in CURVE.windows(2) {
        let (hi_mv, hi_p) = w[0];
        let (lo_mv, lo_p) = w[1];
        if mv >= lo_mv {
            let frac = (mv - lo_mv) as f32 / (hi_mv - lo_mv).max(1) as f32;
            return (lo_p as f32 + (hi_p - lo_p) as f32 * frac).round().clamp(0.0, 100.0) as u8;
        }
    }
    0
}

fn parse_battery_voltage(reply: &[u8]) -> Option<BatteryReading> {
    if reply.len() < 3 {
        return None;
    }
    let mv = u16::from_be_bytes([reply[0], reply[1]]);
    if mv < 2500 || mv > 5000 {
        return None;
    }
    Some(BatteryReading {
        percent: voltage_to_percent(mv),
        charging: (reply[2] & 0x80) != 0,
    })
}

fn parse_adc_measurement(reply: &[u8]) -> Option<BatteryReading> {
    if reply.len() < 3 {
        return None;
    }
    let mv = u16::from_be_bytes([reply[0], reply[1]]);
    let flags = reply[2];
    if (flags & 0x01) == 0 {
        return None;
    }
    let pct = if flags == 0x07 { 100 } else { voltage_to_percent(mv) };
    Some(BatteryReading {
        percent: pct,
        charging: (flags & 0x02) != 0,
    })
}

fn build_long_request(index: u8, feature: u8, function: u8, params: &[u8]) -> [u8; LONG_LEN] {
    let mut msg = [0u8; LONG_LEN];
    msg[0] = REPORT_LONG;
    msg[1] = index;
    msg[2] = feature;
    msg[3] = (function << 4) | (SOFTWARE_ID & 0x0F);
    let n = params.len().min(LONG_LEN - 4);
    msg[4..4 + n].copy_from_slice(&params[..n]);
    msg
}

fn match_hidpp_reply(
    report: &[u8],
    index: u8,
    feature: u8,
    function: u8,
) -> Option<Result<Vec<u8>, u8>> {
    if report.len() < 6 || (report[0] != REPORT_SHORT && report[0] != REPORT_LONG) || report[1] != index {
        return None;
    }
    let fsw = (function << 4) | (SOFTWARE_ID & 0x0F);
    if report[2] == feature && report[3] == fsw {
        return Some(Ok(report[4..].to_vec()));
    }
    if report[0] == REPORT_LONG && report[2] == 0xFF && report[3] == feature && report[4] == fsw {
        return Some(Err(report[5]));
    }
    if report[0] == REPORT_SHORT && report[2] == 0x8F && report[3] == feature && report[4] == fsw {
        return Some(Err(report[5]));
    }
    None
}

fn hid_group_key(path: &str) -> String {
    // Strip `&colXX`, trailing `{guid}`, and the final `&000X` collection instance suffix so
    // sibling short/long HID collections on the exact same USB receiver pair cleanly.
    let lower = path.to_ascii_lowercase();
    let mut out = String::with_capacity(lower.len());
    let mut rest = lower.as_str();
    while let Some(pos) = rest.find("&col") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 4..];
        let skip = after.bytes().take_while(|b| b.is_ascii_hexdigit()).count();
        rest = &after[skip..];
    }
    out.push_str(rest);
    if let Some(hash) = out.rfind('#') {
        out.truncate(hash);
    }
    if let Some(amp) = out.rfind('&') {
        let tail = &out[amp + 1..];
        if tail.len() == 4 && tail.bytes().all(|b| b.is_ascii_hexdigit()) {
            out.truncate(amp);
        }
    }
    out
}

fn enumerate_logitech_collections() -> Vec<HidCollectionInfo> {
    let mut out = Vec::new();
    unsafe {
        let hid_guid = HidD_GetHidGuid();
        let Ok(hdev) = SetupDiGetClassDevsW(
            Some(&hid_guid),
            None,
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        ) else {
            return out;
        };

        let mut idx = 0u32;
        loop {
            let mut if_data = SP_DEVICE_INTERFACE_DATA {
                cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInterfaces(hdev, None, &hid_guid, idx, &mut if_data).is_err() {
                break;
            }
            idx += 1;

            let mut req_bytes = 0u32;
            let _ = SetupDiGetDeviceInterfaceDetailW(
                hdev,
                &if_data,
                None,
                0,
                Some(&mut req_bytes),
                None,
            );
            if req_bytes < std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32
                || req_bytes > 4096
            {
                continue;
            }
            let mut detail_buf = vec![0u8; req_bytes as usize];
            let detail = detail_buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(
                hdev,
                &if_data,
                Some(detail),
                req_bytes,
                None,
                None,
            )
            .is_err()
            {
                continue;
            }
            let path_ptr = &(*detail).DevicePath as *const u16;
            let max_u16 = (req_bytes as usize - 4) / 2;
            let slice = std::slice::from_raw_parts(path_ptr, max_u16);
            let nul = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
            let path = String::from_utf16_lossy(&slice[..nul]);
            let lower = path.to_ascii_lowercase();
            // Fast pre-filter: Logitech VID only, skip Bluetooth HID (handled by BT battery path).
            if !lower.contains("vid_046d") || lower.contains("bthle") || lower.contains("bthenum") {
                continue;
            }

            if let Some(info) = probe_hid_collection(&path) {
                out.push(info);
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(hdev);
    }
    out
}

fn probe_hid_collection(path: &str) -> Option<HidCollectionInfo> {
    let mut wide: Vec<u16> = path.encode_utf16().collect();
    wide.push(0);
    unsafe {
        let handle = CreateFileW(
            PCWSTR(wide.as_ptr()),
            0, // Query-only metadata access (never blocked by exclusive mouse/keyboard drivers)
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )
        .ok()?;
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }

        let mut attrs = HIDD_ATTRIBUTES {
            Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
            ..Default::default()
        };
        let attrs_ok = HidD_GetAttributes(handle, &mut attrs).as_bool();
        let mut caps = HIDP_CAPS::default();
        let mut caps_ok = false;
        let mut preparsed = windows::Win32::Devices::HumanInterfaceDevice::PHIDP_PREPARSED_DATA::default();
        if HidD_GetPreparsedData(handle, &mut preparsed).as_bool() {
            if HidP_GetCaps(preparsed, &mut caps) == HIDP_STATUS_SUCCESS {
                caps_ok = true;
            }
            let _ = HidD_FreePreparsedData(preparsed);
        }

        let mut name_buf = [0u16; 128];
        let product_name = if HidD_GetProductString(
            handle,
            name_buf.as_mut_ptr() as *mut c_void,
            (name_buf.len() * 2) as u32,
        )
        .as_bool()
        {
            let nul = name_buf.iter().position(|&c| c == 0).unwrap_or(name_buf.len());
            String::from_utf16_lossy(&name_buf[..nul]).trim().to_string()
        } else {
            String::new()
        };
        let _ = CloseHandle(handle);

        if !attrs_ok || !caps_ok || attrs.VendorID != LOGITECH_VID {
            return None;
        }
        Some(HidCollectionInfo {
            path: path.to_string(),
            group: hid_group_key(path),
            product: attrs.ProductID,
            usage_page: caps.UsagePage,
            usage: caps.Usage,
            input_len: caps.InputReportByteLength,
            output_len: caps.OutputReportByteLength,
            product_name,
        })
    }
}

struct AsyncPipe {
    handle: HANDLE,
    event: HANDLE,
    input_len: usize,
    output_len: usize,
}

impl AsyncPipe {
    fn open(path: &str, input_len: usize, output_len: usize) -> Option<Self> {
        let mut wide: Vec<u16> = path.encode_utf16().collect();
        wide.push(0);
        unsafe {
            let handle = CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
            .ok()?;
            if handle == INVALID_HANDLE_VALUE {
                return None;
            }
            let Ok(event) = CreateEventW(None, true, false, None) else {
                let _ = CloseHandle(handle);
                return None;
            };
            Some(Self {
                handle,
                event,
                input_len: input_len.max(LONG_LEN),
                output_len: output_len.max(SHORT_LEN),
            })
        }
    }

    fn write_report(&self, report: &[u8]) -> Result<(), HidppErr> {
        let mut buf = vec![0u8; self.output_len.max(report.len())];
        buf[..report.len()].copy_from_slice(report);
        unsafe {
            let Ok(ev) = CreateEventW(None, true, false, None) else {
                return Err(HidppErr::Io);
            };
            let mut ov = Box::new(OVERLAPPED {
                hEvent: ev,
                ..Default::default()
            });
            let res = WriteFile(self.handle, Some(&buf), None, Some(&mut *ov));
            let ok = if res.is_ok() {
                true
            } else if GetLastError() == ERROR_IO_PENDING {
                let wait = WaitForSingleObject(ev, 200);
                if wait == WAIT_OBJECT_0 {
                    let mut written = 0u32;
                    GetOverlappedResult(self.handle, &*ov, &mut written, false).is_ok()
                } else {
                    let _ = CancelIoEx(self.handle, Some(&*ov));
                    let mut written = 0u32;
                    let _ = GetOverlappedResult(self.handle, &*ov, &mut written, true);
                    false
                }
            } else {
                false
            };
            let _ = CloseHandle(ev);
            if ok { Ok(()) } else { Err(HidppErr::Io) }
        }
    }
}

impl Drop for AsyncPipe {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.event);
            let _ = CloseHandle(self.handle);
        }
    }
}

struct PendingRead {
    buf: Vec<u8>,
    ov: Box<OVERLAPPED>,
    active: bool,
}

impl PendingRead {
    fn start(&mut self, pipe: &AsyncPipe) -> bool {
        self.buf.fill(0);
        unsafe {
            let _ = ResetEvent(pipe.event);
            *self.ov = OVERLAPPED {
                hEvent: pipe.event,
                ..Default::default()
            };
            let res = ReadFile(pipe.handle, Some(&mut self.buf), None, Some(&mut *self.ov));
            if res.is_ok() || GetLastError() == ERROR_IO_PENDING {
                self.active = true;
                true
            } else {
                self.active = false;
                false
            }
        }
    }

    fn cancel_and_drain(&mut self, pipe: &AsyncPipe) {
        if !self.active {
            return;
        }
        unsafe {
            let _ = CancelIoEx(pipe.handle, Some(&*self.ov));
            let mut n = 0u32;
            let _ = GetOverlappedResult(pipe.handle, &*self.ov, &mut n, true);
        }
        self.active = false;
    }
}

struct HidChannel {
    pipes: Vec<AsyncPipe>, // pipes[0] is long, pipes[1] (optional) is short
}

impl HidChannel {
    fn open(long_info: &HidCollectionInfo, short_info: Option<&HidCollectionInfo>) -> Option<Self> {
        let long_pipe = AsyncPipe::open(
            &long_info.path,
            long_info.input_len as usize,
            long_info.output_len as usize,
        )?;
        let mut pipes = vec![long_pipe];
        if let Some(si) = short_info
            && let Some(sp) = AsyncPipe::open(&si.path, si.input_len as usize, si.output_len as usize)
        {
            pipes.push(sp);
        }
        Some(Self { pipes })
    }

    fn transact<F, T>(&mut self, write_pipe_idx: usize, request: &[u8], timeout_ms: u32, mut matcher: F) -> Result<T, HidppErr>
    where
        F: FnMut(&[u8]) -> Option<Result<T, u8>>,
    {
        if write_pipe_idx >= self.pipes.len() {
            return Err(HidppErr::Io);
        }
        let mut reads: Vec<PendingRead> = self
            .pipes
            .iter()
            .map(|p| PendingRead {
                buf: vec![0u8; p.input_len],
                ov: Box::new(OVERLAPPED::default()),
                active: false,
            })
            .collect();

        // Arm overlapped reads BEFORE writing so ultra-fast replies are never missed.
        for (p, r) in self.pipes.iter().zip(reads.iter_mut()) {
            let _ = r.start(p);
        }

        if let Err(e) = self.pipes[write_pipe_idx].write_report(request) {
            for (p, r) in self.pipes.iter().zip(reads.iter_mut()) {
                r.cancel_and_drain(p);
            }
            return Err(e);
        }

        let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);
        let mut outcome: Result<T, HidppErr> = Err(HidppErr::Timeout);

        loop {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let wait_ms = (deadline - now).as_millis().min(u32::MAX as u128) as u32;
            let mut active_indices = Vec::with_capacity(self.pipes.len());
            let mut handles = Vec::with_capacity(self.pipes.len());
            for (i, (p, r)) in self.pipes.iter().zip(reads.iter()).enumerate() {
                if r.active {
                    active_indices.push(i);
                    handles.push(p.event);
                }
            }
            if handles.is_empty() {
                break;
            }

            let wait = unsafe { WaitForMultipleObjects(&handles, false, wait_ms) };
            let idx_val = wait.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
            if idx_val >= active_indices.len() {
                break;
            }
            let pipe_i = active_indices[idx_val];
            reads[pipe_i].active = false;
            let mut bytes_read = 0u32;
            let got = unsafe {
                GetOverlappedResult(
                    self.pipes[pipe_i].handle,
                    &*reads[pipe_i].ov,
                    &mut bytes_read,
                    false,
                )
            };
            if got.is_ok() && bytes_read > 0 {
                let slice = &reads[pipe_i].buf[..(bytes_read as usize).min(reads[pipe_i].buf.len())];
                if let Some(matched) = matcher(slice) {
                    outcome = matched.map_err(HidppErr::Protocol);
                    break;
                }
            }
            let _ = reads[pipe_i].start(&self.pipes[pipe_i]);
        }

        for (p, r) in self.pipes.iter().zip(reads.iter_mut()) {
            r.cancel_and_drain(p);
        }
        outcome
    }

    fn request_long(
        &mut self,
        index: u8,
        feature: u8,
        function: u8,
        params: &[u8],
        timeout_ms: u32,
    ) -> Result<Vec<u8>, HidppErr> {
        let req = build_long_request(index, feature, function, params);
        self.transact(0, &req, timeout_ms, |report| {
            match_hidpp_reply(report, index, feature, function)
        })
    }

    fn read_short_register(
        &mut self,
        index: u8,
        register: u8,
        timeout_ms: u32,
    ) -> Result<Vec<u8>, HidppErr> {
        if self.pipes.len() < 2 {
            return Err(HidppErr::Io);
        }
        let req = [REPORT_SHORT, index, 0x81, register, 0, 0, 0];
        self.transact(1, &req, timeout_ms, |report| {
            if report.len() < 6 || report[1] != index {
                return None;
            }
            if report[2] == 0x81 && report[3] == register {
                return Some(Ok(report[4..].to_vec()));
            }
            if report[2] == 0x8F && report[3] == 0x81 && report[4] == register {
                return Some(Err(report[5]));
            }
            None
        })
    }

    fn enable_wireless_notifications(&mut self) {
        if self.pipes.len() < 2 {
            return;
        }
        let Ok(flags) = self.read_short_register(0xFF, REG_NOTIFICATION_FLAGS, 350) else {
            return;
        };
        if flags.len() < 3 || (flags[1] & FLAG_WIRELESS_NOTIFICATIONS) != 0 {
            return;
        }
        let req = build_notification_write(flags[0], flags[1] | FLAG_WIRELESS_NOTIFICATIONS, flags[2]);
        let _ = self.transact(1, &req, 350, |report| {
            if report.len() >= 4 && report[1] == 0xFF && (report[2] == 0x80 || report[2] == 0x8F) {
                Some(Ok(()))
            } else {
                None
            }
        });
    }
}

fn build_notification_write(p0: u8, p1: u8, p2: u8) -> [u8; SHORT_LEN] {
    [REPORT_SHORT, 0xFF, 0x80, REG_NOTIFICATION_FLAGS, p0, p1, p2]
}

fn parse_connection_event(report: &[u8]) -> Option<(u8, bool)> {
    if report.len() >= 5
        && (report[0] == REPORT_SHORT || report[0] == REPORT_LONG)
        && report[2] == SUBID_CONNECTION_EVENT
    {
        Some((report[1], (report[4] & 0x40) == 0))
    } else {
        None
    }
}

fn parse_hidpp20_event(report: &[u8]) -> Option<(u8, u8, u8, &[u8])> {
    if report.len() >= LONG_LEN
        && report[0] == REPORT_LONG
        && report[2] > 0
        && report[2] < 0x40
        && (report[3] & 0x0F) == 0
    {
        Some((report[1], report[2], report[3] >> 4, &report[4..LONG_LEN]))
    } else {
        None
    }
}

#[derive(Clone, Default)]
pub struct HidppSnapshot {
    pub ready: bool,
    pub devices: Vec<(String, DeviceBattery)>,
}

struct WakeEvent(HANDLE);
unsafe impl Send for WakeEvent {}
unsafe impl Sync for WakeEvent {}

impl WakeEvent {
    fn new() -> Option<Self> {
        let h = unsafe { CreateEventW(None, true, false, None).ok()? };
        Some(Self(h))
    }
    fn signal(&self) {
        unsafe {
            let _ = SetEvent(self.0);
        }
    }
    fn reset(&self) {
        unsafe {
            let _ = ResetEvent(self.0);
        }
    }
    fn handle(&self) -> HANDLE {
        self.0
    }
}

impl Drop for WakeEvent {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

#[derive(Default)]
struct HidppState {
    ready: bool,
    active: BTreeMap<String, DeviceBattery>,
}

/// Real-time event-driven Logitech HID++ monitor (2.4G Lightspeed / Unifying / Bolt / USB).
///
/// Keeps overlapped read handles open on discovered receivers with wireless notifications (`0x41`)
/// enabled, so mouse connect/disconnect and charging transitions surface in milliseconds instead
/// of waiting for a 12-second poll or a 10-minute stale sleep cache.
pub struct HidppMonitor {
    state: Arc<Mutex<HidppState>>,
    revision: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    refresh_requested: Arc<AtomicBool>,
    wake: Option<Arc<WakeEvent>>,
}

impl HidppMonitor {
    pub fn new() -> Self {
        let state = Arc::new(Mutex::new(HidppState::default()));
        let revision = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let refresh_requested = Arc::new(AtomicBool::new(false));
        let wake = WakeEvent::new().map(Arc::new);

        if let Some(wake_arc) = wake.clone() {
            let st = Arc::clone(&state);
            let rev = Arc::clone(&revision);
            let sp = Arc::clone(&stop);
            let rr = Arc::clone(&refresh_requested);
            let _ = std::thread::Builder::new()
                .name("Glint HID++ events".into())
                .spawn(move || run_hidpp_monitor(st, rev, sp, rr, wake_arc));
        } else if let Ok(mut g) = state.lock() {
            g.ready = true;
            revision.fetch_add(1, Ordering::AcqRel);
        }

        Self {
            state,
            revision,
            stop,
            refresh_requested,
            wake,
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    pub fn trigger_refresh(&self) {
        self.refresh_requested.store(true, Ordering::Release);
        if let Some(w) = &self.wake {
            w.signal();
        }
    }

    pub fn snapshot(&self, disabled_names: &[String]) -> HidppSnapshot {
        let Ok(g) = self.state.lock() else {
            return HidppSnapshot::default();
        };
        let mut dedup: Vec<(String, DeviceBattery)> = Vec::new();
        for (key, bat) in &g.active {
            if disabled_names
                .iter()
                .any(|d| d.eq_ignore_ascii_case(&bat.name))
            {
                continue;
            }
            if let Some(existing) = dedup
                .iter_mut()
                .find(|(_, b)| b.name.eq_ignore_ascii_case(&bat.name))
            {
                if bat.charging && !existing.1.charging {
                    *existing = (key.clone(), bat.clone());
                }
            } else {
                dedup.push((key.clone(), bat.clone()));
            }
        }
        HidppSnapshot {
            ready: g.ready,
            devices: dedup,
        }
    }
}

impl Default for HidppMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for HidppMonitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(w) = &self.wake {
            w.signal();
        }
    }
}

#[derive(Clone)]
struct ReceiverGroup {
    group_key: String,
    long_info: HidCollectionInfo,
    short_info: Option<HidCollectionInfo>,
    is_receiver: bool,
}

struct ListenPipe {
    group_key: String,
    pipe: AsyncPipe,
    read: PendingRead,
}

impl Drop for ListenPipe {
    fn drop(&mut self) {
        self.read.cancel_and_drain(&self.pipe);
    }
}

struct HidWatcherGuard {
    watcher: DeviceWatcher,
    tokens: [windows::Foundation::EventRegistrationToken; 3],
}

impl Drop for HidWatcherGuard {
    fn drop(&mut self) {
        let _ = self.watcher.Stop();
        let _ = self.watcher.RemoveAdded(self.tokens[0]);
        let _ = self.watcher.RemoveRemoved(self.tokens[1]);
        let _ = self.watcher.RemoveEnumerationCompleted(self.tokens[2]);
    }
}

fn is_logitech_usb_hid_id(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    lower.contains("vid_046d") && !lower.contains("bthle") && !lower.contains("bthenum")
}

fn start_hid_usb_watcher(
    usb_dirty: &Arc<AtomicBool>,
    wake: &Arc<WakeEvent>,
) -> windows::core::Result<HidWatcherGuard> {
    let aqs = HSTRING::from(HID_LOGITECH_AQS);
    let watcher = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(
        &aqs,
        None,
        DeviceInformationKind::DeviceInterface,
    )?;
    let listed = Arc::new(AtomicBool::new(false));
    let (d, w, l) = (usb_dirty.clone(), wake.clone(), listed.clone());
    let added = watcher.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(
        move |_, info| {
            if l.load(Ordering::Acquire)
                && let Some(info) = info
                && let Ok(id) = info.Id()
                && is_logitech_usb_hid_id(&id.to_string())
            {
                d.store(true, Ordering::Release);
                w.signal();
            }
            Ok(())
        },
    ))?;
    let (d, w, l) = (usb_dirty.clone(), wake.clone(), listed.clone());
    let removed = watcher.Removed(
        &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, info| {
            if l.load(Ordering::Acquire)
                && let Some(info) = info
                && let Ok(id) = info.Id()
                && is_logitech_usb_hid_id(&id.to_string())
            {
                d.store(true, Ordering::Release);
                w.signal();
            }
            Ok(())
        }),
    )?;
    let l = listed.clone();
    let completed = watcher.EnumerationCompleted(&TypedEventHandler::<
        DeviceWatcher,
        windows::core::IInspectable,
    >::new(move |_, _| {
        l.store(true, Ordering::Release);
        Ok(())
    }))?;
    let guard = HidWatcherGuard {
        watcher,
        tokens: [added, removed, completed],
    };
    guard.watcher.Start()?;
    Ok(guard)
}

fn discover_receiver_groups() -> Vec<ReceiverGroup> {
    let collections = enumerate_logitech_collections();
    if collections.is_empty() {
        return Vec::new();
    }
    let mut shorts: HashMap<String, HidCollectionInfo> = HashMap::new();
    for info in &collections {
        if info.usage_page == 0xFF00 && info.usage == 0x0001 && info.input_len >= SHORT_LEN as u16 {
            shorts
                .entry(info.group.clone())
                .or_insert_with(|| info.clone());
        }
    }
    let mut groups = Vec::new();
    for long_info in collections {
        let is_long_vendor = long_info.usage_page == 0xFF00
            && long_info.usage == 0x0002
            && long_info.input_len >= LONG_LEN as u16
            && long_info.output_len >= LONG_LEN as u16;
        let is_headset = (long_info.usage_page == 0xFF43 || long_info.usage_page == 0x43FF)
            && long_info.usage == 0x0202
            && long_info.input_len >= LONG_LEN as u16
            && long_info.output_len >= LONG_LEN as u16;
        if !is_long_vendor && !is_headset {
            continue;
        }
        let short_info = if is_long_vendor {
            shorts.get(&long_info.group).cloned()
        } else {
            None
        };
        let is_receiver =
            is_long_vendor && is_logitech_receiver(long_info.product, &long_info.product_name);
        groups.push(ReceiverGroup {
            group_key: long_info.group.clone(),
            long_info,
            short_info,
            is_receiver,
        });
    }
    groups
}

fn active_key(group: &str, index: u8) -> String {
    format!("hidpp:{group}|{index}")
}

fn open_listen_pipes(groups: &[ReceiverGroup]) -> Vec<ListenPipe> {
    let mut pipes = Vec::new();
    for g in groups {
        if g.is_receiver && g.short_info.is_some() {
            if let Some(mut ch) = HidChannel::open(&g.long_info, g.short_info.as_ref()) {
                ch.enable_wireless_notifications();
            }
        }
        if let Some(p) = AsyncPipe::open(
            &g.long_info.path,
            g.long_info.input_len as usize,
            g.long_info.output_len as usize,
        ) {
            let mut r = PendingRead {
                buf: vec![0u8; p.input_len],
                ov: Box::new(OVERLAPPED::default()),
                active: false,
            };
            if r.start(&p) {
                pipes.push(ListenPipe {
                    group_key: g.group_key.clone(),
                    pipe: p,
                    read: r,
                });
            }
        }
        if let Some(si) = &g.short_info
            && let Some(p) = AsyncPipe::open(&si.path, si.input_len as usize, si.output_len as usize)
        {
            let mut r = PendingRead {
                buf: vec![0u8; p.input_len],
                ov: Box::new(OVERLAPPED::default()),
                active: false,
            };
            if r.start(&p) {
                pipes.push(ListenPipe {
                    group_key: g.group_key.clone(),
                    pipe: p,
                    read: r,
                });
            }
        }
    }
    pipes
}

fn probe_single_slot(group: &ReceiverGroup, index: u8) -> Option<DeviceBattery> {
    let mut ch = HidChannel::open(&group.long_info, group.short_info.as_ref())?;
    poll_slot(&mut ch, &group.long_info, index)
}

fn probe_all_groups(groups: &[ReceiverGroup]) -> BTreeMap<String, DeviceBattery> {
    let mut out = BTreeMap::new();
    for g in groups {
        let Some(mut ch) = HidChannel::open(&g.long_info, g.short_info.as_ref()) else {
            continue;
        };
        let indices: &[u8] = if g.is_receiver { &[1, 2, 3, 4, 5, 6] } else { &[0xFF] };
        for &index in indices {
            if let Some(bat) = poll_slot(&mut ch, &g.long_info, index) {
                out.insert(active_key(&g.group_key, index), bat);
            }
        }
    }
    out
}

fn apply_unsolicited_battery(
    group_key: &str,
    dev_idx: u8,
    feat_idx: u8,
    event_num: u8,
    params: &[u8],
    state: &Arc<Mutex<HidppState>>,
    revision: &Arc<AtomicU64>,
) {
    if event_num != 0 {
        return;
    }
    let slot_key = format!("{group_key}|{dev_idx}");
    let updated_bat = {
        let Ok(mut map) = slot_cache().lock() else {
            return;
        };
        let Some(slot) = map.get_mut(&slot_key) else {
            return;
        };
        let reading = if slot.features.get(&FEAT_UNIFIED_BATTERY) == Some(&feat_idx) {
            parse_unified_battery(params, slot.unified_caps.as_deref())
        } else if slot.features.get(&FEAT_BATTERY_STATUS) == Some(&feat_idx) {
            parse_battery_status(params)
        } else if slot.features.get(&FEAT_BATTERY_VOLTAGE) == Some(&feat_idx) {
            parse_battery_voltage(params)
        } else {
            None
        };
        let Some(reading) = reading else {
            return;
        };
        let bat = DeviceBattery {
            name: slot.name.clone(),
            percent: reading.percent,
            charging: reading.charging,
            kind_label: if reading.charging {
                "充电中".to_string()
            } else {
                slot.kind_label.clone()
            },
        };
        slot.explicitly_disconnected = false;
        slot.last = Some(bat.clone());
        slot.last_at = Instant::now();
        bat
    };

    let key = active_key(group_key, dev_idx);
    if let Ok(mut g) = state.lock() {
        let same = g.active.get(&key).is_some_and(|old| {
            old.name == updated_bat.name
                && old.percent == updated_bat.percent
                && old.charging == updated_bat.charging
                && old.kind_label == updated_bat.kind_label
        });
        if !same {
            g.active.insert(key, updated_bat);
            revision.fetch_add(1, Ordering::AcqRel);
        }
    }
}

fn run_hidpp_monitor(
    state: Arc<Mutex<HidppState>>,
    revision: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    refresh_requested: Arc<AtomicBool>,
    wake: Arc<WakeEvent>,
) {
    let initialized = unsafe {
        windows::Win32::System::WinRT::RoInitialize(
            windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
        )
    }
    .is_ok();
    struct WinRtGuard(bool);
    impl Drop for WinRtGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe {
                    windows::Win32::System::WinRT::RoUninitialize();
                }
            }
        }
    }
    let _winrt = WinRtGuard(initialized);

    let usb_dirty = Arc::new(AtomicBool::new(false));
    let _watcher = start_hid_usb_watcher(&usb_dirty, &wake).ok();

    let mut groups = discover_receiver_groups();
    let mut pipes = open_listen_pipes(&groups);

    // Startup baseline scan before flipping `ready = true` so already-connected mice never
    // trigger a false connect notice at boot.
    let baseline = probe_all_groups(&groups);
    if let Ok(mut g) = state.lock() {
        g.active = baseline;
        g.ready = true;
    }
    revision.fetch_add(1, Ordering::AcqRel);

    let mut last_steady = Instant::now();
    let mut pending_probes: Vec<(Instant, String, u8)> = Vec::new();
    let mut recent_link_up: HashMap<(String, u8), Instant> = HashMap::new();

    while !stop.load(Ordering::Acquire) {
        let now = Instant::now();

        // 1. Handle USB dongle arrival / removal / broken pipe immediately.
        if usb_dirty.swap(false, Ordering::AcqRel) {
            drop(pipes);
            groups = discover_receiver_groups();
            let live_groups: HashSet<&str> = groups.iter().map(|g| g.group_key.as_str()).collect();
            pending_probes.retain(|(_, gk, _)| live_groups.contains(gk.as_str()));
            if let Ok(mut g) = state.lock() {
                let before_len = g.active.len();
                g.active.retain(|k, _| {
                    k.strip_prefix("hidpp:")
                        .and_then(|rest| rest.rsplit_once('|'))
                        .is_some_and(|(gk, _)| live_groups.contains(gk))
                });
                if g.active.len() != before_len {
                    revision.fetch_add(1, Ordering::AcqRel);
                }
            }
            pipes = open_listen_pipes(&groups);
            let scanned = probe_all_groups(&groups);
            if let Ok(mut g) = state.lock() {
                let changed = g.active.len() != scanned.len()
                    || g.active.iter().zip(scanned.iter()).any(|((k1, v1), (k2, v2))| {
                        k1 != k2
                            || v1.name != v2.name
                            || v1.percent != v2.percent
                            || v1.charging != v2.charging
                            || v1.kind_label != v2.kind_label
                    });
                if changed {
                    g.active = scanned;
                    revision.fetch_add(1, Ordering::AcqRel);
                }
            }
            last_steady = Instant::now();
            continue;
        }

        // 2. Run any due single-slot follow-up probes after a fresh 0x41 link-up.
        if !pending_probes.is_empty() {
            let mut due = Vec::new();
            pending_probes.retain(|item| {
                if item.0 <= now {
                    due.push((item.1.clone(), item.2));
                    false
                } else {
                    true
                }
            });
            for (gk, idx) in due {
                if let Some(group) = groups.iter().find(|g| g.group_key == gk) {
                    if let Some(bat) = probe_single_slot(group, idx) {
                        let key = active_key(&gk, idx);
                        pending_probes.retain(|(_, g2, i2)| !(g2 == &gk && *i2 == idx));
                        if let Ok(mut g) = state.lock() {
                            let same = g.active.get(&key).is_some_and(|old| {
                                old.name == bat.name
                                    && old.percent == bat.percent
                                    && old.charging == bat.charging
                                    && old.kind_label == bat.kind_label
                            });
                            if !same {
                                g.active.insert(key, bat);
                                revision.fetch_add(1, Ordering::AcqRel);
                            }
                        }
                    }
                }
            }
        }

        // 3. Steady-state battery refresh (every 15s, or immediately on explicit refresh).
        let explicit = refresh_requested.swap(false, Ordering::AcqRel);
        if explicit || last_steady.elapsed() >= STEADY_REFRESH_INTERVAL {
            last_steady = Instant::now();
            let scanned = probe_all_groups(&groups);
            if let Ok(mut g) = state.lock() {
                let changed = g.active.len() != scanned.len()
                    || g.active.iter().zip(scanned.iter()).any(|((k1, v1), (k2, v2))| {
                        k1 != k2
                            || v1.name != v2.name
                            || v1.percent != v2.percent
                            || v1.charging != v2.charging
                            || v1.kind_label != v2.kind_label
                    });
                if changed {
                    g.active = scanned;
                    revision.fetch_add(1, Ordering::AcqRel);
                }
            }
        }

        // 4. Sleep zero-CPU in WaitForMultipleObjects across wake event + all open HID pipes.
        let mut wait_ms = STEADY_REFRESH_INTERVAL
            .saturating_sub(last_steady.elapsed())
            .as_millis()
            .clamp(50, 15_000) as u32;
        if let Some(next_probe) = pending_probes.iter().map(|p| p.0).min() {
            let until = next_probe
                .saturating_duration_since(Instant::now())
                .as_millis()
                .min(wait_ms as u128) as u32;
            wait_ms = until.max(10);
        }

        let mut handles: Vec<HANDLE> = Vec::with_capacity(1 + pipes.len());
        let mut pipe_map: Vec<usize> = Vec::with_capacity(pipes.len());
        handles.push(wake.handle());
        for (i, lp) in pipes.iter().enumerate() {
            if lp.read.active && handles.len() < 64 {
                handles.push(lp.pipe.event);
                pipe_map.push(i);
            }
        }

        let wait = unsafe { WaitForMultipleObjects(&handles, false, wait_ms) };
        let idx_val = wait.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
        if idx_val == 0 {
            wake.reset();
            continue;
        }
        if idx_val >= handles.len() {
            continue;
        }

        let pipe_i = pipe_map[idx_val - 1];
        pipes[pipe_i].read.active = false;
        let mut bytes_read = 0u32;
        let got = unsafe {
            GetOverlappedResult(
                pipes[pipe_i].pipe.handle,
                &*pipes[pipe_i].read.ov,
                &mut bytes_read,
                false,
            )
        };
        if got.is_err() {
            // Receiver unplugged or handle reset -> re-enumerate immediately.
            usb_dirty.store(true, Ordering::Release);
            continue;
        }

        if bytes_read > 0 {
            let group_key = pipes[pipe_i].group_key.clone();
            let len = (bytes_read as usize).min(pipes[pipe_i].read.buf.len());
            let report = pipes[pipe_i].read.buf[..len].to_vec();

            if let Some((dev_idx, linked)) = parse_connection_event(&report) {
                let slot_key = format!("{group_key}|{dev_idx}");
                let key = active_key(&group_key, dev_idx);
                if !linked {
                    // Instant disconnect (<50ms): mark explicitly disconnected & remove live entry.
                    pending_probes.retain(|(_, gk, idx)| !(gk == &group_key && *idx == dev_idx));
                    recent_link_up.remove(&(group_key.clone(), dev_idx));
                    if let Ok(mut cache) = slot_cache().lock()
                        && let Some(slot) = cache.get_mut(&slot_key)
                    {
                        slot.explicitly_disconnected = true;
                        slot.last = None;
                    }
                    if let Ok(mut g) = state.lock()
                        && g.active.remove(&key).is_some()
                    {
                        revision.fetch_add(1, Ordering::AcqRel);
                    }
                } else {
                    // Instant connect (<50ms): deduplicate twin short/long 0x41 bursts.
                    let now_ev = Instant::now();
                    let recently_handled = recent_link_up
                        .get(&(group_key.clone(), dev_idx))
                        .is_some_and(|t| now_ev.saturating_duration_since(*t) < Duration::from_millis(250));
                    if !recently_handled {
                        recent_link_up.insert((group_key.clone(), dev_idx), now_ev);
                        let cached_identity = slot_cache().lock().ok().and_then(|mut cache| {
                            let slot = cache.get_mut(&slot_key)?;
                            slot.explicitly_disconnected = false;
                            (!slot.name.is_empty())
                                .then(|| (slot.name.clone(), slot.kind_label.clone()))
                        });
                        let probed = groups
                            .iter()
                            .find(|g| g.group_key == group_key)
                            .and_then(|grp| probe_single_slot(grp, dev_idx));
                        if let Some(bat) = probed {
                            pending_probes
                                .retain(|(_, gk, idx)| !(gk == &group_key && *idx == dev_idx));
                            if let Ok(mut g) = state.lock() {
                                let same = g.active.get(&key).is_some_and(|old| {
                                    old.name == bat.name
                                        && old.percent == bat.percent
                                        && old.charging == bat.charging
                                        && old.kind_label == bat.kind_label
                                });
                                if !same {
                                    g.active.insert(key, bat);
                                    revision.fetch_add(1, Ordering::AcqRel);
                                }
                            }
                        } else {
                            // Mouse radio is still waking its HID++ 2.0 stack: announce immediately
                            // with unknown battery (255 -> "已连接") if identity is known, then
                            // sweep real charge in as soon as the rapid follow-up probe succeeds.
                            if let Some((name, kind_label)) = cached_identity
                                && let Ok(mut g) = state.lock()
                                && !g.active.contains_key(&key)
                            {
                                g.active.insert(
                                    key,
                                    DeviceBattery {
                                        name,
                                        percent: 255,
                                        charging: false,
                                        kind_label,
                                    },
                                );
                                revision.fetch_add(1, Ordering::AcqRel);
                            }
                            let base = Instant::now();
                            pending_probes.push((base + Duration::from_millis(140), group_key.clone(), dev_idx));
                            pending_probes.push((base + Duration::from_millis(420), group_key.clone(), dev_idx));
                            pending_probes.push((base + Duration::from_millis(900), group_key.clone(), dev_idx));
                        }
                    }
                }
            } else if let Some((dev_idx, feat_idx, event_num, params)) = parse_hidpp20_event(&report) {
                apply_unsolicited_battery(
                    &group_key,
                    dev_idx,
                    feat_idx,
                    event_num,
                    params,
                    &state,
                    &revision,
                );
            }
        }

        let rearmed = {
            let lp = &mut pipes[pipe_i];
            lp.read.start(&lp.pipe)
        };
        if !rearmed {
            usb_dirty.store(true, Ordering::Release);
        }
    }

    drop(pipes);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidpp_request_and_reply_match_uses_software_id_0c() {
        let req = build_long_request(1, 0x05, 1, &[0x00]);
        assert_eq!(req[0], 0x11);
        assert_eq!(req[1], 1);
        assert_eq!(req[2], 0x05);
        assert_eq!(req[3], 0x1C); // fn=1, sw=0x0C

        let mut reply = [0u8; 20];
        reply[0] = 0x11;
        reply[1] = 1;
        reply[2] = 0x05;
        reply[3] = 0x1C;
        reply[4] = 86;
        reply[5] = 0;
        reply[6] = 0;
        assert_eq!(
            match_hidpp_reply(&reply, 1, 0x05, 1).unwrap().unwrap()[0],
            86
        );

        // BrimDeck's SoftwareId (0x0E) MUST NOT match our matcher!
        reply[3] = 0x1E;
        assert!(match_hidpp_reply(&reply, 1, 0x05, 1).is_none());
    }

    #[test]
    fn hidpp_connection_0x41_and_unsolicited_events_parse_cleanly() {
        // Short 0x41 link-up (bit 0x40 clear)
        let up = [0x10, 0x01, 0x41, 0x04, 0x02, 0x00, 0x00];
        assert_eq!(parse_connection_event(&up), Some((1, true)));
        // Short 0x41 link-lost (bit 0x40 set)
        let down = [0x10, 0x01, 0x41, 0x04, 0x42, 0x00, 0x00];
        assert_eq!(parse_connection_event(&down), Some((1, false)));
        // Long 0x41 link-lost
        let mut long_down = [0u8; 20];
        long_down[0] = 0x11;
        long_down[1] = 2;
        long_down[2] = 0x41;
        long_down[4] = 0x40;
        assert_eq!(parse_connection_event(&long_down), Some((2, false)));

        // Unsolicited HID++ 2.0 event (sw_id == 0, event == 0)
        let mut ev = [0u8; 20];
        ev[0] = 0x11;
        ev[1] = 1;
        ev[2] = 0x08; // feature index
        ev[3] = 0x00; // event 0, sw 0
        ev[4] = 92;
        ev[6] = 1; // charging
        let parsed = parse_hidpp20_event(&ev).unwrap();
        assert_eq!((parsed.0, parsed.1, parsed.2, parsed.3[0]), (1, 0x08, 0, 92));

        // Software-solicited reply (sw_id != 0) MUST NOT be treated as unsolicited event
        ev[3] = 0x0C;
        assert!(parse_hidpp20_event(&ev).is_none());

        // Wireless notification register write preserves other flag bits
        let wr = build_notification_write(0x12, 0x04 | FLAG_WIRELESS_NOTIFICATIONS, 0x34);
        assert_eq!(wr, [0x10, 0xFF, 0x80, 0x00, 0x12, 0x05, 0x34]);
    }

    #[test]
    fn voltage_curve_and_unified_battery_parse_accurately() {
        assert_eq!(voltage_to_percent(4200), 100);
        assert_eq!(voltage_to_percent(3811), 50);
        assert_eq!(voltage_to_percent(3500), 0);
        let u = parse_unified_battery(&[78, 0, 1], Some(&[0, 0x02])).unwrap();
        assert_eq!(u.percent, 78);
        assert!(u.charging);
    }

    #[test]
    fn hid_group_key_pairs_sibling_collections_on_same_receiver() {
        let a = hid_group_key(r"\\?\hid#vid_046d&pid_c547&mi_02&col01#8&1234&0&0000#{4d1e55b2}");
        let b = hid_group_key(r"\\?\hid#vid_046d&pid_c547&mi_02&col02#8&1234&0&0001#{4d1e55b2}");
        assert_eq!(a, b);
    }
}
