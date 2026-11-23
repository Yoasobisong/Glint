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
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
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

const SIDEBAR_W: f32 = 176.0;
const NAV_ITEMS: [&str; 5] = [
    "外观与主题",
    "常规与交互",
    "模块管理",
    "中转站与 Agent",
    "关于 Glint",
];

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
    active_tab: usize,
    rt: ID2D1HwndRenderTarget,
    fmt_brand: IDWriteTextFormat,
    fmt_title: IDWriteTextFormat,
    fmt_body: IDWriteTextFormat,
    fmt_center: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    scale: f32,
}

/// BrimDeck-faithful 2-pane Sidebar Dark Settings Window (Direct2D + DirectWrite).
/// Created strictly ON DEMAND and completely destroyed on close (zero idle RAM).
pub struct SettingsWindow {
    hwnd: HWND,
}

impl SettingsWindow {
    pub fn open(owner_hwnd: HWND, config: &GlintConfig) -> windows::core::Result<Self> {
        unsafe {
            let hinst: HINSTANCE = GetModuleHandleW(None)?.into();
            let cls = w!("GlintSidebarSettingsClass");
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
                220,
                110,
                740,
                530,
                None,
                None,
                hinst,
                None,
            )?;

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

            let mk = |sz: f32, wgt, align| -> windows::core::Result<IDWriteTextFormat> {
                let f = dwrite.CreateTextFormat(
                    w!("Microsoft YaHei UI"),
                    None,
                    wgt,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    sz,
                    w!("zh-CN"),
                )?;
                let _ = f.SetTextAlignment(align);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                Ok(f)
            };

            let state = Box::new(SettingsState {
                owner_hwnd,
                config: config.clone(),
                autostart: SystemControls::is_autostart_enabled(),
                active_tab: 0,
                rt,
                fmt_brand: mk(21.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING)?,
                fmt_title: mk(16.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING)?,
                fmt_body: mk(12.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING)?,
                fmt_center: mk(12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER)?,
                fmt_small: mk(11.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING)?,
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

fn c(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xFF) as f32 / 255.0,
        g: ((hex >> 8) & 0xFF) as f32 / 255.0,
        b: (hex & 0xFF) as f32 / 255.0,
        a,
    }
}

fn fill_rr(rt: &ID2D1HwndRenderTarget, x: f32, y: f32, w: f32, h: f32, r: f32, col: D2D1_COLOR_F) {
    unsafe {
        if let Ok(b) = rt.CreateSolidColorBrush(&col, None) {
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                radiusX: r,
                radiusY: r,
            };
            rt.FillRoundedRectangle(&rr, &b);
        }
    }
}

fn stroke_rr(
    rt: &ID2D1HwndRenderTarget,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    sw: f32,
    col: D2D1_COLOR_F,
) {
    unsafe {
        if let Ok(b) = rt.CreateSolidColorBrush(&col, None) {
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                radiusX: r,
                radiusY: r,
            };
            rt.DrawRoundedRectangle(&rr, &b, sw, None);
        }
    }
}

fn text(
    rt: &ID2D1HwndRenderTarget,
    fmt: &IDWriteTextFormat,
    s: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    col: D2D1_COLOR_F,
) {
    let wide: Vec<u16> = s.encode_utf16().collect();
    let r = D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    };
    unsafe {
        if let Ok(b) = rt.CreateSolidColorBrush(&col, None) {
            rt.DrawText(&wide, fmt, &r, &b, Default::default(), Default::default());
        }
    }
}

