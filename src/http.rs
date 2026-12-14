use std::ffi::c_void;
use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts, URL_COMPONENTS, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_CONTENT_TYPE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

pub struct HttpResponse {
    pub status: u16,
    pub content_type: String,
    pub body: String,
}

#[derive(Debug)]
pub enum HttpError {
    InvalidUrl(String),
    Timeout,
    Network(String),
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HttpError::InvalidUrl(s) => write!(f, "Invalid URL: {s}"),
            HttpError::Timeout => write!(f, "Request timed out"),
            HttpError::Network(s) => write!(f, "{s}"),
        }
    }
}

struct HandleGuard(*mut c_void);
impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Minimal synchronous GET via Windows native WinHTTP.
/// Uses OS proxy settings and OS root certificates with zero bundled TLS bloat.
pub fn get_json(
    url: &str,
    headers: &[(&str, &str)],
    timeout_ms: i32,
) -> Result<HttpResponse, HttpError> {
    let url_w = to_wide(url.trim());
    let mut host_buf = vec![0u16; 512];
    let mut path_buf = vec![0u16; 2048];
    let mut extra_buf = vec![0u16; 1024];

    let mut comps = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        lpszHostName: windows::core::PWSTR(host_buf.as_mut_ptr()),
        dwHostNameLength: host_buf.len() as u32,
        lpszUrlPath: windows::core::PWSTR(path_buf.as_mut_ptr()),
        dwUrlPathLength: path_buf.len() as u32,
        lpszExtraInfo: windows::core::PWSTR(extra_buf.as_mut_ptr()),
        dwExtraInfoLength: extra_buf.len() as u32,
        ..Default::default()
    };

    unsafe {
        WinHttpCrackUrl(&url_w[..url_w.len() - 1], 0, &mut comps)
            .map_err(|_| HttpError::InvalidUrl(url.to_string()))?;
    }

    let is_https = comps.nScheme == windows::Win32::Networking::WinHttp::WINHTTP_INTERNET_SCHEME(2); // INTERNET_SCHEME_HTTPS
    if comps.nScheme != windows::Win32::Networking::WinHttp::WINHTTP_INTERNET_SCHEME(1) && !is_https {
        return Err(HttpError::InvalidUrl(url.to_string()));
    }

    let host = String::from_utf16_lossy(&host_buf[..comps.dwHostNameLength as usize]);
    let mut path = String::from_utf16_lossy(&path_buf[..comps.dwUrlPathLength as usize]);
    let extra = String::from_utf16_lossy(&extra_buf[..comps.dwExtraInfoLength as usize]);
    if path.is_empty() {
        path.push('/');
    }
    path.push_str(&extra);

    let agent_w = to_wide("LocalDeck/2.0");
    let session = unsafe {
        WinHttpOpen(
            PCWSTR(agent_w.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    };
    if session.is_null() {
        return Err(HttpError::Network("WinHttpOpen failed".into()));
    }
    let _session_guard = HandleGuard(session);

    unsafe {
        let _ = WinHttpSetTimeouts(session, timeout_ms, timeout_ms, timeout_ms, timeout_ms);
    }

    let host_w = to_wide(&host);
    let connect = unsafe { WinHttpConnect(session, PCWSTR(host_w.as_ptr()), comps.nPort, 0) };
    if connect.is_null() {
        return Err(HttpError::Network("WinHttpConnect failed".into()));
    }
    let _connect_guard = HandleGuard(connect);

    let method_w = to_wide("GET");
    let path_w = to_wide(&path);
    let flags = if is_https { WINHTTP_FLAG_SECURE } else { windows::Win32::Networking::WinHttp::WINHTTP_OPEN_REQUEST_FLAGS(0) };

    let request = unsafe {
        WinHttpOpenRequest(
            connect,
            PCWSTR(method_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        )
    };
    if request.is_null() {
        return Err(HttpError::Network("WinHttpOpenRequest failed".into()));
    }
    let _req_guard = HandleGuard(request);

    let mut header_block = String::new();
    for (k, v) in headers {
        header_block.push_str(k);
        header_block.push_str(": ");
        header_block.push_str(v);
        header_block.push_str("\r\n");
    }
    let header_w = to_wide(&header_block);
    let header_slice = if header_block.is_empty() {
        None
    } else {
        Some(&header_w[..header_w.len() - 1])
    };

    let send_res = unsafe {
        WinHttpSendRequest(request, header_slice, None, 0, 0, 0)
    };
    if let Err(e) = send_res {
        let code = e.code().0 as u32;
        // ERROR_WINHTTP_TIMEOUT = 12002
        if (code & 0xFFFF) == 12002 {
            return Err(HttpError::Timeout);
        }
        return Err(HttpError::Network(format!("WinHttpSendRequest failed: {e}")));
    }

    let recv_res = unsafe { WinHttpReceiveResponse(request, std::ptr::null_mut()) };
    if let Err(e) = recv_res {
        let code = e.code().0 as u32;
        if (code & 0xFFFF) == 12002 {
            return Err(HttpError::Timeout);
        }
        return Err(HttpError::Network(format!("WinHttpReceiveResponse failed: {e}")));
    }

    let mut status_code: u32 = 0;
    let mut status_len = std::mem::size_of::<u32>() as u32;
    unsafe {
        let _ = WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status_code as *mut u32 as *mut c_void),
            &mut status_len,
            std::ptr::null_mut(),
        );
    }

    let mut ct_buf = vec![0u16; 256];
    let mut ct_len = (ct_buf.len() * 2) as u32;
    let content_type = unsafe {
        if WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_CONTENT_TYPE,
            PCWSTR::null(),
            Some(ct_buf.as_mut_ptr() as *mut c_void),
            &mut ct_len,
            std::ptr::null_mut(),
        )
        .is_ok()
        {
            let chars = (ct_len as usize) / 2;
            String::from_utf16_lossy(&ct_buf[..chars.min(ct_buf.len())])
                .trim_end_matches('\0')
                .to_string()
        } else {
            String::new()
        }
    };

    let mut body_bytes = Vec::new();
    loop {
        let mut avail: u32 = 0;
        unsafe {
            if WinHttpQueryDataAvailable(request, &mut avail).is_err() || avail == 0 {
                break;
            }
            let chunk_size = avail.min(64 * 1024) as usize;
            let mut chunk = vec![0u8; chunk_size];
            let mut read: u32 = 0;
            if WinHttpReadData(
                request,
                chunk.as_mut_ptr() as *mut c_void,
                chunk_size as u32,
                &mut read,
            )
            .is_err()
                || read == 0
            {
                break;
            }
            body_bytes.extend_from_slice(&chunk[..read as usize]);
            if body_bytes.len() > 2 * 1024 * 1024 {
                break;
            }
        }
    }

    let _ = (WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE);

    Ok(HttpResponse {
        status: status_code as u16,
        content_type,
        body: String::from_utf8_lossy(&body_bytes).into_owned(),
    })
}
