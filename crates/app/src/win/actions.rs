//! 開く, コピー, kill などの実際の操作.

use super::storage::{env, expand};
use super::util::{wide, WStr};
use hikidashi_core::builtin::SysAction;
use hikidashi_core::config::Config;
use hikidashi_core::pathlike;
use hikidashi_core::router::url_encode;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GlobalFree, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, ShellExecuteW, SHERB_NOCONFIRMATION, SHERB_NOSOUND};
use windows::Win32::UI::WindowsAndMessaging::{
    IsIconic, PostMessageW, SetForegroundWindow, ShowWindow, SW_HIDE, SW_RESTORE, SW_SHOWNORMAL, WM_CLOSE,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// ShellExecuteで開く. 失敗したら文を返す.
pub fn shell(verb: &str, file: &str, params: &str, dir: &str, show_hidden: bool) -> Result<(), String> {
    let v = WStr::new(verb);
    let f = WStr::new(file);
    let p = WStr::new(params);
    let d = WStr::new(dir);
    let r = unsafe {
        ShellExecuteW(
            None,
            if verb.is_empty() { PCWSTR::null() } else { v.pcwstr() },
            f.pcwstr(),
            if params.is_empty() { PCWSTR::null() } else { p.pcwstr() },
            if dir.is_empty() { PCWSTR::null() } else { d.pcwstr() },
            if show_hidden { SW_HIDE } else { SW_SHOWNORMAL },
        )
    };
    if r.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!("Could not open {file} (error {})", r.0 as isize))
    }
}

/// 既定のアプリで開く(フォルダーはExplorer. D7)
pub fn open_path(path: &str, cfg: &Config) -> Result<(), String> {
    if is_wsl_path(path) && Path::new(path).is_dir() {
        // WSLのフォルダーはWezTermでそこにcdして開く(D4)
        if open_wsl_dir_in_wezterm(path, cfg).is_ok() {
            return Ok(());
        }
    }
    shell("open", path, "", "", false)
}

pub fn is_wsl_path(p: &str) -> bool {
    let l = p.to_ascii_lowercase();
    l.starts_with("\\\\wsl.localhost\\") || l.starts_with("\\\\wsl$\\")
}

/// 管理者として実行(C2)
pub fn run_as_admin(path: &str, args: &str) -> Result<(), String> {
    shell("runas", path, args, "", false)
}

/// 入っているフォルダーを開き, そのファイルを選んだ状態にする(D7)
pub fn reveal(path: &str) -> Result<(), String> {
    shell("open", "explorer.exe", &format!("/select,\"{path}\""), "", false)
}

pub fn copy_text(hwnd: HWND, text: &str) -> Result<(), String> {
    let data = wide(text);
    unsafe {
        OpenClipboard(Some(hwnd)).map_err(|e| e.message())?;
        let _ = EmptyClipboard();
        let bytes = data.len() * 2;
        let h = match GlobalAlloc(GMEM_MOVEABLE, bytes) {
            Ok(h) => h,
            Err(e) => {
                let _ = CloseClipboard();
                return Err(e.message());
            }
        };
        let p = GlobalLock(h) as *mut u16;
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            let _ = GlobalUnlock(h);
        }
        if SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(h.0))).is_err() {
            let _ = GlobalFree(Some(h));
        }
        let _ = CloseClipboard();
    }
    Ok(())
}

fn first_existing(cands: &[PathBuf]) -> Option<PathBuf> {
    cands.iter().find(|p| p.is_file()).cloned()
}

/// chrome.exeの場所
pub fn chrome_exe(cfg: &Config) -> Option<PathBuf> {
    if !cfg.chrome.exe.is_empty() {
        let p = PathBuf::from(expand(&cfg.chrome.exe));
        return p.is_file().then_some(p);
    }
    let rel = r"Google\Chrome\Application\chrome.exe";
    first_existing(&[
        PathBuf::from(env("ProgramFiles")).join(rel),
        PathBuf::from(env("ProgramFiles(x86)")).join(rel),
        PathBuf::from(env("LOCALAPPDATA")).join(rel),
    ])
}

/// URLを新しいChromeの窓で開く(E1, E4). Chromeがなければ既定のブラウザー
pub fn open_url(url: &str, cfg: &Config) -> Result<(), String> {
    if let Some(chrome) = chrome_exe(cfg) {
        let r = std::process::Command::new(chrome)
            .arg("--new-window")
            .arg(format!("--profile-directory={}", cfg.chrome.profile))
            .arg(url)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
        if r.is_ok() {
            return Ok(());
        }
    }
    shell("open", url, "", "", false)
}

/// ChatGPTに質問する(F2): `?q=`で開くか, コピーしてChatGPTを開く
pub fn ask_chatgpt(hwnd: HWND, q: &str, cfg: &Config) -> Result<(), String> {
    if cfg.chatgpt.mode == "clipboard" {
        copy_text(hwnd, q)?;
        open_url(&cfg.chatgpt.home, cfg)
    } else {
        open_url(&cfg.chatgpt.url.replace("{q}", &url_encode(q)), cfg)
    }
}

pub fn google(q: &str, cfg: &Config) -> Result<(), String> {
    open_url(&cfg.google.url.replace("{q}", &url_encode(q)), cfg)
}