fn draw_toggle_row(
    st: &SettingsState,
    x: f32,
    y: f32,
    w: f32,
    title: &str,
    sub: &str,
    on: bool,
) {
    fill_rr(&st.rt, x, y, w, 54.0, 11.0, c(0x181A20, 1.0));
    stroke_rr(&st.rt, x, y, w, 54.0, 11.0, 0.8, c(0x282C36, 1.0));
    text(&st.rt, &st.fmt_body, title, x + 14.0, y + 6.0, w - 90.0, 22.0, c(0xF2F3F7, 1.0));
    text(&st.rt, &st.fmt_small, sub, x + 14.0, y + 27.0, w - 90.0, 18.0, c(0x8D93A2, 1.0));

    let sw_x = x + w - 58.0;
    let sw_y = y + 15.0;
    fill_rr(&st.rt, sw_x, sw_y, 44.0, 24.0, 12.0, if on { c(0x2584FF, 1.0) } else { c(0x323642, 1.0) });
    unsafe {
        if let Ok(b) = st.rt.CreateSolidColorBrush(&c(0xFFFFFF, 1.0), None) {
            let cx = if on { sw_x + 32.0 } else { sw_x + 12.0 };
            st.rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: sw_y + 12.0 },
                    radiusX: 9.0,
                    radiusY: 9.0,
                },
                &b,
            );
        }
    }
}

fn draw_info_card(st: &SettingsState, x: f32, y: f32, w: f32, title: &str, sub: &str) {
    fill_rr(&st.rt, x, y, w, 54.0, 11.0, c(0x16181E, 1.0));
    stroke_rr(&st.rt, x, y, w, 54.0, 11.0, 0.8, c(0x242832, 1.0));
    text(&st.rt, &st.fmt_body, title, x + 14.0, y + 6.0, w - 28.0, 22.0, c(0xE8EAF0, 1.0));
    text(&st.rt, &st.fmt_small, sub, x + 14.0, y + 27.0, w - 28.0, 18.0, c(0x8B91A0, 1.0));
}

