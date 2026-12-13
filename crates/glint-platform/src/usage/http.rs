//! Native Windows WinHTTP client for AI Usage quota & OpenRouter pricing queries.
//! Honors Windows automatic system proxy, enforces HTTPS unless loopback/allowed,
//! and disables auto-redirects so API keys are never forwarded across hosts.

use std::ffi::c_void;

type HInternet = *mut c_void;

const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const WINHTTP_ACCESS_TYPE_NO_PROXY: u32 = 1;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
const WINHTTP_OPTION_REDIRECT_POLICY_NEVER: u32 = 0;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
const WINHTTP_ADDREQ_FLAG_ADD: u32 = 0x2000_0000;
const WINHTTP_ADDREQ_FLAG_REPLACE: u32 = 0x8000_0000;

#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(
        psz_agent: *const u16,
        dw_access_type: u32,
        psz_proxy: *const u16,
        psz_proxy_bypass: *const u16,
        dw_flags: u32,
    ) -> HInternet;
    fn WinHttpSetTimeouts(
        h_internet: HInternet,
        resolve_timeout: i32,
        connect_timeout: i32,
        send_timeout: i32,
        receive_timeout: i32,
    ) -> i32;
    fn WinHttpConnect(
        h_session: HInternet,
        pswz_server_name: *const u16,
        n_server_port: u16,
        dw_reserved: u32,
    ) -> HInternet;
    fn WinHttpOpenRequest(
        h_connect: HInternet,
        pwsz_verb: *const u16,
        pwsz_object_name: *const u16,
        pwsz_version: *const u16,
        pwsz_referrer: *const u16,
        ppwsz_accept_types: *const *const u16,
        dw_flags: u32,
    ) -> HInternet;
    fn WinHttpSetOption(
        h_internet: HInternet,
        dw_option: u32,
        lp_buffer: *const c_void,
        dw_buffer_length: u32,
    ) -> i32;
    fn WinHttpAddRequestHeaders(
        h_request: HInternet,
        lpsz_headers: *const u16,
        dw_headers_length: u32,
        dw_modifiers: u32,
    ) -> i32;
    fn WinHttpSendRequest(
        h_request: HInternet,
        lpsz_headers: *const u16,
        dw_headers_length: u32,
        lp_optional: *const c_void,
        dw_optional_length: u32,
        dw_total_length: u32,
        dw_context: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(h_request: HInternet, lp_reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(
        h_request: HInternet,
        dw_info_level: u32,
        pwsz_name: *const u16,
        lp_buffer: *mut c_void,
        lpdw_buffer_length: *mut u32,
        lpdw_index: *mut u32,
    ) -> i32;
    fn WinHttpQueryDataAvailable(h_request: HInternet, lpdw_bytes_available: *mut u32) -> i32;
    fn WinHttpReadData(
        h_request: HInternet,
        lp_buffer: *mut c_void,
        dw_number_of_bytes_to_read: u32,
        lpdw_number_of_bytes_read: *mut u32,
    ) -> i32;
    fn WinHttpCloseHandle(h_internet: HInternet) -> i32;
}

struct HandleGuard(HInternet);
impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub retry_after: Option<String>,
}

impl HttpResponse {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json(&self) -> Option<serde_json::Value> {
        serde_json::from_slice(&self.body).ok()
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub struct ParsedUrl {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

pub fn parse_url(url: &str, allow_http: bool) -> Result<ParsedUrl, String> {
    let trimmed = url.trim();
    if trimmed.contains('#') {
        return Err("站点地址不能包含 # 片段。".to_string());
    }
    let (secure, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        if glint_core::needs_https(trimmed, allow_http) {
            return Err("须使用 HTTPS；HTTP 仅限本机地址".to_string());
        }
        (false, r)
    } else {
        return Err("请填写有效的 HTTPS 站点地址。".to_string());
    };
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') {
        return Err("站点地址无效或包含用户名密码。".to_string());
    }
    let (host, port) = if authority.starts_with('[') {
        let end = authority.find(']').ok_or_else(|| "IPv6 地址格式错误".to_string())?;
        let h = authority[1..end].to_string();
        let after = &authority[end + 1..];
        let p = if let Some(ps) = after.strip_prefix(':') {
            ps.parse::<u16>().map_err(|_| "端口号无效".to_string())?
        } else if secure {
            443
        } else {
            80
        };
        (h, p)
    } else if let Some((h, ps)) = authority.rsplit_once(':') {
        let p = ps.parse::<u16>().map_err(|_| "端口号无效".to_string())?;
        (h.to_string(), p)
    } else {
        (authority.to_string(), if secure { 443 } else { 80 })
    };
    if host.is_empty() {
        return Err("站点主机名为空。".to_string());
    }
    Ok(ParsedUrl {
        secure,
        host,
        port,
        path: path.to_string(),
    })
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host.parse::<std::net::IpAddr>().is_ok_and(|a| a.is_loopback())
}

pub fn http_request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    timeout_ms: i32,
    allow_http: bool,
    max_bytes: usize,
) -> Result<HttpResponse, String> {
    let parsed = parse_url(url, allow_http)?;
    let agent = wide("Glint/0.1.0");
    let session = unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            if is_loopback_host(&parsed.host) { WINHTTP_ACCESS_TYPE_NO_PROXY } else { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY },
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    };
    if session.is_null() {
        return Err("无法初始化 WinHTTP 会话".to_string());
    }
    let _session_guard = HandleGuard(session);
    unsafe {
        WinHttpSetTimeouts(session, timeout_ms, timeout_ms, timeout_ms, timeout_ms);
    }

