use super::{
    load_module, read_meta, search_error, short_error, ActionResult, ActionRow, DetailResult, ExtMeta, Guard,
    Http, ItemsResult, Loaded, LogRedactions, Options, Redaction, Runner, SearchResult, ServiceSource, Services, Settings, TestError,
};
use rquickjs::Runtime;
use std::collections::{BTreeMap, VecDeque};
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};

struct Extension {
    meta: Arc<ExtMeta>,
    source: Arc<Source>,
    search: Option<Lane>,
    detail: Option<Lane>,
    job: Option<Lane>,
}

struct Source {
    path: PathBuf,
    text: String,
}

/// 設定画面で使うファイルの情報. ファイルを読み直したときは別のArcになる.
pub struct ExtensionFile {
    pub name: String,
    pub path: PathBuf,
    pub meta: Option<Arc<ExtMeta>>,
    pub load_error: Option<String>,
    /// ログ用の警告一覧, または読み込めなかった理由.
    pub load_messages: Result<Vec<String>, String>,
    pub source_fingerprint: Option<u64>,
    source: Option<Arc<Source>>,
}

impl ExtensionFile {
    pub fn source(&self) -> Option<&str> {
        self.source.as_ref().map(|source| source.text.as_str())
    }
}

pub enum Access {
    Allowed,
    Off,
    NeedsPermission(PermissionChanges),
}

#[derive(Default)]
pub struct PermissionChanges {
    pub first: bool,
    pub new_net: Vec<String>,
    pub new_clipboard: bool,
    pub new_uses: Vec<String>,
    pub new_run: Vec<String>,
    pub new_files: Vec<String>,
}

type AccessPolicy = Arc<dyn Fn(&ExtMeta, &Path, &str) -> Access + Send + Sync>;

impl Extension {
    fn close(&self) {
        for lane in [&self.search, &self.detail, &self.job].into_iter().flatten() {
            lane.close();
        }
    }
}

#[derive(Default)]
struct Catalogue {
    extensions: BTreeMap<String, Extension>,
    files: Vec<Arc<ExtensionFile>>,
}

enum Load {
    Reload(Option<Sender<bool>>),
    Quit,
}

pub struct ExtHost {
    tx: Sender<Load>,
    catalogue: Arc<Mutex<Catalogue>>,
    settings: Arc<Mutex<Settings>>,
    http: Option<Arc<dyn Http>>,
    access: AccessPolicy,
    services: Option<Arc<dyn Services>>,
    stopping: Arc<AtomicBool>,
    loader: Option<JoinHandle<()>>,
}

impl ExtHost {
    /// 専用のスレッドを立て, フォルダーの`*.js`を読む(読み終わるまで待つ).
    /// フォルダーは先のものほど優先(同じファイル名は先のものを使う).
    pub fn start(dirs: Vec<PathBuf>, http: Option<Arc<dyn Http>>) -> Self {
        Self::start_with_access(dirs, http, |_, _, _| Access::Allowed)
    }

    pub fn start_with_access(
        dirs: Vec<PathBuf>, http: Option<Arc<dyn Http>>,
        access: impl Fn(&ExtMeta, &Path, &str) -> Access + Send + Sync + 'static,
    ) -> Self {
        let (tx, rx) = channel();
        let (ready, wait) = channel();
        let catalogue = Arc::new(Mutex::new(Catalogue::default()));
        let stopping = Arc::new(AtomicBool::new(false));
        let (worker_catalogue, worker_stop) = (catalogue.clone(), stopping.clone());
        let loader = thread::Builder::new().name("hikidashi-ext".into())
            .spawn(move || load_extensions(dirs, rx, ready, worker_catalogue, worker_stop))
            .expect("拡張の読み込みスレッドを立てられない");
        let _ = wait.recv();
        Self { tx, catalogue, settings: Arc::default(), http, access: Arc::new(access), services: None, stopping, loader: Some(loader) }
    }

    pub fn with_services(mut self, services: Arc<dyn Services>) -> Self {
        self.services = Some(services);
        self
    }

