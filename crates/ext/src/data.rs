use rquickjs::{Exception, Value};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_BYTES: usize = 1024 * 1024;
const TOO_LARGE: &str = "Extension data exceeds 1 MiB.";
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

pub(super) fn encode(value: Value<'_>) -> rquickjs::Result<Option<String>> {
    let ctx = value.ctx().clone();
    if value.is_undefined() {
        return Ok(None);
    }
    let json = ctx.json_stringify(value)?
        .ok_or_else(|| Exception::throw_message(&ctx, "data must be a JSON value."))?.to_string()?;
    if json.len() > MAX_BYTES {
        return Err(Exception::throw_message(&ctx, TOO_LARGE));
    }
    Ok(Some(json))
}

pub(super) fn read(root: &Path, name: &str) -> io::Result<Vec<u8>> {
    let path = root.join("extensions/data").join(format!("{}.json", name.to_lowercase()));
    let file = match File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(b"null".to_vec()),
        Err(err) => return Err(err),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, TOO_LARGE));
    }
    Ok(bytes)
}

pub(super) fn save(root: &Path, name: &str, json: &str) -> io::Result<()> {
    let dir = root.join("extensions/data");
    fs::create_dir_all(&dir)?;
    // 設定の書き出しに途中のファイルが入らないよう, extensionsの外で書く.
    let (tmp, mut file) = loop {
        let number = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let tmp = root.join(format!(".extension-data-{}-{number}.tmp", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(file) => break (tmp, file),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    };
    let result = file.write_all(json.as_bytes());
    drop(file);
    let result = result.and_then(|()| fs::rename(&tmp, dir.join(format!("{}.json", name.to_lowercase()))));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