    let host_w = wide(&parsed.host);
    let conn = unsafe { WinHttpConnect(session, host_w.as_ptr(), parsed.port, 0) };
    if conn.is_null() {
        return Err(format!("无法连接到 {}", parsed.host));
    }
    let _conn_guard = HandleGuard(conn);

    let verb_w = wide(method);
    let path_w = wide(&parsed.path);
    let flags = if parsed.secure { WINHTTP_FLAG_SECURE } else { 0 };
    let req = unsafe {
        WinHttpOpenRequest(
            conn,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            flags,
        )
    };
    if req.is_null() {
        return Err("创建 HTTP 请求失败".to_string());
    }
    let _req_guard = HandleGuard(req);

    // Never auto-follow redirects (prevents leaking API keys to third-party hosts).
    let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
    unsafe {
        WinHttpSetOption(
            req,
            WINHTTP_OPTION_REDIRECT_POLICY,
            &policy as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
    }

    for (k, v) in headers {
        let line = wide(&format!("{k}: {v}\r\n"));
        unsafe {
            WinHttpAddRequestHeaders(
                req,
                line.as_ptr(),
                (line.len() - 1) as u32,
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            );
        }
    }

    let (body_ptr, body_len) = match body {
        Some(b) => (b.as_ptr() as *const c_void, b.len() as u32),
        None => (std::ptr::null(), 0),
    };
    let sent = unsafe {
        WinHttpSendRequest(req, std::ptr::null(), 0, body_ptr, body_len, body_len, 0)
    };
    if sent == 0 {
        return Err("网络请求发送失败或超时".to_string());
    }
    let recvd = unsafe { WinHttpReceiveResponse(req, std::ptr::null_mut()) };
    if recvd == 0 {
        return Err("未收到服务器响应或请求超时".to_string());
    }

    let mut status_code: u32 = 0;
    let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
    let mut idx: u32 = 0;
    unsafe {
        WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            &mut status_code as *mut u32 as *mut c_void,
            &mut status_len,
            &mut idx,
        );
    }

    // Only the retry timing header is exposed, never response headers containing account state.
    let header_name = wide("Retry-After");
    let mut header = [0u16; 256];
    let mut header_bytes = (header.len() * 2) as u32;
    let mut header_index = 0u32;
    let has_retry = unsafe { WinHttpQueryHeaders(req, 65535, header_name.as_ptr(), header.as_mut_ptr().cast(), &mut header_bytes, &mut header_index) } != 0;
    let retry_after = has_retry.then(|| String::from_utf16_lossy(&header[..header.iter().position(|c| *c == 0).unwrap_or(header.len())]));

    let mut out = Vec::new();
    loop {
        let mut avail: u32 = 0;
        let ok = unsafe { WinHttpQueryDataAvailable(req, &mut avail) };
        if ok == 0 || avail == 0 {
            break;
        }
        let to_read = (avail as usize).min(max_bytes.saturating_sub(out.len()));
        if to_read == 0 {
            break;
        }
        let start = out.len();
        out.resize(start + to_read, 0);
        let mut read_now: u32 = 0;
        let ok_read = unsafe {
            WinHttpReadData(
                req,
                out[start..].as_mut_ptr() as *mut c_void,
                to_read as u32,
                &mut read_now,
            )
        };
        out.truncate(start + read_now as usize);
        if ok_read == 0 || read_now == 0 {
            break;
        }
    }

    Ok(HttpResponse {
        status: status_code as u16,
        body: out,
        retry_after,
    })
}

pub fn http_get(
    url: &str,
    headers: &[(&str, &str)],
    timeout_ms: i32,
    allow_http: bool,
) -> Result<HttpResponse, String> {
    http_request("GET", url, headers, None, timeout_ms, allow_http, 4 * 1024 * 1024)
}

#[cfg(test)]
mod proxy_tests {
    use super::*;
    #[test]
    fn only_loopback_bypasses_the_system_proxy() {
        for host in ["127.0.0.1","127.12.3.4","::1","localhost"] {assert!(is_loopback_host(host));}
        for host in ["api.anthropic.com","chatgpt.com","127.0.0.1.example.com","10.0.0.1"] {assert!(!is_loopback_host(host));}
    }
}
