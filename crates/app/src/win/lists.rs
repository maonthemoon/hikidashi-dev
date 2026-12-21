//! スクリプトと拡張の一覧を裏で読み, 読み直し中も前の結果を使う.

use super::{clipboard, ext, ext_permission, scripts, storage, util, App, HWND, LPARAM, WPARAM, SearchFiles};
use hikidashi_core::ext_lists::{self, SavedList};
use hikidashi_core::ext_permissions::{Grants, FILE_NAME};
use hikidashi_core::ext_view::{file_status, FileIssue};
use hikidashi_core::router::{Mode, Row};
use hikidashi_core::scripts::{self as cscripts, ListCache, ListEntry, Script, TIMEOUT_SECS};
use hikidashi_ext::{Access, ActionRow, ExtHost, ExtItem, ExtMeta, FileKind, FileSpec, ListOptions, LogRedactions, RowStyle};
use hikidashi_ext::presentation::{apply_list_style, list_entry};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const WM_APP_LIST: u32 = 0x8000 + 42;

static SAVING_LIST: Mutex<()> = Mutex::new(());

#[derive(Clone)]
pub enum Target {
    Script(Script),
    Extension(ExtMeta),
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    Script(String),
    Extension(String),
}

impl Target {
    fn key(&self) -> Key {
        match self {
            Self::Script(s) => Key::Script(s.path.clone()),
            Self::Extension(m) => Key::Extension(m.name.clone()),
        }
    }

    fn keyword(&self) -> &str {
        match self {
            Self::Script(s) => s.keyword.as_deref().unwrap_or_default(),
            Self::Extension(m) => &m.keyword,
        }
    }

    fn title(&self) -> &str {
        match self {
            Self::Script(s) => &s.title,
            Self::Extension(m) => &m.title,
        }
    }

    fn refresh_secs(&self) -> u64 {
        match self {
            Self::Script(s) => s.refresh_secs,
            Self::Extension(m) => m.refresh_secs,
        }
    }

    fn is_process_list(&self) -> bool {
        matches!(self, Self::Extension(meta) if Mode::Kill.extension_name() == Some(meta.name.as_str()))
    }

    fn key_prefix(&self) -> String {
        match self {
            Self::Script(_) => format!("list:{}", self.keyword()),
            Self::Extension(m) => format!("ext:{}", m.name),
        }
    }

    fn saved_list_path(&self) -> Option<PathBuf> {
        let Self::Extension(meta) = self else { return None };
        (!meta.files.is_empty()).then(|| storage::install_dir().join(ext_lists::DIRECTORY).join(format!("{}.json", meta.name)))
    }

    fn load_saved_list(&self) -> Option<CachedList> {
        let saved = SavedList::<Vec<ExtItem>, ListOptions, LogRedactions>::read(&self.saved_list_path()?).ok()??;
        let current = self.current_files()?;
        if !ext_lists::paths_match(&saved.files, &current) { return None; }
        let mut cache = CachedList::from_items(self, saved.items, saved.options, saved.log_redactions);
        cache.files = saved.files;
        cache.read_at = saved.read_at;
        cache.file_read_at = saved.file_read_at;
        Some(cache)
    }

    fn current_files(&self) -> Option<BTreeMap<String, String>> {
        let Self::Extension(meta) = self else { return None };
        let grants = Grants::read(&storage::data_dir().join(FILE_NAME)).ok()?;
        Some(meta.files.iter().filter_map(|spec| {
            grants.get(&meta.name).and_then(|grant| grant.file_path(&spec.name, spec.path.as_deref()))
                .map(|path| (spec.name.clone(), path.to_owned()))
        }).collect())
    }

    fn cache_matches(&self, cache: &CachedList) -> bool {
        match self {
            Self::Extension(meta) if !meta.files.is_empty() => self.current_files()
                .is_some_and(|current| ext_lists::paths_match(&cache.files, &current)),
            _ => true,
        }
    }
}

