//! 拡張の操作を依頼し, UIのスレッドで結果を受け取る.

use super::{ext, storage, App};
use hikidashi_ext::presentation::action_status;
use hikidashi_ext::{ActionResult, ActionRow, ExtMeta, LogRedactions};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Instant;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

pub(super) const TIMER: usize = 9;
const FRAME_MS: u32 = 100;

struct Running {
    meta: ExtMeta,
    row: ActionRow,
    title: String,
    log_title: String,
    log_redactions: LogRedactions,
    started: Instant,
    display_id: u64,
    reply: Receiver<ActionResult>,
}

#[derive(Default)]
pub(super) struct State {
    running: Vec<Running>,
    pub(super) result: Option<(String, bool)>,
    pub(super) display_id: u64,
}

impl State {
    pub(super) fn running(&self) -> Option<(&str, u32)> {
        let last = self.running.last()?;
        Some((&last.title, spin_frame(last.started)))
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

    pub(super) fn run_ext_action(&mut self, row_index: usize, action_index: usize) {
        let Some((meta, row)) = self.ext_row(row_index) else { return };
        if self.ext_actions.running.iter().any(|job| job.meta.name == meta.name) {
            return;
        }
        let Some(action) = row.actions.get(action_index) else { return };
        let Some(host) = self.ext.host() else { return };
        let title = action.title.clone();
        let log_redactions = self.ext_log_redactions().cloned().unwrap_or_default();
        let log_title = log_redactions.redact(&title);
        let (meta, row) = (meta.clone(), row.clone());
        if self.ext_actions.running.is_empty() && unsafe { SetTimer(Some(self.hwnd), TIMER, FRAME_MS, None) } == 0 {
            let reason = "could not start timer";
            storage::log(&format!("ext: action {:?} {:?} failed: {reason} 0ms", meta.name, log_title));
            self.ext_actions.result = Some((action_status(&meta.title, Err(reason)), true));
            self.layout();
            return;
        }
        storage::log(&format!("ext: action {:?} {:?}", meta.name, log_title));
        let reply = host.run_action(&meta.name, action_index, row.clone());
        self.ext_actions.result = None;
        self.ext_actions.running.push(Running { meta, row, title, log_title, log_redactions, started: Instant::now(), display_id: self.ext_actions.display_id, reply });
        self.layout();
    }

    pub(super) fn on_ext_action_timer(&mut self) {
        let mut finished = Vec::new();
        self.ext_actions.running.retain(|job| {
            let result = match job.reply.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => ActionResult {
                    result: Err("Extension host is unavailable".into()), http: vec![], elapsed: job.started.elapsed(),
                },
            };
            finished.push((job.meta.clone(), job.log_title.clone(), job.log_redactions.clone(), job.display_id, result));
            false
        });
        if self.ext_actions.running.is_empty() {
            unsafe { let _ = KillTimer(Some(self.hwnd), TIMER); }
        }
        let redraw_layout = !finished.is_empty();
        for (meta, title, log_redactions, display_id, result) in finished {
            ext::log_http(result.http);
            let ms = result.elapsed.as_millis();
            match result.result {
                Ok(outcome) => {
                    storage::log(&format!(
                        "ext: action {:?} {title:?} ok {ms}ms close={} refresh={}", meta.name, outcome.close, outcome.refresh,
                    ));
                    if let Some(command) = outcome.start {
                        if self.visible() && self.ext_actions.display_id == display_id {
                            self.hide();
                        }
                        self.start_ext_program(meta.title.clone(), command);
                    } else if outcome.close {
                        if self.visible() && self.ext_actions.display_id == display_id {
                            self.hide();
                        }
                        self.action_notice(meta.title.clone(), outcome.message, None);
                    } else if self.visible() {
                        let text = action_status(&meta.title, Ok(&outcome.message));
                        self.ext_actions.result = Some((text, false));
                    }
                    if outcome.refresh && meta.items {
                        self.refresh_ext_list(meta);
                    }
                }
                Err(reason) => {
                    let reason = log_redactions.redact(&reason).replace(['\r', '\n'], " ");
                    storage::log(&format!("ext: action {:?} {title:?} failed: {reason} {ms}ms", meta.name));
                    if self.visible() {
                        let title = log_redactions.redact(&meta.title);
                        self.ext_actions.result = Some((action_status(&title, Err(&reason)), true));
                    }
                }
            }
        }
        if self.visible() {
            if redraw_layout {
                self.layout();
            } else {
                unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); }
            }
        }
    }
}
