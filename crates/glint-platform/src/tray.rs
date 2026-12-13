use glint_core::ThemeKind;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    HICON, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, SetForegroundWindow,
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
    locale: String,
}

fn write_tip(nid: &mut NOTIFYICONDATAW, locale: &str) {
    let tip = glint_core::locale::label("Glint 浮光 · 液态玻璃灵动岛", locale);
    nid.szTip.fill(0);
    let limit = nid.szTip.len() - 1;
    for (slot, unit) in nid.szTip.iter_mut().take(limit).zip(tip.encode_utf16()) { *slot = unit; }
}

impl TrayIcon {
    pub fn new(hwnd: HWND, locale: &str) -> Self {
        let icon = crate::app_icon::owned_icon(32);
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_GLINT_TRAY,
            hIcon: icon,
            ..Default::default()
        };
        write_tip(&mut nid, locale);

        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid).as_bool() };
        Self { hwnd, icon, added, locale: locale.into() }
    }

    pub fn set_locale(&mut self, locale: &str) {
        if self.locale == locale { return; }
        self.locale = locale.into();
        if !self.added { return; }
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd, uID: 1, uFlags: NIF_TIP, ..Default::default()
        };
        write_tip(&mut nid, locale);
        unsafe { let _ = Shell_NotifyIconW(NIM_MODIFY, &nid); }
    }

    pub fn set_visible(&mut self, visible: bool) {
        if visible == self.added { return; }
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd, uID: 1, uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_GLINT_TRAY, hIcon: self.icon, ..Default::default()
        };
        write_tip(&mut nid, &self.locale);
        if unsafe { Shell_NotifyIconW(if visible { NIM_ADD } else { NIM_DELETE }, &nid).as_bool() } { self.added = visible; }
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
                let mut wide: Vec<u16> = glint_core::locale::label(label, &self.locale).encode_utf16().collect();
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tray_tooltip_follows_language_and_keeps_its_terminator() {
        let mut nid = NOTIFYICONDATAW::default();
        for (locale, expected) in [("en-US", "Glint · liquid glass island"), ("zh-CN", "Glint 浮光 · 液态玻璃灵动岛")] {
            write_tip(&mut nid, locale);
            let len = nid.szTip.iter().position(|c| *c == 0).unwrap();
            assert_eq!(String::from_utf16_lossy(&nid.szTip[..len]), expected);
            assert!(nid.szTip[len..].iter().all(|c| *c == 0));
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
