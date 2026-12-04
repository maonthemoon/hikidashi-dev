//! 行の種類ごとに出す操作.

use crate::config::Config;
use crate::router::RowKind;
use crate::scripts::{normalize_extension, RunOutcome, Script};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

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

pub fn notification_title(title: &str, exit: i32, elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    let time = match secs {
        0..=59 => format!("{secs}s"),
        60..=3599 => format!("{}m {}s", secs / 60, secs % 60),
        _ => format!("{}h {}m", secs / 3600, secs / 60 % 60),
    };
    if exit == 0 {
        format!("{title} · Finished in {time}")
    } else {
        format!("{title} · Failed (exit {exit}) after {time}")
    }
}

pub fn notification_body(outcome: &RunOutcome, cwd: &Path) -> (String, Option<PathBuf>) {
    #[derive(serde::Deserialize)]
    struct Payload {
        title: String,
        path: String,
    }
    let last_line = |text: &str| -> String {
        text.lines().rev().map(str::trim).find(|line| !line.is_empty()).unwrap_or("").to_string()
    };
    let mut line = if outcome.exit_code == Some(0) { String::new() } else { last_line(&outcome.stderr) };
    if line.is_empty() {
        line = last_line(&outcome.stdout);
    }
    if line.is_empty() {
        return (line, None);
    }
    if let Ok(payload) = serde_json::from_str::<Payload>(&line) {
        let path = (!payload.path.is_empty()).then(|| cwd.join(payload.path));
        return (payload.title, path);
    }
    let path = cwd.join(&line);
    let target = (path.is_file() || path.is_dir()).then_some(path);
    (line, target)
}

pub fn working_dir<'a>(value: &'a Path, home: &'a Path) -> &'a Path {
    if value.is_dir() {
        value
    } else if value.is_file() {
        value.parent().filter(|path| !path.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."))
    } else {
        home
    }
}

pub fn excess_run_logs(mut logs: Vec<(PathBuf, SystemTime)>) -> Vec<PathBuf> {
    logs.retain(|(path, _)| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("log")));
    logs.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
    logs.into_iter().skip(20).map(|(path, _)| path).collect()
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

    #[test]
    fn action_notification_titles_use_two_largest_units() {
        let title = |exit, secs| notification_title("Export", exit, Duration::from_secs(secs));
        assert_eq!(title(0, 14), "Export · Finished in 14s");
        assert_eq!(title(0, 134), "Export · Finished in 2m 14s");
        assert_eq!(title(0, 3800), "Export · Finished in 1h 3m");
        assert_eq!(title(1, 18), "Export · Failed (exit 1) after 18s");
    }

    #[test]
    fn action_notification_reads_last_output_line_and_payload() {
        let cwd = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut o = RunOutcome {
            exit_code: Some(0),
            stdout: "one\n{\"title\":\"Saved\",\"path\":\"Cargo.toml\"}\n \n".into(),
            stderr: "warning".into(),
            ..Default::default()
        };
        assert_eq!(notification_body(&o, cwd), ("Saved".into(), Some(cwd.join("Cargo.toml"))));
        o.exit_code = Some(1);
        o.stderr = "other error\n last error \r\n\n".into();
        assert_eq!(notification_body(&o, cwd), ("last error".into(), None));
        o.stderr = " \n".into();
        for (line, path) in [("Cargo.toml", Some(cwd.join("Cargo.toml"))), ("src", Some(cwd.join("src"))), ("missing/path", None)] {
            o.stdout = format!("ignored\n{line}\n");
            assert_eq!(notification_body(&o, cwd), (line.into(), path));
        }
        o.stdout.clear();
        assert_eq!(notification_body(&o, cwd), (String::new(), None));
    }

    #[test]
    fn action_working_dir_uses_directory_file_parent_or_home() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"));
        let home = base.join("src");
        assert_eq!(working_dir(base, &home), base);
        assert_eq!(working_dir(&base.join("Cargo.toml"), &home), base);
        assert_eq!(working_dir(Path::new("https://example.com"), &home), home);
        assert_eq!(working_dir(&base.join("missing/path"), &home), home);
    }

    #[test]
    fn action_run_log_cleanup_selects_only_logs_older_than_latest_twenty() {
        let log = |i| PathBuf::from(format!("run-{i:02}.log"));
        let time = |i| SystemTime::UNIX_EPOCH + Duration::from_secs(i);
        let mut logs: Vec<_> = (1..=22).rev().map(|i| (log(i), time(i / 2))).collect();
        logs.rotate_left(4);
        logs.push((PathBuf::from("keep.txt"), time(999)));
        assert_eq!(excess_run_logs(logs), [log(2), log(1)]);
        assert!(excess_run_logs(vec![(log(1), time(1))]).is_empty());
    }
}
