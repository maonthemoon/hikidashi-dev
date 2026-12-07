//! 拡張を動かす前の許可と, ランチャーで出す確認.

use super::{ext, storage};
use hikidashi_core::ext_permissions::{Grants, FILE_NAME};
use hikidashi_core::router::{Action, Icon, Row, Sym};
use hikidashi_ext::{Access, ExtMeta, SettingKind};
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
        if grants.allows(&meta.name, &meta.net, meta.clipboard) {
            return Ok(());
        }
        let now = unsafe { GetLocalTime() };
        let date = format!("{:04}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay);
        grants.allow(&meta.name, meta.net.clone(), meta.clipboard, date);
        let bytes = grants.to_json().map_err(|err| err.to_string())?;
        storage::write_atomic(FILE_NAME, &bytes).map_err(|err| err.to_string())?;
        storage::log(&format!("ext: allowed {} net={} clipboard={}", meta.name, meta.net.len(),
            if meta.clipboard { "yes" } else { "no" }));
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
    (!meta.net.is_empty() || meta.clipboard) && !ext::is_bundled(path, source)
}

pub(super) fn permission_access(meta: &ExtMeta, grants: &Grants) -> Access {
    if grants.allows(&meta.name, &meta.net, meta.clipboard) {
        return Access::Allowed;
    }
    let previous = grants.get(&meta.name);
    Access::NeedsPermission {
        first: previous.is_none(),
        new_net: meta.net.iter().filter(|url| previous.is_none_or(|grant| !grant.net.contains(url))).cloned().collect(),
        new_clipboard: meta.clipboard && previous.is_none_or(|grant| !grant.clipboard),
    }
}

pub(super) struct Prompt {
    pub meta: ExtMeta,
    pub path: String,
    pub lines: Vec<Line>,
}

pub(super) struct Line {
    pub text: String,
    pub suffix: String,
    pub new: bool,
}

impl Prompt {
    pub fn new(meta: ExtMeta, first: bool, new_net: &[String], new_clipboard: bool) -> (Self, Row) {
        let file = format!("{}.js", meta.name);
        let name = if first {
            format!("Allow {}?", meta.title)
        } else if new_clipboard {
            format!("{file} wants to read the clipboard")
        } else {
            format!("{file} wants to send to a new place")
        };
        let sub = if first {
            "Press Enter to allow. Nothing is sent until you do."
        } else {
            "Press Enter to allow the new permission."
        };
        let mut lines: Vec<_> = meta.net.iter().map(|url| Line {
            text: format!("Sends what you type to {}", url.split('?').next().unwrap_or(url)),
            suffix: String::new(),
            new: !first && new_net.contains(url),
        }).collect();
        if meta.clipboard {
            lines.push(Line {
                text: "Reads the clipboard".into(), suffix: String::new(), new: !first && new_clipboard,
            });
        }
        if let Some((last, others)) = meta.settings.split_last() {
            let labels: Vec<_> = others.iter().map(|setting| setting.label.as_str()).collect();
            let labels = if labels.is_empty() { last.label.clone() } else { format!("{} and {}", labels.join(", "), last.label) };
            let mut secrets = meta.settings.iter().filter(|setting| setting.kind == SettingKind::Secret);
            let suffix = match (secrets.next(), secrets.next()) {
                (Some(setting), None) => format!(" (the {} is encrypted on this PC)", setting.label),
                (Some(_), Some(_)) => " (the token is encrypted on this PC)".into(),
                _ => String::new(),
            };
            lines.push(Line { text: format!("Asks for {labels}"), suffix, new: false });
        }
        lines.push(Line { text: String::new(), suffix: "Can't read files or run programs.".into(), new: false });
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