fn paint(st: &SettingsState) {
    let sz = unsafe { st.rt.GetSize() };
    let w = sz.width;
    let h = sz.height;
    let cx = SIDEBAR_W + 28.0;
    let cw = (w - cx - 28.0).max(260.0);

    unsafe {
        st.rt.BeginDraw();
        st.rt.Clear(Some(&c(0x101115, 1.0)));

        // Left Sidebar (matching BrimDeck SettingsWindow.cs 176px sidebar + brand mark!)
        fill_rr(&st.rt, 0.0, 0.0, SIDEBAR_W, h, 0.0, c(0x16171C, 1.0));
        if let Ok(div) = st.rt.CreateSolidColorBrush(&c(0x252832, 1.0), None) {
            st.rt.DrawLine(
                D2D_POINT_2F { x: SIDEBAR_W, y: 0.0 },
                D2D_POINT_2F { x: SIDEBAR_W, y: h },
                &div,
                1.0,
                None,
            );
        }
        // Brand wordmark "Glint" + coral status dot (just like BrimDeck.Brand!)
        text(&st.rt, &st.fmt_brand, "Glint", 22.0, 22.0, 80.0, 28.0, c(0xF5F6FA, 1.0));
        if let Ok(dot) = st.rt.CreateSolidColorBrush(&c(0xE5A385, 1.0), None) {
            st.rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: 86.0, y: 28.0 },
                    radiusX: 3.5,
                    radiusY: 3.5,
                },
                &dot,
            );
        }
        text(&st.rt, &st.fmt_small, "浮光 · Rust 原生", 22.0, 50.0, 130.0, 16.0, c(0x7E8494, 1.0));
        fill_rr(&st.rt, 22.0, 72.0, 32.0, 1.5, 0.75, c(0x5B9BFF, 0.65));

        // Sidebar navigation items
        for (i, label) in NAV_ITEMS.iter().enumerate() {
            let ny = 92.0 + i as f32 * 38.0;
            let active = st.active_tab == i;
            if active {
                fill_rr(&st.rt, 12.0, ny, SIDEBAR_W - 24.0, 32.0, 8.0, c(0x242834, 1.0));
                fill_rr(&st.rt, 16.0, ny + 8.0, 3.0, 16.0, 1.5, c(0x38A3FF, 1.0));
            }
            text(
                &st.rt,
                &st.fmt_body,
                label,
                28.0,
                ny,
                SIDEBAR_W - 44.0,
                32.0,
                if active { c(0xFFFFFF, 1.0) } else { c(0x9BA1B0, 1.0) },
            );
        }

        // Right Content Area per tab
        text(&st.rt, &st.fmt_title, NAV_ITEMS[st.active_tab], cx, 22.0, cw, 28.0, c(0xF4F5F8, 1.0));

        match st.active_tab {
            0 => {
                // Tab 0: 外观与主题
                text(&st.rt, &st.fmt_small, "面板主题（严格保留 3 套）", cx, 62.0, cw, 18.0, c(0x9AA0AE, 1.0));
                let themes = [
                    (ThemeKind::Dark, "深色 Dark"),
                    (ThemeKind::Light, "浅色 Light"),
                    (ThemeKind::Glass, "液态玻璃 Glass"),
                ];
                let tw = (cw - 16.0) / 3.0;
                for (i, (tk, lbl)) in themes.iter().enumerate() {
                    let tx = cx + i as f32 * (tw + 8.0);
                    let on = st.config.theme == *tk;
                    fill_rr(&st.rt, tx, 84.0, tw, 36.0, 10.0, if on { c(0x2584FF, 1.0) } else { c(0x181A20, 1.0) });
                    if !on {
                        stroke_rr(&st.rt, tx, 84.0, tw, 36.0, 10.0, 0.8, c(0x282C36, 1.0));
                    }
                    text(&st.rt, &st.fmt_center, lbl, tx, 84.0, tw, 36.0, if on { c(0xFFFFFF, 1.0) } else { c(0xC2C7D4, 1.0) });
                }

                // Style selector: Capsule vs Notch
                text(&st.rt, &st.fmt_small, "顶部形态（胶囊 / 贴边刘海凹肩）", cx, 134.0, cw, 18.0, c(0x9AA0AE, 1.0));
                let sw = (cw - 8.0) * 0.5;
                for (i, (is_notch, lbl)) in [(false, "悬浮胶囊 Capsule"), (true, "顶边刘海 Notch（凹肩）")].iter().enumerate() {
                    let sx = cx + i as f32 * (sw + 8.0);
                    let on = st.config.notch_mode == *is_notch;
                    fill_rr(&st.rt, sx, 156.0, sw, 34.0, 10.0, if on { c(0x2584FF, 1.0) } else { c(0x181A20, 1.0) });
                    if !on {
                        stroke_rr(&st.rt, sx, 156.0, sw, 34.0, 10.0, 0.8, c(0x282C36, 1.0));
                    }
                    text(&st.rt, &st.fmt_center, lbl, sx, 156.0, sw, 34.0, if on { c(0xFFFFFF, 1.0) } else { c(0xC2C7D4, 1.0) });
                }

                draw_toggle_row(
                    st,
                    cx,
                    206.0,
                    cw,
                    "展开态实时液态玻璃折射",
                    "DXGI 显存直通零拷贝折射，拖窗自动无缝回退，默认开启",
                    st.config.expanded_refraction,
                );

                // Wave color swatches
                text(&st.rt, &st.fmt_small, "收起态声波律动配色（展开时 180ms 平滑淡出）", cx, 276.0, cw, 18.0, c(0x9AA0AE, 1.0));
                fill_rr(&st.rt, cx, 298.0, cw, 58.0, 11.0, c(0x181A20, 1.0));
                stroke_rr(&st.rt, cx, 298.0, cw, 58.0, 11.0, 0.8, c(0x282C36, 1.0));
                for (i, (hex, name)) in WAVE_SWATCHES.iter().enumerate() {
                    let sx = cx + 28.0 + i as f32 * 88.0;
                    let sy = 320.0;
                    let selected = st.config.wave_color_hex == *hex;
                    if let Ok(b) = st.rt.CreateSolidColorBrush(&c(*hex, 1.0), None) {
                        st.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: sx, y: sy }, radiusX: 11.0, radiusY: 11.0 }, &b);
                    }
                    if selected {
                        if let Ok(w_b) = st.rt.CreateSolidColorBrush(&c(0xFFFFFF, 0.95), None) {
                            st.rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: sx, y: sy }, radiusX: 14.5, radiusY: 14.5 }, &w_b, 1.8, None);
                        }
                    }
                    text(&st.rt, &st.fmt_small, name, sx - 20.0, sy + 16.0, 40.0, 16.0, c(0xB4BAC8, 1.0));
                }
            }
            1 => {
                // Tab 1: 常规与交互
                draw_toggle_row(
                    st,
                    cx,
                    66.0,
                    cw,
                    "鼠标悬停自动展开（140ms 触发 / 300ms 移出收起）",
                    "关闭后仅支持单击或快捷键展开，滚轮始终可切页",
                    st.config.hover_to_expand,
                );
                draw_toggle_row(
                    st,
                    cx,
                    132.0,
                    cw,
                    "全屏应用自动隐藏（游戏 / 全屏视频免打扰）",
                    "检测到前台全屏窗口时自动隐藏并降至极低开销",
                    st.config.hide_in_fullscreen,
                );
                draw_toggle_row(
                    st,
                    cx,
                    198.0,
                    cw,
                    "随 Windows 开机自启动",
                    "写入当前用户 Run 注册表项，无 UAC 弹窗",
                    st.autostart,
                );
                draw_info_card(
                    st,
                    cx,
                    270.0,
                    cw,
                    "全局快捷键：Alt + G 展开/收起  ·  Alt + A 唤起小助手",
                    "按 Esc 依次关闭搜索框 / 监控详情 / 面板；仅点击触发水波纹，切页无波纹",
                );
            }
            2 => {
                // Tab 2: 模块管理
                draw_info_card(
                    st,
                    cx,
                    66.0,
                    cw,
                    "默认启用 6 大模块",
                    "控制台（含内嵌音乐卡）、硬件监控、中转站、用量、Agent、小助手",
                );
                draw_toggle_row(
                    st,
                    cx,
                    132.0,
                    cw,
                    "独立音乐页面（页签栏显示）",
                    "保留能力、默认关闭；控制台左上角已内置 iOS 风格音乐卡片",
                    st.config.music_page_enabled,
                );
                draw_info_card(
                    st,
                    cx,
                    198.0,
                    cw,
                    "小助手模块 · 空壳占位",
                    "已预留 Alt+A 快捷键入口与 VoiceProvider 语音插槽（面向 deepseek-voice）",
                );
            }
            3 => {
                // Tab 3: 中转站与 Agent
                draw_info_card(
                    st,
                    cx,
                    66.0,
                    cw,
                    "剪贴板与自动粘贴",
                    "支持文本与截图（CF_DIB 缩略图）3 列卡片网格，单击自动发送 Ctrl+V 粘贴到原窗口",
                );
                draw_info_card(
                    st,
                    cx,
                    132.0,
                    cw,
                    "LocalSend 局域网互传（UDP 224.0.0.167:53317 / HTTP v2）",
                    "接收文件自动保存至 Downloads\\Glint，收起态显示液态青光传输光带",
                );
                draw_info_card(
                    st,
                    cx,
                    198.0,
                    cw,
                    "Agent 独立水滴球（永不合并操场形）",
                    "收起态横向排布、展开态自动竖排为 52×52 独立球面折射水滴，自动监听 Claude/Codex/Antigravity",
                );
            }
            _ => {
                // Tab 4: 关于 Glint
                draw_info_card(
                    st,
                    cx,
                    66.0,
                    cw,
                    "Glint（浮光）v1.0 — 原生 Rust Windows 11 灵动岛",
                    "Rust 2024 + Win32 + DirectComposition + D3D11 HLSL + Direct2D/DirectWrite + DXGI GPU→GPU",
                );
                draw_info_card(
                    st,
                    cx,
                    132.0,
                    cw,
                    "极致零负担架构",
                    "按需帧率（静止 0 FPS）、独立设置窗关闭即彻底销毁、常驻内存 ~10–15 MB",
                );
            }
        }

        // Bottom Close Button
        let close_x = cx + cw - 110.0;
        let close_y = h - 52.0;
        fill_rr(&st.rt, close_x, close_y, 110.0, 34.0, 9.0, c(0x232732, 1.0));
        text(&st.rt, &st.fmt_center, "完成并释放内存", close_x, close_y, 110.0, 34.0, c(0xECEEF5, 1.0));
        let _ = st.rt.EndDraw(None, None);
    }
}

