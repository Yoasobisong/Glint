use glint_core::{GlintConfig, ThemeKind};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT, D2D1CreateFactory, ID2D1Factory1,
    ID2D1HwndRenderTarget,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWriteCreateFactory,
    IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA,
    GetClientRect, GetWindowLongPtrW, IDC_ARROW, LoadCursorW, PostMessageW, RegisterClassExW,
    SW_SHOW, SetWindowLongPtrW, ShowWindow, WM_APP, WM_CLOSE, WM_DESTROY, WM_LBUTTONUP, WM_PAINT,
    WNDCLASSEXW, WS_CAPTION, WS_OVERLAPPED, WS_SYSMENU, WS_VISIBLE,
};
use windows::core::w;

use crate::controls::SystemControls;

pub const WM_GLINT_SETTINGS_CHANGED: u32 = WM_APP + 30;
pub const WM_GLINT_SETTINGS_CLOSED: u32 = WM_APP + 31;

const WAVE_SWATCHES: [(u32, &str); 5] = [
    (0x38A3FF, "海蓝"),
    (0x5CE1E6, "冰青"),
    (0x9B7BFF, "紫霞"),
    (0xF472B6, "玫红"),
    (0x3CD39A, "薄荷"),
];

struct SettingsState {
    owner_hwnd: HWND,
    config: GlintConfig,
    autostart: bool,
    rt: ID2D1HwndRenderTarget,
    fmt_title: IDWriteTextFormat,
    fmt_body: IDWriteTextFormat,
    fmt_center: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    scale: f32,
}

/// Modern dark Direct2D + DirectWrite on-demand Settings window matching BrimDeck aesthetics.
/// Created ONLY when opened and completely destroyed on close (zero idle RAM).
pub struct SettingsWindow {
    hwnd: HWND,
}

impl SettingsWindow {
    pub fn open(owner_hwnd: HWND, config: &GlintConfig) -> windows::core::Result<Self> {
        unsafe {
            let hinst: HINSTANCE = GetModuleHandleW(None)?.into();
            let cls = w!("GlintModernSettingsClass");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(settings_wnd_proc),
                hInstance: hinst,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: cls,
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);

            let hwnd = CreateWindowExW(
                Default::default(),
                cls,
                w!("Glint 浮光 · 设置"),
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
                240,
                120,
                460,
                500,
                None,
                None,
                hinst,
                None,
            )?;

            // Enable native Win11 dark titlebar
            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const _ as *const _,
                std::mem::size_of::<i32>() as u32,
            );

            let dpi = GetDpiForWindow(hwnd).max(96) as f32;
            let scale = dpi / 96.0;
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let w_px = (rc.right - rc.left).max(1) as u32;
            let h_px = (rc.bottom - rc.top).max(1) as u32;

            let factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                dpiX: dpi,
                dpiY: dpi,
                ..Default::default()
            };
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U {
                    width: w_px,
                    height: h_px,
                },
                ..Default::default()
            };
            let rt = factory.CreateHwndRenderTarget(&rt_props, &hwnd_props)?;

            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let fmt_title = make_fmt(&dwrite, 14.0, true, false)?;
            let fmt_body = make_fmt(&dwrite, 12.5, false, false)?;
            let fmt_center = make_fmt(&dwrite, 12.0, true, true)?;
            let fmt_small = make_fmt(&dwrite, 11.0, false, false)?;

            let state = Box::new(SettingsState {
                owner_hwnd,
                config: config.clone(),
                autostart: SystemControls::is_autostart_enabled(),
                rt,
                fmt_title,
                fmt_body,
                fmt_center,
                fmt_small,
                scale,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);

            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = InvalidateRect(hwnd, None, false);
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

fn make_fmt(
    dw: &IDWriteFactory,
    size: f32,
    bold: bool,
    center: bool,
) -> windows::core::Result<IDWriteTextFormat> {
    unsafe {
        let fmt = dw.CreateTextFormat(
            w!("Microsoft YaHei UI"),
            None,
            if bold {
                DWRITE_FONT_WEIGHT_SEMI_BOLD
            } else {
                DWRITE_FONT_WEIGHT_NORMAL
            },
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("zh-CN"),
        )?;
        let _ = fmt.SetTextAlignment(if center {
            DWRITE_TEXT_ALIGNMENT_CENTER
        } else {
            DWRITE_TEXT_ALIGNMENT_LEADING
        });
        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        Ok(fmt)
    }
}

fn col(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xFF) as f32 / 255.0,
        g: ((hex >> 8) & 0xFF) as f32 / 255.0,
        b: (hex & 0xFF) as f32 / 255.0,
        a,
    }
}

