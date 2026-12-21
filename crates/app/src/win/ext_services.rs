//! 拡張のレーンから本体の機能を使う.

use super::{clipboard, dict, ext_permission::Permissions, ext_run, ext_windows, indexer, outlook, storage, util, winlist};
use hikidashi_core::{calendar, clip::{ClipEntry, ClipHistory, ClipKind}};
use hikidashi_ext::{CalendarEvent, CalendarRange, CalendarStatus, ClipboardEntry, FileEntry, FileKind, FilePath, FileServices, FileSpec, Process, RunCommand, RunError, RunResult, Services};
use std::collections::HashMap;
use std::fs;
use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use windows::Win32::Foundation::HWND;

struct Launcher {
    hwnd: isize,
    clips: Arc<Mutex<ClipHistory>>,
    cal: Arc<Mutex<outlook::Cal>>,
    shared: Arc<indexer::Shared>,
    permissions: Arc<Permissions>,
}

pub(super) struct WindowsServices {
    launcher: Option<Launcher>,
    descriptions: Mutex<HashMap<String, Option<String>>>,
}

impl WindowsServices {
    pub fn launcher(hwnd: HWND, clips: Arc<Mutex<ClipHistory>>, cal: Arc<Mutex<outlook::Cal>>,
        shared: Arc<indexer::Shared>, permissions: Arc<Permissions>) -> Self
    {
        Self {
            launcher: Some(Launcher { hwnd: hwnd.0 as isize, clips, cal, shared, permissions }),
            descriptions: Mutex::default(),
        }
    }

    pub fn command_line() -> Self {
        Self { launcher: None, descriptions: Mutex::default() }
    }
}

impl Services for WindowsServices {
    fn clipboard_history(&self, limit: usize) -> Vec<ClipboardEntry> {
        if let Some(launcher) = &self.launcher {
            let entries = launcher.clips.lock().unwrap().entries().iter().take(limit).cloned().collect::<Vec<_>>();
            return clipboard_entries(entries);
        }
        Vec::new()
    }

    // Outlookが入っているかは見ない(今までの`cal`と同じ). 前の予定を出して読みに行き, 失敗は読んだときの理由で出す.
    fn calendar_events(&self, range: CalendarRange) -> Vec<CalendarEvent> {
        let cache = match &self.launcher {
            Some(launcher) => {
                let mut cal = launcher.cal.lock().unwrap();
                cal.load_cache();
                let cache = cal.cache.clone();
                cal.refresh_for_extension(HWND(launcher.hwnd as *mut _));
                cache
            }
            None => storage::load_calendar().ok().map(Arc::new),
        };
        let Some(cache) = cache else { return Vec::new() };
        calendar::events_in_range(&cache.events, range.from, range.until).into_iter().map(|event| CalendarEvent {
            id: event.entry_id.clone(),
            subject: event.subject.clone(),
            location: event.location.clone(),
            start: calendar::local_iso_minute(event.start),
            end: calendar::local_iso_minute(event.end),
            all_day: event.all_day,
        }).collect()
    }

    fn calendar_status(&self) -> CalendarStatus {
        if let Some(launcher) = &self.launcher {
            let mut cal = launcher.cal.lock().unwrap();
            cal.load_cache();
            cal.refresh_for_extension(HWND(launcher.hwnd as *mut _));
            let error = cal.error.clone().unwrap_or_default();
            return CalendarStatus {
                read_at: cal.cache.as_ref().map_or(0, |cache| cache.read_at),
                reading: cal.running,
                error,
            };
        }
        let read_at = storage::load_calendar().map_or(0, |cache| cache.read_at);
        CalendarStatus { read_at, ..CalendarStatus::default() }
    }

    fn processes(&self) -> Vec<Process> {
        let hwnd = self.launcher.as_ref().map_or(0, |launcher| launcher.hwnd);
        winlist::extension_processes(hwnd, &mut self.descriptions.lock().unwrap(), false)
            .into_iter().map(|(process, _)| process).collect()
    }

    fn processes_in_window_order(&self) -> Vec<(Process, Vec<usize>)> {
        let hwnd = self.launcher.as_ref().map_or(0, |launcher| launcher.hwnd);
        winlist::extension_processes(hwnd, &mut self.descriptions.lock().unwrap(), true)
    }

    fn windows(&self) -> Vec<hikidashi_ext::Window> {
        let tables = self.launcher.as_ref().map_or_else(Vec::new, |launcher| {
            let shared = &launcher.shared;
            let mut tables = shared.user_tables.lock().unwrap().clone();
            tables.extend(shared.tables.lock().unwrap().iter().flatten().cloned());
            tables
        });
        ext_windows::windows(Some(&tables), &mut self.descriptions.lock().unwrap())
    }

    fn window_summaries(&self) -> Vec<hikidashi_ext::Window> {
        ext_windows::windows(None, &mut self.descriptions.lock().unwrap())
    }

    fn displays(&self) -> Vec<hikidashi_ext::Display> {
        ext_windows::displays()
    }

