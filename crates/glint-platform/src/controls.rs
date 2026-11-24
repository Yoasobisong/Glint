use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use glint_core::{AgentProvider, ControlSnapshot, DeviceBattery, PowerPlan};
use windows::Networking::Connectivity::NetworkInformation;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_ALLCLASSES, DIGCF_PRESENT, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDevicePropertyW,
};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_FriendlyName, DEVPROPKEY, DEVPROPTYPE,
};
use windows::Win32::Foundation::{BOOL, HLOCAL, HWND, LPARAM, LocalFree, POINT};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, GetSystemPowerStatus,
    PowerGetActiveScheme, SYSTEM_POWER_STATUS, SetThreadExecutionState,
};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_SZ, RegCloseKey, RegDeleteValueW,
    RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetSystemMetrics, GetWindowTextW, IsIconic, IsWindowVisible, SM_CMONITORS,
    SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow, ShowWindow,
};
use windows::core::{GUID, PCWSTR, w};

const PERSONALIZE_KEY: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

#[derive(Default, Clone)]
struct AsyncDeviceInfo {
    wifi_name: String,
    wifi_connected: bool,
    bt_batteries: Vec<DeviceBattery>,
}

pub struct SystemControls {
    keep_awake: bool,
    keep_awake_until: Option<Instant>,
    airplane_on: bool,
    hotspot_on: bool,
    projection_idx: usize,
    screen_timeout_idx: usize,
    power_plan: PowerPlan,
    brightness: u8,
    brightness_supported: bool,
    async_info: Arc<Mutex<AsyncDeviceInfo>>,
    last_async_poll: Instant,
}

impl Default for SystemControls {
    fn default() -> Self {
        let async_info = Arc::new(Mutex::new(AsyncDeviceInfo::default()));
        spawn_device_poll(Arc::clone(&async_info));
        let (bri, bri_ok) = read_ddc_brightness().unwrap_or((80, false));
        let monitors = unsafe { GetSystemMetrics(SM_CMONITORS) };
        let initial_proj = if monitors >= 2 { 2 } else { 0 };
        let initial_plan = read_active_power_plan().unwrap_or(PowerPlan::Balanced);
        Self {
            keep_awake: false,
            keep_awake_until: None,
            airplane_on: false,
            hotspot_on: false,
            projection_idx: initial_proj,
            screen_timeout_idx: 0,
            power_plan: initial_plan,
            brightness: bri,
            brightness_supported: bri_ok,
            async_info,
            last_async_poll: Instant::now(),
        }
    }
}

const PROJECTION_LABELS: [&str; 4] = ["仅电脑", "复制", "扩展", "仅第二屏"];
const SCREEN_TIMEOUT_LABELS: [&str; 4] = ["从不", "5 分钟", "15 分钟", "30 分钟"];

