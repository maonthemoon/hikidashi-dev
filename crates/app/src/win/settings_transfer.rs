//! 設定の入出力を設定画面とコマンドラインから共通で使う.

use super::{ext, storage, util::{self, WStr}, APP_NAME, VERSION};
use hikidashi_core::{calendar, settings_transfer::{self, ImportKind, Manifest, PreparedImport}};
use std::cell::RefCell;
use std::ffi::OsString;
use std::io::Write;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Storage::FileSystem::{GetFileType, FILE_TYPE_DISK, FILE_TYPE_PIPE};
use windows::Win32::System::Console::{
    AttachConsole, GetStdHandle, WriteConsoleW, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::*;

const EXPORT_MAGIC: usize = 0x4B51_0002;
const IMPORT_MAGIC: usize = 0x4B51_0003;
const ERROR_MAGIC: usize = 0x4B51_0004;
const REPLY_CLASS: PCWSTR = w!("HikidashiSettingsTransferReply");
pub(super) const WM_APP_IMPORTED: u32 = WM_APP + 58;

pub(super) fn today() -> String {
    let now = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay)
}

pub(super) fn backup_name() -> String {
    let now = calendar::local_now(util::now_secs(), util::tz_offset_secs());
    let root = storage::data_dir();
    // 同じ秒に作った控えも残す. 名前は次の空いている秒を使う.
    (now..).map(|time| {
        let (y, m, d, h, min) = calendar::parts(time);
        let sec = time.rem_euclid(60);
        format!("backup-{y:04}{m:02}{d:02}-{h:02}{min:02}{sec:02}")
    }).find(|name| !root.join(name).exists()).unwrap()
}

pub(super) fn export(path: &Path) -> Result<(), String> {
    let now = unsafe { GetLocalTime() };
    let exported = format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond);
    let manifest = Manifest::new(VERSION, &exported);
    let count = settings_transfer::export_zip(&storage::data_dir(), path, &storage::expand("%USERPROFILE%"),
        &manifest, ext::secret_setting_keys).map_err(|e| e.to_string())?;
    storage::log(&format!("settings: exported \"{}\" {count} files", path.display()));
    Ok(())
}

pub(super) fn prepare_import(path: &Path) -> Result<PreparedImport, String> {
    PreparedImport::prepare(&storage::data_dir(), path).map_err(|err| import_error(path, err))
}

pub(super) fn import(path: &Path, prepared: PreparedImport, backup: &str) -> Result<ImportKind, String> {
    let kind = prepared.kind();
    prepared.apply(&storage::data_dir(), backup).map_err(|err| import_error(path, err))?;
    storage::log(&format!("settings: imported \"{}\" {}", path.display(), kind.how()));
    Ok(kind)
}

fn import_error(path: &Path, err: std::io::Error) -> String {
    let error = err.to_string();
    let reason = error.lines().collect::<Vec<_>>().join(" ");
    storage::log(&format!("settings: import failed \"{}\": {reason}", path.display()));
    reason
}

pub(super) fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

pub(super) fn reload(hwnd: HWND, path: &Path, kind: ImportKind) {
    if super::with_app(|app| app.on_settings_import()).is_none() {
        unsafe { let _ = PostMessageW(Some(hwnd), WM_APP_IMPORTED, WPARAM(0), LPARAM(0)); }
    }
    super::settings::imported(file_name(path), kind.replaces_all() || kind == ImportKind::Config);
}

#[derive(Clone, Copy)]
enum Operation {
    Export,
    Import,
}

impl Operation {
    fn magic(self) -> usize {
        match self {
            Self::Export => EXPORT_MAGIC,
            Self::Import => IMPORT_MAGIC,
        }
    }

    fn perform(self, path: &Path) -> Result<Option<ImportKind>, String> {
        match self {
            Self::Export => export(path).map(|()| None),
            Self::Import => import(path, prepare_import(path)?, &backup_name()).map(Some),
        }
    }
}

pub(super) fn cli(class: PCWSTR) -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    let flag = args.next()?;
    let operation = match flag.to_str()? {
        "--export-settings" => Operation::Export,
        "--import-settings" => Operation::Import,
        _ => return None,
    };
    let result = match (args.next(), args.next()) {
        (Some(path), None) if !path.is_empty() => std::path::absolute(PathBuf::from(path)).map_err(|err| err.to_string())
            .and_then(|path| dispatch(class, operation, &path)),
        _ => Err(format!("Usage: Hikidashi.exe {} \"<path>\"", flag.to_string_lossy())),
    };
    Some(match result {
        Ok(()) => 0,
        Err(err) => {
            write_error(&err);
            1
        }
    })
}

pub(super) fn instance_mutex_name() -> WStr {
    WStr::new(&format!(r"Local\{APP_NAME}SingleInstance"))
}

