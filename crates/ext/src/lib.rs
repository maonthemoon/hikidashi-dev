//! JavaScriptの拡張(1ファイル1拡張)を動かす. Windowsに依存しない.
//!
//! 拡張の形:
//! ```js
//! export const meta = { title: "MIPI RFFE", keyword: "mipi", clipboard: true };
//! export function search(query, ctx) {
//!   return [{ title: "…", subtitle: "…", copy: "…", url: "…", fill: "…",
//!     copies: [{ label: "Copy bits", copy: "1001…" }], hint: "Copy SSC + 23 bits",
//!     guide: [{ text: "SA", state: "done" }, { text: "[BC]", state: "now" }] }];
//! }
//! ```
//! `copies`(メニューのコピー項目), `hint`(Enterの説明), `guide`(題名の位置に描く案内)は省ける.
//! `ctx`には入力, 設定, 許可した送り先に通信するための関数を渡す.
//! `rquickjs`の`Runtime`はスレッドをまたげないので, 専用のスレッドを1本立ててその中で全部行う.
//! 呼ぶ側は`ExtHost`にメッセージを送り, 結果を`Receiver`で受ける.

use rquickjs::{Context, Ctx, Function, Module, Object, Persistent, Runtime, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

mod http;
use http::{without_query, CallHttp};
pub use http::{Http, HttpLog, HttpRequest, HttpResponse, LogRedactions, RequestUrl, MAX_HTTP_RESPONSE_BYTES};
pub mod presentation;
pub mod secrets;

/// 返す行の最大数
pub const MAX_ROWS: usize = 50;
/// 1回の`search`の制限時間
pub const SEARCH_TIMEOUT: Duration = Duration::from_millis(200);
pub const ITEMS_TIMEOUT: Duration = Duration::from_millis(3000);
const NET_SEARCH_TIMEOUT: Duration = Duration::from_millis(3000);
const DETAIL_TIMEOUT: Duration = Duration::from_millis(3000);
const ACTION_TIMEOUT: Duration = Duration::from_millis(10000);
/// `hikidashi_core::scripts::MAX_LIST_ENTRIES`と同じ上限
const MAX_LIST_ENTRIES: usize = 5000;
/// ファイルを読み込む(モジュールの最上位を実行する)ときの制限時間
const LOAD_TIMEOUT: Duration = Duration::from_millis(1000);
const MEMORY_LIMIT: usize = 32 * 1024 * 1024;

/// 拡張の情報(`meta`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtMeta {
    /// ファイル名から拡張子を除いたもの
    pub name: String,
    pub keyword: String,
    pub title: String,
    /// trueなら`search`の`ctx.clipboard`にクリップボードの文字を渡す
    pub clipboard: bool,
    /// trueなら計算のモード(`= `)の中でも使える
    pub calc: bool,
    /// 計算のモードで, 0と1(と空白, `_`)だけがこの数以上なら, keywordなしでもこの拡張に渡す(0なら渡さない)
    pub calc_bits: usize,
    pub items: bool,
    pub ignores_search: bool,
    pub refresh_secs: u64,
    pub refresh_after_action: bool,
    pub settings: Vec<SettingSpec>,
    pub net: Vec<String>,
    pub wait_ms: u64,
    pub detail: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingSpec {
    pub key: String,
    pub label: String,
    pub kind: SettingKind,
    pub required: bool,
    pub placeholder: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingKind {
    Text,
    Choice(Vec<String>),
    Secret,
}

pub fn missing_setting(meta: &ExtMeta, options: &SettingValues, secrets: &SettingValues) -> Option<SettingSpec> {
    meta.settings.iter().find(|setting| {
        setting.required && secrets.get(&setting.key).or_else(|| options.get(&setting.key))
            .is_none_or(String::is_empty)
    }).cloned()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemKind {
    File,
    Folder,
    App,
    Url,
    Text,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub words: Vec<String>,
    pub kind: ItemKind,
    pub value: String,
    pub actions: Vec<ExtAction>,
}

pub struct ItemsResult {
    pub rows: Result<Vec<ExtItem>, String>,
    pub skipped: Vec<(usize, String)>,
    pub http: Vec<HttpLog>,
    pub elapsed: Duration,
    pub log_redactions: LogRedactions,
}

/// 結果の1行
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtRow {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    /// Enterでコピーする文字(省くとtitle)
    pub copy: String,
    pub copy_explicit: bool,
    /// →のメニューに出すコピー項目
    pub copies: Vec<ExtCopy>,
    /// 選んだときに下の帯に出すEnterの説明
    pub hint: Option<String>,
    /// 題名の位置に描く案内
    pub guide: Vec<GuidePart>,
    /// あればEnterでURLを開く(Tabのメニューでコピー)
    pub url: Option<String>,
    /// あればEnterかTabで入力欄に入れる
    pub fill: Option<String>,
    /// あればTabで入力欄に入れる(Enterはコピー)
    pub complete: Option<String>,
    /// 帯(区切りごとの小さな箱の並び). あれば, 字の代わりに描く
    pub band: Vec<Seg>,
    /// 誤りの行(色を変える)
    pub bad: bool,
    pub actions: Vec<ExtAction>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtAction {
    pub title: String,
    pub run: String,
}

/// 操作と詳細に渡す行. `actions`はホスト側で関数を選ぶために使う.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionRow {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub value: String,
    pub kind: ItemKind,
    pub actions: Vec<ExtAction>,
}

impl From<&ExtRow> for ActionRow {
    fn from(row: &ExtRow) -> Self {
        Self {
            id: row.id.clone(), title: row.title.clone(), subtitle: row.subtitle.clone(),
            value: row.copy.clone(), kind: ItemKind::Text, actions: row.actions.clone(),
        }
    }
}

impl From<&ExtItem> for ActionRow {
    fn from(row: &ExtItem) -> Self {
        Self {
            id: row.id.clone(), title: row.title.clone(), subtitle: row.subtitle.clone(),
            value: row.value.clone(), kind: row.kind.clone(), actions: row.actions.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionOutcome {
    pub message: String,
    pub refresh: bool,
    pub close: bool,
}

pub struct ActionResult {
    pub result: Result<ActionOutcome, String>,
    pub http: Vec<HttpLog>,
    pub elapsed: Duration,
}

pub struct DetailResult {
    pub result: Result<String, String>,
    pub http: Vec<HttpLog>,
    pub elapsed: Duration,
}

/// 帯の1つの箱
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Seg {
    pub label: String,
    pub bits: String,
    pub kind: String,
    /// 前の箱との間を空ける(フレームの始まり)
    pub gap: bool,
    pub bad: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtCopy {
    pub label: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuidePart {
    pub text: String,
    pub state: String,
}

impl ExtRow {
    fn error(name: &str, msg: &str) -> ExtRow {
        let title = format!("{}: {}", name, msg);
        ExtRow {
            id: String::new(), copy: title.clone(), title, subtitle: String::new(), url: None, fill: None,
            complete: None, band: vec![], bad: true, copies: vec![], hint: None, guide: vec![],
            actions: vec![], copy_explicit: false,
        }
    }
}

/// `search`の結果. `generation`は呼んだときに渡した値
#[derive(Clone, Debug)]
pub struct SearchResult {
    pub generation: u64,
    pub rows: Vec<ExtRow>,
    pub failed: bool,
    pub http: Vec<HttpLog>,
    pub log_redactions: LogRedactions,
}

enum Cmd {
    Reload(Option<Sender<()>>),
    Search { keyword: String, query: String, clipboard: Option<String>, generation: u64, reply: Sender<SearchResult> },
    Items { name: String, clipboard: Option<String>, reply: Sender<ItemsResult> },
    Action { name: String, index: usize, row: ActionRow, reply: Sender<ActionResult> },
    Detail { name: String, row: ActionRow, reply: Sender<DetailResult> },
    Quit,
}

#[derive(Default)]
struct Shared {
    metas: Vec<ExtMeta>,
    /// (ファイル名, 理由)
    errors: Vec<(String, String)>,
    /// 拡張ごとの設定(設定ファイルの`[ext.<名前>]`)
    options: Options,
    secrets: Options,
}

pub type SettingValues = BTreeMap<String, String>;
pub type Options = BTreeMap<String, SettingValues>;

pub struct ExtHost {
    tx: Sender<Cmd>,
    shared: Arc<Mutex<Shared>>,
    latest: Arc<AtomicU64>,
    join: Option<JoinHandle<()>>,
}

impl ExtHost {
    /// 専用のスレッドを立て, フォルダーの`*.js`を読む(読み終わるまで待つ).
    /// フォルダーは先のものほど優先(同じファイル名は先のものを使う). フォルダーがなくてもよい(拡張が0個になる).
    pub fn start(dirs: Vec<PathBuf>, http: Option<Arc<dyn Http>>) -> ExtHost {
        let (tx, rx) = channel();
        let shared = Arc::new(Mutex::new(Shared::default()));
        let latest = Arc::new(AtomicU64::new(0));
        let (ready_tx, ready_rx) = channel();
        let (s, l) = (shared.clone(), latest.clone());
        let join = std::thread::Builder::new()
            .name("hikidashi-ext".into())
            .spawn(move || worker(dirs, rx, s, l, ready_tx, http))
            .expect("拡張のスレッドを立てられない");
        let _ = ready_rx.recv();
        ExtHost { tx, shared, latest, join: Some(join) }
    }

    /// 読み込めた拡張の一覧(ファイル名順)
    pub fn list(&self) -> Vec<ExtMeta> {
        self.shared.lock().unwrap().metas.clone()
    }

    /// 拡張ごとの設定を渡す
    pub fn set_options(&self, o: Options) {
        self.shared.lock().unwrap().options = o;
    }

    pub fn set_secrets(&self, secrets: Options) {
        self.shared.lock().unwrap().secrets = secrets;
    }

    /// 読めなかったファイルと理由
    pub fn errors(&self) -> Vec<(String, String)> {
        self.shared.lock().unwrap().errors.clone()
    }

    /// ファイルの更新日時が変わったものを読み直す(待たない. 更新がなければ`read_dir`と`metadata`だけ).
    /// 直後の`list()`にはまだ反映されていないことがある. 終わるまで待つなら`reload_wait`.
    pub fn reload(&self) {
        let _ = self.tx.send(Cmd::Reload(None));
    }

    /// `reload`して, 終わるまで待つ
    pub fn reload_wait(&self) {
        let _ = self.reload_async().recv();
    }

    /// 読み直しを頼み, 終了の通知を別のスレッドでも待てるようにする
    pub fn reload_async(&self) -> Receiver<()> {
        let (reply, rx) = channel();
        let _ = self.tx.send(Cmd::Reload(Some(reply)));
        rx
    }

    /// 非同期に`search`する. 結果は返り値の`Receiver`に1回だけ届く.
    /// 新しい`generation`の要求が来て実行されなかった古い要求は, `Receiver`が切れる(`recv`が`Err`).
    /// keywordに合う拡張がなければ空の行が届く.
    pub fn search(&self, keyword: &str, query: &str, clipboard: Option<String>, generation: u64) -> Receiver<SearchResult> {
        let (reply, rx) = channel();
        self.latest.fetch_max(generation, Ordering::SeqCst);
        let _ = self.tx.send(Cmd::Search {
            keyword: keyword.to_string(),
            query: query.to_string(),
            clipboard,
            generation,
            reply,
        });
        rx
    }

    /// ファイル名で指定した拡張の一覧を読む. 入力が変わっても実行する.
    pub fn items(&self, name: &str, clipboard: Option<String>) -> Receiver<ItemsResult> {
        let (reply, rx) = channel();
        let _ = self.tx.send(Cmd::Items { name: name.to_string(), clipboard, reply });
        rx
    }

    pub fn run_action(&self, name: &str, action_index: usize, row: impl Into<ActionRow>) -> Receiver<ActionResult> {
        let (reply, rx) = channel();
        let _ = self.tx.send(Cmd::Action { name: name.into(), index: action_index, row: row.into(), reply });
        rx
    }

    pub fn detail(&self, name: &str, row: impl Into<ActionRow>) -> Receiver<DetailResult> {
        let (reply, rx) = channel();
        let _ = self.tx.send(Cmd::Detail { name: name.into(), row: row.into(), reply });
        rx
    }
}

impl Drop for ExtHost {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Quit);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

/// 制限時間の見張り. 割り込みの関数(`set_interrupt_handler`)から読まれる
struct Guard {
    base: Instant,
    /// 期限(`base`からのナノ秒). 0は期限なし
    deadline: AtomicU64,
    fired: AtomicBool,
}

impl Guard {
    fn arm(&self, d: Duration) -> Instant {
        self.fired.store(false, Ordering::SeqCst);
        let deadline = Instant::now() + d;
        let t = deadline.duration_since(self.base).as_nanos() as u64;
        self.deadline.store(t.max(1), Ordering::SeqCst);
        deadline
    }
    fn disarm(&self) {
        self.deadline.store(0, Ordering::SeqCst);
    }
    fn check(&self) -> bool {
        let d = self.deadline.load(Ordering::Relaxed);
        if d != 0 && self.base.elapsed().as_nanos() as u64 >= d {
            self.fired.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    }
}

type Stamp = (SystemTime, u64);

struct Loaded {
    meta: ExtMeta,
    stamp: Stamp,
    warnings: Vec<String>,
    exports: Persistent<Object<'static>>,
    ctx: Context,
}

/// スレッドの中の状態
#[derive(Default)]
struct State {
    exts: HashMap<String, Loaded>,
    /// 読み込みに失敗したファイル(変わるまで読み直さない)
    failed: HashMap<String, (Stamp, String)>,
}

fn worker(dirs: Vec<PathBuf>, rx: Receiver<Cmd>, shared: Arc<Mutex<Shared>>, latest: Arc<AtomicU64>, ready: Sender<()>, http: Option<Arc<dyn Http>>) {
    let guard = Arc::new(Guard { base: Instant::now(), deadline: AtomicU64::new(0), fired: AtomicBool::new(false) });
    let rt = Runtime::new().expect("QuickJSを初期化できない");
    rt.set_memory_limit(MEMORY_LIMIT);
    let g = guard.clone();
    rt.set_interrupt_handler(Some(Box::new(move || g.check())));
    let runner = Runner { guard: &guard, shared: &shared, http };
    // stateはrtより後に作る(= 先に捨てる)
    let mut st = State::default();

    reload_all(&rt, &guard, &dirs, &mut st, &shared);
    let _ = ready.send(());

    loop {
        let Ok(first) = rx.recv() else { break };
        let mut cmds = vec![first];
        while let Ok(c) = rx.try_recv() {
            cmds.push(c);
        }
        // 読み直しを先に済ませ, 検索は最新の1件だけ実行する
        let mut last_search = None;
        let mut calls = Vec::new();
        let mut quit = false;
        let mut acks = Vec::new();
        let mut want_reload = false;
        for c in cmds {
            match c {
                Cmd::Quit => quit = true,
                Cmd::Reload(a) => {
                    want_reload = true;
                    acks.extend(a);
                }
                s @ Cmd::Search { .. } => last_search = Some(s),
                call => calls.push(call),
            }
        }
        if quit {
            break;
        }
        if want_reload {
            reload_all(&rt, &guard, &dirs, &mut st, &shared);
        }
        for a in acks {
            let _ = a.send(());
        }
        if let Some(Cmd::Search { keyword, query, clipboard, generation, reply }) = last_search {
            if generation >= latest.load(Ordering::SeqCst) {
                let _ = reply.send(runner.search(&st.exts, &keyword, &query, clipboard, generation));
            }
        }
        for call in calls {
            match call {
                Cmd::Items { name, clipboard, reply } => {
                    let _ = reply.send(runner.items(st.exts.get(&name), clipboard));
                }
                Cmd::Action { name, index, row, reply } => {
                    let _ = reply.send(runner.action(st.exts.get(&name), index, row));
                }
                Cmd::Detail { name, row, reply } => {
                    let _ = reply.send(runner.detail(st.exts.get(&name), row));
                }
                _ => unreachable!(),
            }
        }
    }
    st.exts.clear();
}

fn reload_all(rt: &Runtime, guard: &Guard, dirs: &[PathBuf], st: &mut State, shared: &Mutex<Shared>) {
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    // 先のフォルダーから順に見て, 同じ名前は最初に見つけたものだけ使う
    for dir in dirs {
        let mut found: Vec<(String, PathBuf)> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                let is_js = p.extension().and_then(|x| x.to_str()).map(|x| x.eq_ignore_ascii_case("js")) == Some(true);
                if let (true, Some(stem)) = (is_js, p.file_stem().and_then(|s| s.to_str())) {
                    found.push((stem.to_string(), p.clone()));
                }
            }
        }
        found.sort();
        for (n, p) in found {
            if !files.iter().any(|(m, _)| *m == n) {
                files.push((n, p));
            }
        }
    }
    files.sort();
    let names: Vec<&String> = files.iter().map(|(n, _)| n).collect();
    st.exts.retain(|k, _| names.contains(&k));
    st.failed.retain(|k, _| names.contains(&k));
    for (name, path) in &files {
        let stamp = match std::fs::metadata(path).and_then(|m| Ok((m.modified()?, m.len()))) {
            Ok(s) => s,
            Err(e) => {
                st.exts.remove(name);
                st.failed.insert(name.clone(), ((SystemTime::UNIX_EPOCH, 0), format!("読めない: {}", e)));
                continue;
            }
        };
        let unchanged = st.exts.get(name).map(|l| l.stamp == stamp).unwrap_or(false)
            || st.failed.get(name).map(|f| f.0 == stamp).unwrap_or(false);
        if unchanged {
            continue;
        }
        st.exts.remove(name);
        st.failed.remove(name);
        match load_file(rt, guard, name, path, stamp) {
            Ok(l) => {
                st.exts.insert(name.clone(), l);
            }
            Err(e) => {
                st.failed.insert(name.clone(), (stamp, e));
            }
        }
    }
    let mut metas: Vec<ExtMeta> = st.exts.values().map(|l| l.meta.clone()).collect();
    metas.sort_by(|a, b| a.name.cmp(&b.name));
    let mut errors: Vec<(String, String)> = st.failed.iter().map(|(n, (_, r))| (n.clone(), r.clone())).collect();
    errors.extend(st.exts.iter().flat_map(|(name, loaded)| {
        loaded.warnings.iter().map(move |warning| (name.clone(), warning.clone()))
    }));
    errors.sort_by(|a, b| a.0.cmp(&b.0));
    let mut sh = shared.lock().unwrap();
    sh.metas = metas;
    sh.errors = errors;
}

/// エラーを1行の短い文にする
fn describe(ctx: &Ctx<'_>, guard: &Guard, e: rquickjs::Error, timeout: Duration) -> String {
    if guard.fired.load(Ordering::SeqCst) {
        let _ = ctx.catch();
        return timeout_error(timeout);
    }
    short_error(&exception_message(ctx, e))
}

fn timeout_error(timeout: Duration) -> String {
    format!("時間切れ({}ms)", timeout.as_millis())
}

fn exception_message(ctx: &Ctx<'_>, e: rquickjs::Error) -> String {
    match e {
        rquickjs::Error::Exception => {
            let v = ctx.catch();
            match v.as_exception().and_then(|x| x.message()) {
                Some(m) => m,
                None => match v.as_string().and_then(|s| s.to_string().ok()) {
                    Some(s) => s,
                    None => "例外".to_string(),
                },
            }
        }
        other => other.to_string(),
    }
}

fn short_error(msg: &str) -> String {
    let line = msg.lines().next().unwrap_or("").trim();
    let mut out: String = line.chars().take(120).collect();
    if line.chars().count() > 120 {
        out.push('…');
    }
    out
}

fn load_file(rt: &Runtime, guard: &Guard, name: &str, path: &Path, stamp: Stamp) -> Result<Loaded, String> {
    let src = std::fs::read(path).map_err(|e| format!("読めない: {}", e))?;
    let src = String::from_utf8(src).map_err(|_| "UTF-8ではない".to_string())?;
    let ctx = Context::full(rt).map_err(|e| e.to_string())?;
    guard.arm(LOAD_TIMEOUT);
    let r = ctx.with(|c| -> Result<_, String> {
        let d = |e| describe(&c, guard, e, LOAD_TIMEOUT);
        let m = Module::declare(c.clone(), format!("{}.js", name), src).map_err(d)?;
        let (m, p) = m.eval().map_err(d)?;
        p.finish::<()>().map_err(d)?;
        let meta: Value = m.get("meta").map_err(|_| "metaがexportされていない".to_string())?;
        if meta.is_undefined() {
            return Err("metaがexportされていない".into());
        }
        let items: Value = m.get("items").map_err(d)?;
        let search: Value = m.get("search").map_err(|_| "searchがexportされていない".to_string())?;
        let has_items = !items.is_undefined();
        let ignores_search = has_items && !search.is_undefined();
        let detail: Value = m.get("detail").map_err(d)?;
        if has_items {
            items.into_function().ok_or("itemsが関数ではない")?;
        } else {
            search.into_function().ok_or("searchが関数ではない")?;
        }
        let json = c.json_stringify(meta).map_err(d)?;
        let json = json.map(|s| s.to_string().unwrap_or_default()).unwrap_or_default();
        let v: serde_json::Value = serde_json::from_str(&json).map_err(|_| "metaがオブジェクトではない".to_string())?;
        let keyword = v.get("keyword").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        if keyword.is_empty() {
            return Err("meta.keywordがない".into());
        }
        let title = v.get("title").and_then(|x| x.as_str()).unwrap_or(name).to_string();
        let clipboard = v.get("clipboard").and_then(|x| x.as_bool()).unwrap_or(false);
        let calc = v.get("calc").and_then(|x| x.as_bool()).unwrap_or(false);
        let calc_bits = v.get("calcBits").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
        let refresh_secs = v.get("refresh").and_then(|x| x.as_f64()).map_or(1800, |s| s.max(10.0) as u64);
        let refresh_after_action = v.get("refresh_after_action").and_then(|x| x.as_bool()).unwrap_or(false);
        let mut warnings = Vec::new();
        let settings = read_settings(&v, &mut warnings);
        let net = read_net(&v, &mut warnings);
        let wait_ms = v.get("wait_ms").and_then(|x| x.as_f64())
            .map_or(if net.is_empty() { 0 } else { 300 }, |ms| ms.clamp(0.0, 2000.0) as u64);
        let meta = ExtMeta { name: name.to_string(), keyword, title, clipboard, calc, calc_bits,
            items: has_items, ignores_search, refresh_secs, refresh_after_action,
            settings, net, wait_ms, detail: detail.is_function() };
        let exports = Persistent::save(&c, m.namespace().map_err(d)?);
        Ok((meta, warnings, exports))
    });
    guard.disarm();
    let (meta, warnings, exports) = r?;
    Ok(Loaded { meta, stamp, warnings, exports, ctx })
}

fn read_settings(meta: &serde_json::Value, warnings: &mut Vec<String>) -> Vec<SettingSpec> {
    meta.get("settings").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|field| {
        let key = field.get("key").and_then(|v| v.as_str()).unwrap_or_default();
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            warnings.push(format!("settings: bad key \"{key}\""));
            return None;
        }
        let secret = field.get("secret").and_then(|v| v.as_bool()).unwrap_or(false);
        let choices = field.get("choices").and_then(|v| v.as_array());
        let kind = match (secret, choices) {
            (true, Some(_)) => {
                warnings.push(format!("settings: \"{key}\" cannot be both secret and choices"));
                return None;
            }
            (true, None) => SettingKind::Secret,
            (false, Some(choices)) => {
                let values = choices.iter().map(|v| v.as_str().map(str::to_string)).collect::<Option<Vec<_>>>();
                let Some(values) = values else {
                    warnings.push(format!("settings: \"{key}\" choices must be strings"));
                    return None;
                };
                SettingKind::Choice(values)
            }
            (false, None) => SettingKind::Text,
        };
        Some(SettingSpec {
            key: key.into(),
            label: field.get("label").and_then(|v| v.as_str()).unwrap_or(key).into(),
            kind,
            required: field.get("required").and_then(|v| v.as_bool()).unwrap_or(false),
            placeholder: field.get("placeholder").and_then(|v| v.as_str()).map(str::to_string),
        })
    }).collect()
}

fn read_net(meta: &serde_json::Value, warnings: &mut Vec<String>) -> Vec<String> {
    meta.get("net").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|entry| {
        let prefix = entry.as_str().unwrap_or_default();
        if http::valid_net_prefix(prefix) {
            Some(prefix.to_string())
        } else {
            warnings.push(format!("net: \"{}\" must start with https://", without_query(prefix)));
            None
        }
    }).collect()
}

struct Runner<'a> {
    guard: &'a Guard,
    shared: &'a Mutex<Shared>,
    http: Option<Arc<dyn Http>>,
}

#[derive(Clone, Copy)]
enum CallKind {
    Search,
    Items,
    Action,
    Detail,
}

impl CallKind {
    fn timeout(self, meta: &ExtMeta) -> Duration {
        match self {
            Self::Search if meta.net.is_empty() => SEARCH_TIMEOUT,
            Self::Search => NET_SEARCH_TIMEOUT,
            Self::Items => ITEMS_TIMEOUT,
            Self::Action => ACTION_TIMEOUT,
            Self::Detail => DETAIL_TIMEOUT,
        }
    }
}

impl Runner<'_> {
    fn invoke<T>(
        &self, loaded: &Loaded, kind: CallKind, raw: &str, clipboard: Option<&str>,
        call: impl for<'js> FnOnce(&Ctx<'js>, &Object<'js>, Object<'js>, &CallHttp<'_>) -> Result<T, String>,
    ) -> (Result<T, String>, Vec<HttpLog>, Duration, LogRedactions) {
        let start = Instant::now();
        let (options, secrets) = {
            let shared = self.shared.lock().unwrap();
            let name = &loaded.meta.name;
            (shared.options.get(name).cloned().unwrap_or_default(),
             shared.secrets.get(name).cloned().unwrap_or_default())
        };
        let timeout = kind.timeout(&loaded.meta);
        let deadline = self.guard.arm(timeout);
        let http = CallHttp::new(self.http.clone(), &loaded.meta.net, deadline, matches!(kind, CallKind::Action), &secrets);
        let mut result = loaded.ctx.with(|c| {
            let err = |e| exception_message(&c, e);
            let exports = loaded.exports.clone().restore(&c).map_err(err)?;
            let ctx = call_context(&c, raw, clipboard, &options, &secrets, &http).map_err(err)?;
            call(&c, &exports, ctx, &http)
        });
        // 通信が期限を過ぎて戻り, JSがそのままreturnした場合も時間切れにする.
        let expired = self.guard.check() || self.guard.fired.load(Ordering::SeqCst);
        self.guard.disarm();
        if expired {
            result = Err(timeout_error(timeout));
        } else if let Err(err) = &mut result {
            *err = http.redact(err);
        }
        let (logs, log_redactions) = http.finish();
        (result, logs, start.elapsed(), log_redactions)
    }

    fn search(
        &self, exts: &HashMap<String, Loaded>, keyword: &str, query: &str,
        clipboard: Option<String>, generation: u64,
    ) -> SearchResult {
        let kw = keyword.to_lowercase();
        let loaded = exts.values().filter(|l| l.meta.keyword.to_lowercase() == kw)
            .min_by(|a, b| a.meta.name.cmp(&b.meta.name));
        let Some(l) = loaded.filter(|l| !l.meta.items) else {
            return SearchResult { generation, rows: vec![], failed: false, http: vec![], log_redactions: LogRedactions::default() };
        };
        let cb = if l.meta.clipboard { clipboard.unwrap_or_default() } else { String::new() };
        let (rows, http, _, mut log_redactions) = self.invoke(l, CallKind::Search, query, Some(&cb), |c, exports, ctx, _| {
            let err = |e| exception_message(c, e);
            let f: Function = exports.get("search").map_err(err)?;
            let v: Value = f.call((query.trim(), ctx)).map_err(err)?;
            if !v.is_array() {
                return Err("返り値が配列ではない".into());
            }
            let json = c.json_stringify(v).map_err(err)?;
            let json = json.map(|s| s.to_string().unwrap_or_default()).unwrap_or_default();
            let v: serde_json::Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
            Ok(rows_from_json(&v, exports))
        });
        let failed = rows.is_err();
        let rows = rows.unwrap_or_else(|err| {
            let label = if l.meta.title.is_empty() { &l.meta.name } else { &l.meta.title };
            vec![ExtRow::error(label, &short_error(&err))]
        });
        log_redactions.retain_for(std::iter::once(query).chain(rows.iter().flat_map(|row| {
            [&*l.meta.title, &row.id, &row.title, &row.subtitle, &row.copy].into_iter()
                .chain(row.actions.iter().map(|a| a.title.as_str()))
                .chain(row.copies.iter().map(|c| c.label.as_str()))
        })));
        SearchResult { generation, rows, failed, http, log_redactions }
    }

    fn items(&self, loaded: Option<&Loaded>, clipboard: Option<String>) -> ItemsResult {
        let start = Instant::now();
        let mut skipped = Vec::new();
        let Some(l) = loaded.filter(|l| l.meta.items) else {
            return ItemsResult {
                rows: Err("itemsがexportされていない".into()), skipped, http: vec![], elapsed: start.elapsed(),
                log_redactions: LogRedactions::default(),
            };
        };
        let clip = l.meta.clipboard.then(|| clipboard.as_deref().unwrap_or_default());
        let (rows, http, elapsed, mut log_redactions) = self.invoke(l, CallKind::Items, "", clip, |c, exports, ctx, _| {
            let err = |e| exception_message(c, e);
            let f: Function = exports.get("items").map_err(err)?;
            let value: Value = f.call((ctx,)).map_err(err)?;
            let items = value.as_array().ok_or("返り値が配列ではない")?;
            let mut rows = Vec::new();
            for i in 0..array_len(items).map_err(err)? {
                if self.guard.check() {
                    break;
                }
                let mut record_skip = |reason: &str| {
                    if skipped.len() < 5 {
                        skipped.push((i + 1, reason.to_owned()));
                    }
                };
                let item = items.get::<Value>(i).and_then(|value| {
                    let obj = value.as_object().ok_or_else(|| rquickjs::Error::new_from_js("item", "object"))?;
                    let mut item = read_item(obj)?;
                    item.actions = read_item_actions(obj, exports, self.guard, &mut record_skip);
                    Ok(item)
                });
                match item {
                    Ok(item) => rows.push(item),
                    Err(e) if self.guard.fired.load(Ordering::SeqCst) => return Err(err(e)),
                    Err(e) => record_skip(&err(e)),
                }
                if rows.len() == MAX_LIST_ENTRIES {
                    break;
                }
            }
            Ok(rows)
        });
        for (_, reason) in &mut skipped {
            *reason = short_error(&log_redactions.redact(reason));
        }
        log_redactions.retain_for(rows.iter().flatten().flat_map(|row| {
            [&*l.meta.title, &row.id, &row.title, &row.subtitle, &row.value].into_iter()
                .chain(row.actions.iter().map(|a| a.title.as_str()))
        }));
        ItemsResult { rows: rows.map_err(|err| short_error(&err)), skipped, http, elapsed, log_redactions }
    }

    fn action(&self, loaded: Option<&Loaded>, index: usize, row: ActionRow) -> ActionResult {
        let start = Instant::now();
        let (result, http, elapsed, _) = match (loaded, row.actions.get(index)) {
            (Some(l), Some(action)) => self.invoke(l, CallKind::Action, "", None, |c, exports, ctx, _| {
                let err = |e| exception_message(c, e);
                let f: Function = exports.get(action.run.as_str()).map_err(err)?;
                let value: Value = f.call((row_object(c, &row).map_err(err)?, ctx)).map_err(err)?;
                action_outcome(&value).map_err(err)
            }),
            _ => (Err("action not found".into()), vec![], start.elapsed(), LogRedactions::default()),
        };
        ActionResult { result, http, elapsed }
    }

    fn detail(&self, loaded: Option<&Loaded>, row: ActionRow) -> DetailResult {
        let start = Instant::now();
        let (result, http, elapsed, _) = match loaded.filter(|l| l.meta.detail) {
            Some(l) => self.invoke(l, CallKind::Detail, "", None, |c, exports, ctx, _| {
                let err = |e| exception_message(c, e);
                let f: Function = exports.get("detail").map_err(err)?;
                let value: Value = f.call((row_object(c, &row).map_err(err)?, ctx)).map_err(err)?;
                let text = value.as_string().ok_or("detail must return text")?;
                Ok(text.to_string().map_err(err)?.chars().take(4000).collect())
            }),
            None => (Err("detail not found".into()), vec![], start.elapsed(), LogRedactions::default()),
        };
        DetailResult { result, http, elapsed }
    }
}

fn call_context<'js>(
    c: &Ctx<'js>, raw: &str, clipboard: Option<&str>, options: &SettingValues,
    secrets: &SettingValues, http: &CallHttp<'_>,
) -> rquickjs::Result<Object<'js>> {
    let ctx = Object::new(c.clone())?;
    if let Some(text) = clipboard {
        ctx.set("clipboard", text)?;
    }
    ctx.set("raw", raw)?;
    let opts = Object::new(c.clone())?;
    let settings = Object::new_proto(c.clone(), None)?;
    for (key, value) in options {
        opts.set(key.as_str(), value.as_str())?;
        settings.set(key.as_str(), value.as_str())?;
    }
    for (key, value) in secrets {
        settings.set(key.as_str(), value.as_str())?;
    }
    ctx.set("options", opts)?;
    ctx.set("settings", settings)?;
    ctx.set("http", http.function(c)?)?;
    Ok(ctx)
}

