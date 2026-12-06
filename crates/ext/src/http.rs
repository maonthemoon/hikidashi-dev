use crate::string_field;
use rquickjs::{Ctx, Exception, Function, Object, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_REQUESTS: usize = 20;
const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

pub trait Http: Send + Sync {
    /// 送信に使える残り時間を渡す. エラー文にはヘッダや本文を含めない.
    fn send(&self, req: &HttpRequest, timeout: Duration) -> Result<HttpResponse, String>;
}

pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub body: Option<String>,
}

pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpLog {
    pub method: String,
    pub url_without_query: String,
    pub status_or_error: Result<u16, String>,
    pub elapsed: Duration,
}

pub(super) fn without_query(url: &str) -> &str {
    url.split('?').next().unwrap_or_default()
}

pub(super) fn loopback_url(url: &str) -> bool {
    parse_url(url).is_some_and(|(scheme, host, _, _)| scheme == "http" && matches!(host.as_str(), "127.0.0.1" | "localhost"))
}

fn parse_url(url: &str) -> Option<(String, String, Option<String>, String)> {
    let (scheme, rest) = url.split_once("://")?;
    if !matches!(scheme, "http" | "https") { return None; }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.is_empty() || authority.contains('@') { return None; }
    let (host, port) = if let Some(ipv6) = authority.strip_prefix('[') {
        let close = ipv6.find(']')?;
        let host = format!("[{}]", &ipv6[..close]).to_ascii_lowercase();
        let suffix = &ipv6[close + 1..];
        let port = if suffix.is_empty() { None } else { Some(suffix.strip_prefix(':')?.to_owned()) };
        (host, port)
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if host.contains(':') { return None; }
        (host.to_ascii_lowercase(), Some(port.to_owned()))
    } else { (authority.to_ascii_lowercase(), None) };
    if host.is_empty() || port.as_ref().is_some_and(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) { return None; }
    let path = if end == rest.len() { "/" } else if rest.as_bytes()[end] == b'/' {
        &rest[end..rest.find(['?', '#']).unwrap_or(rest.len())]
    } else { "/" };
    Some((scheme.to_owned(), host, port, path.to_owned()))
}

pub(super) fn valid_net_prefix(prefix: &str) -> bool {
    parse_url(prefix).is_some_and(|(scheme, host, _, _)| scheme == "https" || (scheme == "http" && matches!(host.as_str(), "127.0.0.1" | "localhost")))
}

fn matches_prefix(prefix: &str, url: &str) -> bool {
    let (Some((ps, ph, pp, path)), Some((us, uh, up, url_path))) = (parse_url(prefix), parse_url(url)) else { return false; };
    ps == us && ph == uh && pp == up && url_path.starts_with(&path)
}

pub(super) struct CallHttp<'a> {
    transport: Option<Arc<dyn Http>>,
    net: &'a [String],
    deadline: Instant,
    allow_write: bool,
    state: Rc<RefCell<State>>,
}

#[derive(Default)]
struct State {
    hidden: BTreeSet<String>,
    logs: Vec<HttpLog>,
}

impl State {
    fn hide(&mut self, text: &str) {
        if !text.is_empty() {
            self.hidden.insert(strip_url_queries(text));
        }
    }

    fn redact(&self, text: &str) -> String {
        let text = strip_url_queries(text);
        let mut ranges: Vec<_> = self.hidden.iter().flat_map(|value| {
            text.match_indices(value).map(|(i, part)| (i, i + part.len()))
        }).collect();
        ranges.sort_unstable();
        let mut out = String::new();
        let mut end = 0;
        for (start, stop) in ranges {
            if start >= end {
                out.push_str(&text[end..start]);
                out.push_str("[redacted]");
            }
            end = end.max(stop);
        }
        out.push_str(&text[end..]);
        out
    }
}

fn strip_url_queries(text: &str) -> String {
    let mut out = String::new();
    let mut pos = 0;
    for (start, _) in text.match_indices("http") {
        let rest = &text[start..];
        if start < pos || !(rest.starts_with("http://") || rest.starts_with("https://")) {
            continue;
        }
        let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '\'' | '"' | '<' | '>' | '`'))
            .map_or(text.len(), |len| start + len);
        out.push_str(&text[pos..start]);
        out.push_str(without_query(&text[start..end]));
        pos = end;
    }
    out.push_str(&text[pos..]);
    out
}

