//! 拡張から見える窓と画面, および操作で指定された窓の配置.

use super::{ext_documents, file_open, storage, winlist};
use hikidashi_core::files::FileTable;
use hikidashi_core::window_layout::{front_window, has_url_scheme, opens_with_saved_exe, Rect};
use hikidashi_ext::{Arrangement, Display, Window, WindowPlacement, WindowState};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::process::Command;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::BOOL;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, RECT};
use windows::Win32::Globalization::{CompareStringOrdinal, CSTR_EQUAL};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromRect, MonitorFromWindow, HDC, HMONITOR,
    MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, IsIconic, IsZoomed, SendMessageTimeoutW, SetWindowPlacement, MONITORINFOF_PRIMARY,
    SW_SHOWMAXIMIZED, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, WINDOWPLACEMENT,
    SMTO_ABORTIFHUNG, WM_NULL,
};
use windows::Win32::Foundation::{S_FALSE, S_OK, WPARAM};
use windows::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_NOTRUNCATE, ASSOCSTR_EXECUTABLE};
use windows::core::{PCWSTR, PWSTR};

// 別の配置が開いた窓を, 今の配置で開いた窓として拾わないよう, 1件ずつ処理する.
static ARRANGING: Mutex<()> = Mutex::new(());
const OPEN_TIMEOUT: Duration = Duration::from_secs(20);
/// 2つ目の窓を開けなかったアプリのexe(小文字, 1行に1つ). 次からは, 開いていれば起動せずに動かす(X64)
const SINGLE_FILE: &str = "single-window-apps.txt";

fn single_path() -> std::path::PathBuf {
    storage::data_dir().join(SINGLE_FILE)
}

/// 開いていれば起動せずに動かすアプリ(exeのファイル名). Outlookはもう一度起動すると2つ目の窓を開くので,
/// 起動して確かめる覚え方(`SINGLE_FILE`)では拾えず, 再現のたびに窓が増えていた(2026-12-30. X74)
const MOVE_IF_OPEN: &[&str] = &["outlook.exe"];

fn is_single(exe: &str) -> bool {
    let name = std::path::Path::new(exe).file_name().and_then(|name| name.to_str()).unwrap_or(exe);
    MOVE_IF_OPEN.iter().any(|known| name.eq_ignore_ascii_case(known))
        || std::fs::read_to_string(single_path()).is_ok_and(|text| text.lines().any(|line| line.trim().eq_ignore_ascii_case(exe)))
}

fn remember_single(exe: &str) {
    if is_single(exe) {
        return;
    }
    use std::io::Write;
    let result = std::fs::OpenOptions::new().create(true).append(true).open(single_path())
        .and_then(|mut file| writeln!(file, "{}", exe.to_lowercase()));
    match result {
        Ok(()) => storage::log(&format!("windows: \"{exe}\" opened no second window; next time it is moved without starting")),
        Err(err) => storage::log(&format!("windows: could not remember \"{exe}\": {err}")),
    }
}
const POLL_INTERVAL: Duration = Duration::from_millis(100);

fn from_win32(r: RECT) -> Rect {
    Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
}

fn to_win32(r: Rect) -> RECT {
    RECT { left: r.x, top: r.y, right: r.x.saturating_add(r.w), bottom: r.y.saturating_add(r.h) }
}

fn monitor_info(monitor: HMONITOR) -> Option<MONITORINFO> {
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool().then_some(info)
}

unsafe extern "system" fn enum_monitor(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    let monitors = &mut *(data.0 as *mut Vec<(HMONITOR, MONITORINFO)>);
    if let Some(info) = monitor_info(monitor) {
        monitors.push((monitor, info));
    }
    true.into()
}