impl SystemControls {
    pub fn snapshot(
        &mut self,
        volume_percent: u8,
        volume_muted: bool,
        mic_muted: bool,
        mic_available: bool,
        audio_output: &str,
    ) -> ControlSnapshot {
        if self.last_async_poll.elapsed() >= Duration::from_secs(12) {
            self.last_async_poll = Instant::now();
            spawn_device_poll(Arc::clone(&self.async_info));
            if let Some(plan) = read_active_power_plan() {
                self.power_plan = plan;
            }
        }

        // Auto-expire timed keep-awake when deadline passes
        let mut keep_awake_remaining_min = None;
        if self.keep_awake {
            if let Some(until) = self.keep_awake_until {
                let now = Instant::now();
                if now >= until {
                    self.keep_awake = false;
                    self.keep_awake_until = None;
                    unsafe {
                        let _ = SetThreadExecutionState(ES_CONTINUOUS);
                    }
                } else {
                    let rem_secs = until.duration_since(now).as_secs();
                    keep_awake_remaining_min = Some(((rem_secs + 59) / 60).max(1) as u32);
                }
            }
        }

        let mut batteries = Vec::new();
        unsafe {
            let mut st = SYSTEM_POWER_STATUS::default();
            if GetSystemPowerStatus(&mut st).is_ok() && st.BatteryLifePercent <= 100 {
                batteries.push(DeviceBattery {
                    name: "本机电池".to_string(),
                    percent: st.BatteryLifePercent,
                    charging: st.ACLineStatus == 1,
                    kind_label: if st.ACLineStatus == 1 {
                        "充电中".to_string()
                    } else {
                        "电池".to_string()
                    },
                });
            }
        }

        let info = self
            .async_info
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let bt_connected_count = info.bt_batteries.len();
        for bt in info.bt_batteries {
            if batteries.len() < 4 {
                batteries.push(bt);
            }
        }

        ControlSnapshot {
            volume_percent,
            volume_muted,
            brightness_percent: self.brightness,
            brightness_supported: self.brightness_supported,
            dark_mode_on: read_windows_dark_mode(),
            keep_awake: self.keep_awake,
            keep_awake_remaining_min,
            airplane_on: self.airplane_on,
            hotspot_on: self.hotspot_on,
            projection_label: PROJECTION_LABELS[self.projection_idx].to_string(),
            screen_timeout_label: SCREEN_TIMEOUT_LABELS[self.screen_timeout_idx].to_string(),
            mic_muted,
            mic_available,
            wifi_label: if !info.wifi_name.is_empty() {
                info.wifi_name
            } else {
                "网络设置".to_string()
            },
            wifi_connected: info.wifi_connected,
            bluetooth_on: true,
            bt_connected_count,
            power_plan: self.power_plan,
            audio_output: audio_output.to_string(),
            batteries,
        }
    }

    pub fn set_power_plan(&mut self, plan: PowerPlan) {
        self.power_plan = plan;
        let guid = match plan {
            PowerPlan::Saver => "a1841308-3541-4fab-bc81-f71556f20b4a",
            PowerPlan::Balanced => "381b4222-f694-41f0-9685-ff5bb260df2e",
            PowerPlan::Performance => "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c",
            PowerPlan::Ultimate => "e9a42b02-d5df-448d-aa00-03f14749eb61",
        };
        let _ = Command::new("powercfg").args(["/setactive", guid]).spawn();
    }

    pub fn toggle_airplane(&mut self) {
        Self::open_uri("ms-settings:network-airplanemode");
    }

    pub fn toggle_hotspot(&mut self) {
        Self::open_uri("ms-settings:network-mobilehotspot");
    }

    pub fn cycle_projection(&mut self) {
        self.projection_idx = (self.projection_idx + 1) % PROJECTION_LABELS.len();
        let arg = match self.projection_idx {
            0 => "/internal",
            1 => "/clone",
            2 => "/extend",
            _ => "/external",
        };
        let _ = Command::new("DisplaySwitch.exe").arg(arg).spawn();
    }

    pub fn cycle_screen_timeout(&mut self) {
        self.screen_timeout_idx = (self.screen_timeout_idx + 1) % SCREEN_TIMEOUT_LABELS.len();
        let mins = match self.screen_timeout_idx {
            0 => "0",
            1 => "5",
            2 => "15",
            _ => "30",
        };
        let _ = Command::new("powercfg")
            .args(["/change", "monitor-timeout-ac", mins])
            .spawn();
    }