fn row_object<'js>(c: &Ctx<'js>, row: &ActionRow) -> rquickjs::Result<Object<'js>> {
    let obj = Object::new(c.clone())?;
    obj.set("id", row.id.as_str())?;
    obj.set("title", row.title.as_str())?;
    obj.set("subtitle", row.subtitle.as_str())?;
    obj.set("value", row.value.as_str())?;
    let kind = match row.kind {
        ItemKind::File => "file",
        ItemKind::Folder => "folder",
        ItemKind::App => "app",
        ItemKind::Url => "url",
        ItemKind::Text => "text",
    };
    obj.set("kind", kind)?;
    Ok(obj)
}

fn string_field(obj: &Object<'_>, key: &'static str) -> rquickjs::Result<Option<String>> {
    let value: Value = obj.get(key)?;
    if value.is_undefined() {
        return Ok(None);
    }
    let s = value.as_string().ok_or_else(|| rquickjs::Error::new_from_js(key, "string"))?;
    Ok(Some(s.to_string()?))
}

fn action_outcome(value: &Value<'_>) -> rquickjs::Result<ActionOutcome> {
    if value.is_undefined() || value.is_null() {
        return Ok(ActionOutcome::default());
    }
    if let Some(s) = value.as_string() {
        return Ok(ActionOutcome { message: s.to_string()?, ..ActionOutcome::default() });
    }
    let obj = value.as_object().filter(|_| !value.is_array() && !value.is_function() && !value.is_promise())
        .ok_or_else(|| rquickjs::Error::new_from_js("action result", "text or object"))?;
    Ok(ActionOutcome {
        message: string_field(obj, "message")?.unwrap_or_default(),
        refresh: obj.get::<_, Option<bool>>("refresh")?.unwrap_or(false),
        close: obj.get::<_, Option<bool>>("close")?.unwrap_or(false),
    })
}

