//! 選んだ拡張の行の詳しい内容を読み, 窓を閉じるまで覚えておく.

use super::{ext, storage, App};
use hikidashi_core::ext_view::{wait_remaining, DetailKey};
use hikidashi_ext::{ActionRow, DetailResult, LogRedactions};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, PostMessageW, SetTimer};

pub(super) const TIMER: usize = 11;
pub(super) const WM_APP_EXT_DETAIL: u32 = 0x8000 + 48;
const WAIT_MS: u32 = 150;

type Content = Result<String, String>;
type Replies = Arc<Mutex<Vec<(u64, DetailKey, Option<Content>)>>>;

struct Selection {
    key: DetailKey,
    title: String,
    changed_at: Instant,
}

#[derive(Default)]
pub(super) struct State {
    selected: Option<Selection>,
    cache: HashMap<DetailKey, Content>,
    running: HashSet<DetailKey>,
    replies: Replies,
    session: u64,
}

impl State {
    pub(super) fn panel(&self) -> Option<(&str, Option<&Content>)> {
        let selected = self.selected.as_ref()?;
        let result = self.cache.get(&selected.key);
        if result.is_some_and(|r| r.as_ref().is_ok_and(|text| text.is_empty())) {
            return None;
        }
        Some((&selected.title, result))
    }

    pub(super) fn reset(&mut self, hwnd: HWND) {
        unsafe { let _ = KillTimer(Some(hwnd), TIMER); }
        self.selected = None;
        self.cache.clear();
        self.running.clear();
        self.session = self.session.wrapping_add(1);
    }
}

impl App {
    fn detail_row(&self) -> Option<(&str, &ActionRow)> {
        if self.composing() || self.entering_action() || self.menu.is_some() || self.capture
            || self.script_view || self.nothing_selected() || self.rows.get(self.sel).is_none()
        {
            return None;
        }
        self.ext.detail_row(self.sel).or_else(|| self.list_ext_row(self.sel).filter(|(meta, _)| meta.detail))
            .map(|(meta, row)| (meta.name.as_str(), row))
    }

    pub(super) fn sync_ext_detail(&mut self) {
        let selection = self.detail_row().map(|(name, row)| {
            (DetailKey::new(name, &row.id, &row.title), row.title.clone())
        });
        if let (Some((key, title)), Some(selected)) = (&selection, &mut self.ext_detail.selected) {
            if selected.key == *key {
                selected.title.clone_from(title);
                return;
            }
        }
        if self.ext_detail.selected.is_some() {
            unsafe { let _ = KillTimer(Some(self.hwnd), TIMER); }
        }
        self.ext_detail.selected = selection.map(|(key, title)| Selection { key, title, changed_at: Instant::now() });
        if self.ext_detail.selected.as_ref().is_some_and(|s| {
            !self.ext_detail.cache.contains_key(&s.key) && !self.ext_detail.running.contains(&s.key)
        }) {
            unsafe { SetTimer(Some(self.hwnd), TIMER, WAIT_MS, None); }
        }
    }

    pub(super) fn on_ext_detail_timer(&mut self) {
        unsafe { let _ = KillTimer(Some(self.hwnd), TIMER); }
        let Some(selected) = &self.ext_detail.selected else { return };
        if self.ext_detail.cache.contains_key(&selected.key) || self.ext_detail.running.contains(&selected.key) {
            return;
        }
        if let Some(ms) = wait_remaining(selected.changed_at, Instant::now(), WAIT_MS.into()) {
            unsafe { SetTimer(Some(self.hwnd), TIMER, ms, None); }
            return;
        }
        let Some((name, row)) = self.detail_row() else { return };
        let Some(host) = self.ext.host() else { return };
        let (name, row, key) = (name.to_owned(), row.clone(), selected.key.clone());
        if key != DetailKey::new(&name, &row.id, &row.title) {
            return;
        }
        self.ext_detail.running.insert(key.clone());
        let redactions = self.ext_log_redactions().cloned().unwrap_or_default();
        let (hwnd, session, replies) = (self.hwnd.0 as isize, self.ext_detail.session, self.ext_detail.replies.clone());
        let started = Instant::now();
        let reply = host.detail(&name, row);
        std::thread::spawn(move || {
            let DetailResult { cancelled, result, http, elapsed } = reply.recv().unwrap_or_else(|_| DetailResult {
                cancelled: false, result: Err("Extension host is unavailable".into()),
                http: vec![], elapsed: started.elapsed(),
            });
            ext::log_http(http);
            let ms = elapsed.as_millis();
            let result = if cancelled {
                storage::log(&format!("ext: detail \"{name}\" cancelled {ms}ms"));
                None
            } else {
                let result = result.map_err(|reason| detail_error(&redactions, &reason));
                match &result {
                    Ok(text) => storage::log(&format!("ext: detail \"{name}\" {ms}ms {} chars", text.chars().count())),
                    Err(reason) => storage::log(&format!("ext: detail \"{name}\" failed: {reason} {ms}ms")),
                }
                Some(result)
            };
            replies.lock().unwrap().push((session, key, result));
            unsafe { let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_APP_EXT_DETAIL, WPARAM(0), LPARAM(0)); }
        });
    }

    pub(super) fn on_ext_detail(&mut self) {
        let replies = std::mem::take(&mut *self.ext_detail.replies.lock().unwrap());
        let mut selected_changed = false;
        let mut retry_selected = false;
        for (session, key, result) in replies {
            if session == self.ext_detail.session {
                self.ext_detail.running.remove(&key);
                let selected = self.ext_detail.selected.as_ref().is_some_and(|s| s.key == key);
                if let Some(result) = result {
                    selected_changed |= selected;
                    self.ext_detail.cache.insert(key, result);
                } else {
                    retry_selected |= selected;
                }
            }
        }
        if retry_selected && self.visible() {
            self.on_ext_detail_timer();
        }
        if selected_changed && self.visible() {
            self.layout();
        }
    }
}

fn detail_error(redactions: &LogRedactions, reason: &str) -> String {
    let reason = redactions.redact(reason).replace(['\r', '\n'], " ");
    if reason.trim().is_empty() { "Extension failed".into() } else { reason }
}
