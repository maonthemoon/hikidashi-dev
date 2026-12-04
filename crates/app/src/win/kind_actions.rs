//! 行の操作の確認と実行, 実行結果の通知.

use super::{actions, i18n, scripts, storage, system, App, Menu, HWND, LPARAM, WPARAM};
use hikidashi_core::config;
use hikidashi_core::kind_actions::{self, KindActionType};
use hikidashi_core::router;
use hikidashi_core::scripts::{self as cscripts, RunOutcome, Script, ScriptWait};
use hikidashi_core::trust::Trust;
use std::collections::VecDeque;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, PostMessageW, SetTimer};

pub const WM_APP_ACTION: u32 = 0x8000 + 44;
pub const TIMER_ACTION_HIDE: usize = 6;
const STARTED_MS: u32 = 800;

pub struct Confirmation {
    pub path: String,
    pub preview: Vec<String>,
    bytes: Vec<u8>,
    menu: Menu,
    value: String,
}

struct Notification {
    title: String,
    text: String,
    target: Option<PathBuf>,
}

enum Completion {
    Output(u64, RunOutcome),
    Notify(Notification),
}

#[derive(Default)]
pub struct State {
    pub confirmation: Option<Confirmation>,
    pub hide_at: Option<Instant>,
    finished: Arc<Mutex<VecDeque<Completion>>>,
    notifications: VecDeque<Notification>,
    active: Option<Notification>,
}

impl App {
    pub fn run_kind_action(&mut self, menu: Menu, action: &KindActionType) {
        let Some(kind) = menu.row.kind else { return };
        let Some(value) = router::row_value(&menu.row, self) else {
            self.fail("The selected row has no value.".into());
            return;
        };
        let result = match action {
            KindActionType::Url(template) => config::fill_action_url(kind, template, &value)
                .and_then(|url| actions::open_url(&url, &self.config)),
            KindActionType::Builtin(kind_actions::WSL_HERE) => actions::open_wsl_here(&value),
            KindActionType::Builtin(_) => return,
            KindActionType::Script(index) => {
                let Some(script) = self.scripts.get(*index) else { return };
                self.check_action(menu, value, script.path.clone(), None);
                return;
            }
        };
        match result {
            Ok(()) => self.finish(menu.row.learn_key),
            Err(err) => self.fail(err),
        }
    }

    pub fn confirm_action(&mut self) {
        if let Some(Confirmation { path, bytes, menu, value, .. }) = self.kind_actions.confirmation.take() {
            self.check_action(menu, value, path, Some(bytes));
        }
    }

    fn check_action(&mut self, menu: Menu, value: String, path: String, confirmed: Option<Vec<u8>>) {
        let trust_path = storage::data_dir().join("trusted.tsv");
        let result = (|| {
            let bytes = std::fs::read(&path).map_err(|e| format!("Could not read {path}: {e}"))?;
            let script = scripts::read_action(&path, &bytes)?;
            let mut trust = match std::fs::read_to_string(&trust_path) {
                Ok(text) => Trust::parse(&text),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Trust::default(),
                Err(e) => return Err(format!("Could not read trusted.tsv: {e}")),
            };
            let approved = confirmed.as_ref() == Some(&bytes);
            let changed_since_preview = confirmed.is_some() && !approved;
            if changed_since_preview || (!approved && trust.needs_confirm(&path, &bytes)) {
                let changed = changed_since_preview || trust.has_record(&path);
                self.preview_action(script, bytes, menu, value, changed);
                return Ok(());
            }
            if approved {
                trust.trust(&path, &bytes);
                storage::write_atomic("trusted.tsv", trust.to_text().as_bytes())
                    .map_err(|e| format!("Could not save trusted.tsv: {e}"))?;
            }
            self.start_kind_script(script, menu, value, &[])
        })();
        if let Err(err) = result {
            if confirmed.is_some() {
                self.refresh();
            }
            self.fail(err);
        }
    }

    fn preview_action(&mut self, script: Script, bytes: Vec<u8>, menu: Menu, value: String, changed: bool) {
        storage::log(&format!("action: confirm first run \"{}\"", script.title));
        let sub = if changed {
            "The script changed. Press Enter again to run it."
        } else {
            "Press Enter again to run it. This is the first time it runs."
        };
        let mut row = cscripts::running_row(&script.title);
        row.name = script.title;
        row.sub = sub.into();
        row.tag = "script";
        self.kind_actions.confirmation = Some(Confirmation {
            path: script.path, preview: scripts::preview(&bytes), bytes, menu, value,
        });
        self.begin_script_view(row);
    }

