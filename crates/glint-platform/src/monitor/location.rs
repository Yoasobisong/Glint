//! Reveal an executable with Shell item IDs, never Explorer command-line quoting.
//! All filesystem/Shell work happens on a separate STA, not the animation thread.
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    ILClone, ILFindLastID, ILRemoveLastID, SHOpenFolderAndSelectItems, SHParseDisplayName,
};
use windows::core::PCWSTR;

pub type LocationTask = Receiver<Result<(), String>>;

pub(super) fn request(path: &str) -> Result<LocationTask, String> {
    validate_path(path)?;
    let path = path.to_owned();
    let (send, recv) = mpsc::channel();
    std::thread::Builder::new()
        .name("Glint process location".into())
        .spawn(move || {
            let _ = send.send(reveal(&path));
        })
        .map_err(|e| format!("无法准备打开位置：{e}"))?;
    Ok(recv)
}

fn validate_path(path: &str) -> Result<(), String> {
    if path.trim().is_empty() {
        return Err("所选进程的文件位置暂不可读".into());
    }
    if path.contains('\0') || !Path::new(path).is_absolute() {
        return Err("所选进程没有有效的完整文件路径".into());
    }
    Ok(())
}

struct Apartment;
impl Apartment {
    fn new() -> Result<Self, String> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .map_err(|e| format!("无法准备文件定位：{e}"))?;
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct OwnedPidl(*mut ITEMIDLIST);
impl Drop for OwnedPidl {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.cast())) };
    }
}

struct Selection {
    absolute: OwnedPidl,
    folder: OwnedPidl,
}
impl Selection {
    /// Only resolves item IDs. Tests use this without ever opening Explorer.
    fn resolve(path: &str) -> Result<Self, String> {
        validate_path(path)?;
        let meta = std::fs::metadata(path).map_err(|e| format!("文件已不存在或暂无法访问：{e}"))?;
        if !meta.is_file() {
            return Err("所选位置不是程序文件".into());
        }
        let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
        let mut raw = std::ptr::null_mut();
        // Own even a partial allocation on an error path.
        let result = unsafe { SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut raw, 0, None) };
        let absolute = OwnedPidl(raw);
        result.map_err(|e| format!("无法解析程序文件位置：{e}"))?;
        if absolute.0.is_null() {
            return Err("无法解析程序文件位置".into());
        }
        let folder = OwnedPidl(unsafe { ILClone(absolute.0) });
        if folder.0.is_null() || !unsafe { ILRemoveLastID(Some(folder.0)) }.as_bool() {
            return Err("无法解析程序所在文件夹".into());
        }
        Ok(Self { absolute, folder })
    }
    fn child(&self) -> *const ITEMIDLIST {
        // The child remains borrowed from absolute until selection has completed.
        unsafe { ILFindLastID(self.absolute.0) }
    }
    fn open(&self) -> Result<(), String> {
        let children = [self.child()];
        unsafe { SHOpenFolderAndSelectItems(self.folder.0, Some(&children), 0) }
            .map_err(|e| format!("无法在文件夹中显示程序：{e}"))
    }
}

fn reveal(path: &str) -> Result<(), String> {
    let _apartment = Apartment::new()?;
    Selection::resolve(path)?.open()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::{ILCombine, SHGetNameFromIDList, SIGDN_FILESYSPATH};

    #[test]
    fn empty_relative_and_nul_paths_never_start_explorer() {
        for path in ["", " ", "program.exe", "D:program.exe", "C:\\bad\0.exe"] {
            assert!(request(path).is_err(), "{path:?}");
        }
    }
    #[test]
    fn missing_program_returns_an_error_not_the_documents_folder() {
        let path = std::env::temp_dir().join(format!(
            "glint-missing-{}-{}.exe",
            std::process::id(),
            super::super::now_seconds()
        ));
        let _apartment = Apartment::new().unwrap();
        assert!(Selection::resolve(path.to_str().unwrap()).is_err());
    }
    #[test]
    fn shell_ids_preserve_spaces_chinese_and_commas_without_opening_a_window() {
        let _apartment = Apartment::new().unwrap();
        let root = std::env::temp_dir().join(format!(
            "Glint location test {} {}",
            std::process::id(),
            super::super::now_seconds()
        ));
        std::fs::create_dir(&root).unwrap();
        for name in [
            "Program with spaces.exe",
            "中文程序.exe",
            "program,variant.exe",
            "中文 空格,组合.exe",
        ] {
            let path = root.join(name);
            std::fs::write(&path, b"shell-path-fixture").unwrap();
            let selection = Selection::resolve(path.to_str().unwrap()).unwrap();
            let combined =
                OwnedPidl(unsafe { ILCombine(Some(selection.folder.0), Some(selection.child())) });
            assert!(!combined.0.is_null());
            let text = unsafe { SHGetNameFromIDList(combined.0, SIGDN_FILESYSPATH) }.unwrap();
            let actual = unsafe { text.to_string() }.unwrap();
            unsafe { CoTaskMemFree(Some(text.0.cast())) };
            assert_eq!(actual, path.to_string_lossy());
            assert_eq!(Path::new(&actual).parent().unwrap(), root);
            // Only remove the specific fixture just created, never a user file.
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir(root).unwrap();
    }
}
