//! Application-window rules, deliberately separate from painting and mouse input.
use glint_core::{GlintConfig,runtime_policy::{RectI,WindowContext,classify_window,window_behavior}};
use windows::Win32::Foundation::{CloseHandle,HWND,RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute,DWMWA_CLOAKED,DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::System::Threading::{OpenProcess,QueryFullProcessImageNameW,PROCESS_QUERY_LIMITED_INFORMATION,PROCESS_NAME_FORMAT};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow,GetWindow,GetTopWindow,GetWindowRect,GetWindowLongPtrW,GetWindowThreadProcessId,GetClassNameW,
    IsWindowVisible,IsIconic,IsZoomed,GWL_STYLE,GWL_EXSTYLE,GW_HWNDNEXT,WS_CAPTION,WS_EX_TOOLWINDOW,WS_EX_TRANSPARENT};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState,QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::core::PWSTR;
use crate::dpi::MonitorGeometry;

#[derive(Debug,Clone,Default)]
pub struct AppIdentity {pub name:String,pub path:String}
#[derive(Debug,Clone,Default)]
pub struct ScreenObservation {pub behavior:u8,pub foreground:AppIdentity,pub context:WindowContext}
pub fn describe_process(pid:u32)->AppIdentity {
    let mut path=vec![0u16;32768];let mut length=path.len() as u32;
    let Ok(process)=(unsafe{OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,false,pid)})else{return AppIdentity::default();};
    let result=unsafe{QueryFullProcessImageNameW(process,PROCESS_NAME_FORMAT(0),PWSTR(path.as_mut_ptr()),&mut length)};
    unsafe{let _=CloseHandle(process);}
    if result.is_err(){return AppIdentity::default();}
    let path=String::from_utf16_lossy(&path[..length as usize]);
    let name=std::path::Path::new(&path).file_stem().unwrap_or_default().to_string_lossy().into_owned();
    AppIdentity{name,path}
}
fn rect(window:HWND)->Option<RectI> {
    let mut r=RECT::default();
    unsafe {
        if DwmGetWindowAttribute(window,DWMWA_EXTENDED_FRAME_BOUNDS,&mut r as *mut _ as *mut _,std::mem::size_of::<RECT>() as u32).is_err()
            && GetWindowRect(window,&mut r).is_err(){return None;}
    }
    Some(RectI{left:r.left,top:r.top,right:r.right,bottom:r.bottom})
}
fn eligible(window:HWND)->bool {
    unsafe {
        if window.0.is_null()||!IsWindowVisible(window).as_bool()||IsIconic(window).as_bool(){return false;}
        let mut pid=0;GetWindowThreadProcessId(window,Some(&mut pid));if pid==std::process::id(){return false;}
        let ex=GetWindowLongPtrW(window,GWL_EXSTYLE);
        if ex & (WS_EX_TOOLWINDOW|WS_EX_TRANSPARENT).0 as isize!=0{return false;}
        let mut cloaked=0u32;let _=DwmGetWindowAttribute(window,DWMWA_CLOAKED,&mut cloaked as *mut _ as *mut _,4);if cloaked!=0{return false;}
        let mut buffer=[0u16;128];let n=GetClassNameW(window,&mut buffer).max(0) as usize;
        !matches!(String::from_utf16_lossy(&buffer[..n]).as_str(),"Shell_TrayWnd"|"Shell_SecondaryTrayWnd"|"Progman"|"WorkerW"|"#32768"|"XamlExplorerHostIslandWindow")
    }
}
fn context(window:HWND,screen:RectI,island:RectI,exclusive:bool)->WindowContext {
    let Some(r)=rect(window)else{return WindowContext::Desktop;};if !r.overlaps(screen){return WindowContext::Desktop;}
    let covers=r.left<=screen.left+2&&r.top<=screen.top+2&&r.right>=screen.right-2&&r.bottom>=screen.bottom-2;
    let caption=unsafe{GetWindowLongPtrW(window,GWL_STYLE)} & WS_CAPTION.0 as isize!=0;
    let classified=classify_window(covers,caption,unsafe{IsZoomed(window)}.as_bool(),exclusive);
    if classified==WindowContext::Desktop&&r.overlaps(island){WindowContext::Occupied}else{classified}
}
fn identity(window:HWND)->AppIdentity {let mut pid=0;unsafe{GetWindowThreadProcessId(window,Some(&mut pid));}describe_process(pid)}
fn on_monitor(window:HWND,mon:MonitorGeometry)->bool {
    use windows::Win32::Graphics::Gdi::{MonitorFromWindow,MONITOR_DEFAULTTONEAREST,GetMonitorInfoW,MONITORINFO};
    let mut info=MONITORINFO{cbSize:std::mem::size_of::<MONITORINFO>() as u32,..Default::default()};
    unsafe{GetMonitorInfoW(MonitorFromWindow(window,MONITOR_DEFAULTTONEAREST),&mut info)}.as_bool()
        && info.rcMonitor.left==mon.monitor_left && info.rcMonitor.top==mon.monitor_top
}
/// Own Settings/islands and temporary menus do not count as a new foreground app.
/// The caller can keep the last foreign identity while these are in front.
pub fn foreground_identity()->Option<AppIdentity> {
    let window=unsafe{GetForegroundWindow()};if window.0.is_null(){return Some(AppIdentity::default());}
    let mut pid=0;unsafe{GetWindowThreadProcessId(window,Some(&mut pid));}
    if pid==std::process::id(){return None;}
    let mut buffer=[0u16;128];let n=unsafe{GetClassNameW(window,&mut buffer)}.max(0) as usize;
    if String::from_utf16_lossy(&buffer[..n])=="#32768"{return None;}
    if !eligible(window){return Some(AppIdentity::default());}Some(identity(window))
}