fn read_item(item: &Object<'_>) -> rquickjs::Result<ExtItem> {
    let field = |key| string_field(item, key);
    let title = field("title")?.filter(|s| !s.trim().is_empty())
        .ok_or_else(|| rquickjs::Error::new_from_js("empty or missing title", "non-empty title"))?;
    let kind = match field("kind")?.as_deref() {
        Some("file") => ItemKind::File,
        Some("folder") => ItemKind::Folder,
        Some("app") => ItemKind::App,
        Some("url") => ItemKind::Url,
        Some("text") | None => ItemKind::Text,
        Some(kind) => return Err(rquickjs::Error::new_from_js_message("kind", "list item kind", kind)),
    };
    let words: Value = item.get("words")?;
    let words = if words.is_undefined() {
        Vec::new()
    } else {
        let words = words.as_array().ok_or_else(|| rquickjs::Error::new_from_js("words", "string array"))?;
        let len = array_len(words)?;
        (0..len).map(|i| words.get(i)).collect::<rquickjs::Result<Vec<_>>>()?
    };
    Ok(ExtItem {
        id: field("id")?.unwrap_or_default(),
        subtitle: field("subtitle")?.unwrap_or_default(),
        value: field("value")?.unwrap_or_else(|| title.clone()),
        title,
        words,
        kind,
        actions: vec![],
    })
}