#[derive(Default)]
struct State {
    cache: Option<Arc<CachedList>>,
    fetched: Option<Instant>,
    running: bool,
    queued: bool,
    reading_on_open: bool,
    error: Option<ListError>,
    file_reads: BTreeMap<String, (String, u64)>,
}

impl State {
    fn last_file_read(&self, name: &str, path: &str) -> Option<u64> {
        self.file_reads.get(name).filter(|(saved_path, _)| saved_path == path).map(|(_, at)| *at)
            .or_else(|| {
                let cache = self.cache.as_ref()?;
                cache.files.get(name).filter(|saved_path| saved_path.as_str() == path)?;
                cache.file_read_at.get(name).copied()
            })
    }
}

#[derive(Clone)]
struct ListError {
    message: String,
    file: Option<(String, FileIssue)>,
}

impl From<String> for ListError {
    fn from(message: String) -> Self { Self { message, file: None } }
}

struct CachedList {
    rows: Arc<ListCache>,
    actions: Vec<ItemAction>,
    options: ListOptions,
    log_redactions: LogRedactions,
    files: std::collections::BTreeMap<String, String>,
    read_at: u64,
    file_read_at: BTreeMap<String, u64>,
}

impl CachedList {
    fn new(target: &Target, rows: Vec<ListEntry>, actions: Vec<ItemAction>, options: ListOptions, log_redactions: LogRedactions) -> Self {
        let rows = if target.is_process_list() {
            ListCache::for_processes(rows)
        } else {
            ListCache::new(rows, &target.key_prefix())
        };
        Self { rows: Arc::new(rows), actions, options, log_redactions, files: BTreeMap::new(), read_at: 0, file_read_at: BTreeMap::new() }
    }

    fn from_items(target: &Target, items: Vec<ExtItem>, options: ListOptions, log_redactions: LogRedactions) -> Self {
        let rows = items.iter().map(list_entry).collect();
        let actions = items.into_iter().map(|item| ItemAction {
            row: ActionRow::from(&item), enter_action: item.enter_runs_action(), style: item.style,
        }).collect();
        Self::new(target, rows, actions, options, log_redactions)
    }
}

struct ItemAction {
    row: ActionRow,
    enter_action: bool,
    style: RowStyle,
}

#[derive(Clone, Default)]
pub struct Lists(Arc<Mutex<HashMap<Key, Arc<Mutex<State>>>>>);

impl Lists {
    fn state(&self, target: &Target) -> Arc<Mutex<State>> {
        self.0.lock().unwrap().entry(target.key()).or_default().clone()
    }

    pub(super) fn load_saved_lists(&self, host: &ExtHost, extensions: &[ExtMeta]) {
        for meta in extensions.iter().filter(|meta| meta.items && !meta.files.is_empty()) {
            if !matches!(host.access(meta), Some(Access::Allowed)) {
                continue;
            }
            let target = Target::Extension(meta.clone());
            if let Some(cache) = target.load_saved_list() {
                self.state(&target).lock().unwrap().cache = Some(Arc::new(cache));
            }
        }
    }

    pub fn retain_scripts(&self, scripts: &[Script]) {
        self.0.lock().unwrap().retain(|key, _| match key {
            Key::Script(path) => scripts.iter().any(|s| s.path == *path),
            Key::Extension(_) => true,
        });
    }

    pub(super) fn invalidate_script(&self, path: &str) {
        self.0.lock().unwrap().remove(&Key::Script(path.into()));
    }

    /// 設定が変わった拡張は, 次に開いたときに新しい設定で一覧を読む.
    pub(super) fn invalidate_extension(&self, name: &str) {
        self.0.lock().unwrap().remove(&Key::Extension(name.into()));
    }

