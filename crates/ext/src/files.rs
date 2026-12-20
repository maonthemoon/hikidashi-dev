//! 拡張が宣言した場所の読み取りと, 試しで差し替える場所.

use crate::services::{ServiceCall, ServiceSource};
use crate::{ExtMeta, Services};
use rquickjs::{function::Opt, Ctx, Exception, Function, IntoJs, Object, Value};
use serde_json::json;
use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

const MAX_LOCATIONS: usize = 8;
const MAX_PATH_CHARS: usize = 260;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_ENTRIES: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    File,
    Folder,
}

impl FileKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Folder => "folder",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileSpec {
    pub name: String,
    pub kind: FileKind,
    pub label: String,
    pub path: Option<String>,
}

pub struct FileEntry {
    pub name: String,
    pub kind: FileKind,
    pub size: u64,
}

#[derive(Clone)]
pub struct FilePath {
    /// 利用者が選んだ場所か, 例を置いた拡張のディレクトリ.
    pub root: PathBuf,
    /// rootの中で読む場所. root自体を読むときは空.
    pub relative: PathBuf,
}

impl FilePath {
    pub fn path(&self) -> PathBuf {
        if self.relative.as_os_str().is_empty() { self.root.clone() } else { self.root.join(&self.relative) }
    }

    fn file_name(&self) -> String {
        let path = if self.relative.as_os_str().is_empty() { &self.root } else { &self.relative };
        let path = path.to_string_lossy();
        path.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(&path).into()
    }
}

pub trait FileServices: Send + Sync {
    fn location(&self, _extension: &str, spec: &FileSpec) -> Option<PathBuf> {
        spec.path.as_ref().map(PathBuf::from)
    }

    /// 最多でlimit + 1バイト読む. 余分な1バイトで上限を超えたことを知らせる.
    fn read_file(&self, path: &FilePath, limit: usize) -> io::Result<Vec<u8>>;
    fn list_dir(&self, path: &FilePath) -> io::Result<Box<dyn Iterator<Item = io::Result<FileEntry>>>>;
    fn decode_cp932(&self, bytes: &[u8]) -> Result<String, String>;
    fn log_read(&self, _message: &str) {}
}

#[derive(Default)]
pub(super) struct ExampleFiles {
    pub root: PathBuf,
    pub paths: BTreeMap<String, PathBuf>,
    pub services: Option<Arc<dyn Services>>,
    pub missing: Mutex<Option<String>>,
}

