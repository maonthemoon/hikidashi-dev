//! 拡張を動かす前の許可と, ランチャーで出す確認.

use super::{ext, i18n::tr, storage, util::{file_dialog_result, WStr}};
use hikidashi_core::ext_permissions::{Grants, FILE_NAME};
use hikidashi_core::catalog::Kind;
use hikidashi_core::router::{Action, Icon, Row, Sym};
use hikidashi_ext::presentation::{permission_lines, PermissionLine};
use hikidashi_ext::{Access, ExtMeta, FileKind, FileSpec, PermissionChanges};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS};

#[derive(Default)]
pub(super) struct Permissions(Mutex<State>);

#[derive(Default)]
struct State {
    off: Vec<String>,
    logged_off: Option<(Vec<ExtMeta>, Vec<String>)>,
    read_error: Option<String>,
}

impl State {
    fn read(&mut self) -> Grants {
        match Grants::read(&storage::data_dir().join(FILE_NAME)) {
            Ok(grants) => {
                self.read_error = None;
                grants
            }
            Err(reason) => {
                if self.read_error.as_ref() != Some(&reason) {
                    storage::log(&format!("ext: could not read {FILE_NAME}: {reason}"));
                    self.read_error = Some(reason);
                }
                Grants::default()
            }
        }
    }
}

impl Permissions {
    pub fn grants(&self) -> Grants {
        self.0.lock().unwrap().read()
    }

    pub fn set_off(&self, names: &[String]) {
        let mut state = self.0.lock().unwrap();
        state.off = names.to_vec();
        state.off.sort_unstable();
        state.off.dedup();
    }

    pub fn enabled(&self, name: &str) -> bool {
        !self.0.lock().unwrap().off.iter().any(|off| off == name)
    }

    pub fn log_off(&self, list: Vec<ExtMeta>) {
        let mut state = self.0.lock().unwrap();
        let snapshot = (list, state.off.clone());
        if state.logged_off.as_ref() == Some(&snapshot) {
            return;
        }
        for meta in &snapshot.0 {
            if snapshot.1.contains(&meta.name) {
                storage::log(&format!("ext: off {}", meta.name));
            }
        }
        state.logged_off = Some(snapshot);
    }

    pub fn access(&self, meta: &ExtMeta, path: &Path, source: &str) -> Access {
        let mut state = self.0.lock().unwrap();
        if state.off.contains(&meta.name) {
            return Access::Off;
        }
        if !requires_permission(meta, path, source) {
            return Access::Allowed;
        }
        let grants = state.read();
        permission_access(meta, &grants)
    }

    pub fn allow(&self, meta: &ExtMeta) -> Result<(), String> {
        let mut state = self.0.lock().unwrap();
        let mut grants = state.read();
        let mut required = meta.permission_requirements();
        // パスが未選択の場所は, Enterだけで許可したことにしない.
        let previous = grants.get(&meta.name);
        required.files.retain(|name, path| path.is_some()
            || previous.and_then(|grant| grant.file_path(name, None)).is_some());
        if grants.allows(&meta.name, &required) {
            return Ok(());
        }
        let uses = if required.uses.is_empty() { "-".into() } else { required.uses.join(",") };
        grants.allow(&meta.name, required, today());
        save_grants(&grants)?;
        let files = if meta.files.is_empty() { String::new() } else { format!(" files={}", meta.files.len()) };
        storage::log(&format!("ext: allowed {} net={} clipboard={} uses={uses} run={}{files}", meta.name, meta.net.len(),
            if meta.clipboard { "yes" } else { "no" }, meta.run.len()));
        Ok(())
    }

    pub fn choose_file(&self, meta: &ExtMeta, spec: &FileSpec, path: PathBuf) -> Result<(), String> {
        let _state = self.0.lock().unwrap();
        let mut grants = Grants::read(&storage::data_dir().join(FILE_NAME))?;
        let path = path.to_str().ok_or("The selected path contains unsupported characters.")?;
        if !grants.choose_file(&meta.name, &spec.name, spec.path.as_deref(), path.into(), today()) {
            return Err("The selected path must be absolute.".into());
        }
        save_grants(&grants)?;
        storage::log(&format!("ext: files {} chose {} {path}", meta.name, spec.name));
        Ok(())
    }

    pub fn revoke(&self, name: &str) -> Result<(), String> {
        let _state = self.0.lock().unwrap();
        let mut grants = Grants::read(&storage::data_dir().join(FILE_NAME))?;
        if grants.revoke(name) {
            let bytes = grants.to_json().map_err(|err| err.to_string())?;
            storage::write_atomic(FILE_NAME, &bytes).map_err(|err| err.to_string())?;
            storage::log(&format!("ext: revoked {name}"));
        }
        Ok(())
    }
}

fn today() -> String {
    let now = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay)
}

fn save_grants(grants: &Grants) -> Result<(), String> {
    let bytes = grants.to_json().map_err(|err| err.to_string())?;
    storage::write_atomic(FILE_NAME, &bytes).map_err(|err| err.to_string())
}

