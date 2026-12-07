//! 拡張を動かす前の許可と, ランチャーで出す確認.

use super::{ext, storage};
use hikidashi_core::ext_permissions::{Grants, Requirements, FILE_NAME};
use hikidashi_core::router::{Action, Icon, Row, Sym};
use hikidashi_ext::presentation::{permission_lines, PermissionLine};
use hikidashi_ext::{Access, ExtMeta, PermissionChanges, RunSpec};
use std::path::Path;
use std::sync::Mutex;
use windows::Win32::System::SystemInformation::GetLocalTime;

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
        let required = requirements(meta);
        if grants.allows(&meta.name, &required) {
            return Ok(());
        }
        let now = unsafe { GetLocalTime() };
        let date = format!("{:04}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay);
        let uses = if required.uses.is_empty() { "-".into() } else { required.uses.join(",") };
        grants.allow(&meta.name, required, date);
        let bytes = grants.to_json().map_err(|err| err.to_string())?;
        storage::write_atomic(FILE_NAME, &bytes).map_err(|err| err.to_string())?;
        storage::log(&format!("ext: allowed {} net={} clipboard={} uses={uses} run={}", meta.name, meta.net.len(),
            if meta.clipboard { "yes" } else { "no" }, meta.run.len()));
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

pub(super) fn requires_permission(meta: &ExtMeta, path: &Path, source: &str) -> bool {
    meta.declares_permissions() && !ext::is_bundled(path, source)
}

fn requirements(meta: &ExtMeta) -> Requirements<'_> {
    Requirements {
        net: &meta.net, clipboard: meta.clipboard,
        uses: meta.permission_uses().cloned().collect(),
        run: meta.run.iter().map(RunSpec::grant_key).collect(),
    }
}

pub(super) fn permission_access(meta: &ExtMeta, grants: &Grants) -> Access {
    let required = requirements(meta);
    if grants.allows(&meta.name, &required) {
        return Access::Allowed;
    }
    let previous = grants.get(&meta.name);
    Access::NeedsPermission(PermissionChanges {
        first: previous.is_none(),
        new_net: meta.net.iter().filter(|url| previous.is_none_or(|grant| !grant.net.contains(url))).cloned().collect(),
        new_clipboard: meta.clipboard && previous.is_none_or(|grant| !grant.clipboard),
        new_uses: required.uses.into_iter().filter(|name| previous.is_none_or(|grant| !grant.uses.contains(name))).collect(),
        new_run: required.run.into_iter().filter(|key| previous.is_none_or(|grant| !grant.run.contains(key))).collect(),
    })
}

pub(super) struct Prompt {
    pub meta: ExtMeta,
    pub path: String,
    pub lines: Vec<PermissionLine>,
}

impl Prompt {
    pub fn new(meta: ExtMeta, changes: &PermissionChanges) -> (Self, Row) {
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
        let sub = if changes.first {
            "Press Enter to allow. Nothing is sent until you do."
        } else {
            "Press Enter to allow the new permission."
        };
        let lines = permission_lines(&meta, changes);
        let dir = storage::data_dir();
        let root = dir.file_name().and_then(|name| name.to_str()).unwrap_or("Hikidashi");
        let path = format!(r"%APPDATA%\{root}\extensions\{file}");
        let row = Row {
            name, sub: sub.into(), icon: Icon::Symbol(Sym::Extension), tag: "".into(),
            action: Action::Copy(String::new()), kind: None, learn_key: None, warn: false,
            positions: vec![], sub_bold: vec![], sub_full_path: None, score: 0, parts: Default::default(),
        };
        (Self { meta, path, lines }, row)
    }
}