    pub fn toggle_dark_mode(&self) -> bool {
        let now_dark = read_windows_dark_mode();
        let next_light: u32 = if now_dark { 1 } else { 0 };
        unsafe {
            let mut hkey = Default::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, PERSONALIZE_KEY, 0, KEY_WRITE, &mut hkey).is_ok() {
                let bytes = next_light.to_le_bytes();
                let _ = RegSetValueExW(hkey, w!("AppsUseLightTheme"), 0, REG_DWORD, Some(&bytes));
                let _ =
                    RegSetValueExW(hkey, w!("SystemUsesLightTheme"), 0, REG_DWORD, Some(&bytes));
                let _ = RegCloseKey(hkey);
            }
        }
        !now_dark
    }

    pub fn toggle_keep_awake(&mut self) -> bool {
        self.toggle_keep_awake_for(0)
    }

    pub fn toggle_keep_awake_for(&mut self, minutes: u32) -> bool {
        self.keep_awake = !self.keep_awake;
        self.keep_awake_until = if self.keep_awake && minutes > 0 {
            Some(Instant::now() + Duration::from_secs(minutes as u64 * 60))
        } else {
            None
        };
        unsafe {
            if self.keep_awake {
                let _ = SetThreadExecutionState(
                    ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED,
                );
            } else {
                let _ = SetThreadExecutionState(ES_CONTINUOUS);
            }
        }
        self.keep_awake
    }

    pub fn set_brightness(&mut self, percent: u8) {
        self.brightness = percent.min(100);
        let pct = self.brightness;
        std::thread::spawn(move || {
            if !write_ddc_brightness(pct) {
                let cmd = format!(
                    "(Get-WmiObject -Namespace root/WMI -Class WmiMonitorBrightnessMethods).WmiSetBrightness(1,{pct})"
                );
                let _ = Command::new("powershell")
                    .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &cmd])
                    .spawn();
            }
        });
    }

    pub fn cycle_power_plan(&mut self) -> PowerPlan {
        let next = match self.power_plan {
            PowerPlan::Saver => PowerPlan::Balanced,
            PowerPlan::Balanced => PowerPlan::Performance,
            PowerPlan::Performance => PowerPlan::Ultimate,
            PowerPlan::Ultimate => PowerPlan::Saver,
        };
        self.set_power_plan(next);
        next
    }

    pub fn open_uri(uri: &str) {
        let mut wide: Vec<u16> = uri.encode_utf16().collect();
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

    pub fn is_autostart_enabled() -> bool {
        unsafe {
            let mut hkey = Default::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, 0, KEY_READ, &mut hkey).is_err() {
                return false;
            }
            let exists = RegQueryValueExW(hkey, w!("Glint"), None, None, None, None).is_ok();
            let _ = RegCloseKey(hkey);
            exists
        }
    }

    pub fn set_autostart(enabled: bool) {
        unsafe {
            let mut hkey = Default::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, 0, KEY_WRITE, &mut hkey).is_err() {
                return;
            }
            if enabled {
                if let Ok(exe) = std::env::current_exe() {
                    let quoted = format!("\"{}\"", exe.display());
                    let mut wide: Vec<u16> = quoted.encode_utf16().collect();
                    wide.push(0);
                    let bytes =
                        std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                    let _ = RegSetValueExW(hkey, w!("Glint"), 0, REG_SZ, Some(bytes));
                }
            } else {
                let _ = RegDeleteValueW(hkey, w!("Glint"));
            }
            let _ = RegCloseKey(hkey);
        }
    }
}

fn spawn_device_poll(slot: Arc<Mutex<AsyncDeviceInfo>>) {
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let (wifi_name, wifi_connected) = read_wifi_profile();
        let bt_batteries = read_bluetooth_batteries();
        if let Ok(mut g) = slot.lock() {
            g.wifi_name = wifi_name;
            g.wifi_connected = wifi_connected;
            g.bt_batteries = bt_batteries;
        }
        unsafe {
            CoUninitialize();
        }
    });
}

fn read_wifi_profile() -> (String, bool) {
    if let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() {
        if let Ok(name) = profile.ProfileName() {
            let s = name.to_string();
            if !s.is_empty() {
                return (s.chars().take(12).collect(), true);
            }
        }
        return ("已联网".to_string(), true);
    }
    ("未连接".to_string(), false)
}

