//! killの対象のプロセスとExplorerの扱い. 一覧の行は同梱の拡張`kill.js`が作る.

use std::borrow::Cow;
use std::collections::HashSet;

pub const EXPLORER_EXE: &str = "explorer.exe";

/// 同じセッションに属することを確認できたExplorerだけを選ぶ.
pub fn explorer_pids_in_session(
    entries: &[(u32, String)],
    own_session: u32,
    mut session_of: impl FnMut(u32) -> Option<u32>,
) -> Vec<u32> {
    entries.iter()
        .filter(|(pid, exe)| exe.eq_ignore_ascii_case(EXPLORER_EXE) && session_of(*pid) == Some(own_session))
        .map(|(pid, _)| *pid)
        .collect()
}

/// 終了を要求したプロセスのタスクバーが残っていても, 復帰とみなさない.
pub fn explorer_taskbar_returned(taskbar_pid: Option<u32>, original_taskbar_pid: Option<u32>, restart_pids: &[u32]) -> bool {
    taskbar_pid.is_some_and(|pid| Some(pid) != original_taskbar_pid && !restart_pids.contains(&pid))
}

/// 復帰の待機後, タスクバーの窓がなく元のプロセスも残っていないときだけ起動する.
pub fn explorer_can_start(taskbar_present: bool, original_taskbar_exited: bool) -> bool {
    !taskbar_present && original_taskbar_exited
}

pub struct ExplorerFolder {
    pub pid: u32,
    pub title: String,
    pub hung: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExplorerAction {
    Close,
    Kill,
    Restart,
}

impl ExplorerAction {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Close => "close",
            Self::Kill => "kill",
            Self::Restart => "restart",
        }
    }
}

pub fn explorer_action(folders: &[ExplorerFolder], taskbar_pid: Option<u32>, taskbar_hung: bool) -> Option<ExplorerAction> {
    if taskbar_hung {
        return Some(ExplorerAction::Restart);
    }
    if folders.is_empty() {
        return None;
    }
    let mut hung = folders.iter().filter(|f| f.hung).peekable();
    Some(if hung.peek().is_none() {
        ExplorerAction::Close
    } else if taskbar_pid.is_none() || hung.any(|f| Some(f.pid) == taskbar_pid) {
        ExplorerAction::Restart
    } else {
        ExplorerAction::Kill
    })
}

/// フォルダーの窓を持つプロセスから, タスクバーを除いたPIDの一覧を作る.
pub fn explorer_folder_pids(pids: impl IntoIterator<Item = u32>, taskbar_pid: u32) -> Vec<u32> {
    let mut pids: Vec<_> = pids.into_iter().filter(|&pid| pid != taskbar_pid).collect();
    pids.sort_unstable();
    pids.dedup();
    pids
}

// Windowsの中心のプロセスは出さない(終了するとWindowsが止まる).
const SYSTEM: &[&str] = &[
    "system", "registry", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "svchost.exe", "fontdrvhost.exe", "dwm.exe",
    "memory compression", "secure system", "lsaiso.exe", "sihost.exe", "ctfmon.exe", EXPLORER_EXE, "conhost.exe", "msmpeng.exe", "audiodg.exe",
];

/// 通常のkill一覧に出せるプロセスか. Explorerは専用の行で扱う.
pub fn listed_process(pid: u32, exe: &str, own: u32) -> bool {
    pid > 4 && pid != own && !SYSTEM.iter().any(|name| exe.eq_ignore_ascii_case(name))
}

/// 一覧に載っているPIDだけを, 依頼された順に1回ずつ確認する.
pub fn filter_requested_pids(requested: &[u32], listed: impl IntoIterator<Item = u32>) -> Result<Vec<u32>, &'static str> {
    let mut listed: HashSet<_> = listed.into_iter().collect();
    let pids: Vec<_> = requested.iter().copied().filter(|pid| listed.remove(pid)).collect();
    if pids.is_empty() { Err("No programs to end.") } else { Ok(pids) }
}