    pub(super) fn read_extension(&self, meta: &ExtMeta, host: Option<Arc<ExtHost>>, hwnd: HWND) {
        if meta.items {
            Request { lists: self.clone(), target: Target::Extension(meta.clone()), host, hwnd: hwnd.0 as isize }.ensure(None);
        }
    }

    pub(super) fn file_statuses(&self, meta: &ExtMeta, grants: &Grants) -> Vec<String> {
        let target = Target::Extension(meta.clone());
        let state = self.state(&target);
        let st = state.lock().unwrap();
        let grant = grants.get(&meta.name);
        let rows = st.cache.as_ref().map_or(0, |cache| cache.rows.entries.len());
        meta.files.iter().map(|spec| {
            let path = grant.and_then(|grant| grant.file_path(&spec.name, spec.path.as_deref()));
            let read = path.and_then(|path| st.last_file_read(&spec.name, path))
                .and_then(util::local_read_time);
            let issue = st.error.as_ref().and_then(|error| error.file.as_ref())
                .filter(|(name, _)| name == &spec.name).map(|(_, issue)| issue);
            file_status(path.is_some(), issue, read.as_ref().map(|time| (time, rows)))
        }).collect()
    }
}

pub struct View {
    pub(super) target: Target,
    query: String,
    displayed: Option<(Arc<CachedList>, Vec<usize>)>,
    file_choice: Option<FileSpec>,
    saved_notice: Option<String>,
}

pub struct Request {
    lists: Lists,
    target: Target,
    host: Option<Arc<ExtHost>>,
    hwnd: isize,
}

impl Request {
    fn ensure(self, reason: Option<&'static str>) {
        if let Target::Extension(meta) = &self.target {
            if !matches!(self.host.as_ref().and_then(|host| host.access(meta)), Some(Access::Allowed)) {
                return;
            }
        }
        let state = self.lists.state(&self.target);
        {
            let mut st = state.lock().unwrap();
            if let Some(reason) = reason {
                if reason != "open" {
                    storage::log(&format!("list: refresh {:?} ({reason})", self.target.keyword()));
                }
            }
            st.reading_on_open |= reason == Some("open")
                && matches!(&self.target, Target::Extension(meta) if !meta.files.is_empty());
            if st.running {
                st.queued |= reason.is_some();
                return;
            }
            if reason.is_none() && st.fetched.is_some_and(|t| t.elapsed().as_secs() < self.target.refresh_secs()) {
                return;
            }
            st.running = true;
        }
        let h = self.hwnd;
        let worker = state.clone();
        let spawned = std::thread::Builder::new().name("list-read".into()).spawn(move || {
            let mut reason = reason;
            loop {
                let (result, log) = self.read(reason.take(), &worker);
                {
                    let mut st = worker.lock().unwrap();
                    if st.cache.as_ref().is_some_and(|cache| !self.target.cache_matches(cache)) {
                        st.cache = None;
                    }
                }
                let missing = result.is_err() && worker.lock().unwrap().cache.is_none();
                let saved = missing.then(|| self.load_saved_list()).flatten();
                let mut st = worker.lock().unwrap();
                st.fetched = Some(Instant::now());
                let mut saved_list_log = None;
                match result {
                    Ok(cache) => {
                        st.cache = Some(Arc::new(cache));
                        st.error = None;
                    }
                    Err(error) => {
                        if st.cache.is_none() {
                            st.cache = saved;
                        }
                        if let (Target::Extension(meta), Some(_), Some(cache)) = (&self.target, &error.file, &st.cache) {
                            saved_list_log = util::local_read_time(cache.read_at).map(|time| {
                                format!("ext: items {} using the saved list from {} ({} rows)",
                                    meta.name, time.log(), cache.rows.entries.len())
                            });
                        }
                        st.error = Some(error);
                    }
                }
                let again = std::mem::take(&mut st.queued);
                if !again { st.reading_on_open = false; }
                st.running = again;
                drop(st);
                unsafe {
                    let _ = PostMessageW(Some(HWND(h as *mut _)), WM_APP_LIST, WPARAM(0), LPARAM(0));
                }
                if let Some(line) = log {
                    storage::log(&line);
                }
                if let Some(line) = saved_list_log {
                    storage::log(&line);
                }
                if !again {
                    break;
                }
            }
        });
        if let Err(error) = spawned {
            let mut st = state.lock().unwrap();
            st.fetched = Some(Instant::now());
            st.running = false;
            st.queued = false;
            st.reading_on_open = false;
            st.error = Some(error.to_string().into());
        }
    }

