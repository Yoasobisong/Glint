//! One supplied artwork for the executable, window classes and notification area.
//! The ICO is embedded; no image file or original clipboard path is read at runtime.
use std::sync::OnceLock;
use windows::Win32::{
    Foundation::HINSTANCE,
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::{
        CreateIconFromResourceEx, HICON, IMAGE_ICON, LR_DEFAULTCOLOR, LR_SHARED, LoadImageW,
    },
};
use windows::core::PCWSTR;

const ICON: &[u8] = include_bytes!("../assets/icons/glint.ico");
const RESOURCE_ID: usize = 1;

fn frame(bytes: &[u8], requested: u32) -> Option<&[u8]> {
    let header = bytes.get(..6)?;
    if header[..4] != [0, 0, 1, 0] {
        return None;
    }
    let count = u16::from_le_bytes([header[4], header[5]]) as usize;
    let entries = bytes.get(6..6usize.checked_add(count.checked_mul(16)?)?)?;
    let mut best = None;
    for entry in entries.chunks_exact(16) {
        let w = if entry[0] == 0 { 256 } else { entry[0] as u32 };
        let h = if entry[1] == 0 { 256 } else { entry[1] as u32 };
        if w != h {
            continue;
        }
        let length = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
        let offset = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
        let image = bytes.get(offset..offset.checked_add(length)?)?;
        let score = (u8::from(w < requested), w.abs_diff(requested));
        if best.as_ref().is_none_or(|(previous, _)| score < *previous) {
            best = Some((score, image));
        }
    }
    best.map(|(_, image)| image)
}

/// New owned handle, to be destroyed by its owner (e.g. TrayIcon).
pub(crate) fn owned_icon(size: u32) -> HICON {
    let size = size.clamp(1, 256);
    let Some(image) = frame(ICON, size) else {
        return HICON::default();
    };
    unsafe {
        CreateIconFromResourceEx(
            image,
            true,
            0x0003_0000,
            size as i32,
            size as i32,
            LR_DEFAULTCOLOR,
        )
        .unwrap_or_default()
    }
}

fn class_icon(size: i32) -> HICON {
    if let Ok(module) = unsafe { GetModuleHandleW(None) } {
        // Resource-loaded shared icons are owned by Windows, not the tray/window.
        if let Ok(handle) = unsafe {
            LoadImageW(
                HINSTANCE(module.0),
                PCWSTR(RESOURCE_ID as *const u16),
                IMAGE_ICON,
                size,
                size,
                LR_SHARED,
            )
        } {
            return HICON(handle.0);
        }
    }
    // Tests/examples without the application resource use the same embedded art.
    owned_icon(size as u32)
}

/// Process-lifetime handles: window classes can outlive individual HWNDs.
/// Store handle values, not thread-affine renderer objects; never DestroyIcon these.
pub(crate) fn class_icons() -> (HICON, HICON) {
    static ICONS: OnceLock<(usize, usize)> = OnceLock::new();
    let (large, small) =
        *ICONS.get_or_init(|| (class_icon(32).0 as usize, class_icon(16).0 as usize));
    (HICON(large as *mut _), HICON(small as *mut _))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{
        Graphics::Gdi::{BITMAP, DeleteObject, GetObjectW},
        UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO},
    };
    #[test]
    fn supplied_icon_contains_all_sizes_and_rejects_invalid_directories() {
        for n in [16, 20, 24, 32, 40, 48, 64, 128, 256] {
            assert!(frame(ICON, n).is_some());
        }
        assert!(frame(&[], 32).is_none());
        assert!(frame(&[0; 6], 32).is_none());
        assert!(frame(&ICON[..10], 32).is_none());
    }
    #[test]
    fn native_icons_decode_with_the_requested_dimensions() {
        for size in [16, 20, 24, 32, 40, 48, 64, 128, 256] {
            let icon = owned_icon(size);
            assert!(!icon.is_invalid(), "{size} px icon");
            unsafe {
                let mut info = ICONINFO::default();
                GetIconInfo(icon, &mut info).unwrap();
                let mut bitmap = BITMAP::default();
                assert!(
                    GetObjectW(
                        info.hbmColor,
                        std::mem::size_of::<BITMAP>() as i32,
                        Some((&mut bitmap as *mut BITMAP).cast())
                    ) > 0
                );
                assert_eq!(
                    (bitmap.bmWidth, bitmap.bmHeight),
                    (size as i32, size as i32)
                );
                let _ = DeleteObject(info.hbmColor);
                let _ = DeleteObject(info.hbmMask);
                DestroyIcon(icon).unwrap();
            }
        }
    }
    #[test]
    fn window_class_icon_handles_are_cached_for_the_class_lifetime() {
        let a = class_icons();
        let b = class_icons();
        assert!(!a.0.is_invalid() && !a.1.is_invalid());
        assert_eq!(a, b);
    }
}