    /// 読み込めた拡張の一覧(ファイル名順)
    pub fn list(&self) -> Vec<ExtMeta> {
        self.catalogue.lock().unwrap().extensions.values().map(|ext| (*ext.meta).clone()).collect()
    }

    /// 表示している宣言が読み込み直しで変わっていたら, 古い宣言で判定しない.
    pub fn access(&self, meta: &ExtMeta) -> Option<Access> {
        let catalogue = self.catalogue.lock().unwrap();
        let ext = catalogue.extensions.get(&meta.name).filter(|ext| ext.meta.as_ref() == meta)?;
        Some((self.access)(meta, &ext.source.path, &ext.source.text))
    }

    /// 拡張ごとの設定を渡す
    pub fn set_options(&self, options: Options) {
        self.settings.lock().unwrap().options = options;
    }

    pub fn set_secrets(&self, secrets: Options) {
        self.settings.lock().unwrap().secrets = secrets;
    }

    /// 読めなかったファイルと理由
    pub fn errors(&self) -> Vec<(String, String)> {
        self.files().iter().filter_map(|file| {
            file.load_messages.as_ref().err().map(|reason| (file.name.clone(), reason.clone()))
        }).collect()
    }

    pub fn files(&self) -> Vec<Arc<ExtensionFile>> {
        self.catalogue.lock().unwrap().files.clone()
    }

    /// ファイルの更新日時が変わったものを読み直す(待たない).
    /// 終わるまで待つ場合は`reload_wait`.
    pub fn reload(&self) {
        let _ = self.tx.send(Load::Reload(None));
    }

    /// `reload`して, 終わるまで待つ
    pub fn reload_wait(&self) {
        let _ = self.reload_async().recv();
    }

    /// 読み直しを頼み, 終了の通知を別のスレッドでも待てるようにする
    pub fn reload_async(&self) -> Receiver<bool> {
        let (reply, rx) = channel();
        let _ = self.tx.send(Load::Reload(Some(reply)));
        rx
    }

    /// 同じ拡張の新しい検索で, 待機中の古い検索は破棄されて`recv`が`Err`になる.
    /// 実行中だった検索には, `cancelled`を立てて空の行と通信ログを返す.
    /// keywordに合う拡張がなければ空の行が届く.
    pub fn search(&self, keyword: &str, query: &str, clipboard: Option<String>, generation: u64) -> Receiver<SearchResult> {
        let kw = keyword.to_lowercase();
        self.search_matching(|meta| meta.keyword.to_lowercase() == kw, query, clipboard, generation)
    }

    /// 一覧を見て選んだ拡張に渡す. 同じkeywordの別のファイルに渡さない.
    pub fn search_extension(&self, meta: &ExtMeta, query: &str, clipboard: Option<String>, generation: u64) -> Receiver<SearchResult> {
        self.search_matching(|current| current == meta, query, clipboard, generation)
    }

    fn search_matching(
        &self, matches: impl Fn(&ExtMeta) -> bool, query: &str, clipboard: Option<String>, generation: u64,
    ) -> Receiver<SearchResult> {
        let (reply, rx) = channel();
        let mut catalogue = self.catalogue.lock().unwrap();
        let ext = catalogue.extensions.values_mut().find(|ext| matches(&ext.meta));
        if let Some(ext) = ext.filter(|ext| !ext.meta.items) {
            self.submit(ext, Request::Search { query: query.into(), clipboard, generation, reply });
        } else {
            let _ = reply.send(SearchResult {
                cancelled: false, elapsed: None, generation, rows: vec![], options: Default::default(), warnings: vec![], failed: false, http: vec![],
                log_redactions: LogRedactions::default(),
            });
        }
        rx
    }

    /// ファイル名で指定した拡張の一覧を読む. 入力が変わっても実行する.
    pub fn items(&self, name: &str, clipboard: Option<String>) -> Receiver<ItemsResult> {
        let (reply, rx) = channel();
        let mut catalogue = self.catalogue.lock().unwrap();
        if let Some(ext) = catalogue.extensions.get_mut(name).filter(|ext| ext.meta.items) {
            self.submit(ext, Request::Items { clipboard, reply });
        } else {
            let _ = reply.send(items_error("itemsがexportされていない"));
        }
        rx
    }