fn read_item_actions<'js>(
    item: &Object<'js>, exports: &Object<'js>, guard: &Guard, skip: &mut impl FnMut(&str),
) -> Vec<ExtAction> {
    let value: Value = match item.get("actions") {
        Ok(value) => value,
        Err(e) => {
            skip(&exception_message(item.ctx(), e));
            return vec![];
        }
    };
    if value.is_undefined() {
        return vec![];
    }
    let Some(array) = value.as_array() else {
        skip("actions must be an array");
        return vec![];
    };
    let len = match array_len(array) {
        Ok(len) => len,
        Err(e) => {
            skip(&exception_message(item.ctx(), e));
            return vec![];
        }
    };
    let mut actions = Vec::new();
    for i in 0..len {
        if guard.check() {
            break;
        }
        let action = (|| {
            let obj: Object = array.get(i)?;
            let title: String = obj.get("title")?;
            let run: String = obj.get("run")?;
            Ok::<_, rquickjs::Error>(ExtAction { title, run })
        })();
        match action {
            Ok(action) if has_action(exports, &action.run) => actions.push(action),
            Ok(action) => skip(&format!("action \"{}\" is not an exported function", action.run)),
            Err(e) => skip(&exception_message(item.ctx(), e)),
        }
    }
    actions
}