pub fn observe(cfg:&GlintConfig,mon:MonitorGeometry,island:RectI)->ScreenObservation {
    let screen=RectI{left:mon.monitor_left,top:mon.monitor_top,right:mon.monitor_right,bottom:mon.monitor_bottom};
    let fg=unsafe{GetForegroundWindow()};let mut result=ScreenObservation::default();
    if eligible(fg) {
        let belongs=on_monitor(fg,mon);
        if belongs {
            result.foreground=identity(fg);
            let exclusive=unsafe{SHQueryUserNotificationState()}.is_ok_and(|s|s==QUNS_RUNNING_D3D_FULL_SCREEN);
            result.context=context(fg,screen,island,exclusive);
            if result.context!=WindowContext::Desktop {
                result.behavior=window_behavior(cfg,result.context,&result.foreground.name,&result.foreground.path);
                return result;
            }
        }
    }
    if cfg.check_behind_windows {
        let mut window=unsafe{GetTopWindow(None)}.unwrap_or_default();let mut occupied=None;
        for _ in 0..256 {
            if window.0.is_null(){break;}
            if window!=fg&&eligible(window)&&on_monitor(window,mon) {
                let kind=context(window,screen,island,false);
                if matches!(kind,WindowContext::Maximized|WindowContext::Borderless) {
                    let app=identity(window);result.context=kind;result.behavior=window_behavior(cfg,kind,&app.name,&app.path);return result;
                }
                if kind==WindowContext::Occupied&&occupied.is_none(){occupied=Some(window);}
            }
            window=unsafe{GetWindow(window,GW_HWNDNEXT)}.unwrap_or_default();
        }
        if occupied.is_some(){result.context=WindowContext::Occupied;result.behavior=cfg.on_overlap.min(2);}
    }
    result
}

pub fn running_apps()->Vec<AppIdentity> {
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot,TH32CS_SNAPPROCESS,PROCESSENTRY32W,Process32FirstW,Process32NextW};
    let mut apps=Vec::new();unsafe {
        let Ok(snapshot)=CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS,0)else{return apps;};
        let mut entry=PROCESSENTRY32W{dwSize:std::mem::size_of::<PROCESSENTRY32W>() as u32,..Default::default()};
        if Process32FirstW(snapshot,&mut entry).is_ok(){loop {
            let n=entry.szExeFile.iter().position(|c|*c==0).unwrap_or(entry.szExeFile.len());
            let name=String::from_utf16_lossy(&entry.szExeFile[..n]);
            let mut app=describe_process(entry.th32ProcessID);if app.name.is_empty(){app.name=name.trim_end_matches(".exe").into();}apps.push(app);
            if Process32NextW(snapshot,&mut entry).is_err(){break;}
        }}
        let _=CloseHandle(snapshot);
    }apps
}
