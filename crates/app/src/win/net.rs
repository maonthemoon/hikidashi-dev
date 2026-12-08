//! 辞書の取得(K5, K31)と拡張の通信をWinHTTPで行う.
//! プロキシはWindowsの設定に従う. 会社のプロキシが認証を求めたら, ログインしている人の資格情報で一度だけ答える.

use super::util::wide;
use hikidashi_ext::{CancelToken, Http, HttpRequest, HttpResponse, RequestUrl};
use std::cell::UnsafeCell;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, Error, HRESULT, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

/// 取ってくる大きさの上限(辞書は約5MB)
const MAX_BYTES: usize = 64 << 20;

struct Handle(*mut c_void);

// WinHTTPは別のスレッドでハンドルを閉じられる. 共有する要求ではMutexで使用と解放を直列化する.
unsafe impl Send for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn opened(h: *mut c_void, what: &str) -> Result<Handle, String> {
    if h.is_null() {
        Err(format!("{what}: {}", windows::core::Error::from_thread()))
    } else {
        Ok(Handle(h))
    }
}

/// `https://{host}{path}`を取ってくる. 200以外は失敗とする
pub fn get(host: &str, path: &str) -> Result<Vec<u8>, String> {
    unsafe {
        let session = opened(WinHttpOpen(super::PRODUCT_NAME, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0), "open")?;
        let _ = WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 60_000);
        let host_w = wide(host);
        let conn = opened(WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), 443, 0), "connect")?;
        let path_w = wide(path);
        let req = opened(
            WinHttpOpenRequest(conn.0, w!("GET"), PCWSTR(path_w.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE),
            "request",
        )?;
        // 社内のプロキシ(NTLMなど)には, ログインしている人の資格情報で答えてよい
        allow_proxy_logon(req.0);

        let mut code = 0;
        for attempt in 0..2 {
            WinHttpSendRequest(req.0, None, None, 0, 0, 0).map_err(|e| format!("send: {e}"))?;
            WinHttpReceiveResponse(req.0, std::ptr::null_mut()).map_err(|e| format!("receive: {e}"))?;
            code = status_code(req.0).unwrap_or(0);
            if code != 407 || attempt == 1 || !answer_proxy(req.0) {
                break;
            }
        }
        if code != 200 {
            return Err(format!("HTTP {code}"));
        }

        let mut out: Vec<u8> = Vec::new();
        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(req.0, &mut avail).map_err(|e| format!("read: {e}"))?;
            if avail == 0 {
                break;
            }
            let start = out.len();
            out.resize(start + avail as usize, 0);
            let mut read = 0u32;
            WinHttpReadData(req.0, out[start..].as_mut_ptr() as *mut c_void, avail, &mut read).map_err(|e| format!("read: {e}"))?;
            out.truncate(start + read as usize);
            if read == 0 {
                break;
            }
            if out.len() > MAX_BYTES {
                return Err("too large".into());
            }
        }
        Ok(out)
    }
}

pub(super) struct Transport;

impl Http for Transport {
    fn send(&self, req: &HttpRequest, timeout: Duration, cancel: &CancelToken) -> Result<HttpResponse, String> {
        let (status, body) = request(&req.method, &req.url, &req.headers, req.body.as_deref().map(str::as_bytes), timeout, cancel)?;
        Ok(HttpResponse { status, body })
    }
}

