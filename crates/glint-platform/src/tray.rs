use glint_core::ThemeKind;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, HDC,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    HICON, ICONINFO, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, SetForegroundWindow,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TrackPopupMenu, WM_APP,
};
use windows::core::PCWSTR;

pub const WM_GLINT_TRAY: u32 = WM_APP + 20;

const CMD_TOGGLE_EXPAND: u32 = 1001;
const CMD_THEME_DARK: u32 = 1010;
const CMD_THEME_LIGHT: u32 = 1011;
const CMD_THEME_GLASS: u32 = 1012;
const CMD_TOGGLE_EXPANDED_REFRACTION: u32 = 1020;
const CMD_TOGGLE_MUSIC_PAGE: u32 = 1021;
const CMD_TOGGLE_DEMO_WAVE: u32 = 1022;
const CMD_OPEN_SETTINGS: u32 = 1030;
const CMD_QUIT: u32 = 1099;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ToggleExpand,
    SetTheme(ThemeKind),
    ToggleExpandedRefraction,
    ToggleMusicPage,
    ToggleDemoWave,
    OpenSettings,
    Quit,
}

pub struct TrayIcon {
    hwnd: HWND,
    icon: HICON,
    added: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Self {
        let icon = create_droplet_icon();
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_GLINT_TRAY,
            hIcon: icon,
            ..Default::default()
        };
        let tip: Vec<u16> = "Glint 浮光 · 液态玻璃灵动岛\0".encode_utf16().collect();
        let len = tip.len().min(nid.szTip.len());
        nid.szTip[..len].copy_from_slice(&tip[..len]);

        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid).as_bool() };
        Self { hwnd, icon, added }
    }

    pub fn show_context_menu(
        &self,
        expanded: bool,
        theme: ThemeKind,
        expanded_refraction: bool,
        music_page_enabled: bool,
        demo_wave: bool,
    ) -> Option<TrayAction> {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return None;
            };
            let append = |id: u32, label: &str, checked: bool| {
                let mut wide: Vec<u16> = label.encode_utf16().collect();
                wide.push(0);
                let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
                let _ = AppendMenuW(menu, flags, id as usize, PCWSTR(wide.as_ptr()));
            };

            append(
                CMD_TOGGLE_EXPAND,
                if expanded { "收起灵动岛" } else { "展开灵动岛" },
                false,
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            append(CMD_THEME_GLASS, "主题：液态玻璃", theme == ThemeKind::Glass);
            append(CMD_THEME_DARK, "主题：深色", theme == ThemeKind::Dark);
            append(CMD_THEME_LIGHT, "主题：浅色", theme == ThemeKind::Light);
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            append(
                CMD_TOGGLE_EXPANDED_REFRACTION,
                "展开态 GPU 实时折射",
                expanded_refraction,
            );
            append(
                CMD_TOGGLE_MUSIC_PAGE,
                "显示「音乐」页面（默认关闭）",
                music_page_enabled,
            );
            append(
                CMD_TOGGLE_DEMO_WAVE,
                "演示收起态声波律动",
                demo_wave,
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            append(CMD_OPEN_SETTINGS, "打开设置窗口…", false);
            append(CMD_QUIT, "退出 Glint", false);

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);

            match cmd.0 as u32 {
                CMD_TOGGLE_EXPAND => Some(TrayAction::ToggleExpand),
                CMD_THEME_DARK => Some(TrayAction::SetTheme(ThemeKind::Dark)),
                CMD_THEME_LIGHT => Some(TrayAction::SetTheme(ThemeKind::Light)),
                CMD_THEME_GLASS => Some(TrayAction::SetTheme(ThemeKind::Glass)),
                CMD_TOGGLE_EXPANDED_REFRACTION => Some(TrayAction::ToggleExpandedRefraction),
                CMD_TOGGLE_MUSIC_PAGE => Some(TrayAction::ToggleMusicPage),
                CMD_TOGGLE_DEMO_WAVE => Some(TrayAction::ToggleDemoWave),
                CMD_OPEN_SETTINGS => Some(TrayAction::OpenSettings),
                CMD_QUIT => Some(TrayAction::Quit),
                _ => None,
            }
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        if self.added {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: 1,
                ..Default::default()
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
        }
        if !self.icon.is_invalid() {
            unsafe {
                let _ = DestroyIcon(self.icon);
            }
        }
    }
}

/// Generates a crisp 32x32 ARGB liquid crystal droplet icon with zero external asset files.
fn create_droplet_icon() -> HICON {
    const SIZE: i32 = 32;
    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIZE,
                biHeight: -SIZE,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(hbm_color) = CreateDIBSection(HDC::default(), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            return HICON::default();
        };

        if !bits.is_null() {
            let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (SIZE * SIZE) as usize);
            let cx = 15.5_f32;
            let cy = 15.5_f32;
            let r = 13.0_f32;
            for y in 0..SIZE {
                for x in 0..SIZE {
                    let dx = x as f32 - cx;
                    let dy = y as f32 - cy;
                    let dist = (dx * dx + dy * dy).sqrt();
                    let cov = (r + 0.8 - dist).clamp(0.0, 1.0);
                    if cov <= 0.001 {
                        pixels[(y * SIZE + x) as usize] = 0;
                        continue;
                    }
                    let ny = ((y as f32 - (cy - r)) / (2.0 * r)).clamp(0.0, 1.0);
                    // Smoked obsidian-blue top transitioning into luminous sky-blue crystal bottom
                    let mut rr = 22.0 + 48.0 * ny;
                    let mut gg = 34.0 + 148.0 * ny;
                    let mut bb = 68.0 + 187.0 * ny;
                    // Specular crescent at upper-left
                    let sx = (x as f32 - 11.0) / 5.0;
                    let sy = (y as f32 - 10.0) / 3.5;
                    let spec = (1.0 - (sx * sx + sy * sy)).clamp(0.0, 1.0).powf(2.0);
                    rr = (rr + 220.0 * spec).min(255.0);
                    gg = (gg + 235.0 * spec).min(255.0);
                    bb = (bb + 255.0 * spec).min(255.0);
                    // Crisp rim
                    let rim = ((dist - (r - 1.6)) / 1.6).clamp(0.0, 1.0);
                    rr = (rr + 90.0 * rim).min(255.0);
                    gg = (gg + 125.0 * rim).min(255.0);
                    bb = (bb + 160.0 * rim).min(255.0);

                    let a = (cov * 255.0) as u32;
                    pixels[(y * SIZE + x) as usize] =
                        (a << 24) | ((rr as u32) << 16) | ((gg as u32) << 8) | (bb as u32);
                }
            }
        }

        let mask_bits = [0u8; (SIZE * SIZE / 8) as usize];
        let hbm_mask = CreateBitmap(SIZE, SIZE, 1, 1, Some(mask_bits.as_ptr() as *const _));
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(hbm_color);
        let _ = DeleteObject(hbm_mask);
        icon
    }
}
