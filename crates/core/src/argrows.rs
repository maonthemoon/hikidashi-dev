//! 種類や一覧で選ぶ引数の候補と, 入力した字に対応する選択値.

use crate::files::FileTable;
use crate::pathlike::{split_name, to_wsl};
use crate::router::{notice_row, Action, Icon, Row, RowKind, Sym, VISIBLE_ROWS};
use crate::scripts::ArgumentPlace;
use std::collections::HashSet;

#[derive(Clone)]
pub struct RowFilter {
    pub kind: RowKind,
    place: Option<ArgumentPlace>,
    extensions: Vec<String>,
}

impl RowFilter {
    pub fn new(kind: RowKind, place: Option<ArgumentPlace>, extensions: Vec<String>) -> Self {
        let place = place.map(|place| match place {
            ArgumentPlace::Windows(path) => ArgumentPlace::Windows(windows_key(&path)),
            ArgumentPlace::Wsl(path) => ArgumentPlace::Wsl(path.trim_end_matches('/').to_owned()),
        });
        let extensions = extensions.into_iter().map(|extension| format!(".{extension}")).collect();
        Self { kind, place, extensions }
    }

    pub fn value(&self, path: &str) -> Option<String> {
        match &self.place {
            Some(ArgumentPlace::Wsl(_)) => to_wsl(path),
            _ => Some(path.to_owned()),
        }
    }

    pub fn allows(&self, kind: RowKind, value: &str) -> bool {
        self.kind == kind
            && self.allows_name(split_name(value).0)
            && match &self.place {
                Some(ArgumentPlace::Windows(place)) => descendant(&windows_key(value), place).is_some(),
                Some(ArgumentPlace::Wsl(place)) => descendant(value, place).is_some(),
                None => true,
            }
    }

    pub(crate) fn allows_name(&self, name: &str) -> bool {
        if self.extensions.is_empty() {
            return true;
        }
        let lower = name.to_lowercase();
        self.extensions.iter().any(|extension| lower.ends_with(extension))
    }

    pub(crate) fn file_matches(&self, table: &FileTable, id: u32, direct: bool) -> bool {
        if self.kind != RowKind::for_path(table.is_dir(id)) || !self.allows_name(table.name(id)) {
            return false;
        }
        let Some(place) = &self.place else { return !direct };
        let path = table.path(id);
        let (path, place) = match place {
            ArgumentPlace::Windows(place) => (windows_key(&path), place),
            ArgumentPlace::Wsl(place) => {
                let Some(path) = to_wsl(&path) else { return false };
                (path, place)
            }
        };
        descendant(&path, place).is_some_and(|tail| !direct || !tail.contains('/'))
    }
}

pub fn windows_key(path: &str) -> String {
    path.trim_end_matches(['/', '\\']).replace('\\', "/").to_lowercase()
}

fn descendant<'a>(path: &'a str, root: &str) -> Option<&'a str> {
    path.strip_prefix(root)?.strip_prefix('/').filter(|tail| !tail.is_empty())
}

pub fn windows_contains(root: &str, path: &str) -> bool {
    let root = windows_key(root);
    let path = windows_key(path);
    path == root || descendant(&path, &root).is_some()
}

pub fn row_value(row: &Row) -> &str {
    match &row.action {
        Action::Copy(value) => value,
        _ => unreachable!("Argument rows carry their value as text"),
    }
}

pub fn recent_row(mut row: Row) -> Row {
    row.tag = "recent".into();
    row.icon = Icon::Symbol(Sym::History);
    row
}

pub fn value_row(kind: RowKind, value: &str) -> Row {
    let (name, sub) = match kind {
        RowKind::File | RowKind::Folder | RowKind::App => split_name(value),
        _ => (value, ""),
    };
    let mut row = notice_row(name, sub);
    row.kind = Some(kind);
    row.action = Action::Copy(value.into());
    row.tag = kind.as_str().into();
    row
}

pub struct Rows {
    pub rows: Vec<Row>,
    pub recent: usize,
}

impl Rows {
    pub fn new(typed: &str, recent: impl IntoIterator<Item = Row>, matches: impl IntoIterator<Item = Row>) -> Self {
        let mut seen = HashSet::new();
        let mut rows = Vec::new();
        for row in recent.into_iter().take(crate::argmemo::MAX_VALUES).chain(matches) {
            let value = row_value(&row);
            let key = if matches!(row.kind, Some(RowKind::File | RowKind::Folder | RowKind::App)) && !value.starts_with('/') {
                windows_key(value)
            } else {
                value.to_owned()
            };
            if seen.insert(key) {
                rows.push(row);
                if rows.len() == VISIBLE_ROWS - 1 {
                    break;
                }
            }
        }
        let recent = rows.iter().take_while(|row| row.tag() == "recent").count();
        let mut row = notice_row(&format!("Use “{typed}”"), "");
        row.tag = "as typed".into();
        row.icon = Icon::Symbol(Sym::Edit);
        row.action = Action::Copy(typed.into());
        rows.push(row);
        Self { rows, recent }
    }

    pub fn choice(&self, index: usize) -> Option<&Row> {
        (index < self.rows.len() - 1).then(|| &self.rows[index])
    }

    pub fn selection_index(&self, value: &Selection) -> Option<usize> {
        if value.picked {
            self.rows[..self.rows.len() - 1].iter().position(|row| row_value(row) == value.value)
        } else {
            Some(self.rows.len() - 1)
        }
    }
}

#[derive(Clone)]
pub struct Selection {
    pub value: String,
    pub picked: bool,
    pub learn_key: Option<String>,
}

#[derive(Default)]
pub struct Selections(Vec<Option<(String, Selection)>>);