/// 自作コマンドの実行(H2). cmd.exeに渡す(窓は出さない)
pub fn run_command(cmd: &str) -> Result<(), String> {
    std::process::Command::new("cmd.exe")
        .raw_arg(format!("/c {cmd}"))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not run {cmd}: {e}"))
}

/// VS Codeの場所(なければ`code`コマンド)
fn vscode(cfg: &Config) -> Option<PathBuf> {
    if !cfg.tools.vscode.is_empty() {
        return Some(PathBuf::from(expand(&cfg.tools.vscode)));
    }
    first_existing(&[
        PathBuf::from(env("LOCALAPPDATA")).join(r"Programs\Microsoft VS Code\Code.exe"),
        PathBuf::from(env("ProgramFiles")).join(r"Microsoft VS Code\Code.exe"),
    ])
}

pub fn open_in_vscode(path: &str, cfg: &Config) -> Result<(), String> {
    match vscode(cfg) {
        Some(exe) => std::process::Command::new(exe).arg(path).spawn().map(|_| ()).map_err(|e| e.to_string()),
        None => run_command(&format!("code \"{path}\"")),
    }
}

fn wezterm(cfg: &Config) -> Option<PathBuf> {
    if !cfg.tools.wezterm.is_empty() {
        return Some(PathBuf::from(expand(&cfg.tools.wezterm)));
    }
    first_existing(&[
        PathBuf::from(env("ProgramFiles")).join(r"WezTerm\wezterm-gui.exe"),
        PathBuf::from(env("LOCALAPPDATA")).join(r"Programs\WezTerm\wezterm-gui.exe"),
    ])
}

/// WezTermでフォルダーを開く(D7). ファイルならその親
pub fn open_in_wezterm(path: &str, cfg: &Config) -> Result<(), String> {
    let dir = if Path::new(path).is_dir() { path.to_string() } else { pathlike::split_name(path).1.to_string() };
    if is_wsl_path(&dir) {
        return open_wsl_dir_in_wezterm(&dir, cfg);
    }
    let exe = wezterm(cfg).ok_or("WezTerm was not found. Set [tools] wezterm in config.toml")?;
    std::process::Command::new(exe).args(["start", "--cwd", &dir]).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// `\\wsl.localhost\<distro>\home\me\x` を, WezTermでWSLに入ってそこにcdして開く(D4)
fn open_wsl_dir_in_wezterm(unc: &str, cfg: &Config) -> Result<(), String> {
    let exe = wezterm(cfg).ok_or("WezTerm was not found")?;
    let rest = unc.split_once("\\\\").map(|x| x.1).unwrap_or(unc);
    let mut parts = rest.split('\\');
    let _host = parts.next();
    let distro = parts.next().unwrap_or("").to_string();
    let linux = pathlike::to_wsl(unc).unwrap_or_else(|| "~".into());
    let mut c = std::process::Command::new(exe);
    c.args(["start", "--", "wsl.exe"]);
    if !distro.is_empty() {
        c.args(["-d", &distro]);
    }
    c.args(["--cd", &linux]);
    c.spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// 窓を前に出す(H4, C3)
pub fn switch_to(hwnd: isize) {
    let h = HWND(hwnd as *mut _);
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
}

/// 窓を普通に閉じる(K8). 保存の確認はそのアプリが出す
pub fn close_window(hwnd: isize) {
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

/// プロセスを終了する(G2). 権限が足りなければUACを出してtaskkillで終了する(G3)
pub fn kill(pids: &[u32]) -> Result<(), String> {
    let mut denied = Vec::new();
    for &pid in pids {
        unsafe {
            match OpenProcess(PROCESS_TERMINATE, false, pid) {
                Ok(h) => {
                    if TerminateProcess(h, 1).is_err() {
                        denied.push(pid);
                    }
                    let _ = CloseHandle(h);
                }
                Err(_) => denied.push(pid),
            }
        }
    }
    if denied.is_empty() {
        return Ok(());
    }
    let args: Vec<String> = denied.iter().map(|p| format!("/PID {p}")).collect();
    shell("runas", "taskkill.exe", &format!("/F {}", args.join(" ")), "", true)
}

pub fn system(a: SysAction, hwnd: HWND) -> Result<(), String> {
    unsafe {
        match a {
            SysAction::Lock => LockWorkStation().map_err(|e| e.message()),
            SysAction::Sleep => {
                if SetSuspendState(false, false, false) {
                    Ok(())
                } else {
                    Err("Could not sleep".into())
                }
            }
            SysAction::EmptyRecycleBin => {
                let _ = SHEmptyRecycleBinW(Some(hwnd), PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOSOUND);
                Ok(())
            }
            SysAction::Restart => shell("open", "shutdown.exe", "/r /t 0", "", true),
            SysAction::ShutDown => shell("open", "shutdown.exe", "/s /t 0", "", true),
            SysAction::SignOut => shell("open", "shutdown.exe", "/l", "", true),
        }
    }
}

/// 設定のページを開く(H5-2). `ms-settings:`はURI, ほかはコマンド
pub fn open_setting(target: &str, args: &str) -> Result<(), String> {
    shell("open", target, args, "", false)
}
