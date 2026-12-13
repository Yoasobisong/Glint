//! Windows DPAPI encrypted secret store for AI provider API keys (`%LOCALAPPDATA%\Glint\provider-secrets.json`).
//! Plaintext API keys are never written to `config.json`, matching BrimDeck `ProviderSecrets.cs`.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use glint_core::GlintConfig;

#[repr(C)]
struct CryptoApiBlob {
    cb_data: u32,
    pb_data: *mut u8,
}

#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(
        p_data_in: *const CryptoApiBlob,
        sz_data_descr: *const u16,
        p_optional_entropy: *const CryptoApiBlob,
        pv_reserved: *mut c_void,
        p_prompt_struct: *const c_void,
        dw_flags: u32,
        p_data_out: *mut CryptoApiBlob,
    ) -> i32;

    fn CryptUnprotectData(
        p_data_in: *const CryptoApiBlob,
        ppsz_data_descr: *mut *mut u16,
        p_optional_entropy: *const CryptoApiBlob,
        pv_reserved: *mut c_void,
        p_prompt_struct: *const c_void,
        dw_flags: u32,
        p_data_out: *mut CryptoApiBlob,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(hmem: *mut c_void) -> *mut c_void;
}

const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x01;
const ENTROPY: &[u8] = b"Glint.ProviderSecrets.v1";

static SECRET_LOCK: Mutex<()> = Mutex::new(());

fn secrets_path() -> PathBuf {
    GlintConfig::data_dir().join("provider-secrets.json")
}

fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    let input = CryptoApiBlob {
        cb_data: plain.len() as u32,
        pb_data: plain.as_ptr() as *mut u8,
    };
    let entropy = CryptoApiBlob {
        cb_data: ENTROPY.len() as u32,
        pb_data: ENTROPY.as_ptr() as *mut u8,
    };
    let mut output = CryptoApiBlob {
        cb_data: 0,
        pb_data: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptProtectData(
            &input,
            std::ptr::null(),
            &entropy,
            std::ptr::null_mut(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if ok == 0 || output.pb_data.is_null() {
        return Err("Windows DPAPI 加密失败".to_string());
    }
    let slice = unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize) };
    let out = slice.to_vec();
    unsafe {
        LocalFree(output.pb_data as *mut c_void);
    }
    Ok(out)
}

fn dpapi_unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
    let input = CryptoApiBlob {
        cb_data: cipher.len() as u32,
        pb_data: cipher.as_ptr() as *mut u8,
    };
    let entropy = CryptoApiBlob {
        cb_data: ENTROPY.len() as u32,
        pb_data: ENTROPY.as_ptr() as *mut u8,
    };
    let mut output = CryptoApiBlob {
        cb_data: 0,
        pb_data: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            &entropy,
            std::ptr::null_mut(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if ok == 0 || output.pb_data.is_null() {
        return Err("Windows DPAPI 解密失败".to_string());
    }
    let slice = unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize) };
    let out = slice.to_vec();
    unsafe {
        LocalFree(output.pb_data as *mut c_void);
    }
    Ok(out)
}

fn b64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn b64_decode(text: &str) -> Option<Vec<u8>> {
    let val = |b: u8| -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some((b - b'A') as u32),
            b'a'..=b'z' => Some((b - b'a' + 26) as u32),
            b'0'..=b'9' => Some((b - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let clean: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !clean.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for chunk in clean.chunks_exact(4) {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        let c = if chunk[2] == b'=' { 0 } else { val(chunk[2])? };
        let d = if chunk[3] == b'=' { 0 } else { val(chunk[3])? };
        let n = (a << 18) | (b << 12) | (c << 6) | d;
        out.push(((n >> 16) & 0xFF) as u8);
        if chunk[2] != b'=' {
            out.push(((n >> 8) & 0xFF) as u8);
        }
        if chunk[3] != b'=' {
            out.push((n & 0xFF) as u8);
        }
    }
    Some(out)
}

fn load_map() -> BTreeMap<String, String> {
    let path = secrets_path();
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_map(map: &BTreeMap<String, String>) -> Result<(), String> {
    let path = secrets_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    let raw = serde_json::to_string_pretty(map).map_err(|e| e.to_string())?;
    fs::write(&tmp, raw).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn write_secret(instance_id: u64, secret: &str) -> Result<(), String> {
    let _g = SECRET_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut map = load_map();
    let key = instance_id.to_string();
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        map.remove(&key);
    } else {
        let encrypted = dpapi_protect(trimmed.as_bytes())?;
        map.insert(key, b64_encode(&encrypted));
    }
    save_map(&map)
}

pub fn read_secret(instance_id: u64) -> Option<String> {
    let _g = SECRET_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let map = load_map();
    let encoded = map.get(&instance_id.to_string())?;
    let cipher = b64_decode(encoded)?;
    let plain = dpapi_unprotect(&cipher).ok()?;
    String::from_utf8(plain).ok().filter(|s| !s.is_empty())
}

pub fn delete_secret(instance_id: u64) {
    let _ = write_secret(instance_id, "");
}

pub fn open_external_url(url: &str) {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};
    let clean = url.trim();
    if !(clean.starts_with("https://") || clean.starts_with("http://")) {
        return;
    }
    let wide: Vec<u16> = clean.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_round_trip_and_base64_work() {
        let sample = "sk-test-secret-1234567890";
        let enc = dpapi_protect(sample.as_bytes()).expect("protect");
        let b64 = b64_encode(&enc);
        let dec_b64 = b64_decode(&b64).expect("b64");
        assert_eq!(enc, dec_b64);
        let plain = dpapi_unprotect(&dec_b64).expect("unprotect");
        assert_eq!(String::from_utf8(plain).unwrap(), sample);
    }
}
