//! ローマ字で日本語を探す辞書(SKK-JISYO.L. GPL)を用意する(K5, K31).
//! exeには入れない(GPLのため). リポジトリとZIPの`data`に別のファイルとして置き(K35, K82), そこを読む.
//! なければ`storage::install_dir()`に前に取ってきた`SKK-JISYO.L`, それもなければネットから取ってくる.
//! 取ってくる間と取れなかったときは, ローマ字→ひらがな・カタカナだけで探す(辞書なしでも動く).

use super::indexer::{post_to, Shared, STATUS_DICT, WM_APP_INDEX};
use super::storage;
use hikidashi_core::migemo::Dict;
use hikidashi_core::userdict::{Format, UserDict};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;
use windows::Win32::Foundation::HWND;
use windows::Win32::Globalization::{MultiByteToWideChar, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};

/// 取ってくる元(SKK辞書の公開リポジトリ)
pub const HOST: &str = "raw.githubusercontent.com";
pub const PATH: &str = "/skk-dev/dict/master/SKK-JISYO.L";
pub const FILE_NAME: &str = "SKK-JISYO.L";
/// これより少なければ辞書ではないとみなす(SKK-JISYO.Lは約147,000語)
const MIN_ENTRIES: usize = 50_000;
/// EUC-JP(JIS X 0208と0212)
const CP_EUC_JP: u32 = 20932;
pub(super) const CP932: u32 = 932;

pub const WM_APP_USER_DICT: u32 = 0x8000 + 14;
pub const WM_APP_MAIN_DICT: u32 = 0x8000 + 15;

pub fn path() -> PathBuf {
    storage::install_dir().join(FILE_NAME)
}

/// 裏で辞書を読む. なければ取ってきて保存する. 済んだら窓に知らせる(漢字でも探し直す)
pub fn start(hwnd: HWND, shared: Arc<Shared>, dict: Arc<OnceLock<Dict>>) {
    let h = hwnd.0 as isize;
    let _ = std::thread::Builder::new().name("dict".into()).spawn(move || {
        if let Some(d) = prepare(&shared) {
            if dict.set(d).is_ok() {
                post_to(h, WM_APP_MAIN_DICT);
            }
        }
        post_to(h, WM_APP_INDEX);
    });
}

fn prepare(shared: &Shared) -> Option<Dict> {
    let p = path();
    // 同梱したもの(exeの1つ上の`data`など. K82), 前に取ってきたものの順に読む
    let dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf()));
    let beside = dir.into_iter().flat_map(|d| hikidashi_core::migemo::bundled_paths(&d, FILE_NAME));
    for cand in beside.chain(std::iter::once(p.clone())) {
        let Ok(bytes) = std::fs::read(&cand) else { continue };
        match load(&bytes) {
            Ok(d) => {
                storage::log(&format!("dictionary: {} entries from {}", d.len(), cand.display()));
                return Some(d);
            }
            Err(e) => storage::log(&format!("dictionary: {} could not be used ({e})", cand.display())),
        }
    }
    shared.set_status(STATUS_DICT, "Downloading the dictionary for Japanese names…".into());
    let started = std::time::Instant::now();
    let got = super::net::get(HOST, PATH).and_then(|bytes| load(&bytes).map(|d| (bytes, d)));
    match got {
        Ok((bytes, d)) => {
            save(&p, &bytes);
            storage::log(&format!(
                "dictionary: downloaded {} bytes in {} ms, {} entries",
                bytes.len(),
                started.elapsed().as_millis(),
                d.len()
            ));
            shared.set_status(STATUS_DICT, String::new());
            Some(d)
        }
        Err(e) => {
            storage::log(&format!("dictionary: download failed ({e}). Put SKK-JISYO.L at {}", p.display()));
            shared.set_status(STATUS_DICT, "Couldn't download the dictionary, so romaji finds kana only. See Manual".into());
            None
        }
    }
}

/// 辞書の本文(EUC-JPのまま, または手で置いたUTF-8)を読む
fn load(bytes: &[u8]) -> Result<Dict, String> {
    let text = match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => decode_euc_jp(bytes)?,
    };
    let d = Dict::parse(&text);
    if d.len() < MIN_ENTRIES {
        return Err(format!("only {} entries", d.len()));
    }
    Ok(d)
}

