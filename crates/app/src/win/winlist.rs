//! 開いている窓とプロセスの一覧. 窓の切り替え(H4), 起動中のアプリを前に出す(C3), kill(G1)で共通に使う.

use super::util::{from_wide, WStr};
use hikidashi_core::catalog::{Item, Kind};
use hikidashi_core::kill::{self, ExplorerFolder, Proc, WinInfo, EXPLORER_EXE};
use std::collections::HashMap;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HWND, LPARAM, MAX_PATH};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoExW, GetFileVersionInfoSizeExW, VerQueryValueW, FILE_VER_GET_LOCALISED};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, GetWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsHungAppWindow, IsWindowVisible,
    GWL_EXSTYLE, GW_OWNER, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

/// 開いている窓
#[derive(Debug, Clone)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
    pub pid: u32,
    pub exe: String,
}

/// プロセスのexeのフルパス
pub fn process_path(pid: u32) -> String {
    process_image(pid).map_or_else(String::new, |(_, path)| path)
}

fn process_image(pid: u32) -> Option<(OwnedHandle, String)> {
    unsafe {
        let h = OwnedHandle::from_raw_handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?.0);
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        QueryFullProcessImageNameW(HANDLE(h.as_raw_handle()), PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).ok()?;
        Some((h, from_wide(&buf[..len as usize])))
    }
}

fn process_start(h: &OwnedHandle, path: &str, exe: &str) -> Option<u64> {
    if !path.rsplit('\\').next()?.eq_ignore_ascii_case(exe) {
        return None;
    }
    let mut created = FILETIME::default();
    let (mut exit, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetProcessTimes(HANDLE(h.as_raw_handle()), &mut created, &mut exit, &mut kernel, &mut user) }.ok()?;
    Some(u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime))
}

struct EnumState {
    out: Vec<Win>,
    own: isize,
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let st = &mut *(lparam.0 as *mut EnumState);
    if hwnd.0 as isize == st.own || !IsWindowVisible(hwnd).as_bool() {
        return true.into();
    }
    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
    if ex & WS_EX_TOOLWINDOW.0 != 0 || (!owner.is_invalid() && ex & WS_EX_APPWINDOW.0 == 0) {
        return true.into();
    }
    if is_cloaked(hwnd) {
        return true.into();
    }
    let Some(title) = window_title(hwnd) else { return true.into() };
    let pid = window_pid(hwnd).unwrap_or_default();
    st.out.push(Win { hwnd: hwnd.0 as isize, title, pid, exe: String::new() });
    true.into()
}

// 別の仮想デスクトップの窓や, 隠れたストアアプリの窓を調べる.
fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    let result = unsafe {
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4)
    };
    result.is_ok() && cloaked != 0
}

/// 開いている窓の一覧(Alt+Tabに出るもの). `own`は自分の窓(除く)
pub fn windows(own: isize) -> Vec<Win> {
    let mut wins = visible_windows(own);
    let mut paths: HashMap<u32, String> = HashMap::new();
    for w in &mut wins {
        w.exe = paths.entry(w.pid).or_insert_with(|| process_path(w.pid)).clone();
    }
    wins
}

pub(super) fn visible_windows(own: isize) -> Vec<Win> {
    let mut st = EnumState { out: Vec::new(), own };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut st as *mut _ as isize));
    }
    st.out
}

fn exe_name(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or(path).to_string()
}

/// 窓の切り替え(H4)の一覧. dataに窓のハンドル, argsにexeのパス(アイコン用)
pub fn window_items(wins: &[Win]) -> Vec<Item> {
    wins.iter()
        .map(|w| {
            let mut it = Item::new(Kind::Window, w.title.clone(), exe_name(&w.exe), w.hwnd.to_string());
            it.data = w.hwnd as u64;
            it.args = w.exe.clone();
            it
        })
        .collect()
}

pub fn window_title(hwnd: HWND) -> Option<String> {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len == 0 {
            return None;
        }
        let mut buf = vec![0u16; len as usize + 1];
        GetWindowTextW(hwnd, &mut buf);
        Some(from_wide(&buf))
    }
}

pub fn window_pid(hwnd: HWND) -> Option<u32> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

pub fn explorer_taskbar() -> Option<HWND> {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).ok() }
}

