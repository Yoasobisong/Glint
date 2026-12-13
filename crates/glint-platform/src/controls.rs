use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use glint_core::{
    AgentProvider, ControlSnapshot, ControlSwitchState, DeviceBattery, DevicePref, PowerPlan, screen_timeout_label,
};
use windows::Devices::Bluetooth::{
    BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice,
};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Networking::Connectivity::NetworkInformation;
use windows::Win32::Devices::Bluetooth::{
    BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS, BluetoothFindDeviceClose,
    BluetoothFindFirstDevice, BluetoothFindNextDevice,
};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_ALLCLASSES, DIGCF_PRESENT, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDeviceInstanceIdW,
    SetupDiGetDevicePropertyW,
};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
};
use windows::Win32::Devices::Properties::{DEVPROPKEY, DEVPROPTYPE};
use windows::Win32::Foundation::{BOOL, HLOCAL, HWND, LPARAM, LocalFree, POINT};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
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
    EnumWindows, GetSystemMetrics, GetWindowTextW, HWND_BROADCAST, IsIconic, IsWindowVisible,
    SM_CMONITORS, SMTO_ABORTIFHUNG, SW_RESTORE, SW_SHOWNORMAL, SendMessageTimeoutW,
    SetForegroundWindow, ShowWindow, WM_SETTINGCHANGE,
};
use windows::core::{GUID, PCWSTR, s, w};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[path = "controls/radios.rs"]
mod radios;
#[path = "controls/brightness.rs"]
mod brightness;
#[path = "controls/bluetooth.rs"]
mod bluetooth;
const GUID_VIDEO_SUBGROUP: GUID = GUID::from_u128(0x7516b95f_f776_4464_8c53_06167f40cc99);
const GUID_VIDEO_IDLE: GUID = GUID::from_u128(0x3c0bc021_c8a8_4e07_a973_6b14cbcb2b7e);
const GUID_PLAN_SAVER: GUID = GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a);
const GUID_PLAN_BALANCED: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);
const GUID_PLAN_PERF: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);
const GUID_PLAN_ULTIMATE: GUID = GUID::from_u128(0xe9a42b02_d5df_448d_aa00_03f14749eb61);
const GUID_OVERLAY_SAVER: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
const GUID_OVERLAY_BALANCED: GUID = GUID::from_u128(0x00000000_0000_0000_0000_000000000000);
const GUID_OVERLAY_PERF: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);

#[link(name = "powrprof")]
unsafe extern "system" {
    fn PowerEnumerate(
        root: *const std::ffi::c_void,
        scheme: *const GUID,
        subgroup: *const GUID,
        access_flags: u32,
        index: u32,
        buffer: *mut u8,
        buffer_size: *mut u32,
    ) -> u32;
    fn PowerReadFriendlyName(
        root: *const std::ffi::c_void,
        scheme: *const GUID,
        subgroup: *const GUID,
        setting: *const GUID,
        buffer: *mut u8,
        buffer_size: *mut u32,
    ) -> u32;
    fn PowerSetActiveScheme(root: *const std::ffi::c_void, scheme: *const GUID) -> u32;
    fn PowerDuplicateScheme(
        root: *const std::ffi::c_void,
        src_scheme: *const GUID,
        dst_scheme: *mut *mut GUID,
    ) -> u32;
    fn PowerReadACValueIndex(
        root: *const std::ffi::c_void,
        scheme: *const GUID,
        subgroup: *const GUID,
        setting: *const GUID,
        value: *mut u32,
    ) -> u32;
    fn PowerReadDCValueIndex(
        root: *const std::ffi::c_void,
        scheme: *const GUID,
        subgroup: *const GUID,
        setting: *const GUID,
        value: *mut u32,
    ) -> u32;
    fn PowerWriteACValueIndex(
        root: *const std::ffi::c_void,
        scheme: *const GUID,
        subgroup: *const GUID,
        setting: *const GUID,
        value: u32,
    ) -> u32;
    fn PowerWriteDCValueIndex(
        root: *const std::ffi::c_void,
        scheme: *const GUID,
        subgroup: *const GUID,
        setting: *const GUID,
        value: u32,
    ) -> u32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDisplayConfigBufferSizes(flags: u32, paths: *mut u32, modes: *mut u32) -> i32;
    fn QueryDisplayConfig(
        flags: u32,
        paths: *mut u32,
        path_array: *mut u8,
        modes: *mut u32,
        mode_array: *mut u8,
        topology: *mut u32,
    ) -> i32;
    fn SetDisplayConfig(
        paths: u32,
        path_array: *const u8,
        modes: u32,
        mode_array: *const u8,
        flags: u32,
    ) -> i32;
}

const PERSONALIZE_KEY: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

#[derive(Default, Clone)]
struct AsyncDeviceInfo {
    polling: bool,
    switching: bool,
    revision: u64,
    error: Option<String>,
    wifi_state: ControlSwitchState,
    bluetooth_state: ControlSwitchState,
    airplane_state: ControlSwitchState,
    hotspot_state: ControlSwitchState,
    wifi_name: String,
    wifi_connected: bool,
    disabled_names: Vec<String>,
}

pub struct SystemControls {
    keep_awake: bool,
    keep_awake_until: Option<Instant>,
    projection_idx: usize,
    screen_timeout_seconds: Option<u32>,
    power_plan: PowerPlan,
    brightness: brightness::Brightness,
    bluetooth: bluetooth::BluetoothMonitor,
    last_bluetooth_revision: u64,
    hidpp: crate::hid_batteries::HidppMonitor,
    last_hidpp_revision: u64,
    async_info: Arc<Mutex<AsyncDeviceInfo>>,
    device_worker: DeviceWorker,
    last_async_poll: Instant,
}