fn dispatch(class: PCWSTR, operation: Operation, path: &Path) -> Result<(), String> {
    // 起動中のプロセスと手元の設定を同時に書かない. 窓ができるまで待つ.
    let mutex_name = instance_mutex_name();
    for _ in 0..100 {
        if let Ok(hwnd) = unsafe { FindWindowW(class, PCWSTR::null()) } {
            return send(hwnd, operation, path);
        }
        let handle = unsafe { CreateMutexW(None, true, mutex_name.pcwstr()) }.map_err(|e| e.to_string())?;
        let running = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let owner = unsafe { OwnedHandle::from_raw_handle(handle.0) };
        if !running {
            return operation.perform(path).map(|_| ());
        }
        drop(owner);
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("Hikidashi did not finish starting.".into())
}

thread_local! {
    static REPLY: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn send(hwnd: HWND, operation: Operation, path: &Path) -> Result<(), String> {
    unsafe {
        let instance = GetModuleHandleW(None).map_err(|err| err.to_string())?;
        let window_class = WNDCLASSW {
            hInstance: instance.into(),
            lpszClassName: REPLY_CLASS,
            lpfnWndProc: Some(reply_proc),
            ..Default::default()
        };
        if RegisterClassW(&window_class) == 0 {
            return Err(windows::core::Error::from_thread().to_string());
        }
        let reply = CreateWindowExW(WINDOW_EX_STYLE(0), REPLY_CLASS, PCWSTR::null(), WINDOW_STYLE(0),
            0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(instance.into()), None).map_err(|e| e.to_string())?;
        let data: Vec<u16> = path.as_os_str().encode_wide().collect();
        let bytes = std::slice::from_raw_parts(data.as_ptr().cast(), data.len() * 2);
        let packet = packet(operation.magic(), bytes);
        let result = SendMessageW(hwnd, WM_COPYDATA, Some(WPARAM(reply.0 as usize)), Some(LPARAM(&packet as *const _ as isize)));
        let _ = DestroyWindow(reply);
        let reason = REPLY.take();
        match result.0 {
            1 => Ok(()),
            _ => Err(reason.unwrap_or_else(|| "Could not complete the request in running Hikidashi.".into())),
        }
    }
}

fn packet(magic: usize, bytes: &[u8]) -> COPYDATASTRUCT {
    COPYDATASTRUCT { dwData: magic, cbData: bytes.len() as u32, lpData: bytes.as_ptr().cast_mut().cast() }
}

unsafe extern "system" fn reply_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_COPYDATA {
        let packet = unsafe { (lparam.0 as *const COPYDATASTRUCT).as_ref() };
        if let Some(packet) = packet.filter(|p| p.dwData == ERROR_MAGIC && !p.lpData.is_null() && p.cbData > 0) {
            let bytes = unsafe { std::slice::from_raw_parts(packet.lpData.cast::<u8>(), packet.cbData as usize) };
            REPLY.replace(Some(String::from_utf8_lossy(bytes).into_owned()));
            return LRESULT(1);
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// 呼び出し元の窓に失敗理由を返し, 呼び出し元が標準エラーへ書く.
pub(super) fn receive(hwnd: HWND, wparam: WPARAM, incoming: &COPYDATASTRUCT) -> Option<LRESULT> {
    let operation = match incoming.dwData {
        EXPORT_MAGIC => Operation::Export,
        IMPORT_MAGIC => Operation::Import,
        _ => return None,
    };
    if incoming.lpData.is_null() || incoming.cbData == 0 || incoming.cbData % 2 != 0 {
        return Some(LRESULT(0));
    }
    let bytes = unsafe { std::slice::from_raw_parts(incoming.lpData.cast::<u8>(), incoming.cbData as usize) };
    let data: Vec<u16> = bytes.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
    let path = PathBuf::from(OsString::from_wide(&data));
    match operation.perform(&path) {
        Ok(kind) => {
            if let Some(kind) = kind {
                reload(hwnd, &path, kind);
            }
            Some(LRESULT(1))
        }
        Err(reason) => {
            if wparam.0 != 0 {
                let reply = HWND(wparam.0 as *mut _);
                let packet = packet(ERROR_MAGIC, reason.as_bytes());
                unsafe {
                    SendMessageTimeoutW(reply, WM_COPYDATA, WPARAM(hwnd.0 as usize),
                        LPARAM(&packet as *const _ as isize), SMTO_ABORTIFHUNG, 1_000, None);
                }
            }
            Some(LRESULT(0))
        }
    }
}

fn write_error(reason: &str) {
    unsafe {
        let mut handle = GetStdHandle(STD_ERROR_HANDLE).ok().filter(|h| !h.is_invalid());
        if handle.is_none() {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
            handle = GetStdHandle(STD_ERROR_HANDLE).ok().filter(|h| !h.is_invalid());
        }
        if let Some(handle) = handle {
            if matches!(GetFileType(handle), FILE_TYPE_DISK | FILE_TYPE_PIPE) {
                let _ = writeln!(std::io::stderr().lock(), "{reason}");
            } else {
                let text: Vec<u16> = reason.encode_utf16().chain([13, 10]).collect();
                let _ = WriteConsoleW(handle, &text, None, None);
            }
        }
    }
}