impl Selections {
    pub fn get(&self, index: usize, typed: &str) -> Option<&Selection> {
        let (draft, selected) = self.0.get(index)?.as_ref()?;
        (draft == typed).then_some(selected)
    }

    pub fn keep(&mut self, index: usize, typed: &str, selection: Option<Selection>) {
        if index >= self.0.len() {
            self.0.resize_with(index + 1, || None);
        }
        self.0[index] = selection.map(|value| (typed.to_owned(), value));
    }

    pub fn edit(&mut self, index: usize, typed: &str) {
        if self.get(index, typed).is_none() {
            if let Some(selection) = self.0.get_mut(index) {
                *selection = None;
            }
        }
    }

    pub fn truncate(&mut self, len: usize) {
        self.0.truncate(len);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::FileQuery;
    use crate::learn::Learn;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn filters_kind_place_and_extension_before_taking_the_first_hit() {
        let mut table = FileTable::new('\\');
        let root = table.push(None, r"C:\Work", true, 0);
        let inside = table.push(Some(root), "Reports", true, 0);
        let outside = table.push(Some(root), "Reports2", true, 0);
        table.push(Some(outside), "a.csv", false, 0);
        table.push(Some(inside), "a.txt", false, 0);
        table.push(Some(inside), "a.csv", true, 0);
        table.push(Some(inside), "a_2025-12.CSV", false, 0);
        let filter = RowFilter::new(RowKind::File, Some(ArgumentPlace::Windows("c:/work/REPORTS/".into())), vec!["csv".into()]);
        let cancel = AtomicBool::new(false);
        let learn = Learn::default();
        for query in ["a", "a_*-12.csv", "ext:csv & !missing | ext:txt"] {
            let prepared = FileQuery::parse(query).prepare_argument(Default::default(), 0);
            let hits = table.search_argument(&prepared, 1, &cancel, &learn.for_query(query, 0), &filter);
            assert_eq!(hits.iter().map(|h| table.name(h.id)).collect::<Vec<_>>(), ["a_2025-12.CSV"], "{query}");
        }
    }

    #[test]
    fn two_words_can_match_the_name_and_its_parent_in_a_wsl_index() {
        let table = crate::files::table_from_wsl_list(
            r"\\wsl.localhost\Ubuntu\home\me",
            "d project\nd project/notes\nd project/notes/deep\nd project/Notes/deep\nd project-old/notes/deep\n",
        );
        let filter = RowFilter::new(RowKind::Folder, Some(ArgumentPlace::Wsl("/home/me/project/notes".into())), vec![]);
        let query = "notes dee";
        let prepared = FileQuery::parse(query).prepare_argument(Default::default(), 0);
        let hits = table.search_argument(&prepared, 7, &AtomicBool::new(false), &Learn::default().for_query(query, 0), &filter);
        let paths: Vec<_> = hits.iter().filter_map(|h| filter.value(&table.path(h.id))).collect();
        assert_eq!(paths, ["/home/me/project/notes/deep"]);
    }

    #[test]
    fn empty_input_puts_recent_values_before_sorted_immediate_children() {
        let mut table = FileTable::new('\\');
        let root = table.push(None, r"C:\Work", true, 0);
        let place = table.push(Some(root), "Reports", true, 0);
        let child = table.push(Some(place), "Zebra", true, 0);
        table.push(Some(child), "Archive", true, 0);
        table.push(Some(place), "apple", true, 0);
        table.push(Some(place), "notes.txt", false, 0);
        let filter = RowFilter::new(RowKind::Folder, Some(ArgumentPlace::Windows(r"C:\Work\Reports".into())), vec![]);
        let hits = table.argument_children(7, &AtomicBool::new(false), &filter);
        let children = hits.iter().map(|hit| value_row(RowKind::Folder, &table.path(hit.id)));
        let recent = [recent_row(value_row(RowKind::Folder, r"C:\Work\Reports\ZEBRA"))];
        let rows = Rows::new("", recent, children);
        assert_eq!(rows.recent, 1);
        assert_eq!(rows.rows.iter().map(row_value).collect::<Vec<_>>(), [r"C:\Work\Reports\ZEBRA", r"C:\Work\Reports\apple", ""]);
    }

    #[test]
    fn typed_value_is_last_and_selectable_with_or_without_matches() {
        let matches = (0..12).map(|n| value_row(RowKind::File, &format!(r"C:\Work\file{n}.txt")));
        let rows = Rows::new("orig", [], matches);
        assert_eq!(rows.rows.len(), 8);
        assert_eq!(row_value(rows.choice(0).unwrap()), r"C:\Work\file0.txt");
        assert!(rows.choice(7).is_none());
        assert_eq!(row_value(&rows.rows[7]), "orig");
        let no_matches = Rows::new("absent", [], []);
        assert!(no_matches.choice(0).is_none());
        assert_eq!(row_value(&no_matches.rows[0]), "absent");
    }

    #[test]
    fn selections_survive_other_fields_but_are_forgotten_after_editing() {
        let mut selections = Selections::default();
        selections.keep(0, "short", Some(Selection { value: r"C:\Work\Shortcut".into(), picked: true, learn_key: None }));
        selections.edit(0, "short");
        selections.edit(1, "another value");
        assert_eq!(selections.get(0, "short").unwrap().value, r"C:\Work\Shortcut");
        selections.edit(0, "shorter");
        selections.edit(0, "short");
        assert!(selections.get(0, "short").is_none());
    }

    #[test]
    fn missing_restored_row_falls_back_to_first_row_without_a_stale_value() {
        let rows = Rows::new("typed", [], [value_row(RowKind::Text, "remaining")]);
        let selection = Selection { value: "deleted".into(), picked: true, learn_key: None };
        assert_eq!(rows.selection_index(&selection), None);
        assert_eq!(row_value(rows.choice(0).unwrap()), "remaining");
    }
}