impl Default for SystemControls {
    fn default() -> Self {
        Self::with_device_prefs(&[])
    }
}

impl SystemControls {
    pub fn with_device_prefs(prefs: &[DevicePref]) -> Self {
        let async_info = Arc::new(Mutex::new(AsyncDeviceInfo {
            disabled_names: prefs.iter().filter(|p| !p.read_enabled).map(|p| p.name.to_lowercase()).collect(),
            ..Default::default()
        }));
        let device_worker = DeviceWorker::new(Arc::clone(&async_info));
        device_worker.request_poll();
        let monitors = unsafe { GetSystemMetrics(SM_CMONITORS) };
        let initial_proj = read_projection_idx().unwrap_or(if monitors >= 2 { 2 } else { 0 });
        let initial_plan = read_active_power_plan().unwrap_or(PowerPlan::Balanced);
        let initial_timeout = read_screen_timeout_seconds();
        Self {
            keep_awake: false,
            keep_awake_until: None,
            projection_idx: initial_proj,
            screen_timeout_seconds: initial_timeout,
            power_plan: initial_plan,
            brightness: brightness::Brightness::new(),
            bluetooth: bluetooth::BluetoothMonitor::new(),
            last_bluetooth_revision: u64::MAX,
            hidpp: crate::hid_batteries::HidppMonitor::new(),
            last_hidpp_revision: u64::MAX,
            async_info,
            device_worker,
            last_async_poll: Instant::now(),
        }
    }

    pub fn set_device_prefs(&mut self, prefs: &[DevicePref]) {
        let disabled: Vec<_> = prefs.iter().filter(|p| !p.read_enabled).map(|p| p.name.to_lowercase()).collect();
        let mut changed = false;
        if let Ok(mut info) = self.async_info.lock() && info.disabled_names != disabled {
            info.disabled_names = disabled;
            changed = true;
        }
        if changed {
            self.last_async_poll = Instant::now();
            self.device_worker.request_poll();
            self.hidpp.trigger_refresh();
        }
    }

    /// Cheap revision probe; Bluetooth and 2.4G HID++ connection updates are consumed immediately.
    pub fn bluetooth_changed(&mut self) -> bool {
        let bt_rev = self.bluetooth.revision();
        let hid_rev = self.hidpp.revision();
        let mut changed = false;
        if bt_rev != self.last_bluetooth_revision {
            self.last_bluetooth_revision = bt_rev;
            changed = true;
        }
        if hid_rev != self.last_hidpp_revision {
            self.last_hidpp_revision = hid_rev;
            changed = true;
        }
        changed
    }

    pub fn trigger_async_refresh(&mut self) {
        if self.last_async_poll.elapsed() >= Duration::from_secs(2) {
            self.last_async_poll = Instant::now();
            self.device_worker.request_poll();
            self.hidpp.trigger_refresh();
        }
    }
}

