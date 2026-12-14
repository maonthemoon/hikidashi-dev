//! `storage::data_dir()`の`scripts`フォルダーの読み込みと実行. 見出しや出力の読み取りは`hikidashi_core::scripts`.

use super::{kind_actions, storage};
use hikidashi_core::aiprompt::{self, AiScript};
use hikidashi_core::argflow::{split_arguments, trim_trailing_empty_fields};
use hikidashi_core::argmemo::ArgumentValue;
use hikidashi_core::scripts::{self, Lang, RunOutcome, Script, ScriptMode, ScriptWait, TIMEOUT_SECS};
use hikidashi_core::trust::{Confirmation, Trust};
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use windows::core::w;
use windows::Win32::Globalization::{MultiByteToWideChar, CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// 読む出力の大きさの上限(バイト)
const MAX_OUTPUT: u64 = 4 * 1024 * 1024;
/// 見出しを読むために読むファイルの大きさの上限(バイト)
const MAX_SOURCE: u64 = 256 * 1024;

/// スクリプトが終わった(`run`の結果). wparamは仕事の番号
pub const WM_APP_SCRIPT: u32 = 0x8000 + 41;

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

pub fn check_trust(path: &str, bytes: &[u8], previewed: Option<&[u8]>) -> Result<Confirmation, String> {
    let mut trust = read_trust().map_err(|e| format!("Could not read trusted.tsv: {e}"))?;
    let decision = trust.confirmation(path, bytes, previewed);
    if decision == Confirmation::Approved {
        trust.trust(path, bytes);
        write_trust(&trust).map_err(|e| format!("Could not save trusted.tsv: {e}"))?;
    }
    Ok(decision)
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
        match Script::from_source_with_options(&path.to_string_lossy(), &text, storage::expand, storage::log) {
            Ok(s) => out.push(s),
            Err(e) => storage::log(&format!("scripts: skipped {e}")),
        }
    }
    out
}

/// Windowsに設定されたコードページ(レジストリの`Nls\CodePage`の`ACP`か`OEMCP`). 読めなければ`CP_ACP`.
/// exeの設定(`hikidashi.manifest`の`activeCodePage`)でこのプロセスの`CP_ACP`と`CP_OEMCP`はUTF-8になるので,
/// それで読むとShift_JISの出力が化ける(2026-12-14. 自前のPCでスクリプトの出力の日本語が化けた)
fn windows_code_page(oem: bool) -> u32 {
    static ACP: OnceLock<u32> = OnceLock::new();
    static OEMCP: OnceLock<u32> = OnceLock::new();
    let read = || {
        let name = if oem { w!("OEMCP") } else { w!("ACP") };
        let mut buf = [0u16; 16];
        let mut size = std::mem::size_of_val(&buf) as u32;
        let r = unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, w!(r"SYSTEM\CurrentControlSet\Control\Nls\CodePage"), name, RRF_RT_REG_SZ,
                None, Some(buf.as_mut_ptr().cast()), Some(&mut size))
        };
        let s = String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())]);
        if r.is_ok() { s.trim().parse().unwrap_or(CP_ACP) } else { CP_ACP }
    };
    *if oem { OEMCP.get_or_init(read) } else { ACP.get_or_init(read) }
}

fn decode_with(bytes: &[u8], cp: u32) -> String {
    unsafe {
        let n = MultiByteToWideChar(cp, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, None);
        if n <= 0 {
            return String::from_utf8_lossy(bytes).into_owned();
        }
        let mut buf = vec![0u16; n as usize];
        let m = MultiByteToWideChar(cp, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, Some(&mut buf));
        String::from_utf16_lossy(&buf[..m.max(0) as usize])
    }
}

/// ファイルの中身を, Windowsに設定されたコードページ(ANSI. メモ帳の「ANSI」)で読む
pub(super) fn system_cp(bytes: &[u8]) -> String {
    decode_with(bytes, windows_code_page(false))
}

/// プログラムの出力を, Windowsに設定されたコンソールのコードページ(OEM)で読む. PowerShellとcmdはこれで書く
pub(super) fn console_cp(bytes: &[u8]) -> String {
    decode_with(bytes, windows_code_page(true))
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

fn spawn_python(s: &Script, mut spawn: impl FnMut(Command) -> io::Result<Child>) -> Result<Child, String> {
    let mut launch = |mut c: Command| {
        c.arg(&s.path);
        spawn(c)
    };
    if let Some(python) = &s.python {
        return launch(Command::new(storage::expand(python))).map_err(|e| e.to_string());
    }
    let mut c = Command::new("py");
    c.arg("-3");
    launch(c).or_else(|_| launch(Command::new("python"))).map_err(|e| format!("py and python were not found ({e})"))
}

/// cmdで特別な意味を持つ文字を`^`で打ち消す.
fn cmd_escape(arg: &str) -> String {
    let mut escaped = String::new();
    for ch in arg.chars() {
        if "&|<>^()".contains(ch) {
            escaped.push('^');
        }
        escaped.push(ch);
    }
    escaped
}

fn legacy_batch_command_line(path: &str, remainder: &str) -> String {
    let tail = if remainder.is_empty() { String::new() } else { format!(" {}", cmd_escape(remainder)) };
    format!("/c \"\"{}\"{}\"", path, tail)
}

fn spawn(s: &Script, args: &[String], legacy_batch_remainder: Option<&str>) -> Result<Child, String> {
    let c = match s.lang {
        Lang::PowerShell => powershell(&s.path, false),
        Lang::Batch => {
            let mut c = Command::new("cmd.exe");
            if let Some(remainder) = legacy_batch_remainder {
                c.raw_arg(legacy_batch_command_line(&s.path, remainder));
                return base(c).spawn().map_err(|e| e.to_string());
            }
            c.arg("/c").arg(&s.path);
            c
        }
        Lang::Python => return spawn_python(s, |c| base(c).args(args).spawn()),
    };
    base(c).args(args).spawn().map_err(|e| e.to_string())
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
        Lang::Python => return spawn_python(s, spawn),
    };
    spawn(c).map_err(|e| e.to_string())
}

