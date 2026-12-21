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
//! 拡張ごとに検索, 詳細, 一覧と操作を別のスレッドで動かす. 各スレッドが独自の`Runtime`を持つ.
//! 呼ぶ側は`ExtHost`から結果を`Receiver`で受ける.

use rquickjs::{Context, Ctx, Function, Module, Object, Persistent, Runtime, Value};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod data;
mod declarations;
pub use declarations::{blocked_program, is_absolute_program_path, RunSpec};
mod files;
pub use files::{FileEntry, FileKind, FilePath, FileServices, FileSpec, MAX_FILE_LOCATIONS};
mod host;
pub use host::{Access, ExtHost, ExtensionFile, PermissionChanges};
mod http;
use http::{without_query, CallHttp, Redaction};
pub use http::{CancelToken, Http, HttpLog, HttpRequest, HttpResponse, LogRedactions, RequestUrl, MAX_HTTP_RESPONSE_BYTES};
pub mod presentation;
mod rows;
pub use rows::{ItemWord, ListOptions, RowIcon, RowStyle, RowTag, Selection, retained_selection};
mod run;
pub use run::{windows_command_line, RunCommand, RunError, RunResult};
pub mod secrets;
mod services;
use services::{ServiceCall, ServiceSource};
pub use services::{CalendarEvent, CalendarRange, CalendarStatus, ClipboardEntry, ExplorerProcess, Process, ProcessSnapshot, Services};
mod trial;
pub use trial::{test_extension, ExampleReport, ItemFilter, SourceLine, TestError, TestMeta, TestOptions, TestReport, TestRow};
mod windows;
pub use windows::{Arrangement, Display, Window, WindowPlacement, WindowState};

/// 返す行の最大数
pub const MAX_ROWS: usize = 200;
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
    pub api: u32,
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
    pub items_refresh_open: bool,
    pub refresh_after_action: bool,
    pub settings: Vec<SettingSpec>,
    pub net: Vec<String>,
    pub uses: Vec<String>,
    pub run: Vec<RunSpec>,
    pub files: Vec<FileSpec>,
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

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum ItemKind {
    File,
    Folder,
    App,
    Url,
    Text,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ExtItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub words: Vec<ItemWord>,
    pub kind: ItemKind,
    pub kind_explicit: bool,
    pub style: RowStyle,
    pub value: String,
    pub actions: Vec<ExtAction>,
    pub process_snapshot: Option<ProcessSnapshot>,
}

