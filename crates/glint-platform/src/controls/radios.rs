use glint_core::ControlSwitchState as S;
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Networking::Connectivity::NetworkInformation;
use windows::Networking::NetworkOperators::{
    NetworkOperatorTetheringManager as Manager, TetheringCapability, TetheringOperationStatus,
    TetheringOperationalState,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Registry::{
    HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
};
use windows::core::{GUID, HRESULT, IUnknown_Vtbl, Interface, w};

#[repr(transparent)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IRadioManager(windows::core::IUnknown);
unsafe impl Interface for IRadioManager {
    type Vtable = IRadioManager_Vtbl;
    const IID: GUID = GUID::from_u128(0xdb3afbfb_08e6_46c6_aa70_bf9a34c30ab7);
}
#[repr(C)]
pub struct IRadioManager_Vtbl {
    pub base__: IUnknown_Vtbl,
    supported: unsafe extern "system" fn(*mut std::ffi::c_void, *mut u32) -> HRESULT,
    instances:
        unsafe extern "system" fn(*mut std::ffi::c_void, *mut *mut std::ffi::c_void) -> HRESULT,
    get_state:
        unsafe extern "system" fn(*mut std::ffi::c_void, *mut i32, *mut i32, *mut i32) -> HRESULT,
    set_state: unsafe extern "system" fn(*mut std::ffi::c_void, i32) -> HRESULT,
    refresh: unsafe extern "system" fn(*mut std::ffi::c_void) -> HRESULT,
    slider: unsafe extern "system" fn(*mut std::ffi::c_void, i32, i32) -> HRESULT,
}
fn manager() -> windows::core::Result<IRadioManager> {
    unsafe {
        CoCreateInstance(
            &GUID::from_u128(0x581333f6_28db_41be_bc7a_ff201f12f3f6),
            None,
            CLSCTX_INPROC_SERVER,
        )
    }
}
pub(super) fn states() -> (S, S, S, S) {
    let radios = Radio::GetRadiosAsync().and_then(|a| a.get()).ok();
    let state = |kind| {
        let Some(radios) = &radios else {
            return S::Unknown;
        };
        let matching: Vec<_> = radios
            .into_iter()
            .filter(|r| r.Kind().ok() == Some(kind))
            .collect();
        if matching.is_empty() {
            return S::Unsupported;
        }
        let actual: Vec<_> = matching.iter().filter_map(|r| r.State().ok()).collect();
        if actual.contains(&RadioState::On) {
            S::On
        } else if actual
            .iter()
            .any(|s| *s == RadioState::Off || *s == RadioState::Disabled)
        {
            S::Off
        } else {
            S::Unknown
        }
    };
    let airplane = if radios.as_ref().is_some_and(|r| r.Size().ok() == Some(0)) {
        S::Unsupported
    } else {
        read_airplane()
    };
    (
        state(RadioKind::WiFi),
        state(RadioKind::Bluetooth),
        airplane,
        read_hotspot(),
    )
}
fn read_airplane() -> S {
    if let Ok(manager) = manager() {
        let (mut enabled, mut unused, mut reason) = (0, 0, 0);
        if unsafe {
            (manager.vtable().get_state)(manager.as_raw(), &mut enabled, &mut unused, &mut reason)
        }
        .is_ok()
        {
            return if enabled == 0 { S::On } else { S::Off };
        }
    }
    unsafe {
        let mut key = Default::default();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            w!("SYSTEM\\CurrentControlSet\\Control\\RadioManagement\\SystemRadioState"),
            0,
            KEY_READ,
            &mut key,
        )
        .is_err()
        {
            return S::Unknown;
        }
        let mut value = 0u32;
        let mut len = 4u32;
        let mut kind = REG_DWORD;
        let result = RegQueryValueExW(
            key,
            w!(""),
            None,
            Some(&mut kind),
            Some((&mut value as *mut u32).cast()),
            Some(&mut len),
        );
        let _ = RegCloseKey(key);
        if result.is_ok() && kind == REG_DWORD && len == 4 {
            if value == 0 { S::Off } else { S::On }
        } else {
            S::Unknown
        }
    }
}
fn read_hotspot() -> S {
    let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() else {
        return S::Off;
    };
    let Ok(cap) = Manager::GetTetheringCapabilityFromConnectionProfile(&profile) else {
        return S::Unknown;
    };
    if cap != TetheringCapability::Enabled {
        return if cap == TetheringCapability::DisabledByHardwareLimitation
            || cap == TetheringCapability::DisabledBySku
            || cap == TetheringCapability::DisabledByGroupPolicy
            || cap == TetheringCapability::DisabledBySystemCapability
        {
            S::Unsupported
        } else {
            S::Unknown
        };
    }
    let Ok(manager) = Manager::CreateFromConnectionProfile(&profile) else {
        return S::Unknown;
    };
    match manager.TetheringOperationalState() {
        Ok(TetheringOperationalState::On) => S::On,
        Ok(TetheringOperationalState::Off) => S::Off,
        _ => S::Unknown,
    }
}
pub(super) fn set_airplane(on: bool) -> Result<(), String> {
    let manager = manager().map_err(|_| "此设备不支持直接切换飞行模式".to_string())?;
    unsafe { (manager.vtable().set_state)(manager.as_raw(), if on { 0 } else { 1 }) }
        .ok()
        .map_err(|_| "飞行模式切换失败或权限不足".into())
}
pub(super) fn set_hotspot(on: bool) -> Result<(), String> {
    let profile = NetworkInformation::GetInternetConnectionProfile()
        .map_err(|_| "需要先连接可共享的网络".to_string())?;
    let manager = Manager::CreateFromConnectionProfile(&profile)
        .map_err(|_| "此设备暂不支持移动热点".to_string())?;
    let operation = if on {
        manager.StartTetheringAsync()
    } else {
        manager.StopTetheringAsync()
    };
    let result = operation
        .and_then(|a| a.get())
        .and_then(|r| r.Status())
        .map_err(|_| "移动热点切换失败或权限不足".to_string())?;
    if result == TetheringOperationStatus::Success {
        Ok(())
    } else if result == TetheringOperationStatus::WiFiDeviceOff {
        Err("需要先打开 WLAN".into())
    } else if result == TetheringOperationStatus::NetworkLimitedConnectivity {
        Err("当前网络不能共享".into())
    } else {
        Err("移动热点切换失败".into())
    }
}
