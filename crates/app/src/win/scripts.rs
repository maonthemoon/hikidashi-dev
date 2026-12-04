//! スクリプトのフォルダー(`%APPDATA%\Hikidashi\scripts`)の読み込みと実行. 見出しや出力の読み取りは`hikidashi_core::scripts`.

use super::storage;
use hikidashi_core::aiprompt::{self, AiScript};
use hikidashi_core::scripts::{self, Lang, RunOutcome, Script, ScriptMode, ScriptWait, TIMEOUT_SECS};
use hikidashi_core::trust::Trust;
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::{MultiByteToWideChar, CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// 読む出力の大きさの上限(バイト)
const MAX_OUTPUT: u64 = 4 * 1024 * 1024;
/// 見出しを読むために読むファイルの大きさの上限(バイト)
const MAX_SOURCE: u64 = 256 * 1024;

/// スクリプトが終わった(`run`の結果). wparamは仕事の番号
pub const WM_APP_SCRIPT: u32 = 0x8000 + 41;
/// `list`の結果がそろった
pub const WM_APP_SCRIPT_LIST: u32 = 0x8000 + 42;

pub fn dir() -> PathBuf {
    storage::data_dir().join("scripts")
}

const TRUST_FILE: &str = "trusted.tsv";

pub fn read_trust() -> io::Result<Trust> {
    match std::fs::read_to_string(storage::data_dir().join(TRUST_FILE)) {
        Ok(text) => Ok(Trust::parse(&text)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Trust::default()),
        Err(err) => Err(err),
    }
}

pub fn write_trust(trust: &Trust) -> io::Result<()> {
    storage::write_atomic(TRUST_FILE, trust.to_text().as_bytes())
}

pub fn save_ai_script(script: &AiScript) -> io::Result<String> {
    let dir = dir();
    std::fs::create_dir_all(&dir)?;
    let bytes = aiprompt::file_bytes(&script.file_name, &script.text);
    let (name, mut file) = aiprompt::with_available_file_name(&script.file_name, |name| {
        let path = dir.join(name);
        match std::fs::OpenOptions::new().write(true).create_new(true).share_mode(0).open(&path) {
            Err(err) if err.kind() == io::ErrorKind::PermissionDenied && path.is_dir() => Err(io::ErrorKind::AlreadyExists.into()),
            result => result,
        }
    })?;
    let path = dir.join(&name);
    let saved = (|| {
        // 同名のスクリプトを削除していた場合, 以前の実行確認は使わない.
        let mut trust = read_trust()?;
        if trust.forget(&path.to_string_lossy()) {
            write_trust(&trust)?;
        }
        file.write_all(&bytes)
    })();
    drop(file);
    if let Err(err) = saved {
        let _ = std::fs::remove_file(&path);
        return Err(err);
    }
    Ok(name)
}

/// フォルダーの見た目(ファイル名と更新日時). 変わったら読み直す. フォルダーがなければ空(作らない)
pub fn signature() -> Vec<(String, Option<SystemTime>)> {
    let Ok(rd) = std::fs::read_dir(dir()) else { return vec![] };
    let mut v: Vec<(String, Option<SystemTime>)> = rd
        .filter_map(|e| e.ok())
        .filter(|e| Lang::of(&e.file_name().to_string_lossy()).is_some())
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.metadata().and_then(|m| m.modified()).ok()))
        .collect();
    v.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    v
}

/// フォルダーのスクリプトを読む. 使えないもの(`list`でキーワードがないなど)はログに書いて飛ばす
pub fn load() -> Vec<Script> {
    let mut out = vec![];
    for (name, _) in signature() {
        let path = dir().join(&name);
        let mut bytes = vec![];
        if std::fs::File::open(&path).and_then(|f| f.take(MAX_SOURCE).read_to_end(&mut bytes)).is_err() {
            continue;
        }
        let text = scripts::decode(&bytes, system_cp);
        match Script::from_source(&path.to_string_lossy(), &text) {
            Ok(s) => out.push(s),
            Err(e) => storage::log(&format!("scripts: skipped {e}")),
        }
    }
    out
}

/// システムのコードページ(ANSI)で読む
fn system_cp(bytes: &[u8]) -> String {
    unsafe {
        let n = MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, None);
        if n <= 0 {
            return String::from_utf8_lossy(bytes).into_owned();
        }
        let mut buf = vec![0u16; n as usize];
        let m = MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, Some(&mut buf));
        String::from_utf16_lossy(&buf[..m.max(0) as usize])
    }
}

