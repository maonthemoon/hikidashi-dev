//! 拡張の操作を依頼し, UIのスレッドで結果を受け取る.

use super::{actions, clipboard, ext, ext_windows, outlook, selection, storage, winlist, App};
use hikidashi_core::{builtin::SysAction, clip::ClipKind, file_open::Failure, kill::{self, EXPLORER_EXE}};
use hikidashi_ext::presentation::action_status;
use hikidashi_ext::{ActionEffect, ActionResult, ActionRow, Arrangement, ClipboardHistoryEffect, ExtMeta, LogRedactions, ProcessSnapshot, SystemEffect};
use std::borrow::Cow;
use std::collections::HashMap;
use std::os::windows::io::OwnedHandle;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Instant;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, KillTimer, SetTimer};

pub(super) const TIMER: usize = 9;
const FRAME_MS: u32 = 100;
type KillTarget = (u32, String, Option<u64>);

struct Running {
    meta: ExtMeta,
    row: ActionRow,
    title: String,
    log_title: String,
    log_redactions: LogRedactions,
    started: Instant,
    display_id: u64,
    kill_generation: u64,
    previous_window: isize,
    input: String,
    kill_snapshot: Option<ProcessSnapshot>,
    reply: Receiver<ActionResult>,
}

struct KillConfirmation {
    meta: ExtMeta,
    row: ActionRow,
    targets: Vec<KillTarget>,
    close: bool,
}

struct ActionConfirmation {
    extension: String,
    row: ActionRow,
    action: usize,
}

enum ArrangeUpdate {
    Progress(usize),
    Done(ext_windows::Report),
}

struct Arranging {
    extension: String,
    display_id: u64,
    started: Instant,
    count: usize,
    progress: Option<String>,
    updates: Receiver<ArrangeUpdate>,
}

enum Status {
    Message(String),
    Error(String),
    Kill(String),
    Arrangement(String),
}

#[derive(Default)]
pub(super) struct State {
    running: Vec<Running>,
    arrangements: Vec<Arranging>,
    result: Option<Status>,
    kill: Option<KillConfirmation>,
    confirmation: Option<ActionConfirmation>,
    kill_generation: u64,
    pub(super) display_id: u64,
}

impl State {
    pub(super) fn arranging(&self) -> bool {
        self.arrangements.iter().any(|job| job.display_id == self.display_id)
    }

    pub(super) fn arrange_progress(&self) -> Option<(&str, u32)> {
        self.arrangements.iter().find_map(|job| {
            if job.display_id != self.display_id {
                return None;
            }
            Some((job.progress.as_deref()?, spin_frame(job.started)))
        })
    }

    pub(super) fn running(&self) -> Option<(&str, u32)> {
        let last = self.running.last()?;
        Some((&last.title, spin_frame(last.started)))
    }

    pub(super) fn status(&self, updating_list: impl FnOnce() -> bool) -> Option<(&str, bool)> {
        match self.result.as_ref()? {
            Status::Message(text) if !updating_list() => Some((text, false)),
            Status::Error(text) => Some((text, true)),
            Status::Kill(text) | Status::Arrangement(text) => Some((text, false)),
            Status::Message(_) => None,
        }
    }

    pub(super) fn clear_result(&mut self) -> bool {
        self.result.take().is_some()
    }

    pub(super) fn cancel_confirmation(&mut self) {
        self.kill = None;
        self.confirmation = None;
        self.kill_generation = self.kill_generation.wrapping_add(1);
    }
}

pub(super) fn spin_frame(started: Instant) -> u32 {
    (started.elapsed().as_millis() / u128::from(FRAME_MS) % 8) as u32
}

impl App {
    pub(super) fn ext_row(&self, index: usize) -> Option<(&ExtMeta, &ActionRow)> {
        self.ext.row(index).map(|(meta, row, _)| (meta, row)).or_else(|| self.list_ext_row(index))
    }

    pub(super) fn ext_action_frame(&self, index: usize) -> Option<u32> {
        let (meta, row) = self.ext_row(index)?;
        let job = self.ext_actions.running.iter().find(|job| job.meta.name == meta.name && &job.row == row)?;
        Some(spin_frame(job.started))
    }

