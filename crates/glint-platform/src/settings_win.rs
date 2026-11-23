use glint_core::{GlintConfig, ThemeKind};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_AUTORADIOBUTTON, BS_GROUPBOX, BS_PUSHBUTTON,
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, IDC_ARROW, LoadCursorW,
    PostMessageW, RegisterClassExW, SW_SHOW, SendMessageW, SetWindowLongPtrW, GetWindowLongPtrW,
    GWLP_USERDATA, WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY, WNDCLASSEXW, WS_CAPTION, WS_CHILD,
    WS_GROUP, WS_OVERLAPPED, WS_SYSMENU, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use crate::controls::SystemControls;

pub const WM_GLINT_SETTINGS_CHANGED: u32 = WM_APP + 30;
pub const WM_GLINT_SETTINGS_CLOSED: u32 = WM_APP + 31;

const ID_THEME_GLASS: i32 = 201;
const ID_THEME_DARK: i32 = 202;
const ID_THEME_LIGHT: i32 = 203;
const ID_EXPANDED_REFRACT: i32 = 210;
const ID_MUSIC_PAGE: i32 = 211;
const ID_HIDE_FULLSCREEN: i32 = 212;
const ID_AUTOSTART: i32 = 213;
const ID_WAVE_BLUE: i32 = 220;
const ID_WAVE_CYAN: i32 = 221;
const ID_WAVE_VIOLET: i32 = 222;
const ID_WAVE_ROSE: i32 = 223;
const ID_WAVE_MINT: i32 = 224;
const ID_CLOSE_BTN: i32 = 299;

struct SettingsState {
    owner_hwnd: HWND,
    config: GlintConfig,
}

/// On-demand native Win32 Settings window:
/// Created ONLY when requested and completely destroyed on close (zero idle RAM).
pub struct SettingsWindow {
    hwnd: HWND,
}