impl<'a> CallHttp<'a> {
    pub(super) fn new(
        transport: Option<Arc<dyn Http>>, net: &'a [String], deadline: Instant,
        allow_write: bool, secrets: &BTreeMap<String, String>,
    ) -> Self {
        let mut state = State::default();
        for value in secrets.values() {
            state.hide(value);
        }
        Self { transport, net, deadline, allow_write, state: Rc::new(RefCell::new(state)) }
    }

    pub(super) fn function<'js>(&self, c: &Ctx<'js>) -> rquickjs::Result<Function<'js>> {
        // 保存されたctxから, 呼び出し終了後に通信できないようにする.
        let state = Rc::downgrade(&self.state);
        let transport = self.transport.clone();
        let net = self.net.to_vec();
        let deadline = self.deadline;
        let allow_write = self.allow_write;
        Function::new(c.clone(), move |ctx: Ctx<'js>, value: Value<'js>| -> rquickjs::Result<Object<'js>> {
            let fail = |message: &str| Exception::throw_message(&ctx, message);
            let (Some(state), Some(transport)) = (state.upgrade(), transport.as_ref()) else {
                return Err(fail("http is not available"));
            };
            // JSのプロパティを読む間はstateを借りない. getterがhttpを呼ぶことがある.
            let req = read_request(value)?;
            let url = without_query(&req.url);
            let mut state = state.borrow_mut();
            if !net.iter().any(|prefix| matches_prefix(prefix, &req.url))
                || (req.url.starts_with("http://") && !loopback_url(&req.url))
            {
                return Err(fail(&format!("not in meta.net: {url}")));
            }
            if !allow_write && req.method != "GET" {
                return Err(fail("only GET is allowed here (POST/PUT/DELETE only in actions)"));
            }
            if state.logs.len() >= MAX_REQUESTS {
                return Err(fail("too many requests"));
            }
            for value in req.headers.values().chain(req.body.iter()) {
                state.hide(value);
            }
            let start = Instant::now();
            let remaining = deadline.saturating_duration_since(start);
            if remaining.is_zero() {
                return Err(fail("request timed out"));
            }
            let response = transport.send(&req, remaining);
            let elapsed = start.elapsed();
            let response = match response {
                Ok(response) if response.body.len() > MAX_RESPONSE_BYTES => Err("response too large".into()),
                Ok(response) => {
                    let text = String::from_utf8_lossy(&response.body).into_owned();
                    state.hide(&text);
                    Ok((response.status, text))
                }
                Err(err) => Err(err),
            };
            let log = HttpLog {
                method: state.redact(&req.method),
                url_without_query: state.redact(url),
                status_or_error: response.as_ref().map(|(status, _)| *status).map_err(|err| state.redact(err)),
                elapsed,
            };
            state.logs.push(log);
            drop(state);
            let (status, text) = response.map_err(|err| fail(&err))?;
            let obj = Object::new(ctx)?;
            obj.set("status", status)?;
            obj.set("text", text)?;
            Ok(obj)
        })
    }

    pub(super) fn redact(&self, text: &str) -> String {
        self.state.borrow().redact(text)
    }

    pub(super) fn finish(self) -> Vec<HttpLog> {
        std::mem::take(&mut self.state.borrow_mut().logs)
    }
}

fn read_request(value: Value<'_>) -> rquickjs::Result<HttpRequest> {
    let obj = value.as_object().ok_or_else(|| rquickjs::Error::new_from_js("request", "object"))?;
    let headers: Value = obj.get("headers")?;
    let headers = if headers.is_undefined() {
        BTreeMap::new()
    } else {
        let headers = headers.as_object().filter(|_| !headers.is_array())
            .ok_or_else(|| rquickjs::Error::new_from_js("headers", "object"))?;
        headers.props::<String, String>().collect::<rquickjs::Result<_>>()?
    };
    Ok(HttpRequest {
        method: string_field(obj, "method")?.unwrap_or_else(|| "GET".into()),
        url: obj.get("url")?,
        headers,
        body: string_field(obj, "body")?,
    })
}