    fn start_kind_script(&mut self, script: Script, menu: Menu, value: String, args: &[String]) -> Result<(), String> {
        let wait = script.wait;
        let wait_name = match wait {
            ScriptWait::Start => "start",
            ScriptWait::None => "none",
            ScriptWait::Output => "output",
        };
        let home = std::env::home_dir().unwrap_or_else(std::env::temp_dir);
        let dir = kind_actions::working_dir(Path::new(&value), &home);
        let cwd = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
        storage::log(&format!("action: run \"{}\" wait={wait_name} args={}", script.title, args.len()));
        let start = Instant::now();
        let child = scripts::spawn_action(&script, &value, args, &cwd)
            .map_err(|err| format!("Could not start {}: {err}", script.title))?;
        match wait {
            ScriptWait::Start => self.finish(menu.row.learn_key),
            ScriptWait::None => self.show_action_started(menu, &script.title),
            ScriptWait::Output => {
                self.begin_script_view(cscripts::running_row(&script.title));
            }
        }
        let job = self.script_job;
        let (finished, hwnd) = (self.kind_actions.finished.clone(), self.hwnd.0 as isize);
        std::thread::spawn(move || {
            let (outcome, finished_at) = scripts::wait_action(child, wait);
            let elapsed = finished_at.duration_since(start);
            let exit = outcome.exit_code.unwrap_or(-1);
            storage::log(&format!("action: finished \"{}\" exit={exit} after={}ms", script.title, elapsed.as_millis()));
            let completion = match wait {
                ScriptWait::Start => return,
                ScriptWait::Output => Completion::Output(job, outcome),
                ScriptWait::None => Completion::Notify(run_notification(&script, &outcome, &cwd, exit, elapsed)),
            };
            finished.lock().unwrap().push_back(completion);
            unsafe { let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_APP_ACTION, WPARAM(0), LPARAM(0)); }
        });
        Ok(())
    }

    fn show_action_started(&mut self, menu: Menu, title: &str) {
        self.message = Some((format!("Started · {title} · You will be notified when it finishes"), false));
        self.kind_actions.hide_at = Some(Instant::now() + Duration::from_millis(STARTED_MS.into()));
        if unsafe { SetTimer(Some(self.hwnd), TIMER_ACTION_HIDE, STARTED_MS, None) } == 0 {
            self.finish(menu.row.learn_key);
            return;
        }
        // 確認の行から戻った場合も, 操作を選んだときのメニューを帯の上に出す.
        self.script_view = true;
        self.menu = Some(menu);
        self.layout();
    }

    pub fn on_action_hide(&mut self) {
        if self.kind_actions.hide_at.is_some_and(|at| Instant::now() >= at) {
            let key = self.menu.as_mut().and_then(|menu| menu.row.learn_key.take());
            self.finish(key);
        }
    }

    pub fn clear_action_view(&mut self) {
        self.kind_actions.confirmation = None;
        if self.kind_actions.hide_at.take().is_some() {
            unsafe { let _ = KillTimer(Some(self.hwnd), TIMER_ACTION_HIDE); }
            self.message = None;
        }
    }

    pub fn on_action_done(&mut self) {
        let finished = std::mem::take(&mut *self.kind_actions.finished.lock().unwrap());
        for completion in finished {
            match completion {
                Completion::Output(job, outcome) => self.show_script_outcome(job, outcome),
                Completion::Notify(notice) => self.kind_actions.notifications.push_back(notice),
            }
        }
        self.show_next_action_notice();
    }

    fn show_next_action_notice(&mut self) {
        while self.kind_actions.active.is_none() {
            let Some(notice) = self.kind_actions.notifications.pop_front() else { break };
            storage::log(&format!("notify: {}", notice.title));
            if system::tray_balloon(self.hwnd, &i18n::tr(&notice.title), &notice.text) {
                self.kind_actions.active = Some(notice);
            }
        }
    }

    pub fn on_action_notice_closed(&mut self, clicked: bool) {
        if let Some(notice) = self.kind_actions.active.take() {
            if clicked {
                if let Some(path) = notice.target.filter(|path| path.is_file() || path.is_dir()) {
                    if let Err(err) = actions::open_path(&path.to_string_lossy(), &self.config, None) {
                        storage::log(&format!("error: {err}"));
                    }
                }
            }
        }
        self.show_next_action_notice();
    }
}

fn run_notification(script: &Script, outcome: &RunOutcome, cwd: &Path, exit: i32, elapsed: Duration) -> Notification {
    let title = kind_actions::notification_title(&script.title, exit, elapsed);
    let (text, target) = kind_actions::notification_body(outcome, cwd);
    let target = if exit == 0 {
        target
    } else {
        match write_run_log(&script.stem, outcome) {
            Ok(path) => Some(path),
            Err(err) => {
                storage::log(&format!("error: Could not save run log: {err}"));
                None
            }
        }
    };
    Notification { title, text, target }
}

fn write_run_log(stem: &str, outcome: &RunOutcome) -> io::Result<PathBuf> {
    static WRITING: Mutex<()> = Mutex::new(());
    let _guard = WRITING.lock().unwrap();
    let dir = storage::install_dir().join("runs");
    std::fs::create_dir_all(&dir)?;
    let t = unsafe { GetLocalTime() };
    let name = format!("{stem}-{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    let mut path = dir.join(format!("{name}.log"));
    let mut suffix = 2;
    let mut file = loop {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => break file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                path = dir.join(format!("{name}-{suffix}.log"));
                suffix += 1;
            }
            Err(e) => return Err(e),
        }
    };
    let result = write!(file, "stdout\n{}\n\nstderr\n{}\n", outcome.stdout, outcome.stderr);
    drop(file);
    if let Err(err) = result {
        let _ = std::fs::remove_file(&path);
        return Err(err);
    }
    let logs = std::fs::read_dir(&dir)?.filter_map(|entry| {
        let entry = entry.ok()?;
        entry.file_type().ok()?.is_file().then_some(())?;
        Some((entry.path(), entry.metadata().ok()?.modified().ok()?))
    }).collect();
    for old in kind_actions::excess_run_logs(logs) {
        let _ = std::fs::remove_file(old);
    }
    Ok(path)
}
