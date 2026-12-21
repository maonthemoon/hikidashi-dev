//! 拡張の行と操作を表示するときの決まり.

use crate::{ExtItem, ExtMeta, ExtRow, FileKind, ItemKind, ItemWord, PermissionChanges, RowIcon, RowStyle, SettingKind, SettingValues, missing_setting};
use hikidashi_core::catalog::Kind;
use hikidashi_core::router::{Action, Icon, Mode, Row, RowKind, RowLookup, RowTag, Sym};
use hikidashi_core::scripts::ListEntry;

pub fn list_entry(row: &ExtItem) -> ListEntry {
    let kind = match row.kind {
        ItemKind::File => RowKind::File,
        ItemKind::Folder => RowKind::Folder,
        ItemKind::App => RowKind::App,
        ItemKind::Url => RowKind::Url,
        ItemKind::Text => RowKind::Text,
    };
    ListEntry { id: row.id.clone(), title: row.title.clone(), subtitle: row.subtitle.clone(),
        words: row.words.iter().map(|word| word.text().to_string()).collect(),
        word_subtitles: row.words.iter().filter_map(|word| match word {
            ItemWord::Text(_) => None,
            ItemWord::WithSubtitle { word, subtitle } => Some((word.clone(), subtitle.clone())),
        }).collect(),
        subtitle_bold: row.style.subtitle_bold.clone(), target: Some((kind, row.value.clone())), ..Default::default() }
}

pub fn apply_style(row: &mut Row, style: &RowStyle) {
    if let Some(icon) = &style.icon {
        row.icon = match icon {
            RowIcon::Calendar => Icon::Calendar,
            RowIcon::Clipboard => Icon::Clip,
            RowIcon::Calc => Icon::Calc,
            RowIcon::Window => Icon::Kind(Kind::Window),
            RowIcon::Add => Icon::Symbol(Sym::Add),
            RowIcon::File(path) => Icon::Path(path.clone()),
        };
    }
    if let Some(tag) = &style.tag {
        row.tag = RowTag::Custom(tag.text.clone());
        row.warn = tag.warn;
    }
}

pub fn apply_list_style(row: &mut Row, style: &RowStyle, processes: bool) {
    apply_style(row, style);
    if processes && matches!(&row.icon, Icon::Path(path) if path.is_empty()) {
        row.icon = Icon::Kind(Kind::Process);
    }
}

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
    !row.style.enter_none && !row.actions.is_empty() && !row.copy_explicit && row.url.is_none() && row.fill.is_none()
}

/// 種類ごとのOpenがあるときはその直後に, なければ先頭に挿す.
pub fn insert_row_actions<T>(menu: &mut Vec<T>, open: Option<usize>, actions: impl IntoIterator<Item = T>) {
    let at = open.map_or(0, |i| i + 1);
    menu.splice(at..at, actions);
}

/// →のメニューの項目の印
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuGlyph {
    Code,
    Kill,
    Calendar,
    Copy,
}

/// 拡張の操作を→のメニューに出す名前と印. 本体のモード(`kill`, `calendar`, `clipboard`)の拡張では,
/// 本体が行を作っていたときと同じ名前と印にし, Enterと同じ貼り付けは出さない. Noneならメニューに出さない.
pub fn menu_action<'a>(extension: &str, index: usize, title: &'a str) -> Option<(&'a str, MenuGlyph)> {
    if extension == "workspace" {
        return (title == "Delete workspace").then_some((title, MenuGlyph::Kill));
    }
    match (Mode::from_extension_name(extension), index, title) {
        (Some(Mode::Kill), 0, "End") => Some(("Kill", MenuGlyph::Kill)),
        (Some(Mode::Clipboard), 0, "Paste") => None,
        (Some(Mode::Clipboard), _, "Copy") => Some((title, MenuGlyph::Copy)),
        (Some(Mode::Clipboard), _, "Delete from history") => Some((title, MenuGlyph::Kill)),
        (Some(Mode::Calendar), _, "Open in Outlook") => Some((title, MenuGlyph::Calendar)),
        _ => Some((title, MenuGlyph::Code)),
    }
}

/// 拡張の行の→のメニューに, 行の文字のコピー(Enterで操作が動く行の題名)と種類ごとの操作を足すか.
/// 予定と履歴のモードは, 本体が行を作っていたときと同じく題名のコピーを出さず, 予定は種類ごとの操作も出さない.
pub fn menu_extras(extension: &str) -> (bool, bool) {
    if extension == "workspace" {
        return (false, false);
    }
    match Mode::from_extension_name(extension) {
        Some(Mode::Calendar) => (false, false),
        Some(Mode::Clipboard) => (false, true),
        _ => (true, true),
    }
}