/// cmdで特別な意味を持つ文字を`^`で打ち消す
fn cmd_escape(arg: &str) -> String {
    let mut o = String::new();
    for c in arg.chars() {
        if "&|<>^()".contains(c) {
            o.push('^');
        }
        o.push(c);
    }
    o
}

fn base(mut c: Command) -> Command {
    c.creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).env("PYTHONIOENCODING", "utf-8");
    // 作業フォルダーはユーザーのホーム
    let home = storage::env("USERPROFILE");
    if !home.is_empty() && std::path::Path::new(&home).is_dir() {
        c.current_dir(home);
    }
    c
}

fn powershell(path: &str, bypass: bool) -> Command {
    let mut c = Command::new("powershell.exe");
    c.arg("-NoProfile");
    if bypass {
        c.args(["-ExecutionPolicy", "Bypass"]);
    }
    c.arg("-File").arg(path);
    c
}

fn spawn_python(mut spawn: impl FnMut(Command) -> std::io::Result<Child>) -> Result<Child, String> {
    let mut c = Command::new("py");
    c.arg("-3");
    spawn(c).or_else(|_| spawn(Command::new("python"))).map_err(|e| format!("py and python were not found ({e})"))
}

fn spawn(s: &Script, arg: &str) -> Result<Child, String> {
    match s.lang {
        Lang::PowerShell => {
            let mut c = powershell(&s.path, false);
            if !arg.is_empty() {
                c.arg(arg);
            }
            base(c).spawn().map_err(|e| e.to_string())
        }
        Lang::Batch => {
            // `cmd.exe /c "<path>" [引数]`. 外側をもう1組の引用符で包み, パスの引用符が残るようにする
            let tail = if arg.is_empty() { String::new() } else { format!(" {}", cmd_escape(arg)) };
            let mut c = Command::new("cmd.exe");
            c.raw_arg(format!("/c \"\"{}\"{}\"", s.path, tail));
            base(c).spawn().map_err(|e| e.to_string())
        }
        Lang::Python => spawn_python(|mut c| {
            c.arg(&s.path);
            if !arg.is_empty() {
                c.arg(arg);
            }
            base(c).spawn()
        }),
    }
}

pub fn spawn_action(s: &Script, value: &str, args: &[String], cwd: &Path) -> Result<Child, String> {
    let spawn = |mut c: Command| {
        c.arg(value).args(args);
        let mut c = base(c);
        if cwd.is_dir() {
            c.current_dir(cwd);
        }
        if s.wait == ScriptWait::Start {
            c.stdout(Stdio::null()).stderr(Stdio::null());
        }
        c.spawn()
    };
    let c = match s.lang {
        Lang::PowerShell => powershell(&s.path, true),
        // WindowsのCommandはバッチをcmd.exeで開き, 引数をcmd用に引用する.
        Lang::Batch => Command::new(&s.path),
        Lang::Python => {
            let Some(python) = &s.python else {
                return spawn_python(|mut c| {
                    c.arg(&s.path);
                    spawn(c)
                });
            };
            let mut c = Command::new(storage::expand(python));
            c.arg(&s.path);
            c
        }
    };
    spawn(c).map_err(|e| e.to_string())
}

pub fn preview(bytes: &[u8]) -> Vec<String> {
    scripts::decode(bytes, system_cp).lines().take(12).map(str::to_string).collect()
}

pub fn read_action(path: &str, bytes: &[u8]) -> Result<Script, String> {
    let script = Script::from_source(path, &scripts::decode(bytes, system_cp))?;
    if script.action_target.is_none() {
        return Err(format!("{path}: missing @hikidashi.for"));
    }
    Ok(script)
}

pub fn wait_action(mut child: Child, wait: ScriptWait) -> (RunOutcome, Instant) {
    match wait {
        ScriptWait::Start => {
            let mut o = RunOutcome::default();
            record_exit(&mut o, child.wait());
            (o, Instant::now())
        }
        ScriptWait::None | ScriptWait::Output => collect_output(child, wait == ScriptWait::Output),
    }
}

/// 出力を読み続けるスレッド. 読めた分を共有の入れ物に足す(打ち切ったときも読めた分は使える)
fn reader<R: Read + Send + 'static>(mut r: R) -> (Arc<Mutex<Option<Vec<u8>>>>, std::thread::JoinHandle<()>) {
    let buf = Arc::new(Mutex::new(Some(Vec::new())));
    let b = buf.clone();
    let h = std::thread::spawn(move || {
        let mut chunk = [0u8; 8192];
        loop {
            match r.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let mut buf = b.lock().unwrap();
                    let Some(buf) = buf.as_mut() else { break };
                    buf.extend_from_slice(&chunk[..n]);
                }
            }
        }
    });
    (buf, h)
}