fn has_action(exports: &Object<'_>, run: &str) -> bool {
    exports.get::<_, Value>(run).is_ok_and(|value| value.is_function())
}

fn array_len(array: &rquickjs::Array<'_>) -> rquickjs::Result<usize> {
    let len: f64 = array.as_object().get("length")?;
    Ok(len as usize)
}

fn rows_from_json(v: &serde_json::Value, exports: &Object<'_>) -> Vec<ExtRow> {
    let s = |o: &serde_json::Value, k: &str| o.get(k).and_then(|x| x.as_str()).map(|x| x.to_string());
    let nonempty = |o: &serde_json::Value, k: &str| s(o, k).filter(|x| !x.is_empty());
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|o| {
                    let title = s(o, "title")?;
                    let copy = s(o, "copy");
                    let copy_explicit = copy.is_some();
                    let copy = copy.unwrap_or_else(|| title.clone());
                    let flag = |o: &serde_json::Value, k: &str| o.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
                    let band = o
                        .get("band")
                        .and_then(|b| b.as_array())
                        .map(|b| b.iter().take(64).map(|g| Seg { label: s(g, "label").unwrap_or_default(), bits: s(g, "bits").unwrap_or_default(), kind: s(g, "kind").unwrap_or_default(), gap: flag(g, "gap"), bad: flag(g, "bad") }).collect())
                        .unwrap_or_default();
                    let copies = o.get("copies").and_then(|a| a.as_array()).into_iter().flatten()
                        .filter_map(|item| Some(ExtCopy { label: nonempty(item, "label")?, text: nonempty(item, "copy")? }))
                        .take(16)
                        .collect();
                    let guide = o.get("guide").and_then(|a| a.as_array()).into_iter().flatten()
                        .filter_map(|part| {
                            let text = s(part, "text")?;
                            let state = match part.get("state").and_then(|v| v.as_str()) {
                                Some(state @ ("now" | "done")) => state,
                                _ => "",
                            };
                            Some(GuidePart { text, state: state.into() })
                        })
                        .take(16)
                        .collect();
                    let actions = o.get("actions").and_then(|a| a.as_array()).into_iter().flatten()
                        .filter_map(|action| {
                            let title = s(action, "title")?;
                            let run = s(action, "run")?;
                            has_action(exports, &run).then_some(ExtAction { title, run })
                        }).collect();
                    Some(ExtRow {
                        id: s(o, "id").unwrap_or_default(), actions,
                        title, copy, copy_explicit, copies, hint: nonempty(o, "hint"), guide, band,
                        complete: nonempty(o, "complete"), bad: flag(o, "bad"),
                        subtitle: s(o, "subtitle").unwrap_or_default(), url: nonempty(o, "url"), fill: nonempty(o, "fill"),
                    })
                })
                .take(MAX_ROWS)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
