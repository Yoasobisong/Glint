use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI,
    SetProcessDpiAwarenessContext,
};

#[derive(Debug, Clone, Copy)]
pub struct MonitorGeometry {
    pub work_left: i32,
    pub work_top: i32,
    pub work_right: i32,
    pub work_bottom: i32,
    pub monitor_left: i32,
    pub monitor_top: i32,
    pub monitor_right: i32,
    pub monitor_bottom: i32,
    pub dpi: u32,
    pub scale: f32,
}

#[derive(Debug,Clone)]
pub struct DisplayInfo {pub id:String,pub name:String,pub device_name:String,pub geometry:MonitorGeometry,pub primary:bool}

pub fn enumerate_displays()->Vec<DisplayInfo> {
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors,EnumDisplayDevicesW,HMONITOR,HDC,MONITORINFOEXW,DISPLAY_DEVICEW};
    use windows::Win32::Foundation::{BOOL,LPARAM};
    use windows::core::PCWSTR;
    unsafe extern "system" fn callback(hmon:HMONITOR,_hdc:HDC,_rect:*mut RECT,data:LPARAM)->BOOL {
        let displays=unsafe{&mut *(data.0 as *mut Vec<DisplayInfo>)};
        let mut info=MONITORINFOEXW {monitorInfo:MONITORINFO{cbSize:std::mem::size_of::<MONITORINFOEXW>() as u32,..Default::default()},..Default::default()};
        if !unsafe{GetMonitorInfoW(hmon,&mut info as *mut _ as *mut MONITORINFO)}.as_bool(){return BOOL(1);}
        let length=info.szDevice.iter().position(|c|*c==0).unwrap_or(info.szDevice.len());let device_name=String::from_utf16_lossy(&info.szDevice[..length]);
        let mut device=DISPLAY_DEVICEW{cb:std::mem::size_of::<DISPLAY_DEVICEW>() as u32,..Default::default()};
        let found=unsafe{EnumDisplayDevicesW(PCWSTR(info.szDevice.as_ptr()),0,&mut device,0)}.as_bool();
        let string=|chars:&[u16]|String::from_utf16_lossy(&chars[..chars.iter().position(|c|*c==0).unwrap_or(chars.len())]);
        let identity=if found{string(&device.DeviceID)}else{String::new()};let label=if found{string(&device.DeviceString)}else{device_name.clone()};
        let mut dx=96;let mut dy=96;let _=unsafe{GetDpiForMonitor(hmon,MDT_EFFECTIVE_DPI,&mut dx,&mut dy)};
        let m=info.monitorInfo.rcMonitor;let w=info.monitorInfo.rcWork;let primary=info.monitorInfo.dwFlags&1!=0;
        displays.push(DisplayInfo{id:if identity.is_empty(){device_name.clone()}else{identity},name:format!("{}{}",label,if primary{" · 主显示器"}else{""}),
            device_name,primary,geometry:MonitorGeometry{work_left:w.left,work_top:w.top,work_right:w.right,work_bottom:w.bottom,
                monitor_left:m.left,monitor_top:m.top,monitor_right:m.right,monitor_bottom:m.bottom,dpi:dx.max(96),scale:dx.max(96) as f32/96.0}});
        BOOL(1)
    }
    let mut displays=Vec::new();unsafe{let _=EnumDisplayMonitors(None,None,Some(callback),LPARAM(&mut displays as *mut _ as isize));}
    displays
}

impl MonitorGeometry {
    pub fn work_width(&self) -> i32 {
        (self.work_right - self.work_left).max(1)
    }

    pub fn monitor_width(&self) -> i32 {
        (self.monitor_right - self.monitor_left).max(1)
    }

    pub fn dip_to_px(&self, dip: f32) -> i32 {
        (dip * self.scale).round() as i32
    }
}

use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows::Win32::System::Threading::GetCurrentProcess;

pub fn enable_per_monitor_dpi() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Gently trims cold startup/idle pages from the OS working set to keep Task Manager RAM ultra-low.
pub fn trim_working_set() {
    unsafe {
        let _ = K32EmptyWorkingSet(GetCurrentProcess());
    }
}

pub fn primary_monitor_geometry(hwnd: Option<HWND>) -> MonitorGeometry {
    unsafe {
        let hmon = match hwnd {
            Some(h) if !h.0.is_null() => MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY),
            _ => MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY),
        };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(hmon, &mut info);

        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_err() {
            if let Some(h) = hwnd {
                let d = GetDpiForWindow(h);
                if d > 0 {
                    dpi_x = d;
                }
            }
        }
        let dpi = dpi_x.max(96);
        let rc: RECT = info.rcWork;
        let mrc: RECT = info.rcMonitor;
        MonitorGeometry {
            work_left: rc.left,
            work_top: rc.top,
            work_right: rc.right,
            work_bottom: rc.bottom,
            monitor_left: mrc.left,
            monitor_top: mrc.top,
            monitor_right: mrc.right,
            monitor_bottom: mrc.bottom,
            dpi,
            scale: dpi as f32 / 96.0,
        }
    }
}