fn choose_title(spec: &FileSpec) -> String {
    match spec.kind {
        FileKind::File => format!("Choose the file for {}", spec.label),
        FileKind::Folder => format!("Choose the folder for {}", spec.label),
    }
}

pub(super) fn choose_file(owner: HWND, meta: &ExtMeta, spec: &FileSpec, translate: bool) -> Result<Option<PathBuf>, String> {
    let localize = |text: &str| if translate { tr(text) } else { text.into() };
    let choose = || unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let title = localize(&format!("{} ({})", choose_title(spec), meta.title));
        dialog.SetTitle(WStr::new(&title).pcwstr())?;
        let options = if spec.kind == FileKind::Folder {
            FOS_PICKFOLDERS
        } else {
            let text = WStr::new(&localize("CSV, TSV, text (*.csv;*.tsv;*.txt)"));
            let all = WStr::new(&localize("All files (*.*)"));
            dialog.SetFileTypes(&[
                COMDLG_FILTERSPEC { pszName: text.pcwstr(), pszSpec: w!("*.csv;*.tsv;*.txt") },
                COMDLG_FILTERSPEC { pszName: all.pcwstr(), pszSpec: w!("*.*") },
            ])?;
            FOS_FILEMUSTEXIST
        };
        dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM | options)?;
        file_dialog_result(&dialog, owner)
    };
    let result = choose().map_err(|err| err.to_string())?;
    if result.is_none() {
        storage::log(&format!("ext: files {} canceled {}", meta.name, spec.name));
    }
    Ok(result)
}

pub(super) fn permission_preview_lines(meta: &ExtMeta, changes: &PermissionChanges, grants: &Grants) -> Vec<PermissionLine> {
    let mut lines = permission_lines(meta, changes);
    let Some(grant) = grants.get(&meta.name) else { return lines };
    for line in &mut lines {
        let spec = line.file.as_ref().and_then(|name| meta.files.iter().find(|spec| &spec.name == name));
        if let Some(path) = spec.and_then(|spec| grant.file_path(&spec.name, spec.path.as_deref())) {
            line.code = path.into();
            line.suffix.clear();
        }
    }
    lines
}

pub(super) fn choose_row(meta: &ExtMeta, spec: &FileSpec) -> Row {
    let title = &meta.title;
    let sub = match spec.kind {
        FileKind::File => format!("{title} reads this file. Choosing it allows {title} to read it."),
        FileKind::Folder => format!("{title} reads this folder. Choosing it allows {title} to read it."),
    };
    file_row(spec, choose_title(spec), sub, false)
}

pub(super) fn file_row(spec: &FileSpec, name: String, sub: String, warn: bool) -> Row {
    let kind = if spec.kind == FileKind::Folder { Kind::Folder } else { Kind::File };
    Row {
        name, sub, icon: Icon::Kind(kind), tag: "".into(), action: Action::Copy(String::new()),
        kind: None, learn_key: None, warn, positions: vec![], sub_bold: vec![],
        sub_full_path: None, score: 0, parts: Default::default(),
    }
}

pub(super) fn requires_permission(meta: &ExtMeta, path: &Path, source: &str) -> bool {
    meta.declares_permissions() && !ext::is_bundled(path, source)
}

pub(super) fn permission_access(meta: &ExtMeta, grants: &Grants) -> Access {
    meta.permission_access(grants)
}

pub(super) struct Prompt {
    pub meta: ExtMeta,
    pub path: String,
    pub lines: Vec<PermissionLine>,
}

impl Prompt {
    pub fn new(meta: ExtMeta, changes: &PermissionChanges, permissions: &Permissions) -> (Self, Row) {
        let file = format!("{}.js", meta.name);
        let name = if changes.first {
            format!("Allow {}?", meta.title)
        } else if changes.new_clipboard {
            format!("{file} wants to read the clipboard")
        } else if !changes.new_net.is_empty() {
            format!("{file} wants to send to a new place")
        } else {
            format!("{file} wants new permissions")
        };
        let other_permissions = meta.clipboard || !meta.net.is_empty() || !meta.run.is_empty() || meta.permission_uses().next().is_some();
        let sub = if changes.first && !other_permissions && !meta.files.is_empty() {
            "Press Enter to allow. Nothing is read until you do."
        } else if changes.first {
            "Press Enter to allow. Nothing is sent until you do."
        } else {
            "Press Enter to allow the new permission."
        };
        let lines = if meta.files.is_empty() {
            permission_lines(&meta, changes)
        } else {
            permission_preview_lines(&meta, changes, &permissions.grants())
        };
        let path = format!(r"{}\{file}", ext::user_dir_display());
        let row = Row {
            name, sub: sub.into(), icon: Icon::Symbol(Sym::Extension), tag: "".into(),
            action: Action::Copy(String::new()), kind: None, learn_key: None, warn: false,
            positions: vec![], sub_bold: vec![], sub_full_path: None, score: 0, parts: Default::default(),
        };
        (Self { meta, path, lines }, row)
    }
}