pub struct ItemsResult {
    pub rows: Result<Vec<ExtItem>, String>,
    pub file_issue: Option<(String, hikidashi_core::ext_view::FileIssue)>,
    pub file_reads: BTreeMap<String, u64>,
    pub skipped: Vec<(usize, String)>,
    pub warnings: Vec<String>,
    pub options: ListOptions,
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
    pub style: RowStyle,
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
    pub process_snapshot: Option<ProcessSnapshot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ExtAction {
    pub title: String,
    pub run: String,
    pub confirm: Option<String>,
}

/// 操作と詳細に渡す行. `actions`はホスト側で関数を選ぶために使う.
#[derive(Clone, Debug, Eq)]
pub struct ActionRow {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub value: String,
    pub kind: ItemKind,
    pub actions: Vec<ExtAction>,
    pub process_snapshot: Option<ProcessSnapshot>,
}

impl PartialEq for ActionRow {
    fn eq(&self, other: &Self) -> bool {
        // 行に表示していないプロセスが変わっても, 選んでいる行は同じ.
        self.id == other.id && self.title == other.title && self.subtitle == other.subtitle
            && self.value == other.value && self.kind == other.kind && self.actions == other.actions
    }
}

impl From<&ExtRow> for ActionRow {
    fn from(row: &ExtRow) -> Self {
        Self {
            id: row.id.clone(), title: row.title.clone(), subtitle: row.subtitle.clone(),
            value: row.copy.clone(), kind: ItemKind::Text, actions: row.actions.clone(),
            process_snapshot: row.process_snapshot.clone(),
        }
    }
}

impl From<&ExtItem> for ActionRow {
    fn from(row: &ExtItem) -> Self {
        Self {
            id: row.id.clone(), title: row.title.clone(), subtitle: row.subtitle.clone(),
            value: row.value.clone(), kind: row.kind.clone(), actions: row.actions.clone(),
            process_snapshot: row.process_snapshot.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionOutcome {
    pub message: String,
    pub refresh: bool,
    pub close: bool,
    pub effect: Option<ActionEffect>,
    pub process_snapshot: Option<ProcessSnapshot>,
    data: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionEffect {
    ChatGpt(String),
    Paste(String),
    Kill(Vec<u32>),
    Open(String),
    System(SystemEffect),
    CalendarOpen(String),
    Start(RunCommand),
    ClipboardHistory(ClipboardHistoryEffect),
    Arrange(Arrangement),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardHistoryEffect {
    Paste(u64),
    Copy(u64),
    Delete(u64),
}

impl ClipboardHistoryEffect {
    pub fn name(self) -> &'static str {
        match self {
            Self::Paste(_) => "paste",
            Self::Copy(_) => "copy",
            Self::Delete(_) => "delete",
        }
    }

    pub fn id(self) -> u64 {
        match self {
            Self::Paste(id) | Self::Copy(id) | Self::Delete(id) => id,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemEffect {
    DisplayOff,
    Lock,
}

impl SystemEffect {
    pub fn name(self) -> &'static str {
        match self {
            Self::DisplayOff => "displayOff",
            Self::Lock => "lock",
        }
    }
}

pub struct ActionResult {
    pub result: Result<ActionOutcome, String>,
    pub http: Vec<HttpLog>,
    pub elapsed: Duration,
    pub log_redactions: LogRedactions,
}

pub struct DetailResult {
    pub cancelled: bool,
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
            actions: vec![], copy_explicit: false, style: RowStyle::default(), process_snapshot: Default::default(),
        }
    }
}

/// `search`の結果. `generation`は呼んだときに渡した値
#[derive(Clone, Debug)]
pub struct SearchResult {
    pub cancelled: bool,
    /// 実行にかかった時間. `search`を始められなかったときはNone.
    pub elapsed: Option<Duration>,
    pub generation: u64,
    pub rows: Vec<ExtRow>,
    pub options: ListOptions,
    pub warnings: Vec<String>,
    pub failed: bool,
    pub http: Vec<HttpLog>,
    pub log_redactions: LogRedactions,
}

pub type SettingValues = BTreeMap<String, String>;
pub type Options = BTreeMap<String, SettingValues>;

#[derive(Default)]
struct Settings {
    options: Options,
    secrets: Options,
}

/// 実行中の読み込みや呼び出しの締め切りと打ち切りの印.
#[derive(Default)]
struct Guard {
    active: RefCell<Option<(Instant, Arc<AtomicBool>)>>,
    diagnostics: bool,
}

impl Guard {
    fn runtime(diagnostics: bool) -> Result<(Runtime, Rc<Self>), String> {
        let rt = Runtime::new().map_err(|e| e.to_string())?;
        rt.set_memory_limit(MEMORY_LIMIT);
        let guard = Rc::new(Self { diagnostics, ..Self::default() });
        let interrupt = guard.clone();
        rt.set_interrupt_handler(Some(Box::new(move || interrupt.check())));
        Ok((rt, guard))
    }

    fn arm(&self, timeout: Duration, cancel: &Arc<AtomicBool>) -> Instant {
        let deadline = Instant::now() + timeout;
        *self.active.borrow_mut() = Some((deadline, cancel.clone()));
        deadline
    }

    fn disarm(&self) {
        self.active.borrow_mut().take();
    }

    fn check(&self) -> bool {
        self.active.borrow().as_ref().is_some_and(|(deadline, cancel)| {
            cancel.load(Ordering::Acquire) || Instant::now() >= *deadline
        })
    }

    fn load<T>(&self, cancel: &Arc<AtomicBool>, load: impl FnOnce() -> Result<T, Failure>) -> Result<T, Failure> {
        self.arm(LOAD_TIMEOUT, cancel);
        let result = load();
        let interrupted = self.check();
        self.disarm();
        if interrupted { Err(timeout_error(LOAD_TIMEOUT).into()) } else { result }
    }
}

struct Loaded {
    exports: Persistent<Object<'static>>,
    ctx: Context,
}

#[derive(Debug)]
struct Failure {
    message: String,
    exception: Option<(String, String)>,
    file_issue: Option<(String, hikidashi_core::ext_view::FileIssue)>,
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self { message, exception: None, file_issue: None }
    }
}

impl From<&str> for Failure {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

fn describe(ctx: &Ctx<'_>, guard: &Guard, e: rquickjs::Error) -> Failure {
    if guard.check() {
        let _ = ctx.catch();
        return timeout_error(LOAD_TIMEOUT).into();
    }
    let mut error = exception_failure(ctx, e, guard.diagnostics);
    if !guard.diagnostics {
        error.message = short_error(&error.message);
    }
    error
}

fn timeout_error(timeout: Duration) -> String {
    format!("時間切れ({}ms)", timeout.as_millis())
}

fn exception_failure(ctx: &Ctx<'_>, e: rquickjs::Error, diagnostics: bool) -> Failure {
    if !matches!(e, rquickjs::Error::Exception) {
        return e.to_string().into();
    }
    failure_from_exception(ctx.catch(), diagnostics)
}

fn failure_from_exception(value: Value<'_>, diagnostics: bool) -> Failure {
    let error = value.as_exception();
    let message = error.and_then(|e| e.message())
        .or_else(|| value.as_string().and_then(|s| s.to_string().ok()))
        .unwrap_or_else(|| "例外".into());
    let exception = if diagnostics {
        error.map(|e| {
            let name = e.get::<_, String>("name").unwrap_or_else(|_| "Error".into());
            (name, e.stack().unwrap_or_default())
        })
    } else {
        None
    };
    Failure { message, exception, file_issue: None }
}

fn exception_message(ctx: &Ctx<'_>, e: rquickjs::Error) -> String {
    exception_failure(ctx, e, false).message
}

fn short_error(msg: &str) -> String {
    let line = msg.lines().next().unwrap_or("").trim();
    let mut out: String = line.chars().take(120).collect();
    if line.chars().count() > 120 {
        out.push('…');
    }
    out
}

fn load_module(rt: &Runtime, guard: &Guard, file: &str, source: &str) -> Result<Loaded, Failure> {
    let ctx = Context::full(rt).map_err(|e| e.to_string())?;
    let exports = ctx.with(|c| {
        let d = |e| describe(&c, guard, e);
        let module = Module::declare(c.clone(), file, source).map_err(d)?;
        let (module, ready) = module.eval().map_err(d)?;
        ready.finish::<()>().map_err(d)?;
        Ok::<_, Failure>(Persistent::save(&c, module.namespace().map_err(d)?))
    })?;
    Ok(Loaded { exports, ctx })
}

/// 読み込みの確認画面で使う宣言を読む. 検索や操作は呼ばない.
pub fn inspect_file(path: &std::path::Path) -> Option<ExtMeta> {
    let source = std::fs::read_to_string(path).ok()?;
    inspect_source(path.file_name()?.to_str()?, &source)
}

pub fn inspect_source(file: &str, source: &str) -> Option<ExtMeta> {
    let name = std::path::Path::new(file).file_stem()?.to_str()?;
    let (runtime, guard) = Guard::runtime(false).ok()?;
    guard.load(&Arc::new(AtomicBool::new(false)), || {
        let module = load_module(&runtime, &guard, file, source)?;
        read_meta(&module, &guard, name).map(|(meta, _)| meta)
    }).ok()
}

fn read_meta(loaded: &Loaded, guard: &Guard, name: &str) -> Result<(ExtMeta, Vec<String>), Failure> {
    loaded.ctx.with(|c| {
        let d = |e| describe(&c, guard, e);
        let m = loaded.exports.clone().restore(&c).map_err(d)?;
        let meta: Value = m.get("meta").map_err(|_| "metaがexportされていない")?;
        if meta.is_undefined() {
            return Err("metaがexportされていない".into());
        }
        let items: Value = m.get("items").map_err(d)?;
        let search: Value = m.get("search").map_err(|_| "searchがexportされていない")?;
        let has_items = !items.is_undefined();
        let ignores_search = has_items && !search.is_undefined();
        let detail: Value = m.get("detail").map_err(d)?;
        if has_items {
            items.into_function().ok_or("itemsが関数ではない")?;
        } else {
            search.into_function().ok_or("searchが関数ではない")?;
        }
        // 例の値は例ごとに読む. 循環する値があっても, ほかの宣言の読み込みを妨げない.
        let obj = meta.as_object();
        let has_examples = obj.map(|obj| obj.contains_key("examples")).transpose().map_err(d)?.unwrap_or(false);
        let file_declaration: Value = obj.map(|obj| obj.get("files")).transpose().map_err(d)?
            .unwrap_or_else(|| Value::new_undefined(c.clone()));
        let files = files::read_specs(&file_declaration)?;
        let json = if let Some(obj) = obj.filter(|_| has_examples || !file_declaration.is_undefined()) {
            let declarations = Object::new_proto(c.clone(), None).map_err(d)?;
            for field in ["keyword", "title", "clipboard", "calc", "calcBits", "refresh",
                "refresh_after_action", "settings", "net", "uses", "run", "wait_ms"] {
                declarations.set(field, obj.get::<_, Value>(field).map_err(d)?).map_err(d)?;
            }
            c.json_stringify(declarations).map_err(d)?
        } else {
            c.json_stringify(meta.clone()).map_err(d)?
        };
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
        let obj = obj.ok_or("metaがオブジェクトではない")?;
        let api: Value = obj.get("api").map_err(d)?;
        let api = if api.is_undefined() {
            warnings.push("meta.api is missing. Add api: 1 to meta.".into());
            1
        } else {
            match api.as_number() {
                Some(1.0) => 1,
                Some(n) if n.fract() == 0.0 && n >= 2.0 => {
                    return Err(format!("needs a newer Hikidashi (api {n})").into());
                }
                _ => return Err("meta.api must be a positive integer".into()),
            }
        };
        let refresh: Value = obj.get("itemsRefresh").map_err(d)?;
        let items_refresh_open = refresh.as_string().and_then(|s| s.to_string().ok()).as_deref() == Some("open");
        if !refresh.is_undefined() && !items_refresh_open {
            warnings.push("itemsRefresh must be \"open\"".into());
        }
        let settings = read_settings(&v, &mut warnings);
        let net = read_net(&v, &mut warnings);
        let uses = declarations::read_uses(&v, &mut warnings);
        let run = declarations::read_run(&v, &mut warnings)?;
        let mut meta = ExtMeta { name: name.to_string(), api, keyword, title, clipboard, calc, calc_bits,
            items: has_items, ignores_search, refresh_secs, items_refresh_open, refresh_after_action,
            settings, net, uses, run, files, wait_ms: 0, detail: detail.is_function() };
        meta.wait_ms = v.get("wait_ms").and_then(|x| x.as_f64())
            .map_or(if meta.slow_search() { 100 } else { 0 }, |ms| ms.clamp(0.0, 2000.0) as u64);
        Ok((meta, warnings))
    })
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
    settings: &'a Mutex<Settings>,
    meta: &'a ExtMeta,
    cancel: &'a Arc<AtomicBool>,
    http: Option<Arc<dyn Http>>,
    redaction: Redaction,
    services: ServiceSource,
}

type Invocation<T> = (Result<T, Failure>, Vec<HttpLog>, Duration, LogRedactions, BTreeMap<String, u64>);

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
            Self::Search if !meta.slow_search() => SEARCH_TIMEOUT,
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
        call: impl for<'js> FnOnce(&Ctx<'js>, &Object<'js>, Object<'js>, &ServiceCall) -> Result<T, Failure>,
    ) -> Invocation<T> {
        let start = Instant::now();
        let (options, secrets) = {
            let settings = self.settings.lock().unwrap();
            let name = &self.meta.name;
            (settings.options.get(name).cloned().unwrap_or_default(),
             settings.secrets.get(name).cloned().unwrap_or_default())
        };
        let timeout = kind.timeout(self.meta);
        let deadline = self.guard.arm(timeout, self.cancel);
        let http = CallHttp::new(self.http.clone(), &self.meta.net, deadline, self.cancel.clone(),
            matches!(kind, CallKind::Action), &secrets, self.redaction);
        let services = ServiceCall::new(self.services.clone(), deadline, self.cancel.clone(), !matches!(self.redaction, Redaction::Log));
        let mut result = loaded.ctx.with(|c| {
            let err = |e| exception_failure(&c, e, self.guard.diagnostics);
            let exports = loaded.exports.clone().restore(&c).map_err(err)?;
            let ctx = call_context(&c, raw, clipboard, &options, &secrets, &http).map_err(err)?;
            services.install(&ctx, self.meta, matches!(kind, CallKind::Action)).map_err(err)?;
            files::install(&services, &ctx, self.meta, matches!(kind, CallKind::Items | CallKind::Action)).map_err(err)?;
            call(&c, &exports, ctx, &services)
        });
        let service_timeout = services.take_timeout();
        http.extend_redactions(services.take_redactions());
        // 通信が期限を過ぎて戻り, JSがそのままreturnした場合も時間切れにする.
        let interrupted = self.guard.check();
        self.guard.disarm();
        if self.cancel.load(Ordering::Acquire) {
            result = Err("cancelled".into());
        } else if interrupted {
            if let Some((message, file_issue)) = service_timeout {
                match &mut result {
                    Err(err) if err.message == message => err.file_issue = file_issue,
                    _ => result = Err(Failure { message, exception: Some(("Error".into(), String::new())), file_issue }),
                }
            } else {
                result = Err(timeout_error(timeout).into());
            }
        } else if !self.guard.diagnostics {
            // 試しの報告は操作と詳細にも渡った値をまとめて伏せる.
            if let Err(err) = &mut result {
                err.message = http.redact(&err.message);
            }
        }
        let (logs, log_redactions) = http.finish();
        (result, logs, start.elapsed(), log_redactions, services.take_file_reads())
    }

    fn search(&self, loaded: &Loaded, query: &str, clipboard: Option<String>, generation: u64) -> SearchResult {
        let mut warnings = Vec::new();
        let (result, http, elapsed, mut log_redactions, _) = self.search_rows(loaded, query, clipboard.as_deref(), &mut warnings);
        let failed = result.is_err();
        let (rows, options) = result.unwrap_or_else(|err| (vec![search_error(self.meta, &err.message)], ListOptions::default()));
        redact_warnings(&mut warnings, &log_redactions);
        log_redactions.retain_for(std::iter::once(query).chain(rows.iter().flat_map(|row| {
            [&*self.meta.title, &row.id, &row.title, &row.subtitle, &row.copy].into_iter()
                .chain(row.actions.iter().map(|a| a.title.as_str()))
                .chain(row.copies.iter().map(|c| c.label.as_str()))
        })));
        SearchResult { cancelled: false, elapsed: Some(elapsed), generation, rows, options, warnings, failed, http, log_redactions }
    }

    fn search_rows(&self, loaded: &Loaded, query: &str, clipboard: Option<&str>, warnings: &mut Vec<String>) -> Invocation<(Vec<ExtRow>, ListOptions)> {
        let cb = if self.meta.clipboard { clipboard.unwrap_or_default() } else { "" };
        self.invoke(loaded, CallKind::Search, query, Some(cb), |c, exports, ctx, services| {
            let err = |e| exception_failure(c, e, self.guard.diagnostics);
            let f: Function = exports.get("search").map_err(err)?;
            let value: Value = f.call((query.trim(), ctx)).map_err(err)?;
            let (array, options) = read_list(&value, err)?;
            let json = json_value(array.into_value()).map_err(err)?;
            let rows = json.as_array().ok_or("返り値が配列ではない")?;
            if self.guard.diagnostics && rows.iter().any(|row| !row.get("title").is_some_and(serde_json::Value::is_string)) {
                return Err("row title must be a string".into());
            }
            let mut rows = rows_from_json(rows, exports, warnings);
            let snapshot = services.take_processes();
            for row in &mut rows {
                row.process_snapshot = snapshot.clone();
            }
            Ok((rows, options))
        })
    }

    fn items(&self, loaded: &Loaded, clipboard: Option<String>) -> ItemsResult {
        let mut skipped = Vec::new();
        let mut warnings = Vec::new();
        let (result, http, elapsed, mut log_redactions, file_reads) = self.items_rows(loaded, clipboard.as_deref(), &mut skipped, &mut warnings);
        for (_, reason) in &mut skipped {
            *reason = short_error(&log_redactions.redact(reason));
        }
        redact_warnings(&mut warnings, &log_redactions);
        if let Ok((rows, _)) = &result {
            log_redactions.retain_for(rows.iter().flat_map(|row| {
                [&*self.meta.title, &row.id, &row.title, &row.subtitle, &row.value].into_iter()
                    .chain(row.actions.iter().map(|a| a.title.as_str()))
            }));
        }
        let (rows, options, file_issue) = match result {
            Ok((rows, options)) => (Ok(rows), options, None),
            Err(err) => (Err(short_error(&err.message)), ListOptions::default(), err.file_issue),
        };
        ItemsResult { rows, file_issue, file_reads, options, skipped, warnings, http, elapsed, log_redactions }
    }

    fn items_rows(&self, loaded: &Loaded, clipboard: Option<&str>, skipped: &mut Vec<(usize, String)>, warnings: &mut Vec<String>) -> Invocation<(Vec<ExtItem>, ListOptions)> {
        let clip = self.meta.clipboard.then(|| clipboard.unwrap_or_default());
        self.invoke(loaded, CallKind::Items, "", clip, |c, exports, ctx, services| {
            let err = |e| exception_failure(c, e, self.guard.diagnostics);
            let f: Function = exports.get("items").map_err(err)?;
            let value: Value = f.call((ctx,)).map_err(|error| {
                if !error.is_exception() {
                    return err(error);
                }
                let thrown = c.catch();
                let file_issue = services.file_issue(&thrown);
                Failure { file_issue, ..failure_from_exception(thrown, self.guard.diagnostics) }
            })?;
            let (items, options) = read_list(&value, err)?;
            let mut rows = Vec::new();
            for i in 0..array_len(&items).map_err(err)? {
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
                    let mut warn = |message| row_warning(warnings, i, message);
                    let style = read_fields(obj, rows::STYLE_FIELDS.into_iter().filter(|key| *key != "bold"),
                        |key, err| {
                            if err.is_exception() {
                                let _ = c.catch();
                            }
                            warn(format!("invalid {key}"));
                        });
                    item.style = RowStyle::read(&style, &item.title, &item.subtitle, true, &mut warn);
                    Ok(item)
                });
                match item {
                    Ok(item) => rows.push(item),
                    Err(e) if self.guard.check() => return Err(err(e)),
                    Err(e) if self.guard.diagnostics => {
                        if matches!(&e, rquickjs::Error::FromJs { from: "title" | "empty or missing title", .. }) {
                            return Err("row title must be a string".into());
                        }
                        record_skip(&err(e).message);
                    }
                    Err(e) => record_skip(&err(e).message),
                }
                if rows.len() == MAX_LIST_ENTRIES {
                    break;
                }
            }
            let snapshot = services.take_processes();
            for row in &mut rows {
                row.process_snapshot = snapshot.clone();
            }
            Ok((rows, options))
        })
    }