    pub fn run_action(&self, name: &str, action_index: usize, row: impl Into<ActionRow>) -> Receiver<ActionResult> {
        let (reply, rx) = channel();
        let row = row.into();
        let mut catalogue = self.catalogue.lock().unwrap();
        if let Some(ext) = catalogue.extensions.get_mut(name).filter(|_| action_index < row.actions.len()) {
            self.submit(ext, Request::Action { index: action_index, row, reply });
        } else {
            let _ = reply.send(action_error("action not found"));
        }
        rx
    }

    /// 同じ拡張の新しい詳細要求で古い要求を打ち切る.
    /// 打ち切った要求には`cancelled`を立て, それまでの通信ログを返す.
    pub fn detail(&self, name: &str, row: impl Into<ActionRow>) -> Receiver<DetailResult> {
        let (reply, rx) = channel();
        let mut catalogue = self.catalogue.lock().unwrap();
        if let Some(ext) = catalogue.extensions.get_mut(name).filter(|ext| ext.meta.detail) {
            self.submit(ext, Request::Detail { row: row.into(), reply });
        } else {
            let _ = reply.send(detail_error("detail not found"));
        }
        rx
    }

    fn submit(&self, ext: &mut Extension, request: Request) {
        if !matches!((self.access)(&ext.meta, &ext.source.path, &ext.source.text), Access::Allowed) {
            request.fail(&ext.meta, "Extension is off or needs permission", false);
            return;
        }
        let (lane, name) = match request {
            Request::Search { .. } => (&mut ext.search, "search"),
            Request::Detail { .. } => (&mut ext.detail, "detail"),
            _ => (&mut ext.job, "job"),
        };
        if lane.is_none() {
            match Lane::start(name, ext.meta.clone(), ext.source.clone(), self.settings.clone(), self.http.clone(), self.access.clone(), ServiceSource::Host(self.services.clone())) {
                Ok(started) => *lane = Some(started),
                Err(err) => {
                    request.fail(&ext.meta, &err, false);
                    return;
                }
            }
        }
        lane.as_ref().unwrap().submit(request);
    }
}

impl Drop for ExtHost {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        let extensions = std::mem::take(&mut self.catalogue.lock().unwrap().extensions);
        for ext in extensions.values() {
            ext.close();
        }
        let _ = self.tx.send(Load::Quit);
        drop(extensions);
        if let Some(loader) = self.loader.take() {
            let _ = loader.join();
        }
    }
}

type Stamp = (SystemTime, u64);

struct FileState {
    file: Arc<ExtensionFile>,
    stamp: Option<Stamp>,
}

fn load_extensions(
    dirs: Vec<PathBuf>, rx: Receiver<Load>, ready: Sender<()>, catalogue: Arc<Mutex<Catalogue>>,
    stopping: Arc<AtomicBool>,
) {
    let (runtime, guard) = Guard::runtime(true).expect("QuickJSを初期化できない");
    let mut known = BTreeMap::new();
    let _ = reload_all(&runtime, &guard, &dirs, &mut known, &catalogue, &stopping);
    let _ = ready.send(());

    while let Ok(Load::Reload(reply)) = rx.recv() {
        let mut replies: Vec<_> = reply.into_iter().collect();
        while let Ok(load) = rx.try_recv() {
            match load {
                Load::Reload(reply) => replies.extend(reply),
                Load::Quit => return,
            }
        }
        let changed = reload_all(&runtime, &guard, &dirs, &mut known, &catalogue, &stopping);
        for reply in replies {
            let _ = reply.send(changed);
        }
    }
}

