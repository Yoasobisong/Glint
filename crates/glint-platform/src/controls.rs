use std::process::Command;

use glint_core::{ControlSnapshot, DeviceBattery, PowerPlan};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, GetSystemPowerStatus,
    SYSTEM_POWER_STATUS, SetThreadExecutionState,
};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_SZ, RegCloseKey, RegOpenKeyExW,
    RegQueryValueExW, RegSetValueExW, RegDeleteValueW,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

const PERSONALIZE_KEY: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

pub struct SystemControls {
    keep_awake: bool,
    power_plan: PowerPlan,
    brightness: u8,
}

impl Default for SystemControls {
    fn default() -> Self {
        Self {
            keep_awake: false,
            power_plan: PowerPlan::Balanced,
            brightness: 80,
        }
    }
}

impl SystemControls {
    pub fn snapshot(&self, volume_percent: u8, volume_muted: bool) -> ControlSnapshot {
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

        ControlSnapshot {
            volume_percent,
            volume_muted,
            brightness_percent: self.brightness,
            brightness_supported: true,
            dark_mode_on: read_windows_dark_mode(),
            keep_awake: self.keep_awake,
            mic_muted: false,
            wifi_label: "网络设置".to_string(),
            bluetooth_on: true,
            power_plan: self.power_plan,
            audio_output: "默认音频输出".to_string(),
            batteries,
        }
    }

    pub fn toggle_dark_mode(&self) -> bool {
        let now_dark = read_windows_dark_mode();
        let next_light: u32 = if now_dark { 1 } else { 0 };
        unsafe {
            let mut hkey = Default::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, PERSONALIZE_KEY, 0, KEY_WRITE, &mut hkey).is_ok() {
                let bytes = next_light.to_le_bytes();
                let _ = RegSetValueExW(hkey, w!("AppsUseLightTheme"), 0, REG_DWORD, Some(&bytes));
                let _ = RegSetValueExW(hkey, w!("SystemUsesLightTheme"), 0, REG_DWORD, Some(&bytes));
                let _ = RegCloseKey(hkey);
            }
        }
        !now_dark
    }

    pub fn toggle_keep_awake(&mut self) -> bool {
        self.keep_awake = !self.keep_awake;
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
        // Non-blocking WMI brightness update (works on laptops without stalling UI)
        std::thread::spawn(move || {
            let cmd = format!(
                "(Get-WmiObject -Namespace root/WMI -Class WmiMonitorBrightnessMethods).WmiSetBrightness(1,{pct})"
            );
            let _ = Command::new("powershell")
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &cmd])
                .spawn();
        });
    }

    pub fn cycle_power_plan(&mut self) -> PowerPlan {
        self.power_plan = match self.power_plan {
            PowerPlan::Saver => PowerPlan::Balanced,
            PowerPlan::Balanced => PowerPlan::Performance,
            PowerPlan::Performance => PowerPlan::Saver,
        };
        let guid = match self.power_plan {
            PowerPlan::Saver => "a1841308-3541-4fab-bc81-f71556f20b4a",
            PowerPlan::Balanced => "381b4222-f694-41f0-9685-ff5bb260df2e",
            PowerPlan::Performance => "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c",
        };
        let _ = Command::new("powercfg").args(["/setactive", guid]).spawn();
        self.power_plan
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
                    let bytes = std::slice::from_raw_parts(
                        wide.as_ptr() as *const u8,
                        wide.len() * 2,
                    );
                    let _ = RegSetValueExW(hkey, w!("Glint"), 0, REG_SZ, Some(bytes));
                }
            } else {
                let _ = RegDeleteValueW(hkey, w!("Glint"));
            }
            let _ = RegCloseKey(hkey);
        }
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