    pub fn after_action(self) {
        self.ensure(Some("after action"));
    }

    fn load_saved_list(&self) -> Option<Arc<CachedList>> {
        let Target::Extension(meta) = &self.target else { return None };
        if meta.files.is_empty() || !matches!(self.host.as_ref()?.access(meta), Some(Access::Allowed)) {
            return None;
        }
        self.target.load_saved_list().map(Arc::new)
    }

    fn read(&self, reason: Option<&str>, worker: &Arc<Mutex<State>>) -> (Result<CachedList, ListError>, Option<String>) {
        let (result, log) = match &self.target {
            Target::Script(s) => (read_script(s).map(|rows|
                CachedList::new(&self.target, rows, vec![], ListOptions::default(), LogRedactions::default())).map_err(ListError::from), None),
            Target::Extension(m) => {
                let result = self.read_ext(m, worker);
                let log = match &result {
                    Ok((cache, elapsed)) => format!("ext: items {} {} rows in {} ms", m.name, cache.rows.entries.len(), elapsed.as_millis()),
                    Err(error) => format!("ext: items {} failed: {}", m.name, error.message),
                };
                if reason == Some("open") {
                    if let Ok((cache, elapsed)) = &result {
                        storage::log(&format!("ext: items {} read on open {} rows {}ms", m.name, cache.rows.entries.len(), elapsed.as_millis()));
                    }
                }
                (result.map(|(cache, _)| cache), Some(log))
            }
        };
        (result, log)
    }

    fn read_ext(&self, meta: &ExtMeta, worker: &Arc<Mutex<State>>) -> Result<(CachedList, Duration), ListError> {
        let host = self.host.as_ref().ok_or_else(|| "Extension host is unavailable".to_owned())?;
        if !matches!(host.access(meta), Some(Access::Allowed)) {
            return Err("Extension is off or needs permission".to_owned().into());
        }
        let saved_path = self.target.saved_list_path();
        let files = saved_path.as_ref().and_then(|_| self.target.current_files()).unwrap_or_default();
        let clip = if meta.clipboard { clipboard::read_text(HWND(self.hwnd as *mut _)) } else { None };
        let result = host.items(&meta.name, clip).recv().map_err(|e| e.to_string())?;
        ext::log_http(result.http);
        for (number, reason) in result.skipped {
            storage::log(&format!("ext: {} item {number}: {reason}", meta.name));
        }
        for warning in result.warnings {
            storage::log(&format!("ext: {} {warning}", meta.name));
        }
        if saved_path.is_some() && self.target.current_files().as_ref() != Some(&files) {
            return Err("File locations changed while reading".to_owned().into());
        }
        // 一覧を作れなかった場合も, その前に読めた場所の時刻は設定に出す.
        let file_read_at: BTreeMap<_, _> = {
            let mut st = worker.lock().unwrap();
            for (name, at) in result.file_reads {
                if let Some(path) = files.get(&name) {
                    st.file_reads.insert(name, (path.clone(), at));
                }
            }
            files.iter().filter_map(|(name, path)| st.last_file_read(name, path).map(|at| (name.clone(), at))).collect()
        };
        let items = result.rows.map_err(|message| ListError { message, file: result.file_issue })?;
        let read_at = util::now_secs();
        if let Some(path) = saved_path {
            let _saving = SAVING_LIST.lock().unwrap();
            let active = self.lists.0.lock().unwrap().get(&self.target.key()).is_some_and(|active| Arc::ptr_eq(active, worker));
            if active {
                let saved = SavedList {
                    read_at, items: &items, options: &result.options, log_redactions: &result.log_redactions, files: files.clone(),
                    file_read_at: file_read_at.clone(),
                };
                if ext_lists::should_persist(!result.log_redactions.is_empty()) { let _ = saved.write(&path); }
                else { let _ = std::fs::remove_file(path); }
            }
        }
        let mut cache = CachedList::from_items(&self.target, items, result.options, result.log_redactions);
        cache.files = files;
        cache.read_at = read_at;
        cache.file_read_at = file_read_at;
        Ok((cache, result.elapsed))
    }
}