fn request(
    method: &str, url: &str, headers: &BTreeMap<String, String>, body: Option<&[u8]>, timeout: Duration, cancel: &CancelToken,
) -> Result<(u16, Vec<u8>), String> {
    let deadline = Instant::now() + timeout;
    let url = RequestUrl::parse(url).ok_or("connect: invalid URL")?;
    if url.target.chars().any(char::is_control) {
        return Err("connect: invalid URL".into());
    }
    if !http_token(method) {
        return Err("send: invalid method".into());
    }
    let mut header_lines = String::new();
    for (name, value) in headers {
        if !http_token(name) || value.chars().any(|c| c != '\t' && c.is_control()) {
            return Err("send: invalid header".into());
        }
        header_lines.push_str(name);
        header_lines.push_str(": ");
        header_lines.push_str(value);
        header_lines.push_str("\r\n");
    }
    let len = u32::try_from(body.map_or(0, <[u8]>::len)).map_err(|_| "send: request too large")?;
    let (host, target, method) = (wide(&url.host), wide(&url.target), wide(method));
    let flags = if url.secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS::default() };
    unsafe {
        // 待機中に要求ハンドルを閉じられるよう, WinHTTPでは非同期の要求を使う.
        let session = connect_handle(WinHttpOpen(super::PRODUCT_NAME, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), WINHTTP_FLAG_ASYNC))?;
        set_deadline(session.0, deadline, "connect")?;
        let conn = connect_handle(WinHttpConnect(session.0, PCWSTR(host.as_ptr()), url.port, 0))?;
        let req = connect_handle(WinHttpOpenRequest(
            conn.0, PCWSTR(method.as_ptr()), PCWSTR(target.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags,
        ))?;
        allow_proxy_logon(req.0);
        // リダイレクト先もmeta.netを通した要求でなければ送れない.
        let redirects = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes();
        WinHttpSetOption(Some(req.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&redirects)).map_err(|e| request_error("connect", e))?;
        if !header_lines.is_empty() {
            let headers: Vec<_> = header_lines.encode_utf16().collect();
            WinHttpAddRequestHeaders(req.0, &headers, WINHTTP_ADDREQ_FLAG_ADD).map_err(|e| request_error("send", e))?;
        }

        let req = AsyncRequest::new(req, body, deadline, cancel)?;
        let mut code = 0;
        for attempt in 0..2 {
            req.wait("send", |handle, context| {
                let body = (*context).body.as_ref().map(|bytes| bytes.as_ptr().cast());
                WinHttpSendRequest(handle, None, body, len, len, context as usize)
            })?;
            req.wait("receive", |handle, _| WinHttpReceiveResponse(handle, std::ptr::null_mut()))?;
            code = req.with_handle(|handle| status_code(handle).map_err(|e| request_error("receive", e)))?;
            if code != 407 || attempt == 1 || !req.with_handle(|handle| Ok(answer_proxy(handle)))? {
                break;
            }
        }
        let mut out = Vec::new();
        loop {
            let bytes = req.wait("receive", |handle, context| {
                WinHttpReadData(handle, (*context).read.get().cast(), READ_BYTES as u32, std::ptr::null_mut())
            })?;
            if bytes.is_empty() {
                break;
            }
            if out.len() + bytes.len() > hikidashi_ext::MAX_HTTP_RESPONSE_BYTES {
                return Err("receive: response too large".into());
            }
            out.extend_from_slice(&bytes);
        }
        let status = u16::try_from(code).map_err(|_| "receive: invalid HTTP status")?;
        Ok((status, out))
    }
}

const READ_BYTES: usize = 8192;
type Completion = Result<Vec<u8>, u32>;

struct RequestContext {
    completion: Sender<Completion>,
    body: Option<Vec<u8>>,
    read: UnsafeCell<[u8; READ_BYTES]>,
}

struct AsyncRequest {
    handle: Arc<Mutex<Option<Handle>>>,
    context: *mut RequestContext,
    completion: Receiver<Completion>,
    deadline: Instant,
}

impl AsyncRequest {
    fn new(handle: Handle, body: Option<&[u8]>, deadline: Instant, cancel: &CancelToken) -> Result<Self, String> {
        let (sender, completion) = channel();
        let context = Box::into_raw(Box::new(RequestContext {
            completion: sender, body: body.map(<[u8]>::to_vec), read: UnsafeCell::new([0; READ_BYTES]),
        }));
        let registered = unsafe {
            let flags = WINHTTP_CALLBACK_STATUS_HANDLE_CREATED | WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING
                | WINHTTP_CALLBACK_FLAG_SENDREQUEST_COMPLETE | WINHTTP_CALLBACK_FLAG_HEADERS_AVAILABLE
                | WINHTTP_CALLBACK_FLAG_READ_COMPLETE | WINHTTP_CALLBACK_FLAG_REQUEST_ERROR;
            let previous = WinHttpSetStatusCallback(handle.0, Some(request_callback), flags, 0);
            if previous.is_some_and(|callback| callback as usize == usize::MAX) {
                Err(Error::from_thread())
            } else {
                WinHttpSetOption(Some(handle.0), WINHTTP_OPTION_CONTEXT_VALUE, Some(&(context as usize).to_ne_bytes()))
            }
        };
        if let Err(error) = registered {
            // コンテキストを登録できなかった場合, WinHTTPには所有権が渡っていない.
            unsafe { drop(Box::from_raw(context)); }
            return Err(request_error("connect", error));
        }
        let handle = Arc::new(Mutex::new(Some(handle)));
        let close = handle.clone();
        cancel.on_cancel(Box::new(move || drop(close.lock().unwrap().take())));
        Ok(Self { handle, context, completion, deadline })
    }

    fn with_handle<T>(&self, call: impl FnOnce(*mut c_void) -> Result<T, String>) -> Result<T, String> {
        let handle = self.handle.lock().unwrap();
        call(handle.as_ref().ok_or("cancelled")?.0)
    }

