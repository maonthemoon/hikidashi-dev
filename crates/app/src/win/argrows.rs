//! スクリプトの引数の候補を索引と一覧から取る.

use super::{indexer, lists, netprobe, searcher, storage, App};
use hikidashi_core::argrows::{self, RowFilter, Rows, Selection};
use hikidashi_core::files::{self, Excludes, FileTable};
use hikidashi_core::pathlike;
use hikidashi_core::router::{self, Action, Row, RowKind};
use hikidashi_core::scripts::{ActionArgument, ArgumentKind, ArgumentPlace};
use hikidashi_core::search::Prepared;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex};
use std::time::Duration;

pub const WM_APP_ARGUMENT_SCAN: u32 = 0x8000 + 47;

#[derive(Default)]
pub(super) struct Scans {
    tables: HashMap<String, Arc<Mutex<Option<Arc<FileTable>>>>>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Scans {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub(super) struct View {
    pub text: String,
    pub rows: Rows,
    pub sel: usize,
    pub status: Option<String>,
    file_search: Option<u64>,
    source: Source,
    recent: Vec<Row>,
    pub restored: Option<Selection>,
    explicit_use: bool,
}

enum Source {
    Catalog { filter: RowFilter, wsl: bool },
    List(String),
    MissingWsl,
}

impl View {
    pub fn selection(&self) -> Selection {
        if let Some(restored) = &self.restored {
            return restored.clone();
        }
        let row = &self.rows.rows[self.sel];
        Selection {
            value: argrows::row_value(row).to_owned(),
            picked: self.rows.choice(self.sel).is_some(),
            learn_key: row.learn_key.clone(),
        }
    }

    fn replace_rows(&mut self, rows: Vec<Row>, log: bool) {
        self.rows = Rows::new(&self.text, self.recent.iter().cloned(), rows);
        let restored = self.restored.as_ref().and_then(|value| self.rows.selection_index(value));
        self.sel = restored.unwrap_or(0);
        if restored.is_none() {
            self.restored = None;
        }
        if log {
            let top = self.rows.choice(0).map_or("", |row| &row.name);
            storage::log(&format!("args: rows \"{}\" {} top \"{top}\"", self.text, self.rows.rows.len() - 1));
        }
    }
}

pub(super) fn uses_rows(argument: &ActionArgument) -> bool {
    match &argument.kind {
        ArgumentKind::Row { .. } => true,
        ArgumentKind::Text { list, .. } => list.is_some(),
    }
}

impl App {
    pub(super) fn build_argument_rows(&mut self, argument: &ActionArgument, text: &str, recent: &[String], restored: Option<Selection>) {
        self.kind_actions.candidates = None;
        self.searcher.cancel();
        let (source, tables, status) = match &argument.kind {
            ArgumentKind::Row { kind, place, extensions } => {
                let wsl = matches!(place, Some(ArgumentPlace::Wsl(_)));
                let (tables, place, status) = self.argument_tables(*kind, place.as_ref(), text);
                let source = if wsl && place.is_none() {
                    Source::MissingWsl
                } else {
                    Source::Catalog { filter: RowFilter::new(*kind, place, extensions.clone()), wsl }
                };
                (source, tables, status)
            }
            ArgumentKind::Text { list: Some(keyword), .. } => {
                (Source::List(keyword.clone()), vec![], None)
            }
            _ => return,
        };
        self.gen += 1;
        let file_search = (!tables.is_empty()).then_some(self.gen);
        let mut view = View {
            text: text.to_owned(),
            rows: Rows::new(text, [], []),
            sel: 0,
            status,
            file_search,
            source,
            recent: Vec::new(),
            restored,
            explicit_use: false,
        };
        self.fill_argument_rows(&mut view, recent, &[], &tables);
        if let Some(gen) = file_search {
            let Source::Catalog { filter, .. } = &view.source else { unreachable!() };
            self.searcher.submit(searcher::Job {
                gen, text: text.trim().to_owned(), argument: Some(filter.clone()), tables,
                learn: self.learn.clone(), user_dict: self.user_dict.current.clone(),
            });
        }
        self.kind_actions.candidates = Some(view);
    }

    fn argument_tables(&mut self, kind: RowKind, place: Option<&ArgumentPlace>, text: &str)
        -> (Vec<Arc<FileTable>>, Option<ArgumentPlace>, Option<String>)
    {
        match place {
            Some(ArgumentPlace::Wsl(path)) => {
                self.shared.request_wsl();
                let tables = self.shared.snapshot_slot(indexer::SLOT_WSL);
                let Some(home) = tables.first().filter(|table| !table.is_empty()).and_then(|table| pathlike::to_wsl(table.name(0))) else {
                    storage::log("args: wsl folders are not available");
                    return (vec![], None, None);
                };
                let path = path.strip_prefix("~/").map_or_else(|| path.clone(), |tail| format!("{}/{tail}", home.trim_end_matches('/')));
                (tables, Some(ArgumentPlace::Wsl(path)), None)
            }
            _ if !matches!(kind, RowKind::File | RowKind::Folder) || (place.is_none() && text.trim().is_empty()) => {
                (vec![], place.cloned(), None)
            }
            _ => {
                let mut tables = self.shared.snapshot_slot(indexer::SLOT_USER);
                let Some(ArgumentPlace::Windows(path)) = place else { return (tables, None, None) };
                let path = std::path::absolute(path).map_or_else(|_| path.clone(), |path| path.to_string_lossy().into_owned());
                if !tables.iter().any(|table| !table.is_empty() && argrows::windows_contains(table.name(0), &path)) {
                    let extra = self.scan_argument_place(&path);
                    let status = extra.is_none().then(|| "Loading folders…".to_string());
                    return (extra.into_iter().collect(), Some(ArgumentPlace::Windows(path)), status);
                }
                tables.retain(|table| !table.is_empty() && (argrows::windows_contains(table.name(0), &path)
                    || argrows::windows_contains(&path, table.name(0))));
                (tables, Some(ArgumentPlace::Windows(path)), None)
            }
        }
    }

    fn scan_argument_place(&mut self, place: &str) -> Option<Arc<FileTable>> {
        let scans = &mut self.kind_actions.scans;
        let key = argrows::windows_key(place);
        if let Some(slot) = scans.tables.get(&key) {
            return slot.lock().unwrap().clone();
        }
        let path = std::path::PathBuf::from(place);
        let excludes = Excludes::new(&self.config.files.exclude);
        let config = self.config.clone();
        let slot = Arc::new(Mutex::new(None));
        let worker = slot.clone();
        let cancel = scans.cancel.clone();
        let hwnd = self.hwnd.0 as isize;
        let spawned = std::thread::Builder::new().name("argument-scan".into()).spawn(move || {
            let mut table = FileTable::new('\\');
            let mut skips = indexer::skip_dirs(&config);
            // Boxのフォルダーには問い合わせない(K114. オフラインで返事が来ず, 候補が出ない)
            skips.extend(indexer::box_skip_dir(&config));
            files::scan_limited(&mut table, &path, &excludes, &skips, &cancel, 3, 5000);
            if !cancel.load(Ordering::Relaxed) {
                *worker.lock().unwrap() = Some(Arc::new(table));
                indexer::post_to(hwnd, WM_APP_ARGUMENT_SCAN);
            }
        });
        if spawned.is_err() {
            return Some(Arc::new(FileTable::new('\\')));
        }
        scans.tables.insert(key, slot);
        None
    }

    fn fill_argument_rows(&self, view: &mut View, recent: &[String], hits: &[(usize, files::FileHit)], tables: &[Arc<FileTable>]) {
        let rows = match &view.source {
            Source::Catalog { filter, wsl } => {
                if view.text.trim().is_empty() && !recent.is_empty() {
                    let listing = self.net_listing();
                    view.recent = recent.iter().filter(|value| !value.is_empty() && filter.allows(filter.kind, value))
                        .filter_map(|value| self.recent_argument_row(&listing, filter.kind, value, *wsl)).collect();
                }
                let prep = Prepared::new(view.text.trim(), self.dicts());
                let mut rows = self.with_ctx(tables, |ctx| router::argument_rows(&view.text, ctx, &prep, hits, filter, *wsl));
                rows.retain_mut(|row| {
                    let value = match row.action {
                        Action::File { table, id } => tables.get(table).map(|table| table.path(id)),
                        _ => router::row_value(row, self),
                    };
                    let Some(value) = value.and_then(|value| filter.value(&value)) else { return false };
                    Self::argument_row_value(row, &value);
                    true
                });
                rows
            }
            Source::MissingWsl => vec![],
            Source::List(keyword) => {
                let lists::ArgumentList::Available { cache, status } = self.argument_list(keyword) else {
                    view.recent.clear();
                    view.status = None;
                    view.replace_rows(vec![], true);
                    return;
                };
                view.status = status;
                let boost = self.learn.for_query(view.text.trim(), super::util::now_secs());
                let listing = self.net_listing();
                let exists = |path: &str| lists::path_exists(&listing, path);
                if view.text.trim().is_empty() {
                    view.recent = recent.iter().filter(|value| !value.is_empty()).filter(|value| {
                        cache.as_ref().and_then(|cache| cache.entries.iter().find(|e| e.kind_value().1 == *value))
                            .is_none_or(|entry| !matches!(entry.kind_value().0, RowKind::File | RowKind::Folder) || exists(value))
                    }).map(|value| {
                        let mut row = argrows::value_row(RowKind::Text, value);
                        if let Some(entry) = cache.as_ref().and_then(|cache| cache.entries.iter().find(|e| e.kind_value().1 == value)) {
                            row.name.clone_from(&entry.title);
                            row.sub.clone_from(&entry.subtitle);
                            row.kind = Some(entry.kind_value().0);
                        }
                        argrows::recent_row(row)
                    }).collect();
                }
                cache.map_or_else(Vec::new, |cache| {
                    let mut rows = cache.rows(&view.text, self.dicts(), &boost, exists);
                    rows.retain_mut(|row| {
                        let Some(value) = router::row_value(row, self) else { return false };
                        row.action = Action::Copy(if value.is_empty() { row.name.clone() } else { value });
                        true
                    });
                    rows
                })
            }
        };
        view.replace_rows(rows, view.file_search.is_none() && view.status.is_none());
    }

    fn argument_row_value(row: &mut Row, value: &str) {
        match row.kind {
            Some(RowKind::File | RowKind::Folder) => {
                let (name, parent) = pathlike::split_name(value);
                if row.name != name {
                    row.name = name.into();
                    row.positions.clear();
                }
                row.sub = parent.into();
                row.sub_bold.clear();
                row.sub_full_path = None;
            }
            Some(RowKind::Url) => row.sub = value.into(),
            _ => {}
        }
        if let Some(kind) = row.kind {
            row.tag = kind.as_str().into();
        }
        row.action = Action::Copy(value.to_owned());
    }

    fn recent_argument_row(&self, listing: &netprobe::Listing, kind: RowKind, value: &str, wsl: bool) -> Option<Row> {
        if matches!(kind, RowKind::File | RowKind::Folder) {
            let unc;
            let path = if wsl {
                unc = pathlike::wsl_to_unc(value, &self.wsl_distro(), None);
                &unc
            } else { value };
            let check = if kind == RowKind::Folder { Path::is_dir } else { Path::is_file };
            if !listing.check_for_listing(path, check).unwrap_or(true) {
                return None;
            }
        }
        let mut row = argrows::value_row(kind, value);
        if matches!(kind, RowKind::App | RowKind::Url) {
            if let Some(item) = self.apps.items.iter().chain(&self.bookmarks.items).chain(&self.commands.items)
                .find(|item| item.target == value)
            {
                row.name.clone_from(&item.name);
                row.sub.clone_from(&item.sub);
            }
            if kind == RowKind::Url { row.sub = value.to_owned(); }
        }
        Some(argrows::recent_row(row))
    }

    pub(super) fn waiting_argument_files(&self, gen: u64) -> bool {
        self.kind_actions.candidates.as_ref().is_some_and(|view| view.file_search == Some(gen))
    }

    pub(super) fn on_argument_files(&mut self, done: searcher::Done) {
        let Some(mut view) = self.kind_actions.candidates.take() else { return };
        view.file_search = None;
        self.fill_argument_rows(&mut view, &[], &done.hits, &done.tables);
        self.kind_actions.candidates = Some(view);
        self.layout();
    }

    pub(super) fn wait_argument_files(&mut self) {
        loop {
            let Some(view) = self.kind_actions.candidates.as_ref() else { return };
            if view.sel == view.rows.rows.len() - 1 && view.explicit_use {
                return;
            }
            let gen = view.file_search;
            let loading = view.status.is_some();
            if gen.is_none() && !loading { return; }
            if let Some(gen) = gen {
            let done = {
                let mut slot = self.searcher.result.lock().unwrap();
                if slot.as_ref().is_some_and(|done| done.gen == gen) { slot.take() } else { None }
            };
            if let Some(done) = done {
                self.on_argument_files(done);
                continue;
            }
            }
            if loading {
                self.refresh_argument_rows(None);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub(super) fn move_argument_row(&mut self, delta: i32) -> bool {
        let Some(view) = self.kind_actions.candidates.as_mut() else { return false };
        view.sel = (view.sel as i32 + delta).rem_euclid(view.rows.rows.len() as i32) as usize;
        view.explicit_use = view.sel == view.rows.rows.len() - 1;
        view.restored = None;
        view.restored = Some(view.selection());
        self.redraw_action_hint();
        true
    }

    pub(super) fn refresh_argument_source(&mut self, message: u32) {
        let Some(view) = &self.kind_actions.candidates else { return };
        let refresh = match &view.source {
            Source::MissingWsl => message == indexer::WM_APP_INDEX && self.wsl_root().is_some(),
            Source::Catalog { .. } => message == WM_APP_ARGUMENT_SCAN && view.status.is_some(),
            Source::List(_) => message == lists::WM_APP_LIST,
        };
        if self.visible() && refresh {
            self.refresh_argument_rows(view.restored.clone());
            self.layout();
        }
    }
}