fn read_script(s: &Script) -> Result<Vec<ListEntry>, String> {
    // ワーカーに渡した後に, ファイルや許可が変わっていないかを見る.
    let script = scripts::trusted_list(s)?.ok_or("Script confirmation required")?;
    let o = scripts::run(&script, "");
    let error = if let Some(error) = o.spawn_error {
        error
    } else if o.timed_out {
        format!("Stopped after {TIMEOUT_SECS} seconds")
    } else if o.exit_code.is_some_and(|c| c != 0) {
        let last = cscripts::output_lines(&o.stderr).pop().unwrap_or_default();
        format!("Exit code {}. {}", o.exit_code.unwrap_or(-1), last)
    } else {
        return Ok(cscripts::parse_list(&o.stdout));
    };
    storage::log(&format!("scripts: list {} failed: {error}", s.path));
    Err(error)
}

pub(super) fn path_exists(listing: &super::netprobe::Listing, path: &str) -> bool {
    listing.check_for_listing(path, Path::exists).unwrap_or(true)
}

pub(super) enum ArgumentList {
    Available { cache: Option<Arc<ListCache>>, status: Option<String> },
    NotTrusted,
}

impl App {
    pub(super) fn argument_list(&self, keyword: &str) -> ArgumentList {
        let target = self.scripts.iter().find(|script| script.mode == cscripts::ScriptMode::List
            && script.keyword.as_deref().is_some_and(|key| key.eq_ignore_ascii_case(keyword))
        ).map(|script| Target::Script(script.clone())).or_else(|| {
            let taken = self.ext_taken();
            self.ext.enabled_list().into_iter().find(|meta| {
                meta.items && meta.keyword.eq_ignore_ascii_case(keyword) && !taken.contains(&meta.keyword.to_lowercase())
            }).map(Target::Extension)
        });
        let Some(target) = target else { return ArgumentList::Available { cache: None, status: None } };
        match &target {
            Target::Script(script) => match scripts::trusted_list(script) {
                Ok(Some(_)) => {}
                Ok(None) => return ArgumentList::NotTrusted,
                Err(error) => {
                    storage::log(&format!("scripts: list {} failed: {error}", script.path));
                    return ArgumentList::NotTrusted;
                }
            },
            Target::Extension(meta) => {
                if !matches!(self.ext.access(meta), Some(Access::Allowed)) {
                    return ArgumentList::Available { cache: None, status: None };
                }
                if let Some(setting) = self.ext.missing_setting(meta) {
                    return ArgumentList::Available { cache: None, status: Some(format!("{} is not set", setting.label)) };
                }
            }
        }
        self.list_request(&target).ensure(None);
        let state = self.lists.state(&target);
        let st = state.lock().unwrap();
        let loading = (st.cache.is_none() && (st.running || st.error.is_none())).then(|| "Loading…".into());
        ArgumentList::Available { cache: st.cache.as_ref().map(|cache| cache.rows.clone()), status: loading }
    }

    fn list_request(&self, target: &Target) -> Request {
        Request { lists: self.lists.clone(), target: target.clone(), host: self.ext.host(), hwnd: self.hwnd.0 as isize }
    }

