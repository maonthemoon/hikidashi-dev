//! 行の種類ごとに出す操作.

use crate::config::Config;
use crate::router::RowKind;
use crate::scripts::{normalize_extension, Script};

pub const WSL_HERE: &str = "wsl_here";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindAction {
    pub title: String,
    pub action: KindActionType,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KindActionType {
    Script(usize),
    Url(String),
    Builtin(&'static str),
}

pub fn actions_for(kind: RowKind, ext: Option<&str>, scripts: &[Script], cfg: &Config) -> Vec<KindAction> {
    let mut actions = Vec::new();
    if kind == RowKind::Folder && cfg.actions.builtin.iter().any(|id| id == WSL_HERE) {
        actions.push(KindAction { title: "Open WSL here".into(), action: KindActionType::Builtin(WSL_HERE) });
    }

    let ext = if kind == RowKind::File { ext.map(normalize_extension) } else { None };
    let mut matching: Vec<_> = scripts.iter().enumerate().filter(|(_, script)| {
        script.action_target.as_ref().is_some_and(|target| {
            target.kind == kind && (target.extensions.is_empty() || ext.as_ref().is_some_and(|e| target.extensions.contains(e)))
        })
    }).collect();
    matching.sort_by_cached_key(|(_, script)| crate::pathlike::split_name(&script.path).0.to_lowercase());
    actions.extend(matching.into_iter().map(|(i, script)| KindAction {
        title: script.title.clone(),
        action: KindActionType::Script(i),
    }));
    actions.extend(cfg.kind.get(kind).actions.iter().map(|entry| KindAction {
        title: entry.title.clone(),
        action: KindActionType::Url(entry.url.clone()),
    }));
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_follow_kind_extension_and_source_order() {
        let script = |path, target| Script::from_source(path, &format!("# @hikidashi.for {target}")).unwrap();
        let scripts = [
            script("z.ps1", "folder"), script("a.py", "folder"), script("rf.ps1", "file .S2P"),
            script("read.py", "file"), Script::from_source("other.ps1", "# @hikidashi.keyword other").unwrap(),
        ];
        let cfg = Config::parse("[actions]\nbuiltin = ['wsl_here']\n[[kind.folder.actions]]\ntitle = 'One'\nurl = 'https://example.com/{path}'\n[[kind.folder.actions]]\ntitle = 'Two'\nurl = 'https://example.com/{name}'\n").unwrap();
        let actions = actions_for(RowKind::Folder, Some("s2p"), &scripts, &cfg);
        assert_eq!(actions, [
            KindAction { title: "Open WSL here".into(), action: KindActionType::Builtin(WSL_HERE) },
            KindAction { title: "a".into(), action: KindActionType::Script(1) },
            KindAction { title: "z".into(), action: KindActionType::Script(0) },
            KindAction { title: "One".into(), action: KindActionType::Url("https://example.com/{path}".into()) },
            KindAction { title: "Two".into(), action: KindActionType::Url("https://example.com/{name}".into()) },
        ]);
        let titles = |ext| actions_for(RowKind::File, ext, &scripts, &cfg).into_iter().map(|a| a.title).collect::<Vec<_>>();
        for ext in [".s2p", "S2P", "s2p"] {
            assert_eq!(titles(Some(ext)), ["read", "rf"]);
        }
        assert_eq!(titles(Some("txt")), ["read"]);
        assert_eq!(titles(None), ["read"]);
        assert!(actions_for(RowKind::Folder, None, &[], &Config::default()).is_empty());
    }
}