    fn action(&self, loaded: &Loaded, index: usize, row: ActionRow) -> ActionResult {
        let (result, http, elapsed, mut log_redactions, _) = self.run_action(loaded, index, row);
        let url = match &result {
            Ok(ActionOutcome { effect: Some(ActionEffect::Open(url)), .. }) => Some(without_query(url)),
            _ => None,
        };
        log_redactions.retain_for(url.into_iter());
        ActionResult { result: result.map_err(|err| err.message), http, elapsed, log_redactions }
    }

    fn run_action(&self, loaded: &Loaded, index: usize, row: ActionRow) -> Invocation<ActionOutcome> {
        let action = &row.actions[index];
        self.invoke(loaded, CallKind::Action, "", None, |c, exports, ctx, services| {
            let err = |e| exception_failure(c, e, self.guard.diagnostics);
            let f: Function = exports.get(action.run.as_str()).map_err(err)?;
            let value: Value = f.call((row_object(c, &row).map_err(err)?, ctx)).map_err(err)?;
            action_outcome(&value, self.meta, services).map_err(err)
        })
    }

    fn detail(&self, loaded: &Loaded, row: ActionRow) -> DetailResult {
        let (result, http, elapsed, _, _) = self.run_detail(loaded, row);
        DetailResult { cancelled: false, result: result.map_err(|err| err.message), http, elapsed }
    }