/// 実行して, 終わるか30秒たつまで待つ(呼ぶ側は別のスレッド)
pub fn run(s: &Script, arg: &str) -> RunOutcome {
    storage::log(&format!("scripts: run {}", s.path));
    match spawn(s, arg) {
        Ok(child) => collect_output(child, true).0,
        Err(e) => RunOutcome { spawn_error: Some(e), ..Default::default() },
    }
}

fn record_exit(o: &mut RunOutcome, status: std::io::Result<std::process::ExitStatus>) {
    match status {
        Ok(st) => o.exit_code = Some(st.code().unwrap_or(-1)),
        Err(e) => o.spawn_error = Some(e.to_string()),
    }
}

fn collect_output(mut child: Child, bounded: bool) -> (RunOutcome, Instant) {
    let limit = if bounded { MAX_OUTPUT } else { u64::MAX };
    let (out, out_h) = reader(child.stdout.take().unwrap().take(limit));
    let (err, err_h) = reader(child.stderr.take().unwrap().take(limit));
    let mut o = RunOutcome::default();
    if bounded {
        let start = Instant::now();
        loop {
            match child.try_wait().transpose() {
                Some(status) => {
                    record_exit(&mut o, status);
                    break;
                }
                None if start.elapsed() > Duration::from_secs(TIMEOUT_SECS) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    o.timed_out = true;
                    break;
                }
                None => std::thread::sleep(Duration::from_millis(20)),
            }
        }
    } else {
        record_exit(&mut o, child.wait());
    }
    // 孫のプロセスが出力の口を持ったままのことがあるので, 読み終わりを待つのは1秒まで
    let finished = Instant::now();
    let until = finished + Duration::from_secs(1);
    while Instant::now() < until && !(out_h.is_finished() && err_h.is_finished()) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let out = out.lock().unwrap().take().unwrap_or_default();
    let err = err.lock().unwrap().take().unwrap_or_default();
    o.stdout = scripts::decode(&out, system_cp);
    o.stderr = scripts::decode(&err, system_cp);
    (o, finished)
}

/// `list`のスクリプトごとの, 結果の覚え
#[derive(Default)]
pub struct ListState {
    pub cache: Option<Arc<scripts::ListCache>>,
    pub fetched: Option<Instant>,
    pub running: bool,
    pub error: Option<String>,
}

pub type Lists = Arc<Mutex<HashMap<String, ListState>>>;

/// `list`のスクリプトの結果が古い(または一度もない)なら, 裏で動かし直す. 動かしたらtrue
pub fn ensure_list(lists: &Lists, s: &Script, hwnd: HWND) -> bool {
    debug_assert!(s.mode == ScriptMode::List);
    {
        let mut g = lists.lock().unwrap();
        let st = g.entry(s.path.clone()).or_default();
        let stale = st.fetched.is_none_or(|t| t.elapsed().as_secs() >= s.refresh_secs);
        if st.running || !stale {
            return false;
        }
        st.running = true;
    }
    let (lists, s, h) = (lists.clone(), s.clone(), hwnd.0 as isize);
    let _ = std::thread::Builder::new().name("script-list".into()).spawn(move || {
        let o = run(&s, "");
        let mut g = lists.lock().unwrap();
        let st = g.entry(s.path.clone()).or_default();
        st.running = false;
        st.fetched = Some(Instant::now());
        if let Some(e) = &o.spawn_error {
            st.error = Some(e.clone());
        } else if o.timed_out {
            st.error = Some(format!("Stopped after {TIMEOUT_SECS} seconds"));
        } else if o.exit_code.is_some_and(|c| c != 0) {
            let last = scripts::output_lines(&o.stderr).pop().unwrap_or_default();
            st.error = Some(format!("Exit code {}. {}", o.exit_code.unwrap_or(-1), last));
        } else {
            st.error = None;
            st.cache = Some(Arc::new(scripts::ListCache::new(scripts::parse_list(&o.stdout))));
        }
        if let Some(e) = &st.error {
            storage::log(&format!("scripts: list {} failed: {e}", s.path));
        }
        drop(g);
        unsafe {
            let _ = PostMessageW(Some(HWND(h as *mut _)), WM_APP_SCRIPT_LIST, WPARAM(0), LPARAM(0));
        }
    });
    true
}