fn draw_settings(st: &SettingsState) {
    unsafe {
        let rt = &st.rt;
        rt.BeginDraw();
        rt.Clear(Some(&col(0x111318, 1.0)));

        let Ok(brush) = rt.CreateSolidColorBrush(&col(0xFFFFFF, 1.0), None) else {
            let _ = rt.EndDraw(None, None);
            return;
        };

        let draw_text = |txt: &str, x: f32, y: f32, w_: f32, h_: f32, fmt: &IDWriteTextFormat, c: D2D1_COLOR_F| {
            brush.SetColor(&c);
            let wide: Vec<u16> = txt.encode_utf16().collect();
            rt.DrawText(
                &wide,
                fmt,
                &D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w_,
                    bottom: y + h_,
                },
                &brush,
                windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_NONE,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        };

        let fill_rr = |x: f32, y: f32, w_: f32, h_: f32, r: f32, c: D2D1_COLOR_F| {
            brush.SetColor(&c);
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + w_,
                        bottom: y + h_,
                    },
                    radiusX: r,
                    radiusY: r,
                },
                &brush,
            );
        };

        let stroke_rr = |x: f32, y: f32, w_: f32, h_: f32, r: f32, sw: f32, c: D2D1_COLOR_F| {
            brush.SetColor(&c);
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + w_,
                        bottom: y + h_,
                    },
                    radiusX: r,
                    radiusY: r,
                },
                &brush,
                sw,
                None,
            );
        };

        // Section 1: 3 Theme Cards (Dark, Light, Liquid Glass)
        draw_text("主题外观", 20.0, 14.0, 120.0, 22.0, &st.fmt_title, col(0xF5F5F7, 1.0));
        let themes = [
            (ThemeKind::Glass, "液态玻璃", 0x0A1220, 0x38A3FF),
            (ThemeKind::Dark, "深色", 0x000000, 0x2C2C32),
            (ThemeKind::Light, "浅色", 0xF2F4F8, 0xCBD2DF),
        ];
        for (i, (kind, name, bg, accent)) in themes.iter().enumerate() {
            let cx = 20.0 + i as f32 * 136.0;
            let cy = 44.0;
            let active = st.config.theme == *kind;
            fill_rr(cx, cy, 126.0, 58.0, 12.0, col(*bg, 1.0));
            stroke_rr(
                cx,
                cy,
                126.0,
                58.0,
                12.0,
                if active { 2.0 } else { 1.0 },
                if active {
                    col(0x0A84FF, 1.0)
                } else {
                    col(0xFFFFFF, 0.16)
                },
            );
            fill_rr(cx + 12.0, cy + 12.0, 26.0, 10.0, 5.0, col(*accent, 0.85));
            let text_col = if *kind == ThemeKind::Light {
                col(0x1D1D1F, 1.0)
            } else {
                col(0xF5F5F7, 1.0)
            };
            draw_text(name, cx + 12.0, cy + 28.0, 102.0, 22.0, &st.fmt_body, text_col);
        }

        // Section 2: Toggles
        draw_text("灵动岛行为与模块", 20.0, 118.0, 180.0, 22.0, &st.fmt_title, col(0xF5F5F7, 1.0));
        let toggles = [
            ("展开态开启 GPU 实时折射", st.config.expanded_refraction),
            ("鼠标悬停自动展开 · 移出自动收起", st.config.hover_to_expand),
            ("贴顶刘海模式（贴合屏幕最上沿）", st.config.notch_mode),
            ("显示「音乐」展开页面（默认关闭）", st.config.music_page_enabled),
            ("全屏游戏 / 视频时自动隐藏", st.config.hide_in_fullscreen),
            ("随 Windows 开机自动启动", st.autostart),
        ];
        for (i, (label, on)) in toggles.iter().enumerate() {
            let ry = 148.0 + i as f32 * 36.0;
            fill_rr(20.0, ry, 398.0, 32.0, 9.0, col(0xFFFFFF, 0.055));
            draw_text(label, 32.0, ry, 310.0, 32.0, &st.fmt_body, col(0xE8ECF4, 0.95));

            // Modern iOS/Win11 pill switch
            let sx = 370.0;
            let sy = ry + 7.0;
            fill_rr(
                sx,
                sy,
                36.0,
                18.0,
                9.0,
                if *on {
                    col(0x0A84FF, 1.0)
                } else {
                    col(0xFFFFFF, 0.18)
                },
            );
            brush.SetColor(&col(0xFFFFFF, 1.0));
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: if *on { sx + 27.0 } else { sx + 9.0 },
                        y: sy + 9.0,
                    },
                    radiusX: 6.5,
                    radiusY: 6.5,
                },
                &brush,
            );
        }

        // Section 3: Audio Wave Color Swatches
        draw_text(
            "收起态声波律动配色（LocalSend 风格）",
            20.0,
            372.0,
            300.0,
            22.0,
            &st.fmt_title,
            col(0xF5F5F7, 1.0),
        );
        for (i, (hex, name)) in WAVE_SWATCHES.iter().enumerate() {
            let sx = 20.0 + i as f32 * 81.0;
            let sy = 402.0;
            let selected = st.config.wave_color_hex == *hex;
            fill_rr(sx, sy, 73.0, 34.0, 10.0, col(*hex, if selected { 0.34 } else { 0.16 }));
            stroke_rr(
                sx,
                sy,
                73.0,
                34.0,
                10.0,
                if selected { 1.8 } else { 0.8 },
                col(*hex, if selected { 1.0 } else { 0.45 }),
            );
            draw_text(name, sx, sy, 73.0, 34.0, &st.fmt_center, col(0xF5F5F7, 1.0));
        }

        draw_text(
            "快捷键：Alt+G 展开/收起  ·  Alt+A 小助手占位  ·  关闭本窗自动释放全部资源",
            20.0,
            442.0,
            400.0,
            18.0,
            &st.fmt_small,
            col(0x9AA6BC, 0.8),
        );

        let _ = rt.EndDraw(None, None);
    }
}