const PROJECTION_LABELS: [&str; 4] = ["仅电脑", "复制", "扩展", "仅第二屏"];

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
            self.device_worker.request_poll();
            if let Some(plan) = read_active_power_plan() {
                self.power_plan = plan;
            }
            if let Some(secs) = read_screen_timeout_seconds() {
                self.screen_timeout_seconds = Some(secs);
            }
            if let Some(proj) = read_projection_idx() {
                self.projection_idx = proj;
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

        let info = self.async_info.try_lock().map(|g| g.clone()).unwrap_or_default();
        let brightness = self.brightness.snapshot();
        let mut batteries = Vec::new();
        unsafe {
            let mut st = SYSTEM_POWER_STATUS::default();
            if !info.disabled_names.iter().any(|n| n == "本机电池") && GetSystemPowerStatus(&mut st).is_ok() && st.BatteryLifePercent <= 100 {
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

        let bluetooth = self.bluetooth.snapshot();
        let bt_connected_count = bluetooth.devices.len();
        let hidpp = self.hidpp.snapshot(&info.disabled_names);
        for (_, dev) in &hidpp.devices {
            batteries.push(dev.clone());
        }

        for (_, dev) in &bluetooth.devices {
            if !info.disabled_names.iter().any(|n| n.eq_ignore_ascii_case(&dev.name)) {
                // The live Bluetooth reading wins when HID++ also reports it.
                batteries.retain(|b| !b.name.eq_ignore_ascii_case(&dev.name));
                batteries.push(dev.clone());
            }
        }

        ControlSnapshot {
            volume_percent,
            volume_muted,
            brightness_percent: brightness.percent,
            brightness_supported: brightness.supported,
            brightness_reading: brightness.reading,
            brightness_updating: brightness.updating,
            dark_mode_on: read_windows_dark_mode(),
            keep_awake: self.keep_awake,
            keep_awake_remaining_min,
            airplane_on: info.airplane_state.is_on(),
            hotspot_on: info.hotspot_state.is_on(),
            airplane_state: info.airplane_state,
            hotspot_state: info.hotspot_state,
            projection_label: PROJECTION_LABELS[self.projection_idx].to_string(),
            screen_timeout_label: self
                .screen_timeout_seconds
                .map(screen_timeout_label)
                .unwrap_or_else(|| "从不".to_string()),
            screen_timeout_seconds: self.screen_timeout_seconds,
            mic_muted,
            mic_available,
            wifi_label: if !info.wifi_name.is_empty() {
                info.wifi_name
            } else {
                "网络设置".to_string()
            },
            wifi_connected: info.wifi_connected,
            wifi_state: info.wifi_state,
            bluetooth_on: info.bluetooth_state.is_on(),
            bluetooth_state: info.bluetooth_state,
            bt_connected_count,
            bluetooth_devices_ready: bluetooth.ready,
            bluetooth_devices: bluetooth.devices,
            wireless_devices_ready: hidpp.ready,
            wireless_devices: hidpp.devices,
            power_plan: self.power_plan,
            audio_output: audio_output.to_string(),
            batteries,
        }
    }

    /// Switches Windows power scheme directly via `powrprof.dll` (zero subprocesses, zero terminal flash).
    pub fn set_power_plan(&mut self, plan: PowerPlan) {
        if apply_power_plan_native(plan) {
            self.power_plan = read_active_power_plan().unwrap_or(plan);
        } else {
            self.power_plan = read_active_power_plan().unwrap_or(self.power_plan);
        }
        if let Some(secs) = read_screen_timeout_seconds() {
            self.screen_timeout_seconds = Some(secs);
        }
    }

    pub fn toggle_airplane(&mut self) {
        self.toggle_wireless(true);
    }

    pub fn toggle_hotspot(&mut self) {
        self.toggle_wireless(false);
    }

    fn toggle_wireless(&mut self, airplane: bool) {
        let slot = self.async_info.clone();
        let target = {
            let Ok(mut info) = slot.lock() else { return; };
            if info.switching { return; }
            let state = if airplane { info.airplane_state } else { info.hotspot_state };
            if matches!(state, ControlSwitchState::Unknown | ControlSwitchState::Unsupported) {
                info.error = Some(format!("{}：{}", if airplane { "飞行模式" } else { "移动热点" },state.label())); return;
            }
            info.switching = true; info.revision += 1; !state.is_on()
        };
        if !self.device_worker.request_switch(airplane, target) {
            if let Ok(mut info) = slot.lock() {
                info.switching = false;
                info.error = Some("无法启动无线切换任务".into());
            }
        }
    }
    pub fn take_error(&self)->Option<String> {
        self.brightness.take_error().or_else(|| self.async_info.try_lock().ok()?.error.take())
    }

    /// Cycles Windows display projection topology directly via Win32 `SetDisplayConfig` (zero subprocesses).
    pub fn cycle_projection(&mut self) {
        let next = (self.projection_idx + 1) % PROJECTION_LABELS.len();
        let topology = match next {
            0 => 1u32, // SDC_TOPOLOGY_INTERNAL
            1 => 2u32, // SDC_TOPOLOGY_CLONE
            2 => 4u32, // SDC_TOPOLOGY_EXTEND
            _ => 8u32, // SDC_TOPOLOGY_EXTERNAL
        };
        let status = unsafe { SetDisplayConfig(0, std::ptr::null(), 0, std::ptr::null(), 0x80 | topology) };
        if status == 0 {
            self.projection_idx = next;
        } else if let Some(cur) = read_projection_idx() {
            self.projection_idx = cur;
        }
    }

    pub fn screen_timeout_seconds(&mut self) -> Option<u32> {
        if let Some(s) = read_screen_timeout_seconds() {
            self.screen_timeout_seconds = Some(s);
        }
        self.screen_timeout_seconds
    }

    /// Writes display-idle timeout (`GUID_VIDEO_SUBGROUP / VIDEOIDLE`) directly via `powrprof.dll`.
    pub fn set_screen_timeout_seconds(&mut self, seconds: u32) -> bool {
        let ok = write_screen_timeout_seconds(seconds);
        if ok {
            self.screen_timeout_seconds = read_screen_timeout_seconds().or(Some(seconds));
        }
        ok
    }

    pub fn cycle_screen_timeout(&mut self) {
        let cur = self.screen_timeout_seconds().unwrap_or(0);
        let next = match cur {
            0 => 300,
            300 => 900,
            900 => 1800,
            _ => 0,
        };
        self.set_screen_timeout_seconds(next);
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
                let mut res = 0usize;
                let _ = SendMessageTimeoutW(
                    HWND_BROADCAST,
                    WM_SETTINGCHANGE,
                    windows::Win32::Foundation::WPARAM(0),
                    LPARAM(w!("ImmersiveColorSet").0 as isize),
                    SMTO_ABORTIFHUNG,
                    200,
                    Some(&mut res),
                );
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
        self.brightness.request(percent);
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

    pub fn set_autostart(enabled: bool) -> Result<(),String> {
        unsafe {
            let mut hkey = Default::default();
            let opened=RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, 0, KEY_WRITE, &mut hkey);
            if !enabled && opened==windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {return Ok(());}
            opened.ok().map_err(|e|e.to_string())?;
            let result=(|| -> windows::core::Result<()> {
            if enabled {
                let exe=std::env::current_exe().map_err(|_|windows::core::Error::from_win32())?;
                let quoted = format!("\"{}\"", exe.display());
                let mut wide: Vec<u16> = quoted.encode_utf16().collect();
                wide.push(0);
                let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                RegSetValueExW(hkey, w!("Glint"), 0, REG_SZ, Some(bytes)).ok()?;
            } else {
                let deleted=RegDeleteValueW(hkey,w!("Glint"));
                if deleted!=windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {deleted.ok()?;}
            }
            Ok(())})();
            let _ = RegCloseKey(hkey);
            result.map_err(|e|e.to_string())
        }
    }
}

#[derive(Default)]
struct DeviceWork {
    poll_requested: bool,
    switch_request: Option<(bool, bool)>,
    alive: bool,
    stop: bool,
}

/// One persistent WinRT MTA worker owns periodic radio/Wi-Fi/HID polling and wireless switches,
/// eliminating periodic OS thread creation and repeated `RoInitialize`/`RoUninitialize` churn.
struct DeviceWorker {
    work: Arc<(Mutex<DeviceWork>, Condvar)>,
}

impl DeviceWorker {
    fn new(slot: Arc<Mutex<AsyncDeviceInfo>>) -> Self {
        Self::with_runners(
            slot,
            true,
            |slot| {
                let revision = match slot.lock() {
                    Ok(mut info) => {
                        if info.switching {
                            return;
                        }
                        info.polling = true;
                        info.revision
                    }
                    Err(_) => return,
                };
                let (wifi_name, wifi_connected) = read_wifi_profile();
                let (wifi_state, bluetooth_state, airplane_state, hotspot_state) = radios::states();
                if let Ok(mut g) = slot.lock() {
                    // A switching worker publishes its own post-write state. Never
                    // overwrite it with a poll begun before the user clicked.
                    if !g.switching && g.revision == revision {
                        g.wifi_state = wifi_state;
                        g.bluetooth_state = bluetooth_state;
                        g.airplane_state = airplane_state;
                        g.hotspot_state = hotspot_state;
                        g.wifi_name = wifi_name;
                        g.wifi_connected = wifi_connected;
                    }
                    g.polling = false;
                }
            },
            |slot, airplane, target| {
                let result = if airplane {
                    radios::set_airplane(target)
                } else {
                    radios::set_hotspot(target)
                };
                let (wifi, bt, flight, hotspot) = radios::states();
                let (wifi_name, wifi_connected) = read_wifi_profile();
                if let Ok(mut info) = slot.lock() {
                    info.wifi_state = wifi;
                    info.bluetooth_state = bt;
                    info.airplane_state = flight;
                    info.hotspot_state = hotspot;
                    info.wifi_name = wifi_name;
                    info.wifi_connected = wifi_connected;
                    info.switching = false;
                    info.error = result.err();
                }
            },
        )
    }

    fn with_runners(
        slot: Arc<Mutex<AsyncDeviceInfo>>,
        init_winrt: bool,
        run_poll: impl Fn(&Arc<Mutex<AsyncDeviceInfo>>) + Send + 'static,
        run_switch: impl Fn(&Arc<Mutex<AsyncDeviceInfo>>, bool, bool) + Send + 'static,
    ) -> Self {
        let work = Arc::new((
            Mutex::new(DeviceWork {
                alive: true,
                ..Default::default()
            }),
            Condvar::new(),
        ));
        let shared = Arc::clone(&work);
        let task = std::thread::Builder::new()
            .name("Glint device states".into())
            .spawn(move || {
                let initialized = init_winrt
                    && unsafe {
                        windows::Win32::System::WinRT::RoInitialize(
                            windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
                        )
                    }
                    .is_ok();
                struct WinRt(bool);
                impl Drop for WinRt {
                    fn drop(&mut self) {
                        if self.0 {
                            unsafe {
                                windows::Win32::System::WinRT::RoUninitialize();
                            }
                        }
                    }
                }
                let _winrt = WinRt(initialized);
                loop {
                    let action = {
                        let (lock, cv) = &*shared;
                        let Ok(guard) = lock.lock() else {
                            return;
                        };
                        let Ok(mut state) = cv.wait_while(guard, |s| {
                            !s.stop && s.switch_request.is_none() && !s.poll_requested
                        }) else {
                            return;
                        };
                        if state.stop {
                            return;
                        }
                        if let Some((airplane, target)) = state.switch_request.take() {
                            state.poll_requested = false;
                            Some(Some((airplane, target)))
                        } else if state.poll_requested {
                            state.poll_requested = false;
                            Some(None)
                        } else {
                            None
                        }
                    };
                    match action {
                        Some(Some((airplane, target))) => run_switch(&slot, airplane, target),
                        Some(None) => run_poll(&slot),
                        None => {}
                    }
                }
            });
        if task.is_err() {
            if let Ok(mut state) = work.0.lock() {
                state.alive = false;
                state.stop = true;
            }
        }
        Self { work }
    }

    fn request_poll(&self) {
        if let Ok(mut state) = self.work.0.lock() {
            if !state.alive || state.stop {
                return;
            }
            state.poll_requested = true;
            self.work.1.notify_one();
        }
    }

    fn request_switch(&self, airplane: bool, target: bool) -> bool {
        if let Ok(mut state) = self.work.0.lock() {
            if !state.alive || state.stop {
                return false;
            }
            state.switch_request = Some((airplane, target));
            self.work.1.notify_one();
            true
        } else {
            false
        }
    }
}

impl Drop for DeviceWorker {
    fn drop(&mut self) {
        if let Ok(mut state) = self.work.0.lock() {
            state.stop = true;
            self.work.1.notify_all();
        }
    }
}

fn read_wifi_profile() -> (String, bool) {
    if let Ok(profiles) = NetworkInformation::GetConnectionProfiles() {
        for profile in &profiles {
            if profile.IsWlanConnectionProfile().ok() != Some(true) { continue; }
            if profile.GetNetworkConnectivityLevel().is_ok_and(|l| l != windows::Networking::Connectivity::NetworkConnectivityLevel::None) {
                let name = profile.WlanConnectionProfileDetails().and_then(|d| d.GetConnectedSsid())
                    .or_else(|_| profile.ProfileName()).map(|n| n.to_string()).unwrap_or_default();
                return wifi_profile_label(true,&name).unwrap();
            }
        }
    }
    ("未连接".to_string(), false)
}
fn wifi_profile_label(wlan: bool, name: &str) -> Option<(String,bool)> {
    wlan.then(|| (if name.is_empty(){"已连接".into()}else{name.chars().take(12).collect()},true))
}

/// Extracts the last 12-hex Bluetooth MAC address from an AEP id, device address, or PnP instance ID.
pub(crate) fn extract_bt_mac(text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    let bytes = text.as_bytes();
    // 1) Colon-separated XX:XX:XX:XX:XX:XX (take the last occurrence: radio comes first, device last)
    let mut last_colon: Option<String> = None;
    if bytes.len() >= 17 {
        for i in 0..=bytes.len() - 17 {
            let s = &bytes[i..i + 17];
            let valid = s[2] == b':'
                && s[5] == b':'
                && s[8] == b':'
                && s[11] == b':'
                && s[14] == b':'
                && [0, 1, 3, 4, 6, 7, 9, 10, 12, 13, 15, 16]
                    .iter()
                    .all(|&idx| s[idx].is_ascii_hexdigit());
            let next_ok = i + 17 == bytes.len()
                || (!bytes[i + 17].is_ascii_hexdigit() && bytes[i + 17] != b':');
            if valid && next_ok {
                let mac: String = [0, 1, 3, 4, 6, 7, 9, 10, 12, 13, 15, 16]
                    .iter()
                    .map(|&idx| (s[idx] as char).to_ascii_uppercase())
                    .collect();
                if mac != "000000000000" {
                    last_colon = Some(mac);
                }
            }
        }
    }
    if last_colon.is_some() {
        return last_colon;
    }

    // 2) Standalone 12-hex run preceded by `_`, `&`, `\`, or `-` and not followed by hex.
    let mut last_run: Option<String> = None;
    if bytes.len() >= 12 {
        for i in 0..=bytes.len() - 12 {
            let prev_ok = i == 0 || matches!(bytes[i - 1], b'_' | b'&' | b'\\' | b'-');
            let next_ok = i + 12 == bytes.len() || !bytes[i + 12].is_ascii_hexdigit();
            if prev_ok
                && next_ok
                && bytes[i..i + 12].iter().all(|b| b.is_ascii_hexdigit())
            {
                let mac: String = bytes[i..i + 12]
                    .iter()
                    .map(|&b| (b as char).to_ascii_uppercase())
                    .collect();
                if mac != "000000000000" {
                    last_run = Some(mac);
                }
            }
        }
    }
    last_run
}

/// Fast kernel-table lookup of all paired Classic Bluetooth devices (`MAC -> (name, connected)`).
/// Uses `fIssueInquiry = 0` (zero radio scan, `< 1ms`) so connects/disconnects are observed
/// immediately even when WinRT `AssociationEndpoint` watchers lag by several seconds.
pub(super) fn query_classic_bluetooth_states() -> HashMap<String, (String, bool)> {
    let mut devices: HashMap<String, (String, bool)> = HashMap::new();
    unsafe {
        let params = BLUETOOTH_DEVICE_SEARCH_PARAMS {
            dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
            fReturnAuthenticated: BOOL(1),
            fReturnRemembered: BOOL(1),
            fReturnUnknown: BOOL(0),
            fReturnConnected: BOOL(1),
            fIssueInquiry: BOOL(0),
            cTimeoutMultiplier: 0,
            hRadio: Default::default(),
        };
        let mut info = BLUETOOTH_DEVICE_INFO {
            dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
            ..Default::default()
        };
        if let Ok(hfind) = BluetoothFindFirstDevice(&params, &mut info) {
            loop {
                let addr = info.Address.Anonymous.ullLong & 0xFFFF_FFFF_FFFF;
                if addr != 0 {
                    let mac = format!("{addr:012X}");
                    let nul = info
                        .szName
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(info.szName.len());
                    let name = String::from_utf16_lossy(&info.szName[..nul]).trim().to_string();
                    let is_conn = info.fConnected.as_bool();
                    if !name.is_empty() {
                        devices
                            .entry(mac)
                            .and_modify(|e| {
                                e.1 |= is_conn;
                            })
                            .or_insert((name, is_conn));
                    }
                }
                if BluetoothFindNextDevice(hfind, &mut info).is_err() {
                    break;
                }
            }
            let _ = BluetoothFindDeviceClose(hfind);
        }
    }
    devices
}

/// Collects ONLY currently connected Classic & LE Bluetooth devices as `MAC (12 uppercase hex) -> clean name`.
/// Disconnected paired devices (whose PnP nodes still retain stale `DEVPKEY_Bluetooth_Battery`) are excluded!
fn query_connected_bluetooth_devices() -> HashMap<String, String> {
    let mut connected: HashMap<String, String> = query_classic_bluetooth_states()
        .into_iter()
        .filter_map(|(mac, (name, is_conn))| is_conn.then_some((mac, name)))
        .collect();

    // Source 2: WinRT Connected Bluetooth & BLE selector (authoritative `ConnectionStatus == Connected`)
    let selectors = [
        BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(
            BluetoothConnectionStatus::Connected,
        )
        .ok(),
        BluetoothDevice::GetDeviceSelectorFromConnectionStatus(
            BluetoothConnectionStatus::Connected,
        )
        .ok(),
    ];
    for sel in selectors.into_iter().flatten() {
        let Ok(op) = DeviceInformation::FindAllAsyncAqsFilter(&sel) else {
            continue;
        };
        let Ok(list) = op.get() else {
            continue;
        };
        let count = list.Size().unwrap_or(0);
        for i in 0..count {
            let Ok(dev) = list.GetAt(i) else {
                continue;
            };
            let id_str = dev.Id().map(|s| s.to_string()).unwrap_or_default();
            let Some(mac) = extract_bt_mac(&id_str) else {
                continue;
            };
            let name = dev.Name().map(|s| s.to_string()).unwrap_or_default();
            let clean = name.trim().to_string();
            if !clean.is_empty() {
                connected.entry(mac).or_insert(clean);
            }
        }
    }

    connected
}

/// Queries live connected Windows Bluetooth PnP device nodes for `DEVPKEY_Bluetooth_Battery`
/// (`{104EA319-6EE2-4701-BD47-8DDBF425BBE5}, pid 2`), strictly filtered by real-time connected MACs
/// so disconnected paired devices never show stale cached percentages and HFP nodes get clean device names.
pub fn read_connected_bluetooth_batteries(disabled_names: &[String]) -> (usize, Vec<DeviceBattery>) {
    let connected=query_connected_bluetooth_devices();
    let levels=read_bluetooth_cached_levels(&connected);
    let count=connected.len();
    let mut devices=connected.into_iter().filter(|(_,name)|!disabled_names.iter().any(|n|n.eq_ignore_ascii_case(name)))
        .map(|(mac,name)|DeviceBattery{name,percent:levels.get(&mac).copied().unwrap_or(255),charging:false,kind_label:"蓝牙".into()}).collect::<Vec<_>>();
    devices.sort_by(|a,b|a.name.cmp(&b.name));
    (count,devices)
}
fn read_bluetooth_cached_levels(connected:&HashMap<String,String>)->HashMap<String,u8> {
    const DEVPKEY_BLUETOOTH_BATTERY: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2,
    };
    let mut out=HashMap::new();
    if connected.is_empty(){return out;}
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

                // Match this PnP battery node back to a LIVE connected Bluetooth MAC address.
                let mut id_buf = [0u16; 512];
                let mut id_req = 0u32;
                if SetupDiGetDeviceInstanceIdW(
                    hdev,
                    &dev_info,
                    Some(&mut id_buf),
                    Some(&mut id_req),
                )
                .is_err()
                {
                    continue;
                }
                let nul = id_buf.iter().position(|&c| c == 0).unwrap_or(id_buf.len());
                let inst_id = String::from_utf16_lossy(&id_buf[..nul]);
                let Some(mac) = extract_bt_mac(&inst_id) else {
                    continue;
                };
                let Some(clean_name) = connected.get(&mac) else {
                    // Device is NOT connected right now — ignore stale Windows cached battery!
                    continue;
                };
                let _=clean_name;
                out.entry(mac).or_insert(pct);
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

fn read_projection_idx() -> Option<usize> {
    unsafe {
        let mut paths = 0u32;
        let mut modes = 0u32;
        if GetDisplayConfigBufferSizes(4, &mut paths, &mut modes) != 0 {
            return None;
        }
        let mut path_buf = vec![0u8; paths.max(1) as usize * 72];
        let mut mode_buf = vec![0u8; modes.max(1) as usize * 64];
        let mut topology = 0u32;
        if QueryDisplayConfig(
            4,
            &mut paths,
            path_buf.as_mut_ptr(),
            &mut modes,
            mode_buf.as_mut_ptr(),
            &mut topology,
        ) != 0
        {
            return None;
        }
        match topology {
            1 => Some(0),
            2 => Some(1),
            4 => Some(2),
            8 => Some(3),
            _ => None,
        }
    }
}

fn is_on_battery() -> bool {
    unsafe {
        let mut st = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut st).is_ok() {
            let has_battery = st.BatteryFlag != 255 && (st.BatteryFlag & 128) == 0;
            return has_battery && st.ACLineStatus == 0;
        }
    }
    false
}