fn monitors() -> Vec<(HMONITOR, MONITORINFO)> {
    let mut monitors: Vec<(HMONITOR, MONITORINFO)> = Vec::new();
    if !unsafe { EnumDisplayMonitors(None, None, Some(enum_monitor), LPARAM(&mut monitors as *mut _ as isize)) }.as_bool() {
        return Vec::new();
    }
    monitors.sort_by_key(|(_, info)| {
        from_win32(info.rcMonitor).display_order(info.dwFlags & MONITORINFOF_PRIMARY != 0)
    });
    monitors
}

pub(super) fn displays() -> Vec<Display> {
    monitors().into_iter().enumerate().map(|(i, (monitor, info))| {
        let (mut x, mut y) = (96, 96);
        let scale = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) }
            .map_or(1.0, |()| f64::from(x) / 96.0);
        Display {
            id: i + 1, bounds: from_win32(info.rcMonitor), work: from_win32(info.rcWork),
            scale, primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
        }
    }).collect()
}

fn visible_windows() -> Vec<winlist::Win> {
    let own = std::process::id();
    winlist::windows(0).into_iter().filter(|w| w.pid != own && !w.exe.is_empty()).collect()
}

fn placement(hwnd: HWND) -> windows::core::Result<WINDOWPLACEMENT> {
    let mut placement = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(hwnd, &mut placement)? };
    Ok(placement)
}

fn work_offset(info: &MONITORINFO) -> (i32, i32) {
    (info.rcWork.left - info.rcMonitor.left, info.rcWork.top - info.rcMonitor.top)
}

pub(super) fn windows(
    tables: Option<&[Arc<FileTable>]>, descriptions: &mut HashMap<String, Option<String>>,
) -> Vec<Window> {
    let monitors = monitors();
    let visible = visible_windows();
    let documents = tables.map_or_else(|| vec![None; visible.len()], |tables| ext_documents::resolve(&visible, tables));
    visible.into_iter().zip(documents).filter_map(|(win, document)| {
        let hwnd = HWND(win.hwnd as *mut _);
        let mut bounds = from_win32(placement(hwnd).ok()?.rcNormalPosition);
        // 最小化中も, 最小化する前の画面を使って作業領域座標を画面座標に直す.
        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let (dx, dy) = work_offset(&monitor_info(monitor)?);
        bounds.x += dx;
        bounds.y += dy;
        let display = unsafe { MonitorFromRect(&to_win32(bounds), MONITOR_DEFAULTTONEAREST) };
        let display = monitors.iter().position(|(monitor, _)| *monitor == display)? + 1;
        let state = if unsafe { IsIconic(hwnd) }.as_bool() {
            WindowState::Min
        } else if unsafe { IsZoomed(hwnd) }.as_bool() {
            WindowState::Max
        } else {
            WindowState::Normal
        };
        let app = winlist::process_description(descriptions, &win.exe).unwrap_or_else(|| {
            Path::new(&win.exe).file_stem().and_then(|name| name.to_str()).unwrap_or(&win.exe).to_string()
        });
        Some(Window { exe: win.exe, app, title: win.title, bounds, state, display, document })
    }).collect()
}

pub(super) struct Report {
    pub name: String,
    pub opened: usize,
    pub moved: usize,
    pub failed: Vec<String>,
}

pub(super) fn arrange(request: Arrangement, progress: impl Fn(usize)) -> Report {
    let _lock = ARRANGING.lock().unwrap_or_else(|err| err.into_inner());
    let start = Instant::now();
    let n = request.windows.len();
    storage::log(&format!("windows: arrange start {n}"));
    let mut report = Report { name: request.name, opened: 0, moved: 0, failed: Vec::new() };
    for (i, placement) in request.windows.into_iter().enumerate() {
        progress(i + 1);
        let started = Instant::now();
        let exe = placement.exe.rsplit(['\\', '/']).next().unwrap_or(&placement.exe);
        match place(&placement) {
            Ok(opened) => {
                let verb = if opened {
                    report.opened += 1;
                    "opened"
                } else {
                    report.moved += 1;
                    "moved"
                };
                storage::log(&format!("windows: placed \"{exe}\" {verb} {}ms", started.elapsed().as_millis()));
            }
            Err(reason) => {
                let reason = reason.replace(['\r', '\n'], " ");
                storage::log(&format!("windows: could not place \"{exe}\": {reason}"));
                let app = Path::new(exe).file_stem().and_then(|stem| stem.to_str()).unwrap_or(exe);
                report.failed.push(app.to_string());
            }
        }
    }
    let ok = report.opened + report.moved;
    storage::log(&format!("windows: arrange done {ok}/{n} {}ms", start.elapsed().as_millis()));
    report
}

