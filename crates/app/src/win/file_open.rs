//! ShellExecuteExWの呼び出しはrustyfilesの crates/rf-win/src/shell.rs (commit 0426584, MIT)を元にした.

use super::{indexer, lists, netprobe, storage, util::WStr, App};
use hikidashi_core::{file_open::{self, Completion, Failure}, router::Row};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::core::{BOOL, PCWSTR};
use windows::Win32::Foundation::{ERROR_GEN_FAILURE, GetLastError};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_INVOKEIDLIST, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};

// windowsのResultへの変換が別のWin32 APIを呼ぶ前に, GetLastErrorで起動時のエラーを読む.
windows::core::link!("shell32.dll" "system" fn ShellExecuteExW(info: *mut SHELLEXECUTEINFOW) -> BOOL);

pub(super) const WM_APP_FILE_OPEN: u32 = 0x8000 + 54;

type Callback = Box<dyn FnOnce(&mut App) + Send>;

#[derive(Default)]
pub(super) struct State {
    ready: Arc<Mutex<Vec<Callback>>>,
    pub(super) display_id: u64,
    next_id: u64,
    opening: Vec<Opening>,
}

struct Opening {
    id: u64,
    display_id: u64,
    path: String,
    name: String,
}

impl State {
    pub(super) fn opening_name(&self) -> Option<&str> {
        self.opening.iter().rev()
            .find(|job| job.display_id == self.display_id)
            .map(|job| job.name.as_str())
    }
}

struct FinishRow {
    input: String,
    query: String,
    learn_key: Option<String>,
    refresh: Option<lists::Request>,
}

impl App {
    pub(super) fn run_file_worker<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&mut App, T) + Send + 'static,
    ) -> std::io::Result<()> {
        let hwnd = self.hwnd.0 as isize;
        let ready = self.file_open.ready.clone();
        std::thread::Builder::new().name("file-open".into()).spawn(move || {
            let result = work();
            ready.lock().unwrap().push(Box::new(move |app| done(app, result)));
            indexer::post_to(hwnd, WM_APP_FILE_OPEN);
        }).map(|_| ())
    }

    pub(super) fn on_file_open_ready(&mut self) {
        let ready = std::mem::take(&mut *self.file_open.ready.lock().unwrap());
        for done in ready {
            done(self);
        }
    }

    pub(super) fn open_file(
        &mut self,
        path: String,
        row: Option<&Row>,
        check_exists: bool,
        work: impl FnOnce(&str) -> Result<(), Failure> + Send + 'static,
    ) {
        // 大文字と小文字だけが違うパスも, 開いている間は同じ行として扱う.
        if self.file_open.opening.iter().any(|job| job.path.eq_ignore_ascii_case(&path)) {
            return;
        }
        let name = row.map(|row| row.name.clone())
            .or_else(|| Path::new(&path).file_name().map(|name| name.to_string_lossy().into_owned()))
            .unwrap_or_else(|| path.clone());
        let finish = row.map(|row| {
            let input = self.input();
            let edit_text = self.edit_text();
            let (_, query) = self.search_query(&input, &edit_text);
            FinishRow {
                query: query.to_owned(),
                input,
                learn_key: row.learn_key.clone(),
                refresh: self.list_request_after_action(row),
            }
        });
        self.file_open.next_id = self.file_open.next_id.wrapping_add(1);
        let id = self.file_open.next_id;
        let display_id = self.file_open.display_id;
        let worker_path = path.clone();
        let start = Instant::now();
        storage::log(&format!("open: start \"{path}\""));
        self.file_open.opening.push(Opening { id, display_id, path, name });
        self.message = None;
        let spawned = self.run_file_worker(move || {
            let result = (|| {
                netprobe::check_for_open(&worker_path)?;
                if check_exists {
                    require_path(&worker_path)?;
                }
                in_sta(|| work(&worker_path))
            })();
            (result, finish, start.elapsed().as_millis())
        }, move |app, (result, finish, ms)| app.complete_file_open(id, ms, result, finish));
        if let Err(error) = spawned {
            self.complete_file_open(id, start.elapsed().as_millis(), Err(Failure::Other(format!("Could not start file worker: {error}"))), None);
        } else if self.visible() {
            self.layout();
        }
    }

    fn complete_file_open(&mut self, id: u64, ms: u128, result: Result<(), Failure>, finish: Option<FinishRow>) {
        let Some(index) = self.file_open.opening.iter().position(|job| job.id == id) else { return };
        let job = self.file_open.opening.remove(index);
        match &result {
            Ok(()) => storage::log(&format!("open: done \"{}\" {ms}ms", job.path)),
            Err(error) => storage::log(&format!("open: failed \"{}\" {ms}ms: {}", job.path, error.message())),
        }
        let has_finish = finish.is_some();
        let completion = file_open::completion(self.visible() && self.file_open.display_id == job.display_id, &result);
        if matches!(&completion, Completion::Finish | Completion::SaveOnly) {
            if let Some(row) = finish {
                if let Some(request) = row.refresh {
                    request.after_action();
                }
                self.save_finished_input(&row.input, &row.query, row.learn_key);
            }
        }
        match completion {
            Completion::Finish => {
                if has_finish { self.hide(); } else { self.layout(); }
            }
            Completion::SaveOnly => {
                if !has_finish {
                    self.layout();
                }
            }
            Completion::ShowError(message) => self.fail(message),
            Completion::Ignore => {}
        }
    }
}

pub(super) fn in_sta<T>(work: impl FnOnce() -> Result<T, Failure>) -> Result<T, Failure> {
    struct Sta;
    impl Drop for Sta {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
        .ok().map_err(|error| Failure::Other(format!("Could not initialize the Windows shell: {error}")))?;
    let _sta = Sta;
    work()
}

pub(super) fn parent(path: &str) -> Option<&str> {
    Path::new(path).parent().and_then(Path::to_str).filter(|dir| !dir.is_empty())
}

/// シェル拡張や同期の起動を待つため, STAのワーカーでのみ呼ぶ.
pub(super) fn execute(file: &str, verb: &str, args: &str, directory: Option<&str>, hidden: bool) -> Result<(), Failure> {
    let file_w = WStr::new(file);
    let verb_w = WStr::new(verb);
    let args_w = WStr::new(args);
    let dir_w = directory.map(WStr::new);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: if verb.is_empty() { PCWSTR::null() } else { verb_w.pcwstr() },
        lpFile: file_w.pcwstr(),
        lpParameters: if args.is_empty() { PCWSTR::null() } else { args_w.pcwstr() },
        lpDirectory: dir_w.as_ref().map_or(PCWSTR::null(), WStr::pcwstr),
        nShow: if hidden { SW_HIDE.0 } else { SW_SHOWNORMAL.0 },
        ..Default::default()
    };
    if !unsafe { ShellExecuteExW(&mut info) }.as_bool() {
        let error = unsafe { GetLastError() };
        return Err(Failure::Shell {
            file: file.into(),
            code: if error.0 == 0 { ERROR_GEN_FAILURE.0 } else { error.0 },
        });
    }
    Ok(())
}

pub(super) fn require_path(path: &str) -> Result<(), Failure> {
    if Path::new(path).exists() {
        Ok(())
    } else {
        Err(Failure::NotFound(path.into()))
    }
}