    fn extension_data_root(&self) -> Option<std::path::PathBuf> {
        Some(storage::data_dir())
    }

    fn extension_files(&self) -> Option<Arc<dyn FileServices>> {
        Some(Arc::new(WindowsFileServices(self.launcher.as_ref().map(|launcher| launcher.permissions.clone()))))
    }

    fn run(&self, command: &RunCommand, deadline: Instant, cancel: &AtomicBool) -> Result<RunResult, RunError> {
        ext_run::run(command, Some(deadline), cancel)
    }


    fn local_now(&self) -> i64 {
        calendar::local_now(util::now_secs(), util::tz_offset_secs())
    }

    fn utc_offset(&self) -> i64 {
        util::tz_offset_secs()
    }
}

struct WindowsFileServices(Option<Arc<Permissions>>);

impl FileServices for WindowsFileServices {
    fn location(&self, extension: &str, spec: &FileSpec) -> Option<PathBuf> {
        match &self.0 {
            Some(permissions) => permissions.grants().get(extension)?
                .file_path(&spec.name, spec.path.as_deref()).map(PathBuf::from),
            None => spec.path.as_ref().map(PathBuf::from),
        }
    }

    fn read_file(&self, path: &FilePath, limit: usize) -> io::Result<Vec<u8>> {
        let file = fs::File::open(resolve_file_path(path)?).map_err(file_error)?;
        if !file.metadata().map_err(file_error)?.is_file() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a regular file"));
        }
        let mut bytes = Vec::new();
        file.take(limit as u64 + 1).read_to_end(&mut bytes).map_err(file_error)?;
        Ok(bytes)
    }

    fn list_dir(&self, path: &FilePath) -> io::Result<Box<dyn Iterator<Item = io::Result<FileEntry>>>> {
        let entries = fs::read_dir(resolve_file_path(path)?).map_err(file_error)?;
        Ok(Box::new(entries.filter_map(|entry| {
            let read = || {
                let entry = entry?;
                let ty = entry.file_type()?;
                let (kind, size) = if ty.is_dir() {
                    (FileKind::Folder, 0)
                } else if ty.is_file() {
                    (FileKind::File, entry.metadata()?.len())
                } else {
                    return Ok(None);
                };
                Ok(Some(FileEntry { name: entry.file_name().to_string_lossy().into_owned(), kind, size }))
            };
            read().map_err(file_error).transpose()
        })))
    }

    fn decode_cp932(&self, bytes: &[u8]) -> Result<String, String> {
        dict::decode(bytes, dict::CP932).map_err(|err| err.to_string())
    }

    fn log_read(&self, message: &str) {
        storage::log(message);
    }
}

fn resolve_file_path(path: &FilePath) -> io::Result<PathBuf> {
    let root = path.root.canonicalize().map_err(file_error)?;
    if path.relative.as_os_str().is_empty() {
        return Ok(root);
    }
    let target = root.join(&path.relative).canonicalize().map_err(file_error)?;
    // ジャンクションやシンボリックリンクで, 宣言したフォルダーの外へ出ることを防ぐ.
    if !target.starts_with(&root) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "path is outside the location"));
    }
    Ok(target)
}

fn file_error(error: io::Error) -> io::Error {
    use windows::Win32::Foundation::{
        ERROR_BAD_NETPATH, ERROR_BAD_NET_NAME, ERROR_CONNECTION_UNAVAIL, ERROR_HOST_UNREACHABLE,
        ERROR_NETNAME_DELETED, ERROR_NETWORK_UNREACHABLE, ERROR_NO_NETWORK, ERROR_NO_NET_OR_BAD_PATH,
        ERROR_REM_NOT_LIST, ERROR_SEM_TIMEOUT, ERROR_UNEXP_NET_ERR,
    };
    let network = [ERROR_BAD_NETPATH, ERROR_BAD_NET_NAME, ERROR_CONNECTION_UNAVAIL, ERROR_HOST_UNREACHABLE,
        ERROR_NETNAME_DELETED, ERROR_NETWORK_UNREACHABLE, ERROR_NO_NETWORK, ERROR_NO_NET_OR_BAD_PATH,
        ERROR_REM_NOT_LIST, ERROR_SEM_TIMEOUT, ERROR_UNEXP_NET_ERR];
    if error.raw_os_error().is_some_and(|code| network.iter().any(|err| err.0 == code as u32)) {
        io::Error::new(io::ErrorKind::NetworkUnreachable, error)
    } else {
        error
    }
}

fn clipboard_entries(entries: Vec<ClipEntry>) -> Vec<ClipboardEntry> {
    entries.into_iter().map(|entry| {
        let (text, files, available) = match entry.kind {
            ClipKind::Text(text) => (text, vec![], true),
            ClipKind::Files(files) => {
                let available = files.iter().all(|path| clipboard::path_available(path));
                (String::new(), files, available)
            }
        };
        ClipboardEntry { id: entry.id, available, text, files, at: entry.at }
    }).collect()
}