pub fn preview(bytes: &[u8]) -> Vec<String> {
    scripts::decode(bytes, system_cp).lines().take(12).map(str::to_string).collect()
}

pub fn read_action(path: &str, bytes: &[u8]) -> Result<Script, String> {
    let script = parse(path, bytes)?;
    if script.action_target.is_none() {
        return Err(format!("{path}: missing @hikidashi.for"));
    }
    Ok(script)
}

fn parse(path: &str, bytes: &[u8]) -> Result<Script, String> {
    Script::from_source_with_options(path, &scripts::decode(bytes, system_cp), storage::expand, |_| {})
}

pub fn read_keyword(path: &str, mode: ScriptMode) -> Result<(Script, Vec<u8>), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Could not read {path}: {e}"))?;
    let script = parse(path, &bytes)?;
    if script.mode != mode || script.keyword.is_none() {
        return Err(format!("{path}: no longer a {} script with @hikidashi.keyword", if mode == ScriptMode::List { "list" } else { "run" }));
    }
    Ok((script, bytes))
}

pub fn trusted_list(s: &Script) -> Result<Option<Script>, String> {
    let (script, bytes) = read_keyword(&s.path, ScriptMode::List)?;
    if check_trust(&script.path, &bytes, None)? != Confirmation::Trusted {
        storage::log(&format!("scripts: list \"{}\" not trusted", script.title));
        return Ok(None);
    }
    Ok(Some(script))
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
    let mut fields = if arg.is_empty() { vec![] } else { split_arguments(arg, &s.arguments) };
    trim_trailing_empty_fields(&mut fields);
    let args: Vec<String> = fields.into_iter().map(|field| field.value).collect();
    run_values(s, &args, arg, &[])
}

pub enum RunInput {
    Text(String),
    Values { values: Vec<String>, picked: Vec<usize> },
}

impl RunInput {
    pub fn run(&self, script: &Script) -> RunOutcome {
        match self {
            Self::Text(text) => run(script, text),
            Self::Values { values, picked } => run_values(script, values, values.first().map_or("", String::as_str), picked),
        }
    }
}

fn run_values(s: &Script, args: &[String], remainder: &str, picked: &[usize]) -> RunOutcome {
    storage::log(&format!("scripts: run {}", s.path));
    let legacy_batch = legacy_batch_eligible(s).then_some(remainder);
    match spawn(s, args, legacy_batch) {
        Ok(child) => {
            if s.mode == ScriptMode::Run {
                let entered = s.arguments.iter().zip(args).enumerate()
                    .map(|(index, (argument, value))| (index, argument, if picked.contains(&index) {
                        ArgumentValue::Selected(value)
                    } else {
                        ArgumentValue::Typed(value)
                    }));
                kind_actions::remember_arguments(&s.path, entered);
            }
            collect_output(child, true).0
        }
        Err(e) => RunOutcome { spawn_error: Some(e), ..Default::default() },
    }
}

fn legacy_batch_eligible(script: &Script) -> bool {
    script.lang == Lang::Batch && script.arguments.len() <= 1 && script.arguments.first().is_none_or(|argument| {
        matches!(&argument.kind, scripts::ArgumentKind::Text { choices, list: None } if choices.is_empty())
    })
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
    o.stdout = scripts::decode(&out, console_cp);
    o.stderr = scripts::decode(&err, console_cp);
    (o, finished)
}

#[cfg(test)]
mod tests {
    use super::{legacy_batch_command_line, legacy_batch_eligible};
    use hikidashi_core::scripts::Script;

    #[test]
    fn legacy_single_argument_batch_keeps_the_remainder_unquoted() {
        assert_eq!(legacy_batch_command_line(r"C:\scripts\find.cmd", "abc def"),
            r#"/c ""C:\scripts\find.cmd" abc def""#);
    }

    #[test]
    fn configured_batch_argument_uses_one_argument_per_value() {
        let plain = Script::from_source("plain.cmd", "# @hikidashi.keyword x\n# @hikidashi.argument\n").unwrap();
        let choices = Script::from_source("choices.cmd", "# @hikidashi.keyword x\n# @hikidashi.argument Team choices=Sales,Design\n").unwrap();
        let list = Script::from_source("list.cmd", "# @hikidashi.keyword x\n# @hikidashi.argument Team list=teams\n").unwrap();
        let row_kind = Script::from_source("folder.cmd", "# @hikidashi.keyword x\n# @hikidashi.argument folder Place\n").unwrap();
        assert!(legacy_batch_eligible(&plain));
        assert!(!legacy_batch_eligible(&choices));
        assert!(!legacy_batch_eligible(&list));
        assert!(!legacy_batch_eligible(&row_kind));
    }
}