/// 履歴のモード(同梱の`clipboard`の拡張)の行で, →のメニューの種類ごとの操作に渡す値を,
/// 行の`id`から本体の履歴の項目を引いて取るように行を替える(本体が行を作っていたときと同じく全文).
/// ファイルの項目と, 履歴にもう無いidは値なしにする(種類ごとの操作を出さない). ほかの拡張の行は変えない.
pub fn history_menu_row(extension: &str, id: &str, row: &mut Row, lookup: &dyn RowLookup) {
    if Mode::from_extension_name(extension) != Some(Mode::Clipboard) {
        return;
    }
    match id.parse::<u64>().ok().filter(|&id| lookup.clip_text(id).is_some()) {
        Some(id) => {
            row.action = Action::Clip(id);
            row.kind = Some(RowKind::Text);
        }
        None => row.kind = None,
    }
}

pub fn action_status(title: &str, result: Result<&str, &str>) -> String {
    match result {
        Ok("") => "Done".into(),
        Ok(message) => message.into(),
        Err(reason) => format!("{title}: {reason}"),
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct PermissionLine {
    pub text: String,
    pub code: String,
    pub suffix: String,
    pub new: bool,
    pub file: Option<String>,
}

pub fn permission_lines(meta: &ExtMeta, changes: &PermissionChanges) -> Vec<PermissionLine> {
    let mut lines: Vec<_> = meta.net.iter().map(|url| PermissionLine {
        text: format!("Sends what you type to {}", url.split('?').next().unwrap_or(url)),
        new: !changes.first && changes.new_net.contains(url),
        ..Default::default()
    }).collect();
    if meta.clipboard {
        lines.push(PermissionLine {
            text: "Reads the clipboard".into(), new: !changes.first && changes.new_clipboard,
            ..Default::default()
        });
    }
    lines.extend(service_permission_lines(meta, Some(changes)));
    lines.extend(meta.files.iter().map(|file| {
        let (verb, choose) = match file.kind {
            FileKind::File => ("Reads", "you choose the file next"),
            FileKind::Folder => ("Reads files in", "you choose the folder next"),
        };
        PermissionLine {
            text: format!("{verb} {}: ", file.label),
            code: file.path.clone().unwrap_or_default(),
            suffix: if file.path.is_none() { choose.into() } else { String::new() },
            new: !changes.first && changes.new_files.contains(&file.name),
            file: Some(file.name.clone()),
        }
    }));
    if let Some((last, others)) = meta.settings.split_last() {
        let labels: Vec<_> = others.iter().map(|setting| setting.label.as_str()).collect();
        let labels = if labels.is_empty() { last.label.clone() } else { format!("{} and {}", labels.join(", "), last.label) };
        let mut secrets = meta.settings.iter().filter(|setting| setting.kind == SettingKind::Secret);
        let suffix = match (secrets.next(), secrets.next()) {
            (Some(setting), None) => format!(" (the {} is encrypted on this PC)", setting.label),
            (Some(_), Some(_)) => " (the token is encrypted on this PC)".into(),
            _ => String::new(),
        };
        lines.push(PermissionLine { text: format!("Asks for {labels}"), suffix, ..Default::default() });
    }
    lines.push(permission_limits(meta));
    lines
}

pub fn service_permission_lines(meta: &ExtMeta, changes: Option<&PermissionChanges>) -> Vec<PermissionLine> {
    let changes = changes.filter(|changes| !changes.first);
    let mut lines: Vec<_> = meta.permission_uses().filter_map(|name| {
        let text = match name.as_str() {
            "clipboard-history" => "Reads your clipboard history (text and file paths, not images)",
            "calendar" => "Reads your Outlook calendar",
            "processes" => "Reads the list of running programs",
            "windows" => "Reads the windows that are open (app, title, position), and opens and moves them",
            "kill" => "Can end programs (asks you each time)",
            _ => return None,
        };
        Some(PermissionLine {
            text: text.into(), new: changes.is_some_and(|changes| changes.new_uses.contains(name)),
            ..Default::default()
        })
    }).collect();
    lines.extend(meta.run.iter().map(|run| PermissionLine {
        text: "Runs ".into(),
        code: run.command_template(),
        suffix: if run.typing { " · runs while you type".into() } else { String::new() },
        new: changes.is_some_and(|changes| changes.new_run.contains(&run.grant_key())),
        ..Default::default()
    }));
    if meta.run.iter().any(|run| run.has_placeholder()) {
        lines.push(PermissionLine {
            suffix: "{…} is filled by the extension. Each value is passed as one argument.".into(),
            ..Default::default()
        });
    }
    lines
}

pub fn permission_limits(meta: &ExtMeta) -> PermissionLine {
    let reads_clipboard = meta.clipboard || meta.uses.iter().any(|name| name == "clipboard-history");
    let files = if meta.files.is_empty() { "files" } else { "other files" };
    let read = if reads_clipboard { format!("read {files}") } else { format!("read {files} or the clipboard") };
    let suffix = match (!meta.files.is_empty() && meta.net.is_empty(), meta.run.is_empty()) {
        (true, true) => format!("Can't send what you type, {read}, or run programs."),
        (true, false) => format!("Can't send what you type or {read}."),
        (false, true) if !reads_clipboard => format!("Can't {read}, or run programs."),
        (false, true) => format!("Can't {read} or run programs."),
        (false, false) => format!("Can't {read}."),
    };
    PermissionLine { suffix, ..Default::default() }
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