fn handle_click(hwnd: HWND, st: &mut SettingsState, x: f32, y: f32) {
    let mut changed = false;

    // Theme cards
    if (44.0..=102.0).contains(&y) {
        let kinds = [ThemeKind::Glass, ThemeKind::Dark, ThemeKind::Light];
        for (i, &k) in kinds.iter().enumerate() {
            let cx = 20.0 + i as f32 * 136.0;
            if (cx..=cx + 126.0).contains(&x) {
                st.config.theme = k;
                changed = true;
            }
        }
    }

    // 6 Toggle rows
    for i in 0..6usize {
        let ry = 148.0 + i as f32 * 36.0;
        if (20.0..=418.0).contains(&x) && (ry..=ry + 32.0).contains(&y) {
            match i {
                0 => st.config.expanded_refraction = !st.config.expanded_refraction,
                1 => st.config.hover_to_expand = !st.config.hover_to_expand,
                2 => st.config.notch_mode = !st.config.notch_mode,
                3 => st.config.music_page_enabled = !st.config.music_page_enabled,
                4 => st.config.hide_in_fullscreen = !st.config.hide_in_fullscreen,
                5 => {
                    st.autostart = !st.autostart;
                    SystemControls::set_autostart(st.autostart);
                }
                _ => {}
            }
            changed = true;
        }
    }

    // 5 Wave color swatches
    if (402.0..=436.0).contains(&y) {
        for (i, (hex, _)) in WAVE_SWATCHES.iter().enumerate() {
            let sx = 20.0 + i as f32 * 81.0;
            if (sx..=sx + 73.0).contains(&x) {
                st.config.wave_color_hex = *hex;
                changed = true;
            }
        }
    }

    if changed {
        let _ = st.config.save(&GlintConfig::default_path());
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
            let _ = PostMessageW(st.owner_hwnd, WM_GLINT_SETTINGS_CHANGED, WPARAM(0), LPARAM(0));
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
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            unsafe {
                let _ = BeginPaint(hwnd, &mut ps);
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;
                if !ptr.is_null() {
                    draw_settings(&*ptr);
                }
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut SettingsState;
            if !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / st.scale;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / st.scale;
                handle_click(hwnd, st, x, y);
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