    pub(super) fn open_list(&mut self, target: Target, query: String) -> Vec<Row> {
        self.list_request(&target).ensure(None);
        self.list_view = Some(View { target, query, displayed: None, file_choice: None, saved_notice: None });
        self.list_rows().unwrap_or_default()
    }

    pub(super) fn open_ext_list(&mut self, meta: ExtMeta, query: String, previous: Option<&View>) -> Vec<Row> {
        if !meta.items_refresh_open {
            return self.open_list(Target::Extension(meta), query);
        }
        let already_open = previous.is_some_and(|view| {
            matches!(&view.target, Target::Extension(shown) if shown.name == meta.name && shown.items_refresh_open)
        });
        // ファイルを読む拡張は失敗時に前の一覧を使うため, 読み込み中だけ隠す.
        if !already_open && meta.files.is_empty() {
            self.lists.invalidate_extension(&meta.name);
        }
        let target = Target::Extension(meta);
        if !already_open {
            self.list_request(&target).ensure(Some("open"));
        }
        self.list_view = Some(View { target, query, displayed: None, file_choice: None, saved_notice: None });
        self.list_rows().unwrap_or_default()
    }

    pub(super) fn list_rows(&mut self) -> Option<Vec<Row>> {
        let view = self.list_view.as_ref().filter(|_| !self.script_view)?;
        let state = self.lists.state(&view.target);
        let processes = view.target.is_process_list();
        let (cache, error) = {
            let st = state.lock().unwrap();
            let cache = if st.reading_on_open { None } else { st.cache.clone() };
            (cache.filter(|cache| view.target.cache_matches(cache)), if st.running { None } else { st.error.clone() })
        };
        let file_error = match (&view.target, error.as_ref().and_then(|error| error.file.as_ref())) {
            (Target::Extension(meta), Some((name, issue))) => meta.files.iter().find(|spec| &spec.name == name)
                .map(|spec| (spec.clone(), issue)),
            _ => None,
        };
        let saved_notice = file_error.as_ref().and_then(|(spec, issue)| {
            let read_at = util::local_read_time(cache.as_ref()?.read_at)?;
            Some(issue.saved_list_notice(&spec.label, &read_at))
        });
        let file_choice = file_error.as_ref().filter(|_| cache.is_none()).map(|(spec, _)| spec.clone());
        let had_cache = cache.is_some();
        let rows = match (cache, error.as_ref()) {
            (Some(cache), _) => {
                let input = self.input();
                let text = self.edit_text();
                let (_, query) = self.search_query(&input, &text);
                let boost = self.learn.for_query(query, super::util::now_secs());
                let listing = super::netprobe::Listing::new(self.hwnd.0 as isize, input);
                let exists = |path: &str| path_exists(&listing, path);
                if matches!(view.target, Target::Extension(_)) {
                    let (indices, rows) = cache.rows.rows_with_indices(&view.query, self.dicts(), &boost, exists)
                        .into_iter().map(|(index, mut row)| {
                            apply_list_style(&mut row, &cache.actions[index].style, processes);
                            (index, row)
                        }).unzip();
                    self.list_view.as_mut().unwrap().displayed = Some((cache, indices));
                    rows
                } else {
                    cache.rows.rows(&view.query, self.dicts(), &boost, exists)
                }
            }
            (None, Some(error)) => vec![if let Some((spec, issue)) = file_error {
                let (name, sub) = issue.warning_row(&spec.label, spec.kind == FileKind::Folder);
                ext_permission::file_row(&spec, name, sub, true)
            } else {
                cscripts::error_row(&error.message)
            }],
            (None, None) => vec![cscripts::loading_row()],
        };
        let view = self.list_view.as_mut().unwrap();
        view.file_choice = file_choice;
        view.saved_notice = saved_notice;
        if !had_cache { view.displayed = None; }
        Some(rows)
    }