/// Queries live connected Windows Bluetooth PnP device nodes for `DEVPKEY_Bluetooth_Battery`
/// (`{104EA319-6EE2-4701-BD47-8DDBF425BBE5}, pid 2`) directly via Win32 SetupAPI (<1 ms, zero WinRT overhead).
fn read_bluetooth_batteries() -> Vec<DeviceBattery> {
    const DEVPKEY_BLUETOOTH_BATTERY: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
        pid: 2,
    };

    let mut out = Vec::new();
    for enumerator in [w!("BTHENUM"), w!("BTHLE"), w!("BTHLEDevice")] {
        unsafe {
            let Ok(hdev) = SetupDiGetClassDevsW(
                None,
                enumerator,
                HWND::default(),
                DIGCF_ALLCLASSES | DIGCF_PRESENT,
            ) else {
                continue;
            };
            let mut idx = 0u32;
            loop {
                let mut dev_info = SP_DEVINFO_DATA {
                    cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
                    ..Default::default()
                };
                if SetupDiEnumDeviceInfo(hdev, idx, &mut dev_info).is_err() {
                    break;
                }
                idx += 1;

                let mut prop_type = DEVPROPTYPE::default();
                let mut bat_buf = [0u8; 4];
                let mut req = 0u32;
                if SetupDiGetDevicePropertyW(
                    hdev,
                    &dev_info,
                    &DEVPKEY_BLUETOOTH_BATTERY,
                    &mut prop_type,
                    Some(&mut bat_buf),
                    Some(&mut req),
                    0,
                )
                .is_err()
                {
                    continue;
                }
                let pct = bat_buf[0];
                if pct > 100 {
                    continue;
                }

                let mut name_buf = [0u8; 256];
                let mut name_req = 0u32;
                let mut name_type = DEVPROPTYPE::default();
                let name = if SetupDiGetDevicePropertyW(
                    hdev,
                    &dev_info,
                    &DEVPKEY_Device_FriendlyName,
                    &mut name_type,
                    Some(&mut name_buf),
                    Some(&mut name_req),
                    0,
                )
                .is_ok()
                    && name_req >= 2
                {
                    let u16_len = (name_req as usize / 2).min(name_buf.len() / 2);
                    let wide =
                        std::slice::from_raw_parts(name_buf.as_ptr() as *const u16, u16_len);
                    let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
                    String::from_utf16_lossy(&wide[..end]).trim().to_string()
                } else {
                    "蓝牙设备".to_string()
                };
                let short: String = name.chars().take(14).collect();
                if !out.iter().any(|b: &DeviceBattery| b.name == short) {
                    out.push(DeviceBattery {
                        name: short,
                        percent: pct,
                        charging: false,
                        kind_label: "蓝牙".to_string(),
                    });
                }
            }
            let _ = SetupDiDestroyDeviceInfoList(hdev);
        }
    }
    out
}

fn read_ddc_brightness() -> Option<(u8, bool)> {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            return None;
        }
        let mut mons = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut mons).is_err() {
            return None;
        }
        let (mut min, mut cur, mut max) = (0u32, 0u32, 100u32);
        let ok = GetMonitorBrightness(mons[0].hPhysicalMonitor, &mut min, &mut cur, &mut max) != 0;
        let _ = DestroyPhysicalMonitors(&mons);
        if ok && max > min {
            let pct = ((cur.saturating_sub(min)) as f32 / (max - min) as f32 * 100.0)
                .round()
                .clamp(0.0, 100.0) as u8;
            Some((pct, true))
        } else {
            None
        }
    }
}

fn write_ddc_brightness(percent: u8) -> bool {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            return false;
        }
        let mut mons = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut mons).is_err() {
            return false;
        }
        let (mut min, mut cur, mut max) = (0u32, 0u32, 100u32);
        let mut ok = false;
        if GetMonitorBrightness(mons[0].hPhysicalMonitor, &mut min, &mut cur, &mut max) != 0
            && max > min
        {
            let target = min + ((max - min) as f32 * (percent.min(100) as f32 / 100.0)).round() as u32;
            ok = SetMonitorBrightness(mons[0].hPhysicalMonitor, target) != 0;
        }
        let _ = DestroyPhysicalMonitors(&mons);
        ok
    }
}