fn reload_all(
    rt: &Runtime, guard: &Guard, dirs: &[PathBuf], known: &mut BTreeMap<String, FileState>,
    catalogue: &Mutex<Catalogue>, stopping: &Arc<AtomicBool>,
) -> bool {
    let mut files = BTreeMap::new();
    let mut folded_names = HashSet::new();
    let mut duplicate_data_paths = HashSet::new();
    // 先のフォルダーから順に見て, 同じ名前は最初に見つけたものだけ使う.
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        let mut paths: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        for path in paths {
            if stopping.load(Ordering::Acquire) {
                return false;
            }
            if path.extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case("js")) {
                if let Some(name) = path.file_stem().and_then(|x| x.to_str()) {
                    if !folded_names.insert(name.to_lowercase()) && !files.contains_key(name) {
                        duplicate_data_paths.insert(path.clone());
                    }
                    files.entry(name.to_owned()).or_insert(path);
                }
            }
        }
    }
    let mut changes = Vec::new();
    known.retain(|name, _| {
        let exists = files.contains_key(name);
        if !exists {
            changes.push((name.clone(), None));
        }
        exists
    });
    for (name, path) in files {
        if stopping.load(Ordering::Acquire) {
            return false;
        }
        let stamp = std::fs::metadata(&path).and_then(|m| {
            if !m.is_file() {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "通常のファイルではない"));
            }
            Ok((m.modified()?, m.len()))
        });
        if let Ok(stamp) = stamp {
            if known.get(&name).is_some_and(|f| f.file.path == path && f.stamp == Some(stamp)) {
                continue;
            }
        }
        let filename = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
        let mut source = String::new();
        let mut source_fingerprint = None;
        let loaded = (|| {
            if duplicate_data_paths.contains(&path) {
                return Err("Another extension uses the same data file".into());
            }
            stamp.as_ref().map_err(|err| format!("読めない: {err}"))?;
            let bytes = std::fs::read(&path).map_err(|err| format!("読めない: {err}"))?;
            let mut hasher = DefaultHasher::new();
            bytes.hash(&mut hasher);
            source_fingerprint = Some(hasher.finish());
            source = String::from_utf8(bytes).map_err(|_| "UTF-8ではない")?;
            guard.load(stopping, || {
                let module = load_module(rt, guard, &filename, &source)?;
                read_meta(&module, guard, &name)
            })
        })();
        let redactions = LogRedactions::default();
        let (ext, load_messages, load_error) = match loaded {
            Ok((meta, warnings)) => (Some(Extension {
                meta: Arc::new(meta), source: Arc::new(Source { path: path.clone(), text: source }),
                search: None, detail: None, job: None,
            }), Ok(warnings.iter().map(|warning| redactions.redact(warning).replace(['\r', '\n'], " ")).collect()), None),
            Err(error) => {
                let reason = redactions.redact(&error.message);
                let reason = if error.message.ends_with(crate::declarations::RUN_PROGRAM_ERROR_SUFFIX) {
                    reason.replace(['\r', '\n'], " ")
                } else {
                    short_error(&reason)
                };
                (None, Err(reason), Some(TestError::load_diagnostic(&filename, &source, error)))
            }
        };
        let file = Arc::new(ExtensionFile {
            name: name.clone(), path, load_error, load_messages, source_fingerprint,
            meta: ext.as_ref().map(|ext| ext.meta.clone()),
            source: ext.as_ref().map(|ext| ext.source.clone()),
        });
        known.insert(name.clone(), FileState { file, stamp: stamp.ok() });
        changes.push((name, ext));
    }

    // 新しいファイルの一覧をまとめて公開する. 待つ前に古いレーンすべてに打ち切りを通知する.
    let changed = !changes.is_empty();
    let mut retired = Vec::new();
    let mut catalogue = catalogue.lock().unwrap();
    if stopping.load(Ordering::Acquire) {
        return false;
    }
    for (name, new) in changes {
        if let Some(old) = catalogue.extensions.remove(&name) {
            old.close();
            retired.push(old);
        }
        if let Some(new) = new {
            catalogue.extensions.insert(name, new);
        }
    }
    catalogue.files = known.values().map(|state| state.file.clone()).collect();
    drop(catalogue);
    drop(retired);
    changed
}