/// 始まりを確認できた, 同じプロセスだけを残す.
pub fn unchanged_targets<'a>(
    targets: impl IntoIterator<Item = (u32, &'a str, Option<u64>)>,
    mut current: impl FnMut(u32) -> Option<(&'a str, Option<u64>)>,
) -> (Result<Vec<u32>, &'static str>, usize) {
    let mut unchanged = Vec::new();
    let mut changed = 0;
    for (pid, exe, started_at) in targets {
        if started_at.is_some() && current(pid).is_some_and(|(name, start)| {
            exe.eq_ignore_ascii_case(name) && started_at == start
        }) {
            unchanged.push(pid);
        } else {
            changed += 1;
        }
    }
    (if unchanged.is_empty() { Err("No programs to end.") } else { Ok(unchanged) }, changed)
}

pub fn confirmation_for_targets(count: usize, has_window: bool, explorer_only: bool) -> Option<Cow<'static, str>> {
    (!explorer_only && (count > 1 || count == 1 && !has_window)).then(|| end_confirmation(count))
}

pub fn end_confirmation(count: usize) -> Cow<'static, str> {
    if count == 1 {
        "Press Enter again to end it".into()
    } else {
        format!("Press Enter again to end {count} processes").into()
    }
}

/// 実行ファイルの説明. パスがないか, 説明が空なら None.
pub fn description(path: &str, describe: impl FnOnce(&str) -> Option<String>) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    describe(path).filter(|s| !s.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn folder(pid: u32, title: &str, hung: bool) -> ExplorerFolder {
        ExplorerFolder { pid, title: title.into(), hung }
    }

    #[test]
    fn explorer_targets_only_processes_in_its_own_session() {
        let entries = [
            (10, "explorer.exe".into()),
            (11, "explorer.exe".into()),
            (12, "explorer.exe".into()),
            (13, "other.exe".into()),
            (14, "EXPLORER.EXE".into()),
        ];
        let sessions = HashMap::from([(10, 1), (11, 2), (13, 1), (14, 1)]);
        assert_eq!(explorer_pids_in_session(&entries, 1, |pid| sessions.get(&pid).copied()), [10, 14]);
    }

    #[test]
    fn explorer_recovery_requires_a_taskbar_owned_by_a_new_process() {
        let restart_pids = [11];
        for taskbar_pid in [None, Some(10), Some(11)] {
            assert!(!explorer_taskbar_returned(taskbar_pid, Some(10), &restart_pids));
        }
        assert!(explorer_taskbar_returned(Some(12), Some(10), &restart_pids));
    }

    #[test]
    fn explorer_recovery_starts_only_when_the_original_taskbar_is_gone() {
        assert!(explorer_can_start(false, true));
        assert!(!explorer_can_start(false, false));
        assert!(!explorer_can_start(true, false));
        assert!(!explorer_can_start(true, true));
    }

    #[test]
    fn explorer_closes_responding_folder_windows() {
        let folders = [folder(10, "Documents", false), folder(11, "Pictures", false)];
        assert_eq!(explorer_action(&folders, Some(10), false), Some(ExplorerAction::Close));
        assert_eq!(explorer_action(&folders, None, false), Some(ExplorerAction::Close));
    }

    #[test]
    fn explorer_kills_folder_processes_excluding_taskbar() {
        let folders = [folder(10, "Documents", false), folder(11, "Pictures", true), folder(11, "Downloads", true), folder(12, "Music", false)];
        assert_eq!(explorer_action(&folders, Some(10), false), Some(ExplorerAction::Kill));
        assert_eq!(explorer_folder_pids(folders.iter().map(|f| f.pid), 10), [11, 12]);
    }

    #[test]
    fn explorer_restarts_when_a_hung_folder_shares_the_taskbar_process() {
        let folders = [folder(11, "Pictures", true), folder(10, "Documents", true)];
        assert_eq!(explorer_action(&folders, Some(10), false), Some(ExplorerAction::Restart));
    }

    #[test]
    fn explorer_restarts_with_a_hung_folder_and_unknown_taskbar_pid() {
        assert_eq!(explorer_action(&[folder(11, "Pictures", true)], None, false), Some(ExplorerAction::Restart));
    }

    #[test]
    fn explorer_restarts_when_taskbar_is_hung_even_without_folders() {
        assert_eq!(explorer_action(&[], Some(10), true), Some(ExplorerAction::Restart));
        assert_eq!(explorer_action(&[folder(11, "Pictures", false)], Some(10), true), Some(ExplorerAction::Restart));
    }

    #[test]
    fn explorer_has_no_action_without_folders_or_a_hung_taskbar() {
        for taskbar_pid in [Some(10), None] {
            assert_eq!(explorer_action(&[], taskbar_pid, false), None);
        }
    }

    #[test]
    fn falls_back_to_no_description_when_path_or_description_is_missing() {
        assert_eq!(description(r"C:\EXCEL.EXE", |_| Some("Microsoft Excel".into())).as_deref(), Some("Microsoft Excel"));
        assert_eq!(description(r"C:\EXCEL.EXE", |_| None), None);
        assert_eq!(description(r"C:\Notepad.exe", |_| Some("  ".into())), None);
        assert_eq!(description("", |path| panic!("unexpected path: {path}")), None);
    }

    #[test]
    fn excludes_system_processes_and_own_pid() {
        for (pid, exe, listed) in [
            (4, "other.exe", false),
            (5, "LSASS.EXE", false),
            (6, "Explorer.EXE", false),
            (7, "Hikidashi.exe", false),
            (8, "editor.exe", true),
        ] {
            assert_eq!(listed_process(pid, exe, 7), listed, "{exe}");
        }
    }

    #[test]
    fn extension_kill_confirms_only_distinct_listed_processes() {
        let listed = [12, 17, 22];
        let single = filter_requested_pids(&[8, 17, 17], listed).unwrap();
        assert_eq!(single, [17]);
        assert_eq!(end_confirmation(single.len()), "Press Enter again to end it");
        let multiple = filter_requested_pids(&[22, 8, 12], listed).unwrap();
        assert_eq!(multiple, [22, 12]);
        assert_eq!(end_confirmation(multiple.len()), "Press Enter again to end 2 processes");
        assert_eq!(filter_requested_pids(&[8, 9], listed), Err("No programs to end."));
    }

    #[test]
    fn kill_confirmation_depends_on_count_windows_and_explorer() {
        assert_eq!(confirmation_for_targets(1, true, false), None);
        assert_eq!(confirmation_for_targets(1, false, false).as_deref(), Some("Press Enter again to end it"));
        assert_eq!(confirmation_for_targets(2, true, false).as_deref(), Some("Press Enter again to end 2 processes"));
        assert_eq!(confirmation_for_targets(1, false, true), None);
        assert_eq!(confirmation_for_targets(2, true, true), None);
    }

    #[test]
    fn kill_drops_targets_whose_pid_name_or_start_no_longer_matches() {
        let targets = [
            (10, "Editor.exe", Some(1)),
            (11, "Editor.exe", Some(2)),
            (12, "Editor.exe", Some(3)),
            (13, "Editor.exe", Some(4)),
            (14, "Editor.exe", Some(5)),
            (15, "Editor.exe", None),
        ];
        let current = |pid| match pid {
            10 => Some(("editor.exe", Some(1))),
            11 => Some(("editor.exe", Some(7))),
            12 => Some(("Browser.exe", Some(3))),
            14 | 15 => Some(("editor.exe", None)),
            _ => None,
        };
        assert_eq!(unchanged_targets(targets, current), (Ok(vec![10]), 5));
        assert_eq!(unchanged_targets(targets[1..].iter().copied(), current), (Err("No programs to end."), 5));
    }
}
