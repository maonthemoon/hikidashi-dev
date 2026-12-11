//! 拡張のレーンから本体の機能を使う.

use super::{clipboard, ext_run, ext_windows, indexer, outlook, storage, util, winlist};
use hikidashi_core::{calendar, clip::{ClipEntry, ClipHistory, ClipKind}};
use hikidashi_ext::{CalendarEvent, CalendarRange, CalendarStatus, ClipboardEntry, Process, RunCommand, RunError, RunResult, Services};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use windows::Win32::Foundation::HWND;

struct Launcher {
    hwnd: isize,
    clips: Arc<Mutex<ClipHistory>>,
    cal: Arc<Mutex<outlook::Cal>>,
    shared: Arc<indexer::Shared>,
}

pub(super) struct WindowsServices {
    launcher: Option<Launcher>,
    descriptions: Mutex<HashMap<String, Option<String>>>,
}

impl WindowsServices {
    pub fn launcher(hwnd: HWND, clips: Arc<Mutex<ClipHistory>>, cal: Arc<Mutex<outlook::Cal>>, shared: Arc<indexer::Shared>) -> Self {
        Self {
            launcher: Some(Launcher { hwnd: hwnd.0 as isize, clips, cal, shared }),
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
