//! 拡張のレーンから本体の機能を使う.

use super::{ext_run, outlook, storage, util, winlist};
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
    calendar_opening: Mutex<bool>,
}

pub(super) struct WindowsServices {
    launcher: Option<Launcher>,
    outlook_installed: bool,
    descriptions: Mutex<HashMap<String, Option<String>>>,
}

impl WindowsServices {
    pub fn launcher(hwnd: HWND, clips: Arc<Mutex<ClipHistory>>, cal: Arc<Mutex<outlook::Cal>>, outlook_installed: bool) -> Self {
        Self {
            launcher: Some(Launcher { hwnd: hwnd.0 as isize, clips, cal, calendar_opening: Mutex::new(true) }),
            outlook_installed,
            descriptions: Mutex::default(),
        }
    }

    pub fn command_line() -> Self {
        Self { launcher: None, outlook_installed: outlook::installed(), descriptions: Mutex::default() }
    }
}

impl Services for WindowsServices {
    fn clipboard_history(&self, limit: usize) -> Vec<ClipboardEntry> {
        if let Some(launcher) = &self.launcher {
            return clipboard_entries(launcher.clips.lock().unwrap().entries(), limit);
        }
        Vec::new()
    }

    fn calendar_events(&self, range: CalendarRange) -> Vec<CalendarEvent> {
        if !self.outlook_installed {
            return Vec::new();
        }
        let cache = match &self.launcher {
            Some(launcher) => {
                let mut cal = launcher.cal.lock().unwrap();
                cal.load_cache();
                let cache = cal.cache.clone();
                let opening = std::mem::replace(&mut *launcher.calendar_opening.lock().unwrap(), false);
                cal.refresh_for_extension(HWND(launcher.hwnd as *mut _), opening);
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
            let opening = std::mem::replace(&mut *launcher.calendar_opening.lock().unwrap(), false);
            cal.refresh_for_extension(HWND(launcher.hwnd as *mut _), opening);
            return CalendarStatus {
                read_at: cal.cache.as_ref().map_or(0, |cache| cache.read_at),
                reading: cal.running,
                error: cal.error.clone().unwrap_or_default(),
            };
        }
        let read_at = storage::load_calendar().map_or(0, |cache| cache.read_at);
        CalendarStatus { read_at, ..CalendarStatus::default() }
    }

    fn processes(&self) -> Vec<Process> {
        let hwnd = self.launcher.as_ref().map_or(0, |launcher| launcher.hwnd);
        winlist::extension_processes(hwnd, &mut self.descriptions.lock().unwrap())
    }

    fn run(&self, command: &RunCommand, deadline: Instant, cancel: &AtomicBool) -> Result<RunResult, RunError> {
        ext_run::run(command, Some(deadline), cancel)
    }


    fn local_now(&self) -> i64 {
        calendar::local_now(util::now_secs(), util::tz_offset_secs())
    }
}

fn clipboard_entries(entries: &[ClipEntry], limit: usize) -> Vec<ClipboardEntry> {
    entries.iter().take(limit).map(|entry| {
        let (text, files) = match &entry.kind {
            ClipKind::Text(text) => (text.clone(), vec![]),
            ClipKind::Files(files) => (String::new(), files.clone()),
        };
        ClipboardEntry { text, files, at: entry.at }
    }).collect()
}