    fn is_selected_ext_row(&self, meta: &ExtMeta, row: &ActionRow) -> bool {
        !self.nothing_selected() && self.ext_row(self.sel).is_some_and(|(selected_meta, selected_row)| {
            selected_meta.name == meta.name && selected_row == row
        })
    }

    pub(super) fn check_ext_confirmation_selection(&mut self) {
        if self.ext_actions.kill.as_ref().is_some_and(|job| !self.is_selected_ext_row(&job.meta, &job.row)) {
            self.ext_actions.cancel_confirmation();
        }
        if self.ext_actions.confirmation.is_some() && self.ext_action_confirmation().is_none() {
            self.ext_actions.confirmation = None;
        }
    }

    pub(super) fn ext_kill_subtitle(&self) -> Option<Cow<'static, str>> {
        let job = self.ext_actions.kill.as_ref()?;
        self.is_selected_ext_row(&job.meta, &job.row).then(|| kill::end_confirmation(job.targets.len()))
    }

    pub(super) fn ext_action_confirmation(&self) -> Option<(&str, &str)> {
        let pending = self.ext_actions.confirmation.as_ref()?;
        let (meta, row) = self.ext_row(self.sel)?;
        if self.nothing_selected() || meta.name != pending.extension || *row != pending.row {
            return None;
        }
        let action = row.actions.get(pending.action)?;
        Some((&action.title, action.confirm.as_deref()?))
    }

    pub(super) fn on_ext_confirmation_enter(&mut self, repeat: bool, by_keyboard: bool) -> bool {
        self.check_ext_confirmation_selection();
        if self.ext_actions.confirmation.is_some() {
            if !repeat && by_keyboard {
                let action = self.ext_actions.confirmation.take().unwrap().action;
                self.run_ext_action_confirmed(self.sel, action);
            }
            return true;
        }
        self.on_ext_kill_enter(repeat, by_keyboard)
    }

    pub(super) fn run_ext_action(&mut self, row_index: usize, action_index: usize) {
        if let Some((meta, row)) = self.ext_row(row_index) {
            if row.actions.get(action_index).is_some_and(|action| action.confirm.is_some()) {
                let pending = ActionConfirmation { extension: meta.name.clone(), row: row.clone(), action: action_index };
                self.ext_actions.cancel_confirmation();
                self.ext_actions.confirmation = Some(pending);
                self.layout();
                return;
            }
        }
        self.run_ext_action_confirmed(row_index, action_index);
    }

    fn run_ext_action_confirmed(&mut self, row_index: usize, action_index: usize) {
        let Some((meta, row)) = self.ext_row(row_index) else { return };
        if self.ext_actions.running.iter().any(|job| job.meta.name == meta.name)
            || self.ext_actions.arrangements.iter().any(|job| job.extension == meta.name)
        {
            return;
        }
        let Some(action) = row.actions.get(action_index) else { return };
        let Some(host) = self.ext.host() else { return };
        let title = action.title.clone();
        let log_redactions = self.ext_log_redactions().cloned().unwrap_or_default();
        let log_title = log_redactions.redact(&title);
        let (meta, row) = (meta.clone(), row.clone());
        if self.ext_actions.running.is_empty() && self.ext_actions.arrangements.is_empty()
            && unsafe { SetTimer(Some(self.hwnd), TIMER, FRAME_MS, None) } == 0
        {
            let reason = "could not start timer";
            storage::log(&format!("ext: action {:?} {:?} failed: {reason} 0ms", meta.name, log_title));
            self.ext_actions.result = Some(Status::Error(action_status(&meta.title, Err(reason))));
            self.layout();
            return;
        }
        storage::log(&format!("ext: action {:?} {:?}", meta.name, log_title));
        // killだけを宣言する拡張では, 操作を始める前の一覧を照合に使う.
        let kill_snapshot = if meta.uses.iter().any(|service| service == "kill")
            && !meta.uses.iter().any(|service| service == "processes")
        {
            Some(ProcessSnapshot::new(winlist::killable_processes().into_iter().map(|(pid, exe)| {
                let start = winlist::process_identity(pid, &exe).map(|(start, _)| start);
                (pid, (exe, start))
            }).collect()))
        } else {
            None
        };
        let reply = host.run_action(&meta.name, action_index, row.clone());
        self.ext_actions.clear_result();
        self.ext_actions.cancel_confirmation();
        self.ext_actions.running.push(Running {
            meta, row, title, log_title, log_redactions, started: Instant::now(), reply,
            display_id: self.ext_actions.display_id, kill_generation: self.ext_actions.kill_generation,
            previous_window: self.prev_fg, input: self.input(), kill_snapshot,
        });
        self.layout();
    }

    pub(super) fn on_ext_action_timer(&mut self) {
        let mut finished = Vec::new();
        for job in std::mem::take(&mut self.ext_actions.running) {
            let result = match job.reply.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => {
                    self.ext_actions.running.push(job);
                    continue;
                }
                Err(TryRecvError::Disconnected) => ActionResult {
                    result: Err("Extension host is unavailable".into()), http: vec![], elapsed: job.started.elapsed(),
                    log_redactions: LogRedactions::default(),
                },
            };
            finished.push((job, result));
        }
        let redraw_layout = self.poll_arrangements() || !finished.is_empty();
        for (job, result) in finished {
            self.finish_ext_action(job, result);
        }
        if self.ext_actions.running.is_empty() && self.ext_actions.arrangements.is_empty() {
            unsafe { let _ = KillTimer(Some(self.hwnd), TIMER); }
        }
        if self.visible() {
            if redraw_layout {
                self.layout();
            } else {
                unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); }
            }
        }
    }

    fn start_arrangement(&mut self, job: &Running, request: Arrangement) -> Result<(), String> {
        let (tx, updates) = mpsc::channel();
        let count = request.windows.len();
        std::thread::Builder::new().name("ext-arrange".into()).spawn(move || {
            let report = ext_windows::arrange(request, |i| { let _ = tx.send(ArrangeUpdate::Progress(i)); });
            let _ = tx.send(ArrangeUpdate::Done(report));
        }).map_err(|err| format!("Could not start arranging windows: {err}"))?;
        self.ext_actions.arrangements.push(Arranging {
            extension: job.meta.name.clone(), display_id: job.display_id, started: Instant::now(),
            count, progress: None, updates,
        });
        Ok(())
    }

    fn poll_arrangements(&mut self) -> bool {
        let mut changed = false;
        let display_id = self.ext_actions.display_id;
        let status = &mut self.ext_actions.result;
        self.ext_actions.arrangements.retain_mut(|job| loop {
            match job.updates.try_recv() {
                Ok(ArrangeUpdate::Progress(i)) => {
                    job.progress = Some(format!("Arranging {i}/{}…", job.count));
                    changed = true;
                }
                Ok(ArrangeUpdate::Done(report)) => {
                    if job.display_id == display_id {
                        let mut message = format!("Restored {} · opened {} · moved {}", report.name, report.opened, report.moved);
                        if !report.failed.is_empty() {
                            message.push_str(&format!(" · could not place {}", report.failed.join(", ")));
                        }
                        *status = Some(Status::Arrangement(message));
                    }
                    changed = true;
                    return false;
                }
                Err(TryRecvError::Disconnected) => {
                    if job.display_id == display_id {
                        *status = Some(Status::Error("Could not finish arranging windows".into()));
                    }
                    changed = true;
                    return false;
                }
                Err(TryRecvError::Empty) => return true,
            }
        });
        changed
    }

    fn finish_ext_action(&mut self, job: Running, result: ActionResult) {
        let paste = result.result.as_ref().ok().and_then(|outcome| match &outcome.effect {
            Some(ActionEffect::ClipboardHistory(ClipboardHistoryEffect::Paste(id))) => self.clip_entry(*id),
            _ => None,
        });
        if let Some(ClipKind::Files(files)) = paste.map(|entry| entry.kind) {
            let display_id = self.file_open.display_id;
            let title = job.log_title.clone();
            let name = job.meta.name.clone();
            let ms = result.elapsed.as_millis();
            if let Err(error) = self.run_file_worker(move || clipboard::check_files_for_paste(&files), move |app, checked| {
                if app.file_open.display_id == display_id {
                    app.finish_checked_ext_action(job, result, checked);
                } else if let Err(error) = checked {
                    let reason = job.log_redactions.redact(&error.message()).replace(['\r', '\n'], " ");
                    storage::log(&format!("ext: action {:?} {:?} failed: {reason} {ms}ms", job.meta.name, job.log_title));
                }
            }) {
                let reason = format!("Could not start file worker: {error}");
                storage::log(&format!("ext: action {name:?} {title:?} failed: {reason} {ms}ms"));
                if self.visible() {
                    self.fail(reason);
                }
            }
        } else {
            self.finish_checked_ext_action(job, result, Ok(true));
        }
    }

    fn finish_checked_ext_action(&mut self, job: Running, result: ActionResult, file_check: Result<bool, Failure>) {
        ext::log_http(result.http);
        let server_failed = matches!(file_check, Err(Failure::ServerNotResponding(_)));
        let ms = result.elapsed.as_millis();
        let (meta, title) = (&job.meta, &job.log_title);
        let mut closed_for_effect = false;
        let failure = match result.result {
            Ok(outcome) => {
                let log_ok = || storage::log(&format!(
                    "ext: action {:?} {title:?} ok {ms}ms close={} refresh={}", meta.name, outcome.close, outcome.refresh,
                ));
                if let Some(effect) = outcome.effect {
                    let was_visible = self.visible();
                    let effect_result = match effect {
                        ActionEffect::Kill(pids) => self.prepare_ext_kill(&job, &pids, outcome.process_snapshot.as_ref(), outcome.close),
                        ActionEffect::ClipboardHistory(action) => self.apply_ext_clipboard_history(&job, action, file_check),
                        ActionEffect::Arrange(request) => self.start_arrangement(&job, request),
                        effect => self.apply_ext_effect(&job, effect, &result.log_redactions),
                    };
                    match effect_result {
                        Ok(()) => { log_ok(); return; }
                        Err(reason) => {
                            closed_for_effect = was_visible && !self.visible();
                            reason
                        }
                    }
                } else {
                    log_ok();
                    if outcome.close {
                        self.hide_for_ext_action(&job);
                        self.action_notice(meta.title.clone(), outcome.message, None);
                    } else if self.visible() {
                        self.ext_actions.result = Some(Status::Message(action_status(&meta.title, Ok(&outcome.message))));
                    }
                    if outcome.refresh {
                        if meta.items {
                            self.refresh_ext_list(meta.clone());
                        } else {
                            self.rerun_ext_search(&job);
                        }
                    }
                    return;
                }
            }
            Err(reason) => reason,
        };
        let reason = job.log_redactions.redact(&failure).replace(['\r', '\n'], " ");
        storage::log(&format!("ext: action {:?} {title:?} failed: {reason} {ms}ms", meta.name));
        let title = job.log_redactions.redact(&meta.title);
        if self.visible() {
            if server_failed {
                self.fail(reason);
            } else {
                self.ext_actions.result = Some(Status::Error(action_status(&title, Err(&reason))));
            }
        } else if closed_for_effect {
            self.action_notice(title, reason, None);
        }
    }

    fn hide_for_ext_action(&mut self, job: &Running) {
        if self.visible() && self.ext_actions.display_id == job.display_id {
            self.hide();
        }
    }

    fn rerun_ext_search(&mut self, job: &Running) {
        if self.visible() && self.ext_actions.display_id == job.display_id && self.input() == job.input
            && self.ext.display_options().is_some_and(|(shown, _)| shown.name == job.meta.name)
        {
            self.ext_detail.reset(self.hwnd);
            self.ext.cancel_delayed_search(self.hwnd);
            self.refresh();
        }
    }

    fn apply_ext_clipboard_history(&mut self, job: &Running, action: ClipboardHistoryEffect, file_check: Result<bool, Failure>) -> Result<(), String> {
        let id = action.id();
        let missing = "That item is no longer in the clipboard history.";
        match action {
            ClipboardHistoryEffect::Delete(_) => {
                {
                    let mut clips = self.clips.lock().unwrap();
                    clips.get(id).ok_or(missing)?;
                    clips.remove(id);
                }
                if job.meta.items {
                    self.refresh_ext_list(job.meta.clone());
                } else {
                    self.rerun_ext_search(job);
                }
            }
            ClipboardHistoryEffect::Copy(_) => {
                let entry = self.clip_entry(id).ok_or(missing)?;
                clipboard::set_kind(self.hwnd, &entry.kind)?;
                if self.visible() && self.ext_actions.display_id == job.display_id {
                    self.finish(None);
                }
            }
            ClipboardHistoryEffect::Paste(_) => {
                let entry = self.clip_entry(id).ok_or(missing)?;
                let previous = HWND(job.previous_window as *mut _);
                if !unsafe { IsWindow(Some(previous)) }.as_bool() {
                    return Err("No previous window to paste into.".into());
                }
                if !file_check.map_err(|error| error.message())? {
                    return Ok(());
                }
                clipboard::set_kind(self.hwnd, &entry.kind)?;
                let sequence = clipboard::sequence();
                if self.visible() && self.ext_actions.display_id == job.display_id {
                    self.finish(None);
                    actions::set_foreground(previous);
                }
                selection::paste_when_back_to(self.hwnd.0 as isize, job.previous_window, sequence);
            }
        }
        storage::log(&format!("ext: clipboard-history {} {}", action.name(), job.meta.name));
        Ok(())
    }

    fn apply_ext_effect(&mut self, job: &Running, effect: ActionEffect, redactions: &LogRedactions) -> Result<(), String> {
        let name = &job.meta.name;
        let was_visible = self.visible() && self.ext_actions.display_id == job.display_id;
        self.hide_for_ext_action(job);
        match effect {
            ActionEffect::ChatGpt(text) => {
                storage::log(&format!("ext: chatgpt {name} {} chars", text.chars().count()));
                self.chatgpt_preload.ask_chatgpt(self.hwnd, &text, &self.config)
            }
            ActionEffect::Paste(text) => {
                let previous = HWND(job.previous_window as *mut _);
                if !unsafe { IsWindow(Some(previous)) }.as_bool() {
                    return Err("No previous window to paste into.".into());
                }
                clipboard::set_text(self.hwnd, &text)?;
                let sequence = clipboard::sequence();
                if was_visible {
                    actions::set_foreground(previous);
                }
                selection::paste_when_back_to(self.hwnd.0 as isize, job.previous_window, sequence);
                storage::log(&format!("ext: paste {name} {} chars", text.chars().count()));
                Ok(())
            }
            ActionEffect::Open(url) => {
                let diagnostic = url.split('?').next().unwrap_or_default();
                let diagnostic = redactions.redact(&job.log_redactions.redact(diagnostic)).replace(['\r', '\n'], " ");
                storage::log(&format!("ext: open {name} {diagnostic}"));
                actions::open_url(&url, &self.config).map_err(|_| "Could not open URL.".into())
            }
            ActionEffect::System(action) => {
                storage::log(&format!("ext: system {name} {}", action.name()));
                let action = match action {
                    SystemEffect::DisplayOff => SysAction::DisplayOff,
                    SystemEffect::Lock => SysAction::Lock,
                };
                actions::system(action, self.hwnd)
            }
            ActionEffect::CalendarOpen(id) => {
                storage::log(&format!("ext: calendar open {name}"));
                outlook::open(&id);
                Ok(())
            }
            ActionEffect::Start(command) => {
                self.start_ext_program(job.meta.title.clone(), command);
                Ok(())
            }
            ActionEffect::Kill(_) | ActionEffect::ClipboardHistory(_) | ActionEffect::Arrange(_) => unreachable!(),
        }
    }

    fn prepare_ext_kill(&mut self, job: &Running, pids: &[u32], action_snapshot: Option<&ProcessSnapshot>, close: bool) -> Result<(), String> {
        if !self.visible() || self.ext_actions.display_id != job.display_id
            || self.ext_actions.kill_generation != job.kill_generation || !self.is_selected_ext_row(&job.meta, &job.row)
        {
            return Ok(());
        }
        let snapshots = [job.row.process_snapshot.as_ref(), action_snapshot, job.kill_snapshot.as_ref()];
        let known = snapshots.iter().flatten().flat_map(|snapshot| snapshot.keys()).copied();
        let targets: Vec<_> = kill::filter_requested_pids(pids, known)?.into_iter().map(|pid| {
            let (exe, start) = snapshots.iter().flatten().find_map(|snapshot| snapshot.get(&pid)).unwrap();
            (pid, exe.clone(), *start)
        }).collect();
        let (targets, _handles) = checked_kill_targets(&job.meta.name, targets)?;
        let count = targets.len();
        let explorer_only = targets.iter().all(|(_, exe, _)| exe.eq_ignore_ascii_case(EXPLORER_EXE));
        let has_window = count == 1 && !explorer_only && winlist::visible_windows(self.hwnd.0 as isize)
            .iter().any(|window| window.pid == targets[0].0);
        if kill::confirmation_for_targets(count, has_window, explorer_only).is_some() {
            let unit = if count == 1 { "process" } else { "processes" };
            storage::log(&format!("ext: kill ask {} {count} {unit}", job.meta.name));
            self.ext_actions.kill = Some(KillConfirmation { meta: job.meta.clone(), row: job.row.clone(), targets, close });
        } else {
            self.end_ext_processes(&job.meta, targets, close);
        }
        Ok(())
    }

    fn on_ext_kill_enter(&mut self, repeat: bool, by_keyboard: bool) -> bool {
        if self.ext_actions.kill.is_none() {
            return false;
        }
        if repeat || (!by_keyboard && !self.is_process_list()) {
            return true;
        }
        let job = self.ext_actions.kill.take().unwrap();
        match checked_kill_targets(&job.meta.name, job.targets) {
            Ok((targets, _handles)) => self.end_ext_processes(&job.meta, targets, job.close),
            Err(reason) => self.ext_actions.result = Some(Status::Error(action_status(&job.meta.title, Err(&reason)))),
        }
        self.layout();
        true
    }

    fn end_ext_processes(&mut self, meta: &ExtMeta, targets: Vec<KillTarget>, close: bool) {
        let total = targets.len();
        let mut pids = Vec::new();
        let mut explorers = 0;
        for (pid, exe, _) in targets {
            if exe.eq_ignore_ascii_case(EXPLORER_EXE) {
                explorers += 1;
            } else {
                pids.push(pid);
            }
        }
        let mut ended = actions::kill_counted(&pids);
        if explorers > 0 && winlist::current_explorer_action().and_then(actions::act_on_explorer).is_ok() {
            ended += explorers;
        }
        let failed = total - ended;
        storage::log(&format!("ext: kill {} ended {ended} failed {failed}", meta.name));
        if close && failed == 0 {
            if self.is_process_list() {
                self.finish(self.rows.get(self.sel).and_then(|row| row.learn_key.clone()));
            } else {
                self.hide();
            }
            return;
        }
        let unit = if ended == 1 { "process" } else { "processes" };
        let mut status = format!("Ended {ended} {unit}");
        if failed > 0 {
            status.push_str(&format!(", {failed} failed"));
        }
        self.ext_actions.result = Some(Status::Kill(status));
        if meta.items {
            self.refresh_ext_list(meta.clone());
        }
    }
}

fn checked_kill_targets(name: &str, mut targets: Vec<KillTarget>) -> Result<(Vec<KillTarget>, Vec<OwnedHandle>), String> {
    let listed: HashMap<_, _> = winlist::killable_processes().into_iter().collect();
    // 照合したプロセスのハンドルは, 終了を頼み終わるまで持つ.
    let mut handles = Vec::new();
    let (unchanged, changed) = kill::unchanged_targets(
        targets.iter().map(|(pid, exe, start)| (*pid, exe.as_str(), *start)),
        |pid| {
            let exe = listed.get(&pid)?;
            let (start, handle) = winlist::process_identity(pid, exe)?;
            handles.push(handle);
            Some((exe.as_str(), Some(start)))
        },
    );
    if changed > 0 {
        storage::log(&format!("ext: kill {name} skipped {changed} changed"));
    }
    let unchanged = unchanged?;
    targets.retain(|(pid, _, _)| unchanged.contains(pid));
    Ok((targets, handles))
}