enum Request {
    Search { query: String, clipboard: Option<String>, generation: u64, reply: Sender<SearchResult> },
    Detail { row: ActionRow, reply: Sender<DetailResult> },
    Items { clipboard: Option<String>, reply: Sender<ItemsResult> },
    Action { index: usize, row: ActionRow, reply: Sender<ActionResult> },
}

impl Request {
    fn fail(self, meta: &ExtMeta, err: &str, cancelled: bool) {
        match self {
            Self::Search { generation, reply, .. } => {
                let rows = if cancelled { vec![] } else { vec![search_error(meta, err)] };
                let _ = reply.send(SearchResult {
                    cancelled, elapsed: None, generation, rows, options: Default::default(), warnings: vec![], failed: !cancelled,
                    http: vec![], log_redactions: LogRedactions::default(),
                });
            }
            Self::Detail { reply, .. } => { let _ = reply.send(DetailResult { cancelled, ..detail_error(err) }); }
            Self::Items { reply, .. } => { let _ = reply.send(items_error(err)); }
            Self::Action { reply, .. } => { let _ = reply.send(action_error(err)); }
        }
    }

    fn run(self, runner: &Runner<'_>, loaded: Result<&Loaded, &str>, queue: &Mutex<Queue>) {
        let mut ready = loaded;
        if runner.cancel.load(Ordering::Acquire) {
            ready = Err("cancelled");
        }
        let loaded = match ready {
            Ok(module) => module,
            Err(err) => {
                let mut queue = queue.lock().unwrap();
                let cancelled = queue.finish();
                self.fail(runner.meta, if cancelled { "cancelled" } else { err }, cancelled);
                return;
            }
        };
        match self {
            Self::Search { query, clipboard, generation, reply } => {
                let mut result = runner.search(loaded, &query, clipboard, generation);
                let mut queue = queue.lock().unwrap();
                if queue.finish() {
                    result.cancelled = true;
                    result.failed = false;
                    result.rows.clear();
                    result.log_redactions = LogRedactions::default();
                }
                let _ = reply.send(result);
            }
            Self::Detail { row, reply } => {
                let mut result = runner.detail(loaded, row);
                let mut queue = queue.lock().unwrap();
                if queue.finish() {
                    result.cancelled = true;
                    result.result = Err("cancelled".into());
                }
                let _ = reply.send(result);
            }
            Self::Items { clipboard, reply } => {
                let mut result = runner.items(loaded, clipboard);
                let mut queue = queue.lock().unwrap();
                if queue.finish() {
                    result.rows = Err("cancelled".into());
                    result.skipped.clear();
                    result.log_redactions = LogRedactions::default();
                }
                let _ = reply.send(result);
            }
            Self::Action { index, row, reply } => {
                let mut result = runner.action(loaded, index, row);
                if queue.lock().unwrap().finish() {
                    result.result = Err("cancelled".into());
                } else if let Ok(outcome) = &mut result.result {
                    if let Some(json) = outcome.data.take() {
                        let saved = runner.services.data_root().ok_or_else(|| "Extension data is not available.".to_string())
                            .and_then(|root| super::data::save(&root, &runner.meta.name, &json)
                                .map_err(|err| format!("Could not save extension data: {err}")));
                        if let Err(err) = saved {
                            result.result = Err(err);
                        }
                    }
                }
                let _ = reply.send(result);
            }
        }
    }
}

fn items_error(err: &str) -> ItemsResult {
    ItemsResult {
        rows: Err(err.into()), skipped: vec![], options: Default::default(), warnings: vec![], http: vec![], elapsed: Duration::ZERO,
        log_redactions: LogRedactions::default(), file_issue: None, file_reads: Default::default(),
    }
}

fn action_error(err: &str) -> ActionResult {
    ActionResult { result: Err(err.into()), http: vec![], elapsed: Duration::ZERO, log_redactions: Default::default() }
}

fn detail_error(err: &str) -> DetailResult {
    DetailResult { cancelled: false, result: Err(err.into()), http: vec![], elapsed: Duration::ZERO }
}