    fn wait(
        &self, stage: &str, start: impl FnOnce(*mut c_void, *mut RequestContext) -> windows::core::Result<()>,
    ) -> Result<Vec<u8>, String> {
        // WinHTTPの関数が戻るまでcloseを待たせ, ハンドルとコンテキストを有効に保つ.
        // 完了通知はロックを外して待つので, その間に要求を閉じられる.
        self.with_handle(|handle| {
            set_deadline(handle, self.deadline, stage)?;
            start(handle, self.context).map_err(|e| request_error(stage, e))
        })?;
        match self.completion.recv_timeout(self.deadline.saturating_duration_since(Instant::now())) {
            Ok(Ok(bytes)) if Instant::now() < self.deadline => Ok(bytes),
            Ok(Ok(_)) | Err(RecvTimeoutError::Timeout) => Err("timeout".into()),
            Ok(Err(code)) => Err(request_error(stage, Error::from_hresult(HRESULT::from_win32(code)))),
            Err(RecvTimeoutError::Disconnected) => Err("cancelled".into()),
        }
    }
}

impl Drop for AsyncRequest {
    fn drop(&mut self) {
        drop(self.handle.lock().unwrap().take());
    }
}

unsafe extern "system" fn request_callback(_: *mut c_void, context: usize, status: u32, info: *mut c_void, len: u32) {
    if context == 0 {
        return;
    }
    let context = context as *mut RequestContext;
    let result = match status {
        WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING => {
            // 最後の通知まで送信本文と読み込み先を保持する.
            unsafe { drop(Box::from_raw(context)); }
            return;
        }
        WINHTTP_CALLBACK_STATUS_REQUEST_ERROR => Err(unsafe { (*info.cast::<WINHTTP_ASYNC_RESULT>()).dwError }),
        WINHTTP_CALLBACK_STATUS_READ_COMPLETE if len != 0 => {
            Ok(unsafe { std::slice::from_raw_parts(info.cast::<u8>(), len as usize) }.to_vec())
        }
        WINHTTP_CALLBACK_STATUS_READ_COMPLETE | WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE
        | WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE => Ok(Vec::new()),
        _ => return,
    };
    let _ = unsafe { (*context).completion.send(result) };
}

fn http_token(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^`_|~".contains(&b))
}

fn connect_handle(handle: *mut c_void) -> Result<Handle, String> {
    if handle.is_null() {
        Err(request_error("connect", Error::from_thread()))
    } else {
        Ok(Handle(handle))
    }
}

fn set_deadline(handle: *mut c_void, deadline: Instant, stage: &str) -> Result<(), String> {
    let remaining = deadline.checked_duration_since(Instant::now()).ok_or("timeout")?;
    let ms = remaining.as_millis().clamp(1, i32::MAX as u128) as i32;
    unsafe { WinHttpSetTimeouts(handle, ms, ms, ms, ms) }.map_err(|e| request_error(stage, e))
}

fn request_error(stage: &str, error: Error) -> String {
    if error.code() == HRESULT::from_win32(ERROR_WINHTTP_TIMEOUT) {
        "timeout".into()
    } else {
        format!("{stage}: {error}")
    }
}

fn allow_proxy_logon(req: *mut c_void) {
    let policy = WINHTTP_AUTOLOGON_SECURITY_LEVEL_LOW.to_ne_bytes();
    unsafe { let _ = WinHttpSetOption(Some(req), WINHTTP_OPTION_AUTOLOGON_POLICY, Some(&policy)); }
}

fn status_code(req: *mut c_void) -> windows::core::Result<u32> {
    let mut code = 0u32;
    let mut len = 4u32;
    unsafe {
        WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut code as *mut u32 as *mut c_void),
            &mut len,
            std::ptr::null_mut(),
        )?;
    }
    Ok(code)
}

/// プロキシの認証(407)に, ログインしている人の資格情報で答える. 答えられる方式がなければfalse
fn answer_proxy(req: *mut c_void) -> bool {
    let (mut supported, mut first, mut target) = (0u32, 0u32, 0u32);
    unsafe {
        if WinHttpQueryAuthSchemes(req, &mut supported, &mut first, &mut target).is_err() {
            return false;
        }
        let scheme = [WINHTTP_AUTH_SCHEME_NEGOTIATE, WINHTTP_AUTH_SCHEME_NTLM].into_iter().find(|s| supported & s.0 != 0);
        let Some(scheme) = scheme else { return false };
        WinHttpSetCredentials(req, WINHTTP_AUTH_TARGET_PROXY, scheme.0, PCWSTR::null(), PCWSTR::null(), std::ptr::null_mut()).is_ok()
    }
}