fn decode_euc_jp(bytes: &[u8]) -> Result<String, String> {
    decode(bytes, CP_EUC_JP).map_err(|e| format!("EUC-JP: {e}"))
}

pub(super) fn decode(bytes: &[u8], code_page: u32) -> windows::core::Result<String> {
    let flags = MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
    unsafe {
        let n = MultiByteToWideChar(code_page, flags, bytes, None);
        if n <= 0 {
            return Err(windows::core::Error::from_thread());
        }
        let mut buf = vec![0u16; n as usize];
        let n = MultiByteToWideChar(code_page, flags, bytes, Some(&mut buf));
        if n <= 0 {
            return Err(windows::core::Error::from_thread());
        }
        Ok(String::from_utf16_lossy(&buf[..n as usize]))
    }
}

/// 書きかけのファイルが残らないよう, 別の名前で書いてから置き換える
fn save(p: &PathBuf, bytes: &[u8]) {
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = p.with_extension("L.part");
    let ok = std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, p).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
        storage::log(&format!("dictionary: could not save {}", p.display()));
    }
}

pub struct UserDictionary {
    pub current: Arc<UserDict>,
    request: Sender<()>,
    ready: Arc<Mutex<Option<UserDict>>>,
}

impl UserDictionary {
    pub fn start(hwnd: HWND) -> Self {
        let (request, requests) = mpsc::channel();
        let ready = Arc::new(Mutex::new(None));
        let result = ready.clone();
        let h = hwnd.0 as isize;
        let dir = super::ext::user_dir().join("dict");
        let _ = std::thread::Builder::new().name("user-dict".into()).spawn(move || {
            let mut previous = None;
            while requests.recv().is_ok() {
                while requests.try_recv().is_ok() {}
                let Ok(files) = dict_files(&dir) else { continue };
                if previous.as_ref() == Some(&files) {
                    continue;
                }
                let mut dict = UserDict::default();
                let mut loaded = 0;
                for file in &files {
                    let path = dir.join(&file.name);
                    let format = Format::for_path(&path);
                    let Ok(bytes) = fs::read(&path) else { continue };
                    let text = match std::str::from_utf8(&bytes) {
                        Ok(text) => std::borrow::Cow::Borrowed(text),
                        Err(_) => {
                            let code_page = if format == Format::Skk { CP_EUC_JP } else { CP932 };
                            let Ok(text) = decode(&bytes, code_page) else { continue };
                            std::borrow::Cow::Owned(text)
                        }
                    };
                    dict.add_file(&file.name.to_string_lossy(), format, &text);
                    loaded += 1;
                }
                // 読んでいる間に置き換わったファイルも, 次に窓を出したときに確認する.
                previous = (loaded == files.len()).then_some(files);
                for error in dict.errors().iter().take(20) {
                    storage::log(&format!("dict: {} line {}: {}", error.file, error.line, error.reason));
                }
                let words = dict.entries().len();
                *result.lock().unwrap() = Some(dict);
                post_to(h, WM_APP_USER_DICT);
                storage::log(&format!("dict: {words} words from {loaded} files"));
            }
        });
        let dictionary = Self { current: Arc::new(UserDict::default()), request, ready };
        dictionary.reload();
        dictionary
    }

    pub fn reload(&self) {
        let _ = self.request.send(());
    }

    pub fn finish(&mut self) -> bool {
        let Some(dict) = self.ready.lock().unwrap().take() else { return false };
        self.current = Arc::new(dict);
        true
    }
}

#[derive(PartialEq, Eq)]
struct DictFile {
    name: OsString,
    len: u64,
    modified: SystemTime,
}

fn dict_files(dir: &Path) -> io::Result<Vec<DictFile>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry?;
        let metadata = entry.metadata()?;
        if metadata.is_file() {
            files.push(DictFile { name: entry.file_name(), len: metadata.len(), modified: metadata.modified()? });
        }
    }
    files.sort_by_cached_key(|file| (file.name.to_string_lossy().to_lowercase(), file.name.clone()));
    Ok(files)
}