#[derive(Default)]
struct Queue {
    pending: VecDeque<Request>,
    active: Option<Arc<AtomicBool>>,
    latest_search: Option<u64>,
}

impl Queue {
    fn cancel(&mut self) {
        if let Some(active) = &self.active {
            active.store(true, Ordering::Release);
        }
        for request in self.pending.drain(..) {
            if let Request::Detail { reply, .. } = request {
                let _ = reply.send(DetailResult { cancelled: true, ..detail_error("cancelled") });
            }
        }
    }

    fn finish(&mut self) -> bool {
        self.active.take().is_some_and(|active| active.load(Ordering::Acquire))
    }
}

#[derive(Default)]
struct LaneState {
    queue: Mutex<Queue>,
    ready: Condvar,
    stopping: Arc<AtomicBool>,
}

impl LaneState {
    fn next(&self) -> Option<(Request, Arc<AtomicBool>)> {
        let mut queue = self.queue.lock().unwrap();
        while !self.stopping.load(Ordering::Acquire) {
            if let Some(request) = queue.pending.pop_front() {
                let cancel = Arc::new(AtomicBool::new(false));
                queue.active = Some(cancel.clone());
                return Some((request, cancel));
            }
            queue = self.ready.wait(queue).unwrap();
        }
        None
    }
}

struct Lane {
    state: Arc<LaneState>,
    thread: Option<JoinHandle<()>>,
}

impl Lane {
    fn start(
        name: &str, meta: Arc<ExtMeta>, source: Arc<Source>, settings: Arc<Mutex<Settings>>,
        http: Option<Arc<dyn Http>>, access: AccessPolicy, services: ServiceSource,
    ) -> Result<Self, String> {
        let state = Arc::new(LaneState::default());
        let worker = state.clone();
        #[cfg(test)]
        let pause_between_searches = name == "search" && meta.name == super::tests::LATEST_SEARCH_EXT;
        let thread = thread::Builder::new().name(format!("ext-{}-{name}", meta.name))
            .spawn(move || {
                let runtime = Guard::runtime(false);
                let guard = runtime.as_ref().map(|(_, guard)| guard.clone()).unwrap_or_default();
                let loaded = runtime.as_ref().map_err(String::clone).and_then(|(rt, _)| {
                    guard.load(&worker.stopping, || load_module(rt, &guard, &format!("{}.js", meta.name), &source.text))
                        .map_err(|err| err.message)
                });
                while let Some((request, cancel)) = worker.next() {
                    let runner = Runner { guard: &guard, settings: &settings, meta: &meta, cancel: &cancel, http: http.clone(), redaction: Redaction::Log, services: services.clone() };
                    // 待っている間に設定や許可のファイルが変わることがある.
                    let ready = if matches!(access(&meta, &source.path, &source.text), Access::Allowed) {
                        loaded.as_ref().map_err(String::as_str)
                    } else {
                        Err("Extension is off or needs permission")
                    };
                    request.run(&runner, ready, &worker.queue);
                    #[cfg(test)]
                    if pause_between_searches {
                        drop(super::tests::LATEST_SEARCH_GATE.lock().unwrap());
                    }
                }
            }).map_err(|err| format!("拡張の実行スレッドを立てられない: {err}"))?;
        Ok(Self { state, thread: Some(thread) })
    }

    fn submit(&self, request: Request) {
        let mut queue = self.state.queue.lock().unwrap();
        match &request {
            Request::Search { generation, .. } => {
                if queue.latest_search.is_some_and(|latest| latest > *generation) {
                    return;
                }
                queue.latest_search = Some(*generation);
                queue.cancel();
            }
            Request::Detail { .. } => queue.cancel(),
            _ => (),
        }
        queue.pending.push_back(request);
        self.state.ready.notify_one();
    }

    fn close(&self) {
        let mut queue = self.state.queue.lock().unwrap();
        self.state.stopping.store(true, Ordering::Release);
        queue.cancel();
        self.state.ready.notify_one();
    }
}

impl Drop for Lane {
    fn drop(&mut self) {
        self.close();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