    pub(super) fn list_file_choice(&self) -> Option<(&ExtMeta, &FileSpec)> {
        let view = self.list_view.as_ref().filter(|_| !self.script_view)?;
        let Target::Extension(meta) = &view.target else { return None };
        Some((meta, view.file_choice.as_ref()?))
    }

    pub(super) fn saved_list_notice(&self) -> Option<&str> {
        self.list_view.as_ref().filter(|_| !self.script_view)?.saved_notice.as_deref()
    }

    pub(super) fn list_ext_row(&self, index: usize) -> Option<(&ExtMeta, &ActionRow)> {
        let view = self.list_view.as_ref().filter(|_| !self.script_view)?;
        let Target::Extension(meta) = &view.target else { return None };
        let (cache, indices) = view.displayed.as_ref()?;
        Some((meta, &cache.actions.get(*indices.get(index)?)?.row))
    }

    fn list_item_action(&self, index: usize) -> Option<&ItemAction> {
        let view = self.list_view.as_ref().filter(|_| !self.script_view)?;
        let (cache, indices) = view.displayed.as_ref()?;
        cache.actions.get(*indices.get(index)?)
    }

    pub(super) fn list_item_style(&self, index: usize) -> Option<&RowStyle> {
        Some(&self.list_item_action(index)?.style)
    }

    pub(super) fn list_enter_runs_action(&self, index: usize) -> bool {
        self.list_item_action(index).is_some_and(|action| action.enter_action)
    }

    pub(super) fn list_display_options(&self) -> Option<(&ExtMeta, &ListOptions, bool)> {
        let view = self.list_view.as_ref().filter(|_| !self.script_view)?;
        let Target::Extension(meta) = &view.target else { return None };
        let (cache, _) = view.displayed.as_ref()?;
        Some((meta, &cache.options, view.query.trim().is_empty()))
    }

    pub(super) fn is_process_list(&self) -> bool {
        self.list_view.as_ref().is_some_and(|view| view.target.is_process_list())
    }

    pub(super) fn list_log_redactions(&self) -> Option<&LogRedactions> {
        let view = self.list_view.as_ref().filter(|_| !self.script_view)?;
        let (cache, _) = view.displayed.as_ref()?;
        Some(&cache.log_redactions)
    }

    pub(super) fn list_status(&self) -> Option<String> {
        let view = self.list_view.as_ref().filter(|_| !self.script_view && self.menu.is_none() && !self.entering_action())?;
        let state = self.lists.state(&view.target);
        let st = state.lock().unwrap();
        (st.running && !st.reading_on_open && st.cache.is_some()).then(|| format!("Updating {}…", view.target.title()))
    }

    pub(super) fn is_list_row(&self, row: &Row) -> bool {
        self.list_view.is_some() && !self.script_view && row.learn_key.is_some()
    }

    pub(super) fn refresh_list_from_menu(&mut self) {
        if let Some(view) = &self.list_view {
            self.list_request(&view.target).ensure(Some("menu"));
        }
        self.close_menu_to_list();
    }

    pub(super) fn list_request_after_action(&self, row: &Row) -> Option<Request> {
        if !self.is_list_row(row) {
            return None;
        }
        let target = &self.list_view.as_ref()?.target;
        match target {
            Target::Extension(m) if m.refresh_after_action => Some(self.list_request(target)),
            _ => None,
        }
    }

    pub(super) fn refresh_ext_list(&self, meta: ExtMeta) {
        self.list_request(&Target::Extension(meta)).after_action();
    }

    pub(super) fn on_list(&mut self) {
        if !self.visible() || self.composing() || self.entering_action() || self.menu.is_some() {
            return;
        }
        if let Some(rows) = self.list_rows() {
            self.set_list_rows(rows);
            let text = self.edit_text();
            self.log_search_results(&text, self.mode, SearchFiles::NotSearched, &self.rows);
        }
    }
}
