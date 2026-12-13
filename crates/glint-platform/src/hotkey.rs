use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, HOT_KEY_MODIFIERS, MOD_ALT, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect};

use crate::dpi::MonitorGeometry;

pub const HOTKEY_TOGGLE_ISLAND: i32 = 0x5101;
pub const HOTKEY_ASSISTANT_QUICK: i32 = 0x5102;
const CONFIG_HOTKEY_BASE:i32=0x5200;
pub fn current_modifiers()->u32 {
    [(0x11,2),(0x12,1),(0x10,4),(0x5B,8),(0x5C,8)].into_iter()
        .filter(|(key,_)|unsafe{GetAsyncKeyState(*key)}<0).fold(0,|flags,(_,bit)|flags|bit)
}
pub fn configured_hotkey_id(id:i32)->Option<(glint_core::HotkeyKind,Option<u16>)> {
    let value=id-CONFIG_HOTKEY_BASE;
    let total = glint_core::HotkeyKind::ALL.len() as i32;
    if !(0..total*5).contains(&value) {return None;}
    let kind=*glint_core::HotkeyKind::ALL.get((value/5) as usize)?;
    let slot=value%5;
    if kind.is_arrows() {if slot<4 {Some((kind,Some(0x25+slot as u16)))}else{None}}
    else if slot==0 {Some((kind,None))}else{None}
}
pub fn hotkey_is_down(binding:glint_core::HotkeyBinding)->bool {
    binding.key!=0 && binding.validate().is_ok() && current_modifiers()&binding.modifiers==binding.modifiers
        && unsafe{GetAsyncKeyState(binding.key as i32)}<0
}
pub fn register_configured_hotkeys(hwnd:HWND,config:&glint_core::GlintConfig)->Vec<(glint_core::HotkeyKind,String)> {
    unregister_global_hotkeys(hwnd);let mut errors=Vec::new();let mut claimed=Vec::new();
    let mut bindings: Vec<glint_core::HotkeyBinding> = glint_core::HotkeyKind::ALL.into_iter().map(|k| config.hotkey(k)).collect();
    bindings.sort_by_key(|b|b.kind.is_arrows());
    for binding in bindings {
        if let Err(message)=binding.validate(){errors.push((binding.kind,message));continue;}
        if binding.key==0&&binding.modifiers==0 {continue;}
        if claimed.iter().any(|other|binding.conflicts(*other)) {
            errors.push((binding.kind,"与另一个快捷键重复".into()));continue;
        }
        claimed.push(binding);
        if binding.kind==glint_core::HotkeyKind::Avoid {continue;}
        let keys:Vec<u16>=if binding.kind.is_arrows(){vec![0x25,0x26,0x27,0x28]}else{vec![binding.key]};
        let mut registered=Vec::new();
        for (index,key) in keys.into_iter().enumerate(){
            let id=CONFIG_HOTKEY_BASE+binding.kind as i32*5+index as i32;
            let flags=HOT_KEY_MODIFIERS(binding.modifiers)|if binding.kind.is_arrows(){HOT_KEY_MODIFIERS(0)}else{MOD_NOREPEAT};
            if unsafe{RegisterHotKey(hwnd,id,flags,key as u32)}.is_err(){
                errors.push((binding.kind,"快捷键被其他程序占用，请换一个组合".into()));
                for old in registered {unsafe{let _=UnregisterHotKey(hwnd,old);}}
                break;
            }
            registered.push(id);
        }
    }errors
}

/// Registers global hotkeys:
/// - `Alt + G`: Toggle Glint expand/collapse
/// - `Alt + Space` (or `Alt + A`): Reserved quick Assistant launch hook
pub fn register_global_hotkeys(hwnd: HWND) {
    unsafe {
        // Alt + G
        let _ = RegisterHotKey(hwnd, HOTKEY_TOGGLE_ISLAND, MOD_ALT | MOD_NOREPEAT, 0x47);
        // Alt + A (safe non-conflicting assistant trigger)
        let _ = RegisterHotKey(hwnd, HOTKEY_ASSISTANT_QUICK, MOD_ALT | MOD_NOREPEAT, 0x41);
    }
}

pub fn unregister_global_hotkeys(hwnd: HWND) {
    unsafe {
        let _ = UnregisterHotKey(hwnd, HOTKEY_TOGGLE_ISLAND);
        let _ = UnregisterHotKey(hwnd, HOTKEY_ASSISTANT_QUICK);
        let total = glint_core::HotkeyKind::ALL.len() as i32;
        for id in CONFIG_HOTKEY_BASE..CONFIG_HOTKEY_BASE+total*5 {let _=UnregisterHotKey(hwnd,id);}
    }
}

pub fn local_clock_hhmm() -> String {
    let st = unsafe { GetLocalTime() };
    format!("{:02}:{:02}", st.wHour, st.wMinute)
}

pub fn local_clock_hhmmss() -> String {
    let st = unsafe { GetLocalTime() };
    format!("{:02}:{:02}:{:02}", st.wHour, st.wMinute, st.wSecond)
}

pub fn local_clock_date(locale:&str)->String {
    let st=unsafe{GetLocalTime()};
    if locale=="en-US" {let week=["Sun","Mon","Tue","Wed","Thu","Fri","Sat"];format!("{:02}/{:02} {}",st.wMonth,st.wDay,week[st.wDayOfWeek.min(6) as usize])}
    else {let week=["周日","周一","周二","周三","周四","周五","周六"];format!("{:02}/{:02} {}",st.wMonth,st.wDay,week[st.wDayOfWeek.min(6) as usize])}
}

/// Checks whether a foreign foreground window covers the entire primary monitor (fullscreen game/video).
pub fn is_foreground_fullscreen(own_hwnd: HWND, mon: MonitorGeometry) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg == own_hwnd {
            return false;
        }
        let mut rc = RECT::default();
        if GetWindowRect(fg, &mut rc).is_err() {
            return false;
        }
        rc.left <= mon.monitor_left + 1
            && rc.top <= mon.monitor_top + 1
            && rc.right >= mon.monitor_right - 1
            && rc.bottom >= mon.monitor_bottom - 1
    }
}