pub(super) fn read_specs(value: &Value<'_>) -> Result<Vec<FileSpec>, String> {
    if value.is_undefined() {
        return Ok(vec![]);
    }
    let entries = record(value).ok_or("meta.files: must be an object")?;
    let mut specs = Vec::new();
    for entry in entries.props::<String, Value>() {
        let (name, value) = entry.map_err(|err| format!("meta.files: {err}"))?;
        let invalid = |reason| format!("meta.files.{name}: {reason}");
        if specs.len() == MAX_LOCATIONS {
            return Err(invalid("at most 8 locations are allowed"));
        }
        if name.is_empty() || name.len() > 32 || !name.bytes().all(|b|
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
        {
            return Err(invalid("use 1 to 32 lowercase ASCII letters, digits, underscores, or hyphens"));
        }
        let entry = record(&value).ok_or_else(|| invalid("must be an object"))?;
        let kind = match crate::string_field(entry, "kind").ok().flatten().as_deref() {
            Some("file") => FileKind::File,
            Some("folder") => FileKind::Folder,
            _ => return Err(invalid(r#"kind must be "file" or "folder""#)),
        };
        let label = crate::string_field(entry, "label").map_err(|_| invalid("label must be a string"))?
            .unwrap_or_else(|| name.clone());
        let path = crate::string_field(entry, "path").map_err(|_| invalid("path must be a string"))?;
        if let Some(path) = &path {
            if !absolute_path(path) {
                return Err(invalid("path must be an absolute Windows path"));
            }
            validate_length_and_nul(path).map_err(invalid)?;
        }
        specs.push(FileSpec { name, kind, label, path });
    }
    Ok(specs)
}

fn record<'a, 'js>(value: &'a Value<'js>) -> Option<&'a Object<'js>> {
    value.as_object().filter(|_| !value.is_array() && !value.is_function() && !value.is_promise())
}

fn absolute_path(path: &str) -> bool {
    matches!(path.as_bytes(), [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic())
        || unc_share(path).is_some()
}

fn unc_share(path: &str) -> Option<(&str, &str)> {
    let mut parts = path.strip_prefix(r"\\")?.split(['\\', '/']);
    let (server, share) = (parts.next()?, parts.next()?);
    let valid = |part: &str| !matches!(part.trim_end_matches(' '), "" | "." | ".." | "?");
    (valid(server) && valid(share)).then_some((server, share))
}

fn validate_length_and_nul(path: &str) -> Result<(), &'static str> {
    if path.contains('\0') {
        return Err("path must not contain NUL");
    }
    if path.chars().count() > MAX_PATH_CHARS {
        return Err("path is longer than 260 characters");
    }
    Ok(())
}

pub(super) fn relative_path(path: &str) -> Result<PathBuf, &'static str> {
    validate_length_and_nul(path)?;
    if path.starts_with(['\\', '/']) || path.contains(':') {
        return Err("path must be relative");
    }
    let mut result = PathBuf::new();
    for part in path.split(['\\', '/']) {
        // Windowsは末尾の空白を除いた名前を解釈する.
        match part.trim_end_matches(' ') {
            ".." => return Err("path must not contain .."),
            "." | "" => (),
            _ => result.push(part),
        }
    }
    Ok(result)
}

fn find_path(
    source: &ServiceSource, backend: Option<&dyn FileServices>, extension: &str,
    spec: &FileSpec, relative: &str, list: bool,
) -> Result<FilePath, String> {
    let child = relative_path(relative)?;
    if spec.kind == FileKind::File {
        if !relative.is_empty() {
            return Err("relative must be empty for a file".into());
        }
        if list {
            return Err(format!("{} is not a folder", spec.label));
        }
    }
    let path = match source {
        ServiceSource::Example(example) => example.files.paths.get(&spec.name).map(|fixture| FilePath {
            root: example.files.root.clone(),
            relative: if child.as_os_str().is_empty() { fixture.clone() } else { fixture.join(&child) },
        }),
        ServiceSource::Host(_) => match backend {
            Some(backend) => backend.location(extension, spec),
            None => spec.path.as_ref().map(PathBuf::from),
        }
            .map(|root| FilePath { root, relative: child }),
    };
    let path = path.ok_or_else(|| {
        let message = format!("{} is not set", spec.label);
        if let ServiceSource::Example(example) = source {
            example.files.missing.lock().unwrap().get_or_insert_with(|| format!("{message}; add files to the example"));
        }
        message
    })?;
    validate_length_and_nul(&path.path().to_string_lossy())?;
    Ok(path)
}

fn io_reason(path: &FilePath, error: io::Error) -> String {
    use io::ErrorKind::*;
    let root = path.root.to_string_lossy();
    if let Some((server, share)) = unc_share(&root).filter(|_| matches!(error.kind(),
        HostUnreachable | NetworkUnreachable | NetworkDown | NotConnected | ConnectionAborted |
        ConnectionRefused | ConnectionReset | TimedOut))
    {
        return format!(r"can't reach \\{server}\{share}");
    }
    if error.kind() == NotFound {
        return format!("can't find {}", path.file_name());
    }
    error.to_string()
}

fn read_text(backend: &dyn FileServices, path: &FilePath) -> Result<(String, usize, &'static str), String> {
    let bytes = backend.read_file(path, MAX_BYTES).map_err(|err| io_reason(path, err))?;
    let len = bytes.len();
    if len > MAX_BYTES {
        return Err(format!("{} is larger than 4 MB", path.file_name()));
    }
    match std::str::from_utf8(&bytes) {
        Ok(text) => Ok((text.strip_prefix('\u{feff}').unwrap_or(text).into(), len, "utf-8")),
        Err(_) => Ok((backend.decode_cp932(&bytes)?, len, "cp932")),
    }
}

fn list_files(backend: &dyn FileServices, path: &FilePath) -> Result<String, String> {
    let mut entries = BTreeMap::new();
    for entry in backend.list_dir(path).map_err(|err| io_reason(path, err))? {
        let entry = entry.map_err(|err| io_reason(path, err))?;
        entries.insert(entry.name, (entry.kind, entry.size));
        if entries.len() > MAX_ENTRIES {
            entries.pop_last();
        }
    }
    let rows: Vec<_> = entries.into_iter().map(|(name, (kind, size))|
        json!({ "name": name, "kind": kind.as_str(), "size": size })).collect();
    Ok(serde_json::Value::Array(rows).to_string())
}

enum FileReadResult {
    Text { text: String, len: usize, encoding: &'static str },
    Listing(String),
}

pub(super) fn install<'js>(
    call: &Rc<ServiceCall>, object: &Object<'js>, meta: &ExtMeta, allowed: bool,
) -> rquickjs::Result<()> {
    let specs = Rc::new(meta.files.clone());
    for (method, list) in [("readText", false), ("listFiles", true)] {
        let call = Rc::downgrade(call);
        let specs = specs.clone();
        let extension = meta.name.clone();
        object.set(method, Function::new(object.ctx().clone(),
            move |ctx: Ctx<'js>, name: String, Opt(relative): Opt<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                let fail = |reason| Exception::throw_message(&ctx, &format!("readText: {reason}"));
                let call = call.upgrade().ok_or_else(|| fail("use it in items or an action"))?;
                let services = match &call.source {
                    ServiceSource::Host(host) => host.as_deref(),
                    ServiceSource::Example(example) => example.files.services.as_deref(),
                };
                let backend = services.and_then(Services::extension_files);
                let log_backend = backend.clone();
                let log = |message: &str| {
                    if let Some(backend) = &log_backend {
                        backend.log_read(&format!("ext: read {extension}.{name} {message}"));
                    }
                };
                let start = Instant::now();
                let result = (|| -> Result<String, String> {
                    if !allowed {
                        return Err("use it in items or an action".into());
                    }
                    let spec = specs.iter().find(|spec| spec.name == name).ok_or_else(|| format!("{name} is not set"))?;
                    let relative = relative.filter(|value| !value.is_undefined()).map(|value|
                        value.as_string().and_then(|s| s.to_string().ok()).ok_or("relative must be a string"))
                        .transpose()?.unwrap_or_default();
                    let path = find_path(&call.source, backend.as_deref(), &extension, spec, &relative, list)?;
                    let backend = backend.ok_or("file service is unavailable")?;
                    let (tx, rx) = mpsc::sync_channel(1);
                    let timeout_path = path.clone();
                    let read_backend = backend.clone();
                    std::thread::spawn(move || {
                        let result = if list {
                            list_files(read_backend.as_ref(), &path).map(FileReadResult::Listing)
                        } else {
                            read_text(read_backend.as_ref(), &path).map(|(text, len, encoding)|
                                FileReadResult::Text { text, len, encoding })
                        };
                        let _ = tx.send(result);
                    });
                    let result = rx.recv_timeout(call.file_remaining()).map_err(|_| {
                        if call.file_cancelled() { "cancelled".to_string() }
                        else if let Some((server, share)) = unc_share(&timeout_path.path().to_string_lossy()) {
                            format!(r"can't reach \\{server}\{share}")
                        } else { "timed out".into() }
                    })??;
                    match result {
                        FileReadResult::Text { text, len, encoding } => {
                            log(&format!("{len} bytes {encoding} {}ms", start.elapsed().as_millis()));
                            Ok(text)
                        }
                        FileReadResult::Listing(text) => Ok(text),
                    }
                })();
                match result {
                    Ok(text) if list => ctx.json_parse(text),
                    Ok(text) => text.into_js(&ctx),
                    Err(reason) => {
                        log(&format!("failed: {reason}"));
                        let message = format!("readText: {reason}");
                        // ファイルサーバーの応答が遅いときも, OSが返した失敗理由を使う.
                        call.keep_file_error_after_deadline(&message);
                        Err(Exception::throw_message(&ctx, &message))
                    }
                }
            })?)?;
    }
    Ok(())
}