    fn run_detail(&self, loaded: &Loaded, row: ActionRow) -> Invocation<String> {
        self.invoke(loaded, CallKind::Detail, "", None, |c, exports, ctx, _| {
            let err = |e| exception_failure(c, e, self.guard.diagnostics);
            let f: Function = exports.get("detail").map_err(err)?;
            let value: Value = f.call((row_object(c, &row).map_err(err)?, ctx)).map_err(err)?;
            let text = value.as_string().ok_or("detail must return text")?;
            Ok(text.to_string().map_err(err)?.chars().take(4000).collect())
        })
    }
}

fn search_error(meta: &ExtMeta, err: &str) -> ExtRow {
    let label = if meta.title.is_empty() { &meta.name } else { &meta.title };
    ExtRow::error(label, &short_error(err))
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

fn action_outcome(value: &Value<'_>, meta: &ExtMeta, services: &ServiceCall) -> rquickjs::Result<ActionOutcome> {
    if value.is_undefined() || value.is_null() {
        return Ok(ActionOutcome::default());
    }
    if let Some(s) = value.as_string() {
        return Ok(ActionOutcome { message: s.to_string()?, ..ActionOutcome::default() });
    }
    let obj = value.as_object().filter(|_| !value.is_array() && !value.is_function() && !value.is_promise())
        .ok_or_else(|| rquickjs::Error::new_from_js("action result", "text or object"))?;
    let mut effect = None;
    for key in ["chatgpt", "paste", "kill", "open", "system", "calendar", "start", "clipboardHistory"] {
        let value: Value = obj.get(key)?;
        if !value.is_undefined() && effect.replace((key, value)).is_some() {
            return Err(rquickjs::Exception::throw_message(obj.ctx(),
                "Return only one of chatgpt, paste, kill, open, system, calendar, start, clipboardHistory."));
        }
    }
    let arrange: Value = obj.get("arrange")?;
    let data = data::encode(obj.get("data")?)?;
    if !arrange.is_undefined() {
        let fail = |msg| rquickjs::Exception::throw_message(obj.ctx(), msg);
        if effect.is_some() {
            return Err(fail("Return arrange with no other action effect except data."));
        }
        if !meta.uses.iter().any(|name| name == "windows") {
            return Err(fail("Add \"windows\" to meta.uses."));
        }
        let name = string_field(obj, "name")?.unwrap_or_else(|| meta.title.clone());
        let arrangement = windows::read_arrangement(name, &arrange)?;
        return Ok(ActionOutcome { effect: Some(ActionEffect::Arrange(arrangement)), data, ..ActionOutcome::default() });
    }
    if let Some((key, value)) = effect {
        let effect = read_action_effect(key, &value, meta, services)?;
        let (close, process_snapshot) = if key == "kill" {
            (obj.get::<_, Option<bool>>("close")?.unwrap_or(false), services.take_processes())
        } else {
            (false, None)
        };
        return Ok(ActionOutcome { effect: Some(effect), close, process_snapshot, data, ..ActionOutcome::default() });
    }
    Ok(ActionOutcome {
        message: string_field(obj, "message")?.unwrap_or_default(),
        refresh: obj.get::<_, Option<bool>>("refresh")?.unwrap_or(false),
        close: obj.get::<_, Option<bool>>("close")?.unwrap_or(false),
        data,
        ..ActionOutcome::default()
    })
}

fn read_action_effect(key: &str, value: &Value<'_>, meta: &ExtMeta, services: &ServiceCall) -> rquickjs::Result<ActionEffect> {
    let fail = |message: &str| rquickjs::Exception::throw_message(value.ctx(), message);
    let required = match key {
        "chatgpt" | "kill" | "calendar" => Some(key),
        "clipboardHistory" => Some("clipboard-history"),
        _ => None,
    };
    if let Some(service) = required.filter(|service| !meta.uses.iter().any(|name| name == service)) {
        return Err(fail(&format!("Add \"{service}\" to meta.uses.")));
    }
    let text = || value.as_string().ok_or_else(|| fail(&format!("{key} must be a string.")))?.to_string();
    Ok(match key {
        "chatgpt" => ActionEffect::ChatGpt(text()?),
        "paste" => ActionEffect::Paste(text()?),
        "kill" => {
            let invalid_pid = || fail("kill must be an array of process IDs.");
            let array = value.as_array().ok_or_else(invalid_pid)?;
            let mut pids = Vec::new();
            for i in 0..array_len(array)? {
                let pid: Value = array.get(i)?;
                let pid = pid.as_number().filter(|n| n.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(n))
                    .ok_or_else(invalid_pid)?;
                pids.push(pid as u32);
            }
            ActionEffect::Kill(pids)
        }
        "open" => {
            let url = text()?;
            if !action_url_ok(&url) {
                return Err(fail("open must start with https://, http:// or ms-settings:"));
            }
            ActionEffect::Open(url)
        }
        "system" => ActionEffect::System(match text()?.as_str() {
            "displayOff" => SystemEffect::DisplayOff,
            "lock" => SystemEffect::Lock,
            _ => return Err(fail("system must be \"displayOff\" or \"lock\".")),
        }),
        "calendar" => {
            let invalid = || fail("calendar must be an object with a string open ID.");
            let obj = value.as_object().filter(|_| !value.is_array() && !value.is_function() && !value.is_promise())
                .ok_or_else(invalid)?;
            let id: Value = obj.get("open")?;
            ActionEffect::CalendarOpen(id.as_string().ok_or_else(invalid)?.to_string()?)
        }
        "start" => ActionEffect::Start(services.prepare_start(meta, value)?),
        "clipboardHistory" => ActionEffect::ClipboardHistory(read_clipboard_history_effect(value)?),
        _ => unreachable!("unknown action effect"),
    })
}

fn read_clipboard_history_effect(value: &Value<'_>) -> rquickjs::Result<ClipboardHistoryEffect> {
    let invalid = || rquickjs::Exception::throw_message(value.ctx(),
        "clipboardHistory must be an object with one numeric paste, copy, or delete ID.");
    let obj = value.as_object().filter(|_| !value.is_array() && !value.is_function() && !value.is_promise())
        .ok_or_else(invalid)?;
    let mut effect = None;
    for (key, make) in [
        ("paste", ClipboardHistoryEffect::Paste as fn(u64) -> ClipboardHistoryEffect),
        ("copy", ClipboardHistoryEffect::Copy),
        ("delete", ClipboardHistoryEffect::Delete),
    ] {
        let id: Value = obj.get(key)?;
        if !id.is_undefined() {
            let id = id.as_number().filter(|n| n.fract() == 0.0 && (0.0..=9_007_199_254_740_991.0).contains(n))
                .ok_or_else(invalid)?;
            if effect.replace(make(id as u64)).is_some() {
                return Err(invalid());
            }
        }
    }
    effect.ok_or_else(invalid)
}

pub fn action_url_ok(url: &str) -> bool {
    ["https://", "http://", "ms-settings:"].iter().any(|prefix| url.starts_with(prefix))
}

fn read_item(item: &Object<'_>) -> rquickjs::Result<ExtItem> {
    let field = |key| string_field(item, key);
    let title = field("title")?.filter(|s| !s.trim().is_empty())
        .ok_or_else(|| rquickjs::Error::new_from_js("empty or missing title", "non-empty title"))?;
    let declared_kind = field("kind")?;
    let kind = match declared_kind.as_deref() {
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
        (0..len).map(|i| {
            let value = words.get::<Value>(i)?;
            if let Some(text) = value.as_string() {
                return Ok(ItemWord::Text(text.to_string()?));
            }
            let invalid = || rquickjs::Error::new_from_js("words", "string or { word, subtitle }");
            let obj = value.as_object().filter(|_| !value.is_array()).ok_or_else(invalid)?;
            Ok(ItemWord::WithSubtitle {
                word: string_field(obj, "word")?.ok_or_else(invalid)?,
                subtitle: string_field(obj, "subtitle")?.ok_or_else(invalid)?,
            })
        }).collect::<rquickjs::Result<Vec<_>>>()?
    };
    Ok(ExtItem {
        id: field("id")?.unwrap_or_default(),
        subtitle: field("subtitle")?.unwrap_or_default(),
        value: field("value")?.unwrap_or_else(|| title.clone()),
        title,
        words,
        kind,
        kind_explicit: declared_kind.is_some(),
        style: RowStyle::default(),
        actions: vec![],
        process_snapshot: Default::default(),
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
            let confirm = string_field(&obj, "confirm")?.filter(|text| !text.is_empty());
            Ok::<_, rquickjs::Error>(ExtAction { title, run, confirm })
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

fn rows_from_json(rows: &[serde_json::Value], exports: &Object<'_>, warnings: &mut Vec<String>) -> Vec<ExtRow> {
    let s = |o: &serde_json::Value, k: &str| o.get(k).and_then(|x| x.as_str()).map(|x| x.to_string());
    let nonempty = |o: &serde_json::Value, k: &str| s(o, k).filter(|x| !x.is_empty());
    rows.iter().enumerate().filter_map(|(i, o)| {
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
                let confirm = nonempty(action, "confirm");
                has_action(exports, &run).then_some(ExtAction { title, run, confirm })
            }).collect();
        let subtitle = s(o, "subtitle").unwrap_or_default();
        let style = RowStyle::read(o, &title, &subtitle, false, &mut |message| row_warning(warnings, i, message));
        Some(ExtRow {
            id: s(o, "id").unwrap_or_default(), actions,
            title, copy, copy_explicit, copies, hint: nonempty(o, "hint"), guide, band,
            complete: nonempty(o, "complete"), bad: flag(o, "bad"),
            subtitle, style, url: nonempty(o, "url"), fill: nonempty(o, "fill"),
            process_snapshot: Default::default(),
        })
    }).take(MAX_ROWS).collect()
}

fn json_value(value: Value<'_>) -> rquickjs::Result<serde_json::Value> {
    let json = value.ctx().clone().json_stringify(value)?
        .ok_or_else(|| rquickjs::Error::new_from_js("value", "JSON"))?;
    serde_json::from_str(&json.to_string()?).map_err(|err| rquickjs::Error::new_from_js_message("value", "JSON", err.to_string()))
}

fn read_fields(
    object: &Object<'_>, fields: impl IntoIterator<Item = &'static str>,
    mut on_error: impl FnMut(&str, rquickjs::Error),
) -> serde_json::Value {
    let mut values = serde_json::Map::new();
    for key in fields {
        match object.get::<_, Value>(key).and_then(|value| {
            if value.is_undefined() { Ok(None) } else { json_value(value).map(Some) }
        }) {
            Ok(Some(value)) => { values.insert(key.into(), value); }
            Ok(None) => {}
            Err(err) => on_error(key, err),
        }
    }
    serde_json::Value::Object(values)
}

fn read_list<'js>(value: &Value<'js>, err: impl Fn(rquickjs::Error) -> Failure) -> Result<(rquickjs::Array<'js>, ListOptions), Failure> {
    if let Some(array) = value.as_array() {
        return Ok((array.clone(), ListOptions::default()));
    }
    let (object, array) = value.as_object().and_then(|object| {
        Some((object, object.get::<_, Value>("rows").map(|value| value.into_array())))
    }).ok_or("返り値が配列ではない")?;
    let array = array.map_err(&err)?.ok_or("返り値が配列ではない")?;
    let mut error = None;
    let options = read_fields(object, rows::LIST_FIELDS, |key, cause| {
        error.get_or_insert_with(|| {
            let failure = err(cause);
            Failure::from(format!("invalid {key}: {}", failure.message))
        });
    });
    if let Some(error) = error {
        return Err(error);
    }
    Ok((array, ListOptions::read(&options)?))
}

fn row_warning(warnings: &mut Vec<String>, index: usize, message: String) {
    if warnings.len() < 5 {
        warnings.push(format!("row {}: {message}", index + 1));
    }
}

fn redact_warnings(warnings: &mut [String], redactions: &LogRedactions) {
    for warning in warnings {
        *warning = short_error(&redactions.redact(warning));
    }
}

#[cfg(test)]
mod tests;
