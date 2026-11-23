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
