//! 拡張の行と操作を表示するときの決まり.

use crate::{ExtMeta, ExtRow, SettingValues, missing_setting};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionStatus {
    Ok,
    NeedsSetup,
    NotAllowed,
    Error,
    Off,
}

impl ExtensionStatus {
    pub fn for_settings(meta: Option<&ExtMeta>, enabled: bool, needs_permission: bool,
        options: &SettingValues, secrets: &SettingValues) -> Self
    {
        if !enabled {
            return Self::Off;
        }
        let Some(meta) = meta else { return Self::Error };
        if needs_permission {
            Self::NotAllowed
        } else if missing_setting(meta, options, secrets).is_some() {
            Self::NeedsSetup
        } else {
            Self::Ok
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::NeedsSetup => "Needs setup",
            Self::NotAllowed => "Not allowed",
            Self::Error => "Error",
            Self::Off => "Off",
        }
    }
}

pub fn enter_runs_action(row: &ExtRow) -> bool {
    !row.actions.is_empty() && !row.copy_explicit && row.url.is_none() && row.fill.is_none()
}

/// 種類ごとのOpenがあるときはその直後に, なければ先頭に挿す.
pub fn insert_row_actions<T>(menu: &mut Vec<T>, open: Option<usize>, actions: impl IntoIterator<Item = T>) {
    let at = open.map_or(0, |i| i + 1);
    menu.splice(at..at, actions);
}

pub fn action_status(title: &str, result: Result<&str, &str>) -> String {
    match result {
        Ok("") => "Done".into(),
        Ok(message) => message.into(),
        Err(reason) => format!("{title}: {reason}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_actions_follow_open_and_precede_copy_and_user_actions() {
        let mut items = vec!["Open", "Copy URL", "Send with script"];
        insert_row_actions(&mut items, Some(0), ["Complete task", "Dismiss task"]);
        assert_eq!(items, ["Open", "Complete task", "Dismiss task", "Copy URL", "Send with script"]);

        let mut search = vec!["Copy title", "Open in browser"];
        insert_row_actions(&mut search, None, ["Send memo"]);
        assert_eq!(search, ["Send memo", "Copy title", "Open in browser"]);
    }

    #[test]
    fn action_status_handles_empty_success_and_names_the_failing_extension() {
        assert_eq!(action_status("Tasks", Ok("")), "Done");
        assert_eq!(action_status("Tasks", Ok("Completed: My task")), "Completed: My task");
        assert_eq!(action_status("Tasks", Err("boom")), "Tasks: boom");
    }
}