fn active_power_scheme_guid() -> Option<GUID> {
    unsafe {
        let mut active_ptr: *mut GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut active_ptr).is_err() || active_ptr.is_null() {
            return None;
        }
        let g = *active_ptr;
        let _ = LocalFree(HLOCAL(active_ptr as *mut std::ffi::c_void));
        Some(g)
    }
}

fn read_screen_timeout_seconds() -> Option<u32> {
    let scheme = active_power_scheme_guid()?;
    let battery = is_on_battery();
    let mut secs = 0u32;
    let err = unsafe {
        if battery {
            PowerReadDCValueIndex(
                std::ptr::null(),
                &scheme,
                &GUID_VIDEO_SUBGROUP,
                &GUID_VIDEO_IDLE,
                &mut secs,
            )
        } else {
            PowerReadACValueIndex(
                std::ptr::null(),
                &scheme,
                &GUID_VIDEO_SUBGROUP,
                &GUID_VIDEO_IDLE,
                &mut secs,
            )
        }
    };
    (err == 0).then_some(secs)
}

fn write_screen_timeout_seconds(seconds: u32) -> bool {
    let Some(scheme) = active_power_scheme_guid() else {
        return false;
    };
    let battery = is_on_battery();
    unsafe {
        let mut prev = 0u32;
        let read_err = if battery {
            PowerReadDCValueIndex(
                std::ptr::null(),
                &scheme,
                &GUID_VIDEO_SUBGROUP,
                &GUID_VIDEO_IDLE,
                &mut prev,
            )
        } else {
            PowerReadACValueIndex(
                std::ptr::null(),
                &scheme,
                &GUID_VIDEO_SUBGROUP,
                &GUID_VIDEO_IDLE,
                &mut prev,
            )
        };
        if read_err == 0 && prev == seconds {
            return true;
        }
        let write_err = if battery {
            PowerWriteDCValueIndex(
                std::ptr::null(),
                &scheme,
                &GUID_VIDEO_SUBGROUP,
                &GUID_VIDEO_IDLE,
                seconds,
            )
        } else {
            PowerWriteACValueIndex(
                std::ptr::null(),
                &scheme,
                &GUID_VIDEO_SUBGROUP,
                &GUID_VIDEO_IDLE,
                seconds,
            )
        };
        if write_err != 0 {
            return false;
        }
        if PowerSetActiveScheme(std::ptr::null(), &scheme) != 0 {
            if read_err == 0 {
                if battery {
                    PowerWriteDCValueIndex(
                        std::ptr::null(),
                        &scheme,
                        &GUID_VIDEO_SUBGROUP,
                        &GUID_VIDEO_IDLE,
                        prev,
                    );
                } else {
                    PowerWriteACValueIndex(
                        std::ptr::null(),
                        &scheme,
                        &GUID_VIDEO_SUBGROUP,
                        &GUID_VIDEO_IDLE,
                        prev,
                    );
                }
                PowerSetActiveScheme(std::ptr::null(), &scheme);
            }
            return false;
        }
        true
    }
}