pub fn explorer_path() -> Option<String> {
    let mut buf = [0; MAX_PATH as usize];
    let len = unsafe { GetSystemWindowsDirectoryW(Some(&mut buf)) } as usize;
    if len == 0 || len >= buf.len() {
        return None;
    }
    Some(std::path::Path::new(&from_wide(&buf[..len])).join(EXPLORER_EXE).to_string_lossy().into_owned())
}

struct ExplorerEnum<'a> {
    pids: &'a [u32],
    folders: Vec<(HWND, u32)>,
}

unsafe extern "system" fn enum_explorer_folder(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if IsWindowVisible(hwnd).as_bool() && !is_cloaked(hwnd) {
        let mut class = [0; 32];
        if GetClassNameW(hwnd, &mut class) > 0 && matches!(from_wide(&class).as_str(), "CabinetWClass" | "ExploreWClass") {
            let st = &mut *(lparam.0 as *mut ExplorerEnum<'_>);
            if let Some(pid) = window_pid(hwnd).filter(|pid| st.pids.contains(pid)) {
                st.folders.push((hwnd, pid));
            }
        }
    }
    true.into()
}

pub fn explorer_folder_windows(pids: &[u32]) -> Vec<(HWND, u32)> {
    let mut st = ExplorerEnum { pids, folders: Vec::new() };
    if !pids.is_empty() {
        unsafe { let _ = EnumWindows(Some(enum_explorer_folder), LPARAM(&mut st as *mut _ as isize)); }
    }
    st.folders
}

fn process_entries() -> windows::core::Result<Vec<(u32, String)>> {
    let mut entries = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let mut pe = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let first = Process32FirstW(snap, &mut pe);
        if first.is_ok() {
            loop {
                entries.push((pe.th32ProcessID, from_wide(&pe.szExeFile)));
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        first?;
    }
    Ok(entries)
}

fn process_session(pid: u32) -> windows::core::Result<u32> {
    let mut session = 0;
    unsafe { ProcessIdToSessionId(pid, &mut session)? };
    Ok(session)
}

fn explorer_pids(entries: &[(u32, String)]) -> windows::core::Result<Vec<u32>> {
    let own_session = process_session(std::process::id())?;
    Ok(kill::explorer_pids_in_session(entries, own_session, |pid| process_session(pid).ok()))
}

pub fn explorer_processes() -> Result<Vec<u32>, String> {
    let entries = process_entries().map_err(|e| format!("Could not list Explorer processes: {}", e.message()))?;
    explorer_pids(&entries).map_err(|e| format!("Could not identify the current Windows session: {}", e.message()))
}

struct ExplorerState {
    folders: Vec<ExplorerFolder>,
    taskbar_pid: Option<u32>,
    taskbar_hung: bool,
}

impl ExplorerState {
    fn action(&self) -> Option<kill::ExplorerAction> {
        kill::explorer_action(&self.folders, self.taskbar_pid, self.taskbar_hung)
    }

    fn contains_pid(&self, pid: u32) -> bool {
        self.folders.iter().any(|folder| folder.pid == pid)
            || (self.taskbar_hung && self.taskbar_pid == Some(pid))
    }
}

fn explorer_state(pids: &[u32]) -> ExplorerState {
    let folders = explorer_folder_windows(pids).into_iter().map(|(hwnd, pid)| ExplorerFolder {
        pid,
        title: window_title(hwnd).unwrap_or_default(),
        hung: unsafe { IsHungAppWindow(hwnd).as_bool() },
    }).collect();
    let taskbar = explorer_taskbar();
    ExplorerState {
        folders,
        taskbar_pid: taskbar.and_then(window_pid),
        taskbar_hung: taskbar.is_some_and(|hwnd| unsafe { IsHungAppWindow(hwnd).as_bool() }),
    }
}

pub(super) fn current_explorer_action() -> Result<kill::ExplorerAction, String> {
    explorer_state(&explorer_processes()?).action().ok_or_else(|| "No Explorer windows to end.".into())
}

fn process_paths(entries: impl Iterator<Item = (u32, String)>, wins: &[Win]) -> Vec<Proc> {
    let paths: HashMap<_, _> = wins.iter().map(|w| (w.pid, &w.exe)).collect();
    entries.map(|(pid, exe)| {
        let path = paths.get(&pid).map_or_else(|| process_path(pid), |p| (*p).clone());
        Proc { pid, exe, path }
    }).collect()
}

/// ToolhelpのプロセスとAlt+Tabの窓からkillの一覧を作る.
pub fn process_items(wins: &[Win], descriptions: &mut HashMap<String, Option<String>>) -> Vec<Item> {
    let entries = process_entries().unwrap_or_default();
    let explorer = explorer_state(&explorer_pids(&entries).unwrap_or_default());
    let procs = process_paths(entries.into_iter(), wins);
    let wins = wins.iter().map(|w| WinInfo { pid: w.pid, title: w.title.clone() }).collect();
    let mut describe = |path: &str| cached_description(descriptions, path, file_description);
    let mut items = kill::items(procs, wins, std::process::id(), &mut describe);
    kill::add_explorer(&mut items, &explorer.folders, explorer.taskbar_pid, explorer.taskbar_hung, explorer_path().unwrap_or_default(), describe);
    items
}

/// killの対象をPIDごとに返す. 窓の順序はkillの一覧に使う列挙順.
pub fn extension_processes(own_window: isize, descriptions: &mut HashMap<String, Option<String>>,
    kill_list: bool) -> Vec<(hikidashi_ext::Process, Vec<usize>)> {
    let entries = process_entries().unwrap_or_default();
    let explorer_pids = explorer_pids(&entries).unwrap_or_default();
    let explorer = explorer_state(&explorer_pids);
    let action = explorer.action();
    let mut titles = HashMap::<u32, Vec<(usize, String)>>::new();
    for (index, win) in visible_windows(own_window).into_iter().enumerate() {
        if !kill_list || !explorer_pids.contains(&win.pid) {
            titles.entry(win.pid).or_default().push((index, win.title));
        }
    }
    if kill_list {
        for (index, folder) in explorer.folders.iter().enumerate() {
            titles.entry(folder.pid).or_default().push((index, folder.title.clone()));
        }
    }
    let explorer_image = kill_list.then(|| explorer_path().unwrap_or_default());
    let own = std::process::id();
    entries.into_iter().filter_map(|(pid, name)| {
        let is_explorer = name.eq_ignore_ascii_case(EXPLORER_EXE);
        if !kill::listed_process(pid, &name, own)
            && !(is_explorer && explorer_pids.contains(&pid) && (action.is_none() || explorer.contains_pid(pid)))
        {
            return None;
        }
        let (path, started_at) = process_image(pid).map_or_else(|| (String::new(), None), |(handle, path)| {
            let started_at = process_start(&handle, &path, &name);
            (path, started_at)
        });
        let path = explorer_image.as_ref().filter(|_| is_explorer).cloned().unwrap_or(path);
        let description = kill::description(&path, |path| cached_description(descriptions, path, file_description))
            .unwrap_or_default();
        let explorer = action.filter(|_| is_explorer).map(|action| hikidashi_ext::ExplorerProcess {
            action: action.tag(), folders: explorer.folders.len(),
        });
        let (order, titles) = titles.remove(&pid).unwrap_or_default().into_iter().unzip();
        Some((hikidashi_ext::Process { pid, name, path, titles, description, explorer, started_at },
            if kill_list { order } else { vec![] }))
    }).collect()
}

pub(super) fn killable_processes() -> Vec<(u32, String)> {
    let entries = process_entries().unwrap_or_default();
    let explorer = explorer_pids(&entries).unwrap_or_default();
    let own = std::process::id();
    entries.into_iter().filter(|(pid, exe)| {
        kill::listed_process(*pid, exe, own)
            || (exe.eq_ignore_ascii_case(EXPLORER_EXE) && explorer.contains(pid))
    }).collect()
}

pub(super) fn process_identity(pid: u32, exe: &str) -> Option<(u64, OwnedHandle)> {
    let (handle, path) = process_image(pid)?;
    Some((process_start(&handle, &path, exe)?, handle))
}

fn cached_description(
    descriptions: &mut HashMap<String, Option<String>>,
    path: &str,
    read: impl FnOnce(&str) -> Option<String>,
) -> Option<String> {
    descriptions
        .entry(path.to_string())
        .or_insert_with(|| {
            // 共有の応答待ちで一覧の操作が止まらないよう, UNCパスは読み取らない.
            if path.starts_with(r"\\") {
                None
            } else {
                read(path)
            }
        })
        .clone()
}

/// バージョン情報の言語とコードページからFileDescriptionを読む.
fn file_description(path: &str) -> Option<String> {
    let path = WStr::new(path);
    let mut handle = 0;
    let size = unsafe { GetFileVersionInfoSizeExW(FILE_VER_GET_LOCALISED, path.pcwstr(), &mut handle) };
    if size == 0 {
        return None;
    }
    let mut info = vec![0u32; (size as usize).div_ceil(4)];
    unsafe { GetFileVersionInfoExW(FILE_VER_GET_LOCALISED, path.pcwstr(), None, size, info.as_mut_ptr().cast()) }.ok()?;

    let translation = version_words(&info, w!(r"\VarFileInfo\Translation"), true);
    let preferred = match translation {
        [lang, codepage, ..] => Some((*lang, *codepage)),
        _ => None,
    };
    preferred.into_iter().chain([(0x0409, 0x04B0), (0x0409, 0x04E4)]).find_map(|(lang, codepage)| {
        let key = WStr::new(&format!(r"\StringFileInfo\{lang:04X}{codepage:04X}\FileDescription"));
        let description = from_wide(version_words(&info, key.pcwstr(), false));
        (!description.trim().is_empty()).then_some(description)
    })
}

// Translationの長さはバイト数, FileDescriptionの長さはUTF-16の文字単位.
fn version_words(info: &[u32], key: PCWSTR, length_in_bytes: bool) -> &[u16] {
    let mut value = std::ptr::null_mut();
    let mut len = 0;
    if !unsafe { VerQueryValueW(info.as_ptr().cast(), key, &mut value, &mut len) }.as_bool() {
        return &[];
    }
    let len = len as usize;
    let words = if length_in_bytes { len / 2 } else { len };
    let start = info.as_ptr() as usize;
    let addr = value as usize;
    let end = start + std::mem::size_of_val(info);
    if addr < start || addr > end || addr % 2 != 0 || words > (end - addr) / 2 {
        return &[];
    }
    unsafe { std::slice::from_raw_parts(value.cast(), words) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_folder_enumeration_excludes_cloaked_windows() {
        use windows::Win32::Foundation::{LRESULT, WPARAM};
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, UnregisterClassW,
            WINDOW_EX_STYLE, WNDCLASSW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
        };

        unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        unsafe {
            let instance = GetModuleHandleW(None).unwrap().into();
            let class = w!("CabinetWClass");
            let atom = RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                lpszClassName: class,
                ..Default::default()
            });
            assert_ne!(atom, 0);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE::default(), class, w!("Test folder"), WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                0, 0, 200, 100, None, None, Some(instance), None,
            ).unwrap();
            let pid = std::process::id();
            let before = explorer_folder_windows(&[pid]);
            let cloak = 1u32;
            let result = DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, (&cloak as *const u32).cast(), 4);
            let visible = IsWindowVisible(hwnd).as_bool();
            let after = explorer_folder_windows(&[pid]);
            DestroyWindow(hwnd).unwrap();
            UnregisterClassW(class, Some(instance)).unwrap();

            result.unwrap();
            assert!(visible);
            assert!(before.contains(&(hwnd, pid)));
            assert!(!after.contains(&(hwnd, pid)));
        }
    }

    #[test]
    fn unc_description_is_cached_without_reading() {
        let mut descriptions = HashMap::new();
        for path in [r"\\server\share\app.exe", r"\\?\UNC\server\share\app.exe"] {
            assert_eq!(cached_description(&mut descriptions, path, |_| panic!("unexpected read")), None);
            assert_eq!(descriptions.get(path), Some(&None));
        }
    }

    #[test]
    fn local_description_is_read_once() {
        let mut descriptions = HashMap::new();
        let path = r"C:\Apps\app.exe";
        let description = Some("Example app".to_string());
        assert_eq!(cached_description(&mut descriptions, path, |_| description.clone()), description);
        assert_eq!(cached_description(&mut descriptions, path, |_| panic!("unexpected read")), description);
    }
}