impl SettingsWindow {
    pub fn open(owner_hwnd: HWND, config: &GlintConfig) -> windows::core::Result<Self> {
        unsafe {
            let hinst: HINSTANCE = GetModuleHandleW(None)?.into();
            let cls = w!("GlintSettingsWindowClass");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(settings_wnd_proc),
                hInstance: hinst,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(16 as *mut _),
                lpszClassName: cls,
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);

            let hwnd = CreateWindowExW(
                Default::default(),
                cls,
                w!("Glint 浮光 · 设置"),
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
                260,
                160,
                400,
                390,
                None,
                None,
                hinst,
                None,
            )?;

            let state = Box::new(SettingsState {
                owner_hwnd,
                config: config.clone(),
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);

            let make_ctrl = |class: PCWSTR, text: &str, style: u32, x: i32, y: i32, w_: i32, h_: i32, id: i32| -> HWND {
                let mut wt: Vec<u16> = text.encode_utf16().collect();
                wt.push(0);
                CreateWindowExW(
                    Default::default(),
                    class,
                    PCWSTR(wt.as_ptr()),
                    windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                        WS_CHILD.0 | WS_VISIBLE.0 | style,
                    ),
                    x,
                    y,
                    w_,
                    h_,
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::HMENU(id as isize as *mut _),
                    hinst,
                    None,
                )
                .unwrap_or_default()
            };

            let set_chk = |h: HWND, checked: bool| {
                let _ = SendMessageW(h, BM_SETCHECK, WPARAM(if checked { 1 } else { 0 }), LPARAM(0));
            };

            // Theme group (strictly 3 themes: Glass, Dark, Light)
            make_ctrl(w!("BUTTON"), "主题外观（深色 / 浅色 / 液态玻璃）", BS_GROUPBOX as u32, 16, 12, 352, 62, 0);
            let rb_glass = make_ctrl(w!("BUTTON"), "液态玻璃", BS_AUTORADIOBUTTON as u32 | WS_GROUP.0, 28, 38, 96, 24, ID_THEME_GLASS);
            let rb_dark = make_ctrl(w!("BUTTON"), "深色", BS_AUTORADIOBUTTON as u32, 138, 38, 80, 24, ID_THEME_DARK);
            let rb_light = make_ctrl(w!("BUTTON"), "浅色", BS_AUTORADIOBUTTON as u32, 232, 38, 80, 24, ID_THEME_LIGHT);
            set_chk(rb_glass, config.theme == ThemeKind::Glass);
            set_chk(rb_dark, config.theme == ThemeKind::Dark);
            set_chk(rb_light, config.theme == ThemeKind::Light);

            // Behavior & Module toggles
            make_ctrl(w!("BUTTON"), "功能与材质", BS_GROUPBOX as u32, 16, 84, 352, 138, 0);
            let chk_refract = make_ctrl(w!("BUTTON"), "展开态开启 GPU 实时玻璃折射", BS_AUTOCHECKBOX as u32, 28, 108, 300, 24, ID_EXPANDED_REFRACT);
            let chk_music = make_ctrl(w!("BUTTON"), "显示「音乐」展开页面（默认关闭）", BS_AUTOCHECKBOX as u32, 28, 136, 300, 24, ID_MUSIC_PAGE);
            let chk_fs = make_ctrl(w!("BUTTON"), "全屏应用时自动隐藏灵动岛", BS_AUTOCHECKBOX as u32, 28, 164, 300, 24, ID_HIDE_FULLSCREEN);
            let chk_auto = make_ctrl(w!("BUTTON"), "随 Windows 开机自动启动", BS_AUTOCHECKBOX as u32, 28, 192, 300, 24, ID_AUTOSTART);
            set_chk(chk_refract, config.expanded_refraction);
            set_chk(chk_music, config.music_page_enabled);
            set_chk(chk_fs, config.hide_in_fullscreen);
            set_chk(chk_auto, SystemControls::is_autostart_enabled());

            // Audio wave accent color swatches
            make_ctrl(w!("BUTTON"), "收起态声波律动配色（LocalSend 风格）", BS_GROUPBOX as u32, 16, 232, 352, 64, 0);
            make_ctrl(w!("BUTTON"), "海蓝", BS_PUSHBUTTON as u32, 28, 258, 58, 26, ID_WAVE_BLUE);
            make_ctrl(w!("BUTTON"), "冰青", BS_PUSHBUTTON as u32, 94, 258, 58, 26, ID_WAVE_CYAN);
            make_ctrl(w!("BUTTON"), "紫霞", BS_PUSHBUTTON as u32, 160, 258, 58, 26, ID_WAVE_VIOLET);
            make_ctrl(w!("BUTTON"), "玫红", BS_PUSHBUTTON as u32, 226, 258, 58, 26, ID_WAVE_ROSE);
            make_ctrl(w!("BUTTON"), "薄荷", BS_PUSHBUTTON as u32, 292, 258, 58, 26, ID_WAVE_MINT);

            make_ctrl(w!("BUTTON"), "完成并释放窗口", BS_PUSHBUTTON as u32, 224, 308, 144, 30, ID_CLOSE_BTN);

            let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(hwnd, SW_SHOW);
            Ok(Self { hwnd })
        }
    }

    pub fn close(self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut SettingsState;
            if !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                let ctrl_hwnd = HWND(lparam.0 as *mut _);
                let is_checked = || unsafe {
                    SendMessageW(ctrl_hwnd, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == 1
                };
                let mut changed = true;
                match id {
                    ID_THEME_GLASS => st.config.theme = ThemeKind::Glass,
                    ID_THEME_DARK => st.config.theme = ThemeKind::Dark,
                    ID_THEME_LIGHT => st.config.theme = ThemeKind::Light,
                    ID_EXPANDED_REFRACT => st.config.expanded_refraction = is_checked(),
                    ID_MUSIC_PAGE => st.config.music_page_enabled = is_checked(),
                    ID_HIDE_FULLSCREEN => st.config.hide_in_fullscreen = is_checked(),
                    ID_AUTOSTART => {
                        SystemControls::set_autostart(is_checked());
                        changed = false;
                    }
                    ID_WAVE_BLUE => st.config.wave_color_hex = 0x38A3FF,
                    ID_WAVE_CYAN => st.config.wave_color_hex = 0x5CE1E6,
                    ID_WAVE_VIOLET => st.config.wave_color_hex = 0x9B7BFF,
                    ID_WAVE_ROSE => st.config.wave_color_hex = 0xF472B6,
                    ID_WAVE_MINT => st.config.wave_color_hex = 0x3CD39A,
                    ID_CLOSE_BTN => {
                        unsafe {
                            let _ = DestroyWindow(hwnd);
                        }
                        return LRESULT(0);
                    }
                    _ => changed = false,
                }
                if changed {
                    let _ = st.config.save(&GlintConfig::default_path());
                    unsafe {
                        let _ = PostMessageW(
                            st.owner_hwnd,
                            WM_GLINT_SETTINGS_CHANGED,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let ptr = unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) } as *mut SettingsState;
            if !ptr.is_null() {
                let st = unsafe { Box::from_raw(ptr) };
                unsafe {
                    let _ = PostMessageW(
                        st.owner_hwnd,
                        WM_GLINT_SETTINGS_CLOSED,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