fn read_plan_friendly_name(scheme: &GUID) -> String {
    unsafe {
        let mut size = 0u32;
        PowerReadFriendlyName(
            std::ptr::null(),
            scheme,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut size,
        );
        if size < 2 || size > 4096 {
            return String::new();
        }
        let mut buf = vec![0u8; size as usize];
        if PowerReadFriendlyName(
            std::ptr::null(),
            scheme,
            std::ptr::null(),
            std::ptr::null(),
            buf.as_mut_ptr(),
            &mut size,
        ) != 0
        {
            return String::new();
        }
        let wide: Vec<u16> = buf[..(size as usize).min(buf.len())]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
        String::from_utf16_lossy(&wide[..end]).trim().to_string()
    }
}

fn classify_power_plan(guid: GUID, name: &str) -> Option<PowerPlan> {
    if guid == GUID_PLAN_SAVER {
        return Some(PowerPlan::Saver);
    }
    if guid == GUID_PLAN_BALANCED {
        return Some(PowerPlan::Balanced);
    }
    if guid == GUID_PLAN_PERF {
        return Some(PowerPlan::Performance);
    }
    if guid == GUID_PLAN_ULTIMATE {
        return Some(PowerPlan::Ultimate);
    }
    let lower = name.to_ascii_lowercase();
    if name.contains("卓越") || lower.contains("ultimate") {
        Some(PowerPlan::Ultimate)
    } else if name.contains("高性能") || lower.contains("high performance") || lower.contains("performance") {
        Some(PowerPlan::Performance)
    } else if name.contains("节能") || lower.contains("power saver") || lower.contains("saver") {
        Some(PowerPlan::Saver)
    } else if name.contains("平衡") || lower.contains("balanced") {
        Some(PowerPlan::Balanced)
    } else {
        None
    }
}