fn place(request: &WindowPlacement) -> Result<bool, String> {
    let exe: Vec<_> = request.exe.encode_utf16().collect();
    let find = |before: &[isize]| {
        let windows = visible_windows();
        front_window(&windows, before, |win| (win.hwnd, &win.exe), |path| {
            let path: Vec<_> = path.encode_utf16().collect();
            unsafe { CompareStringOrdinal(&exe, &path, true) == CSTR_EQUAL }
        }).cloned()
    };
    let open = request.open || request.document.is_some();
    let mut opened = false;
    // 2つ目を開けないと分かっているアプリは, 開いていれば起動せずにそれを動かす(X64)
    let known_single = open && request.document.is_none() && is_single(&request.exe);
    let existing = if known_single { find(&[]) } else { None };
    let target = if let Some(win) = existing {
        win
    } else if open {
        let before: Vec<_> = winlist::visible_windows(0).into_iter().map(|win| win.hwnd).collect();
        launch(request)?;
        let deadline = Instant::now() + OPEN_TIMEOUT;
        loop {
            if let Some(win) = find(&before) {
                opened = true;
                break win;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                let win = find(&[]).ok_or("No matching window appeared within 20 seconds")?;
                // 起動しても新しい窓が出ず, 前からの窓があるアプリは, 2つ目を開けないアプリとして覚える
                if request.document.is_none() {
                    remember_single(&request.exe);
                }
                break win;
            }
            thread::sleep(POLL_INTERVAL.min(remaining));
        }
    } else {
        find(&[]).ok_or("No matching window is open")?
    };
    set_placement(&target, request)?;
    Ok(opened)
}

fn launch(request: &WindowPlacement) -> Result<(), String> {
    if !hikidashi_core::window_layout::is_exe_path(&request.exe) {
        return Err("exe must be a .exe file".into());
    }
    let mut command = Command::new(&request.exe);
    if let Some(doc) = &request.document {
        if hikidashi_ext::is_absolute_program_path(doc) {
            if Path::new(doc).is_dir() {
                let explorer = winlist::explorer_path().ok_or("Explorer executable not found")?;
                command = Command::new(explorer);
                command.arg(doc);
            } else {
                // 既定と違うアプリで開いていたファイルは, 保存したexeに渡して開く(X56)
                let default = default_exe(doc);
                if opens_with_saved_exe(&request.exe, default.as_deref()) {
                    command.arg(doc);
                    if let Some(dir) = file_open::parent(doc) {
                        command.current_dir(dir);
                    }
                    match command.spawn() {
                        Ok(_) => {
                            storage::log(&format!("windows: open \"{doc}\" with the saved app (default \"{}\")", default.unwrap_or_default()));
                            return Ok(());
                        }
                        Err(err) => storage::log(&format!("windows: could not open \"{doc}\" with the saved app: {err}. Using the default app")),
                    }
                }
                return file_open::in_sta(|| file_open::execute(doc, "open", "", file_open::parent(doc), false))
                    .map_err(|_| "Could not open the associated document".to_string());
            }
        } else if has_url_scheme(doc) {
            let exe = request.exe.rsplit(['\\', '/']).next().unwrap_or(&request.exe);
            if !["chrome.exe", "msedge.exe"].iter().any(|name| name.eq_ignore_ascii_case(exe)) {
                return Err("Only Chrome and Edge can open a URL with arrange".into());
            }
            command.arg("--new-window").arg(doc);
        } else {
            return Err("Document must be a full file or folder path, or a URL".into());
        }
    }
    command.spawn().map(|_| ()).map_err(|err| format!("Could not start the application: {err}"))
}