fn read_windows_dark_mode() -> bool {
    unsafe {
        let mut hkey = Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PERSONALIZE_KEY, 0, KEY_READ, &mut hkey).is_err() {
            return true;
        }
        let mut val: u32 = 0;
        let mut size: u32 = 4;
        let ok = RegQueryValueExW(
            hkey,
            w!("AppsUseLightTheme"),
            None,
            None,
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok { val == 0 } else { true }
    }
}

fn read_active_power_plan() -> Option<PowerPlan> {
    const GUID_SAVER: GUID = GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a);
    const GUID_BALANCED: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);
    const GUID_PERF: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);
    const GUID_ULTIMATE: GUID = GUID::from_u128(0xe9a42b02_d5df_448d_aa00_03f14749eb61);

    unsafe {
        let mut active_ptr: *mut GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut active_ptr).is_err() || active_ptr.is_null() {
            return None;
        }
        let g = *active_ptr;
        let _ = LocalFree(HLOCAL(active_ptr as *mut std::ffi::c_void));
        if g == GUID_SAVER {
            Some(PowerPlan::Saver)
        } else if g == GUID_PERF {
            Some(PowerPlan::Performance)
        } else if g == GUID_ULTIMATE {
            Some(PowerPlan::Ultimate)
        } else if g == GUID_BALANCED {
            Some(PowerPlan::Balanced)
        } else {
            Some(PowerPlan::Balanced)
        }
    }
}

/// Finds and focuses the best-matching IDE / terminal window for a running Agent session.
pub fn activate_agent_window(provider: AgentProvider, directory: &str) -> bool {
    struct SearchCtx {
        needles: Vec<String>,
        best_hwnd: HWND,
        best_score: i32,
    }

    let mut needles = Vec::new();
    let dir_clean = directory.trim().to_ascii_lowercase();
    if !dir_clean.is_empty() && dir_clean != "antigravity" {
        // Claude project dir names often look like "D--PRJ-Glint" -> extract tail token
        if let Some(last) = dir_clean.rsplit(['-', '\\', '/']).find(|s| s.len() >= 2) {
            needles.push(last.to_string());
        }
    }
    match provider {
        AgentProvider::Antigravity => {
            needles.push("antigravity".to_string());
            needles.push("agy".to_string());
        }
        AgentProvider::Claude => {
            needles.push("claude".to_string());
            needles.push("windows terminal".to_string());
            needles.push("powershell".to_string());
            needles.push("visual studio code".to_string());
            needles.push("cursor".to_string());
        }
        AgentProvider::Codex => {
            needles.push("codex".to_string());
            needles.push("windows terminal".to_string());
            needles.push("powershell".to_string());
            needles.push("visual studio code".to_string());
        }
        AgentProvider::Dsh => {
            needles.push("deepseek".to_string());
            needles.push("windows terminal".to_string());
        }
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let mut buf = [0u16; 256];
            let len = GetWindowTextW(hwnd, &mut buf);
            if len <= 0 {
                return BOOL(1);
            }
            let title = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
            if title == "glint" || title.starts_with("glint ") {
                return BOOL(1);
            }
            let ctx = &mut *(lparam.0 as *mut SearchCtx);
            let mut score = 0i32;
            for (i, needle) in ctx.needles.iter().enumerate() {
                if title.contains(needle) {
                    score += if i == 0 { 10 } else { 5 - (i as i32).min(4) };
                }
            }
            if score > ctx.best_score {
                ctx.best_score = score;
                ctx.best_hwnd = hwnd;
            }
            BOOL(1)
        }
    }

    let mut ctx = SearchCtx {
        needles,
        best_hwnd: HWND::default(),
        best_score: 0,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut SearchCtx as isize));
        if !ctx.best_hwnd.0.is_null() {
            if IsIconic(ctx.best_hwnd).as_bool() {
                let _ = ShowWindow(ctx.best_hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(ctx.best_hwnd);
            return true;
        }
    }
    false
}