fn enumerate_power_schemes() -> Vec<(GUID, String, Option<PowerPlan>)> {
    let mut out = Vec::new();
    for idx in 0..64u32 {
        let mut guid = GUID::zeroed();
        let mut size = std::mem::size_of::<GUID>() as u32;
        let err = unsafe {
            PowerEnumerate(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                16, // ACCESS_SCHEME
                idx,
                &mut guid as *mut GUID as *mut u8,
                &mut size,
            )
        };
        if err != 0 {
            break;
        }
        let name = read_plan_friendly_name(&guid);
        let rank = classify_power_plan(guid, &name);
        out.push((guid, name, rank));
    }
    out
}

fn read_overlay_scheme() -> Option<GUID> {
    unsafe {
        let hmod = LoadLibraryW(w!("powrprof.dll")).ok()?;
        let proc = GetProcAddress(hmod, s!("PowerGetEffectiveOverlayScheme"))?;
        let f: unsafe extern "system" fn(*mut GUID) -> u32 = std::mem::transmute(proc);
        let mut g = GUID::zeroed();
        if f(&mut g) == 0 { Some(g) } else { None }
    }
}

fn set_overlay_scheme(scheme: GUID) -> bool {
    unsafe {
        let Ok(hmod) = LoadLibraryW(w!("powrprof.dll")) else {
            return false;
        };
        let Some(proc) = GetProcAddress(hmod, s!("PowerSetActiveOverlayScheme")) else {
            return false;
        };
        let f: unsafe extern "system" fn(*const GUID) -> u32 = std::mem::transmute(proc);
        f(&scheme) == 0
    }
}