fn handle_click(hwnd: HWND, st: &mut SettingsState, x: f32, y: f32) {
    let sz = unsafe { st.rt.GetSize() };
    let w = sz.width;
    let h = sz.height;
    let cx = SIDEBAR_W + 28.0;
    let cw = (w - cx - 28.0).max(260.0);

    // Sidebar tab clicks
    if x < SIDEBAR_W {
        for i in 0..NAV_ITEMS.len() {
            let ny = 92.0 + i as f32 * 38.0;
            if y >= ny && y <= ny + 32.0 {
                st.active_tab = i;
                unsafe { let _ = InvalidateRect(hwnd, None, false); }
                return;
            }
        }
        return;
    }

    // Bottom close button
    let close_x = cx + cw - 110.0;
    let close_y = h - 52.0;
    if x >= close_x && x <= close_x + 110.0 && y >= close_y && y <= close_y + 34.0 {
        unsafe { let _ = DestroyWindow(hwnd); }
        return;
    }

    let mut changed = false;
    match st.active_tab {
        0 => {
            // Themes
            if (84.0..=120.0).contains(&y) && x >= cx && x <= cx + cw {
                let tw = (cw - 16.0) / 3.0;
                let idx = ((x - cx) / (tw + 8.0)).floor() as usize;
                let next = match idx {
                    0 => ThemeKind::Dark,
                    1 => ThemeKind::Light,
                    _ => ThemeKind::Glass,
                };
                if st.config.theme != next {
                    st.config.theme = next;
                    changed = true;
                }
            }
            // Capsule vs Notch
            if (156.0..=190.0).contains(&y) && x >= cx && x <= cx + cw {
                let sw = (cw - 8.0) * 0.5;
                let next_notch = x >= cx + sw + 4.0;
                if st.config.notch_mode != next_notch {
                    st.config.notch_mode = next_notch;
                    changed = true;
                }
            }
            // Expanded refraction toggle
            if (206.0..=260.0).contains(&y) && x >= cx && x <= cx + cw {
                st.config.expanded_refraction = !st.config.expanded_refraction;
                changed = true;
            }
            // Wave color swatches
            if (298.0..=356.0).contains(&y) {
                for (i, (hex, _)) in WAVE_SWATCHES.iter().enumerate() {
                    let sx = cx + 28.0 + i as f32 * 88.0;
                    if (x - sx).abs() <= 24.0 {
                        st.config.wave_color_hex = *hex;
                        changed = true;
                    }
                }
            }
        }
        1 => {
            if (66.0..=120.0).contains(&y) && x >= cx && x <= cx + cw {
                st.config.hover_to_expand = !st.config.hover_to_expand;
                changed = true;
            } else if (132.0..=186.0).contains(&y) && x >= cx && x <= cx + cw {
                st.config.hide_in_fullscreen = !st.config.hide_in_fullscreen;
                changed = true;
            } else if (198.0..=252.0).contains(&y) && x >= cx && x <= cx + cw {
                st.autostart = !st.autostart;
                SystemControls::set_autostart(st.autostart);
                changed = true;
            }
        }
        2 => {
            if (132.0..=186.0).contains(&y) && x >= cx && x <= cx + cw {
                st.config.music_page_enabled = !st.config.music_page_enabled;
                changed = true;
            }
        }
        _ => {}
    }

    if changed {
        let _ = st.config.save(&GlintConfig::default_path());
        unsafe {
            let _ = PostMessageW(st.owner_hwnd, WM_GLINT_SETTINGS_CHANGED, WPARAM(0), LPARAM(0));
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut SettingsState;
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            unsafe {
                let _ = BeginPaint(hwnd, &mut ps);
                if !ptr.is_null() {
                    paint(&*ptr);
                }
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if !ptr.is_null() {
                let st = unsafe { &mut *ptr };
                let x = ((lparam.0 & 0xFFFF) as i16 as f32) / st.scale;
                let y = (((lparam.0 >> 16) & 0xFFFF) as i16 as f32) / st.scale;
                handle_click(hwnd, st, x, y);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            unsafe { let _ = DestroyWindow(hwnd); }
            LRESULT(0)
        }
        WM_DESTROY => {
            if !ptr.is_null() {
                let boxed = unsafe { Box::from_raw(ptr) };
                unsafe {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    let _ = PostMessageW(boxed.owner_hwnd, WM_GLINT_SETTINGS_CLOSED, WPARAM(0), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