/// ファイルの拡張子の既定の動作に関連付けられたexeを調べる. 分からなければ`None`.
fn default_exe(document: &str) -> Option<String> {
    let ext = Path::new(document).extension()?.to_str()?;
    let ext: Vec<u16> = format!(".{ext}").encode_utf16().chain(Some(0)).collect();
    let mut len = 0;
    let flags = ASSOCF_NOTRUNCATE;
    let result = unsafe { AssocQueryStringW(flags, ASSOCSTR_EXECUTABLE, PCWSTR(ext.as_ptr()), PCWSTR::null(), None, &mut len) };
    if result != S_FALSE || len <= 1 {
        return None;
    }
    let mut buf = vec![0u16; len as usize];
    let result = unsafe { AssocQueryStringW(flags, ASSOCSTR_EXECUTABLE, PCWSTR(ext.as_ptr()), PCWSTR::null(), Some(PWSTR(buf.as_mut_ptr())), &mut len) };
    if result != S_OK {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end])).filter(|exe| !exe.is_empty())
}

fn elevated(pid: u32) -> windows::core::Result<bool> {
    unsafe {
        let process = OwnedHandle::from_raw_handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?.0);
        let mut token = HANDLE::default();
        OpenProcessToken(HANDLE(process.as_raw_handle()), TOKEN_QUERY, &mut token)?;
        let token = OwnedHandle::from_raw_handle(token.0);
        let mut elevation = TOKEN_ELEVATION::default();
        let mut len = 0;
        GetTokenInformation(HANDLE(token.as_raw_handle()), TokenElevation, Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut len)?;
        Ok(elevation.TokenIsElevated != 0)
    }
}

fn set_placement(target: &winlist::Win, request: &WindowPlacement) -> Result<(), String> {
    let hwnd = HWND(target.hwnd as *mut _);
    if winlist::window_pid(hwnd) != Some(target.pid) {
        return Err("The window closed before it could be placed".into());
    }
    if unsafe { SendMessageTimeoutW(hwnd, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 2000, None) }.0 == 0 {
        return Err("The window is not responding".into());
    }
    let is_elevated = |pid| elevated(pid).map_err(|err| format!("Could not check administrator privileges: {err}"));
    // Windowsは権限の低いプロセスから, 管理者として動く窓への操作を制限する.
    if is_elevated(target.pid)? && !is_elevated(std::process::id())? {
        return Err("The application is running as administrator".into());
    }
    let mut bounds = request.bounds;
    let monitor = unsafe { MonitorFromRect(&to_win32(bounds), MONITOR_DEFAULTTONEAREST) };
    let info = monitor_info(monitor).ok_or("Could not identify the display")?;
    let screens: Vec<_> = monitors().iter().map(|(_, info)| from_win32(info.rcMonitor)).collect();
    if !bounds.covered_by(&screens) {
        bounds = bounds.fit_in(from_win32(info.rcWork));
    }
    let (dx, dy) = work_offset(&info);
    bounds.x -= dx;
    bounds.y -= dy;
    let mut placement = placement(hwnd).map_err(|err| format!("Could not read window placement: {err}"))?;
    placement.rcNormalPosition = to_win32(bounds);
    placement.flags = Default::default();
    placement.showCmd = match request.state {
        WindowState::Normal => SW_SHOWNOACTIVATE,
        WindowState::Max => SW_SHOWMAXIMIZED,
        WindowState::Min => SW_SHOWMINNOACTIVE,
    }.0 as u32;
    unsafe { SetWindowPlacement(hwnd, &placement) }.map_err(|err| format!("Could not set window placement: {err}"))
}
