use std::sync::Arc;
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, SelectObject};
use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON, SHGetFileInfoW};
use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx};
pub(super) fn extract_exe_icon_16x16(exe_path: &str) -> Option<Arc<Vec<u8>>> {
    let mut wide: Vec<u16> = exe_path.encode_utf16().collect();
    wide.push(0);
    unsafe {
        let mut shfi = SHFILEINFOW::default();
        let res = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut shfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_SMALLICON,
        );
        if res == 0 || shfi.hIcon.0.is_null() {
            return None;
        }
        let hicon = shfi.hIcon;
        let out = rasterize_hicon_16x16(hicon);
        let _ = DestroyIcon(hicon);
        out
    }
}

unsafe fn rasterize_hicon_16x16(
    hicon: windows::Win32::UI::WindowsAndMessaging::HICON,
) -> Option<Arc<Vec<u8>>> {
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.0.is_null() {
            return None;
        }
        let render_on_bg = |bg: u8| -> Option<Vec<u8>> {
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: 16,
                    biHeight: -16, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let Ok(hbmp) = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                return None;
            };
            if bits.is_null() {
                let _ = DeleteObject(hbmp);
                return None;
            }
            let slice = std::slice::from_raw_parts_mut(bits as *mut u8, 16 * 16 * 4);
            slice.fill(bg);
            let old = SelectObject(dc, hbmp);
            let ok = DrawIconEx(dc, 0, 0, hicon, 16, 16, 0, None, DI_NORMAL).is_ok();
            let result = if ok { Some(slice.to_vec()) } else { None };
            SelectObject(dc, old);
            let _ = DeleteObject(hbmp);
            result
        };

        let on_black = render_on_bg(0x00);
        let on_white = render_on_bg(0xFF);
        let _ = DeleteDC(dc);

        let (black, white) = (on_black?, on_white?);
        let mut pbgra = vec![0u8; 16 * 16 * 4];
        let mut any_visible = false;
        for i in (0..pbgra.len()).step_by(4) {
            // Double-background alpha recovery works identically for 32-bit alpha & legacy AND-mask icons!
            // On black: out = C_premul; on white: out = C_premul + (255 - A)
            // => A = 255 - (white - black)
            let db = white[i].saturating_sub(black[i]);
            let dg = white[i + 1].saturating_sub(black[i + 1]);
            let dr = white[i + 2].saturating_sub(black[i + 2]);
            let diff = ((db as u16 + dg as u16 + dr as u16) / 3) as u8;
            let a = 255u8.saturating_sub(diff);
            if a > 0 {
                any_visible = true;
            }
            pbgra[i] = black[i].min(a);
            pbgra[i + 1] = black[i + 1].min(a);
            pbgra[i + 2] = black[i + 2].min(a);
            pbgra[i + 3] = a;
        }
        if any_visible {
            Some(Arc::new(pbgra))
        } else {
            None
        }
    }
}