fn read_active_power_plan() -> Option<PowerPlan> {
    let schemes = enumerate_power_schemes();
    if schemes.len() <= 1
        && let Some(overlay) = read_overlay_scheme()
    {
        if overlay == GUID_OVERLAY_SAVER {
            return Some(PowerPlan::Saver);
        } else if overlay == GUID_OVERLAY_PERF {
            return Some(PowerPlan::Performance);
        } else {
            return Some(PowerPlan::Balanced);
        }
    }
    let active = active_power_scheme_guid()?;
    let name = schemes
        .iter()
        .find(|(g, _, _)| *g == active)
        .map(|(_, n, _)| n.as_str())
        .unwrap_or("");
    classify_power_plan(active, name).or(Some(PowerPlan::Balanced))
}

fn apply_power_plan_native(plan: PowerPlan) -> bool {
    let schemes = enumerate_power_schemes();
    let template = match plan {
        PowerPlan::Saver => GUID_PLAN_SAVER,
        PowerPlan::Balanced => GUID_PLAN_BALANCED,
        PowerPlan::Performance => GUID_PLAN_PERF,
        PowerPlan::Ultimate => GUID_PLAN_ULTIMATE,
    };
    if schemes.len() > 1 {
        // Prefer exact stock GUID first, then duplicated/custom scheme with matching name (e.g. "卓越性能").
        if let Some((guid, _, _)) = schemes
            .iter()
            .find(|(g, _, _)| *g == template)
            .or_else(|| schemes.iter().find(|(_, _, r)| *r == Some(plan)))
        {
            return unsafe { PowerSetActiveScheme(std::ptr::null(), guid) == 0 };
        }
        // If classic plan doesn't exist yet on desktop (e.g. Ultimate not duplicated yet), duplicate cleanly via powrprof.
        unsafe {
            let mut dup_ptr: *mut GUID = std::ptr::null_mut();
            if PowerDuplicateScheme(std::ptr::null(), &template, &mut dup_ptr) == 0
                && !dup_ptr.is_null()
            {
                let g = *dup_ptr;
                let _ = LocalFree(HLOCAL(dup_ptr as *mut std::ffi::c_void));
                if PowerSetActiveScheme(std::ptr::null(), &g) == 0 {
                    return true;
                }
            }
            if PowerSetActiveScheme(std::ptr::null(), &template) == 0 {
                return true;
            }
        }
    }
    let overlay = match plan {
        PowerPlan::Saver => GUID_OVERLAY_SAVER,
        PowerPlan::Balanced => GUID_OVERLAY_BALANCED,
        PowerPlan::Performance | PowerPlan::Ultimate => GUID_OVERLAY_PERF,
    };
    set_overlay_scheme(overlay)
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

#[cfg(test)]
mod tests {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    #[test] fn ethernet_profiles_never_become_wifi_connections(){
        assert_eq!(super::wifi_profile_label(false,"Ethernet"),None);
        assert_eq!(super::wifi_profile_label(true,"Home WiFi"),Some(("Home WiFi".into(),true)));
    }
    #[test]
    #[ignore = "Read-only native radio state verification, no switching"]
    fn live_radio_states_are_read_without_switching(){
        let initialized=unsafe{windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED)}.is_ok();
        let states=super::radios::states();let (_,connected)=super::read_wifi_profile();
        println!("Native wireless states: {states:?}; WLAN profile connected={connected}");
        if initialized{unsafe{windows::Win32::System::WinRT::RoUninitialize();}}
    }
    use super::*;

    #[test]
    fn device_worker_coalesces_polls_and_serializes_switches_on_one_thread() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let slot = Arc::new(Mutex::new(AsyncDeviceInfo::default()));
        let polls = Arc::new(AtomicUsize::new(0));
        let switches = Arc::new(Mutex::new(Vec::new()));
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let release_rx = Mutex::new(release_rx);
        let (done_tx, done_rx) = std::sync::mpsc::channel();

        let polls_ref = Arc::clone(&polls);
        let switches_ref = Arc::clone(&switches);
        let worker = DeviceWorker::with_runners(
            Arc::clone(&slot),
            false,
            move |_| {
                if polls_ref.fetch_add(1, Ordering::SeqCst) == 0 {
                    let _ = started_tx.send(());
                    let _ = release_rx.lock().unwrap().recv();
                }
            },
            move |_, airplane, target| {
                switches_ref.lock().unwrap().push((airplane, target));
                let _ = done_tx.send(());
            },
        );

        worker.request_poll();
        started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        // Queue multiple polls + a switch while first poll is running; switch supersedes queued polls.
        worker.request_poll();
        worker.request_poll();
        assert!(worker.request_switch(true, true));
        release_tx.send(()).unwrap();
        done_rx.recv_timeout(Duration::from_secs(2)).unwrap();

        assert_eq!(polls.load(Ordering::SeqCst), 1);
        assert_eq!(*switches.lock().unwrap(), vec![(true, true)]);
    }

    #[test]
    fn extract_bt_mac_handles_aep_and_pnp_instance_ids() {
        assert_eq!(
            extract_bt_mac("Bluetooth#Bluetooth10:20:30:40:50:60-88:c9:e8:aa:bb:cc").as_deref(),
            Some("88C9E8AABBCC")
        );
        assert_eq!(
            extract_bt_mac(
                r"BTHENUM\{0000111E-0000-1000-8000-00805F9B34FB}_VID&00010075_PID&A014\7&1234&0&88C9E8AABBCC_C00000000"
            )
            .as_deref(),
            Some("88C9E8AABBCC")
        );
        assert_eq!(
            extract_bt_mac(r"BTHLE\DEV_A4C138123456\8&99&0&A4C138123456").as_deref(),
            Some("A4C138123456")
        );
    }

    #[test]
    fn live_hardware_probe_smoke_test() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let (bt_count, bt_bats) = read_connected_bluetooth_batteries(&[]);
        let hid_bats = crate::hid_batteries::poll_logitech_batteries(&[]);
        let active_plan = read_active_power_plan();
        let timeout_secs = read_screen_timeout_seconds();
        let audio = crate::audio::AudioBackend::new();
        let details = audio.list_audio_details();
        println!("LIVE_BT_CONNECTED_COUNT={bt_count}");
        println!("LIVE_BT_BATTERIES={bt_bats:?}");
        println!("LIVE_HID_BATTERIES={hid_bats:?}");
        println!("LIVE_POWER_PLAN={active_plan:?}");
        println!("LIVE_SCREEN_TIMEOUT_SECS={timeout_secs:?}");
        println!("LIVE_AUDIO_OUTPUTS={:?}", details.outputs);
        println!(
            "LIVE_AUDIO_APPS={:?}",
            details
                .apps
                .iter()
                .map(|a| (&a.name, &a.output_name, (a.volume * 100.0).round() as u8, a.muted))
                .collect::<Vec<_>>()
        );
        unsafe {
            CoUninitialize();
        }
    }
}

/// Explicit Agent-row click only. Never opens a URI supplied by session log text.
pub fn open_codex_thread(id:&str)->bool {
    if !glint_core::agent_tasks::valid_uuid(id){return false;}
    let uri=format!("codex://threads/{}",id.to_ascii_lowercase());let uri:Vec<u16>=uri.encode_utf16().chain(Some(0)).collect();
    unsafe {windows::Win32::UI::Shell::ShellExecuteW(HWND::default(),windows::core::w!("open"),windows::core::PCWSTR(uri.as_ptr()),windows::core::PCWSTR::null(),windows::core::PCWSTR::null(),SW_SHOWNORMAL).0 as isize>32}
}
