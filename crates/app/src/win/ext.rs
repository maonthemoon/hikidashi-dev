//! JavaScriptの拡張(`hikidashi-ext`)をランチャーにつなぐ. 同梱のものは起動時に書き出し, 利用者のものが優先.
//! 検索は専用のスレッドで動き, 結果は`WM_APP_EXT`で窓に知らせる(画面のスレッドでは待たない).

use super::{clipboard, ext_permission::{self, Permissions, Prompt}, lists::Lists, net, secrets, storage};
use hikidashi_core::ext_view::wait_remaining;
use hikidashi_core::help;
use hikidashi_core::router::{Action, Icon, Mode, Row, RowKind, Sym};
use hikidashi_core::scripts as cscripts;
use hikidashi_ext::presentation::{apply_style, enter_runs_action};
use hikidashi_ext::{missing_setting, Access, ActionRow, ExtCopy, ExtHost, ExtMeta, ExtRow, FileSpec, GuidePart, HttpLog, ListOptions, LogRedactions, Options, PermissionChanges, RowStyle, SearchResult, Seg, retained_selection};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, PostMessageW, SetTimer};

/// 拡張の結果が届いた
pub const WM_APP_EXT: u32 = 0x8000 + 43;
pub const WM_APP_EXT_RELOAD: u32 = 0x8000 + 52;
pub(super) const TIMER_SEARCH: usize = 10;

/// exeに埋め込んで配る拡張(ファイル名, 中身)
const BUNDLED: &[(&str, &str)] = &[
    ("mipi.js", include_str!("../../../../extensions/mipi.js")),
    ("kill.js", include_str!("../../../../extensions/kill.js")),
    ("calendar.js", include_str!("../../../../extensions/calendar.js")),
    ("clipboard.js", include_str!("../../../../extensions/clipboard.js")),
    ("workspace.js", include_str!("../../../../extensions/workspace.js")),
];

/// 利用者の拡張のフォルダー(作らない)
pub(super) fn user_dir() -> PathBuf {
    storage::data_dir().join("extensions")
}

/// 書き出す設定に平文で残っている秘密の欄を見分ける.
pub(super) fn secret_setting_keys(name: &str) -> Option<Vec<String>> {
    if name.contains(['\\', '/', ':', '\0']) {
        return None;
    }
    let file = format!("{name}.js");
    let path = user_dir().join(&file);
    let meta = if path.is_file() {
        hikidashi_ext::inspect_file(&path)
    } else {
        BUNDLED.iter().find(|(bundled, _)| *bundled == file)
            .and_then(|(file, source)| hikidashi_ext::inspect_source(file, source))
    };
    let meta = meta?;
    Some(meta.settings.into_iter()
        .filter(|setting| setting.kind == hikidashi_ext::SettingKind::Secret)
        .map(|setting| setting.key).collect())
}

/// 案内やAI向けの仕様書に載せる拡張フォルダーの表記.
pub(super) fn user_dir_display() -> String {
    format!(r"%APPDATA%\{}\extensions", super::APP_NAME)
}

fn write_agents() {
    let write = || -> std::io::Result<()> {
        let exe = std::env::current_exe()?;
        let text = hikidashi_core::aiprompt::extension_agents(&exe.to_string_lossy(), &user_dir_display());
        let dir = user_dir();
        if std::fs::read(dir.join("AGENTS.md")).ok().as_deref() != Some(text.as_bytes()) {
            std::fs::create_dir_all(dir)?;
            storage::write_atomic("extensions/AGENTS.md", text.as_bytes())?;
        }
        Ok(())
    };
    if let Err(err) = write() {
        storage::log(&format!("ext: could not write AGENTS.md: {err}"));
    }
}

/// 同梱の拡張の書き出し先
fn bundled_dir() -> PathBuf {
    storage::install_dir().join("extensions")
}

pub(super) fn is_bundled(path: &Path, source: &str) -> bool {
    BUNDLED.iter().any(|(name, text)| source == *text && path == bundled_dir().join(name))
}

/// 同梱の拡張を書き出す(中身が違うときだけ)
fn write_bundled() {
    let dir = bundled_dir();
    let _ = std::fs::create_dir_all(&dir);
    // 前の版の名前(K50)
    let _ = std::fs::remove_file(dir.join("rffe.js"));
    for (name, text) in BUNDLED {
        let path = dir.join(name);
        if std::fs::read(&path).ok().as_deref() != Some(text.as_bytes()) {
            if let Err(e) = std::fs::write(&path, text) {
                storage::log(&format!("ext: could not write {name}: {e}"));
            }
        }
    }
}

type Slot = Arc<Mutex<Option<Arc<ExtHost>>>>;
type SearchSlot = Arc<Mutex<Option<(u64, ExtMeta, Option<SearchResult>)>>>;

struct DelayedSearch {
    meta: ExtMeta,
    query: String,
    generation: u64,
    sent: bool,
}

pub struct Ext {
    pub(super) settings: ExtSettings,
    result: SearchSlot,
    /// 入っているkeyword(小文字)と, そのとき読んだクリップボードの文字(入った最初に1回だけ読む)
    active: Option<(String, Option<String>)>,
    /// 予定を使う拡張の名前と, その拡張を選んだ最後の一覧の世代.
    calendar_extension: Option<(String, u64)>,
    /// 今の一覧が拡張の行
    pub view: bool,
    prev_view: bool,
    retaining: bool,
    /// 行ごとのEnterでコピーする文字(`view`のとき)
    pub enter_copies: Vec<String>,
    /// 行ごとのメニューのコピー項目, Enterの説明, 題名の位置に描く案内
    pub copies: Vec<Vec<ExtCopy>>,
    pub hints: Vec<Option<String>>,
    pub guides: Vec<Vec<GuidePart>>,
    /// 行ごとの帯, 誤りか, Tabで入れる文字(`view`のとき)
    pub bands: Vec<Vec<Seg>>,
    pub bads: Vec<bool>,
    pub completes: Vec<Option<String>>,
    meta: Option<ExtMeta>,
    rows: Vec<(ActionRow, bool, RowStyle)>,
    display: ListOptions,
    shown_input: String,
    search_failed: bool,
    log_redactions: LogRedactions,
    pub(super) setup: Option<(String, String)>,
    setup_logged: bool,
    pub(super) permission: Option<Prompt>,
    pub(super) file_choice: Option<(ExtMeta, FileSpec)>,
    previous_file_choice: Option<(ExtMeta, FileSpec)>,
    previous_ask: Option<String>,
    pub(super) permission_status: Option<(String, bool)>,
    pub(super) file_choice_status: Option<(String, bool)>,
    input: String,
    input_changed_at: Instant,
    delayed: Option<DelayedSearch>,
    /// 結果を待っている世代
    pending: Option<u64>,
    /// 同じ世代を再検索したときも, 最後に送った要求の通知だけを使う.
    request_id: u64,
    /// ログに書いた内容(同じものは1回だけ)
    logged: Arc<Mutex<HashSet<LogEntry>>>,
}

#[derive(Clone, Default)]
pub(super) struct ExtSettings {
    host: Slot,
    options: Arc<Mutex<Options>>,
    secrets: Arc<Mutex<Option<Options>>>,
    pub(super) permissions: Arc<Permissions>,
}

impl ExtSettings {
    pub(super) fn host(&self) -> Option<Arc<ExtHost>> {
        self.host.lock().unwrap().clone()
    }

    pub(super) fn set_off(&self, names: &[String]) {
        self.permissions.set_off(names);
        if let Some(host) = self.host() {
            self.permissions.log_off(host.list());
        }
    }

    /// 設定ファイルの`[ext.…]`を渡す
    pub(super) fn set_options(&self, values: &Options) {
        let mut options = self.options.lock().unwrap();
        *options = values.clone();
        if let Some(host) = self.host() {
            host.set_options(values.clone());
        }
    }

    pub(super) fn secret_values(&self) -> Options {
        self.secrets.lock().unwrap().get_or_insert_with(secrets::load).clone()
    }

    /// 設定画面で保存したあと, ディスクと拡張ホストに同じ値を置く.
    pub(super) fn save_secrets(&self, values: Options) -> Result<(), String> {
        let mut current = self.secrets.lock().unwrap();
        secrets::save(&values)?;
        if let Some(host) = self.host() {
            host.set_secrets(values.clone());
        }
        *current = Some(values);
        Ok(())
    }
}

#[derive(Hash, PartialEq, Eq)]
struct LogEntry {
    message: String,
    /// ファイルと中身ごとに, 同じ文が複数あっても警告は1行ずつ出す.
    source: Option<(PathBuf, Option<u64>, usize)>,
}

fn log_once(logged: &Mutex<HashSet<LogEntry>>, message: String) {
    if logged.lock().unwrap().insert(LogEntry { message: message.clone(), source: None }) {
        storage::log(&message);
    }
}

fn log_load_messages(host: &ExtHost, logged: &Mutex<HashSet<LogEntry>>) {
    for file in host.files() {
        let name = &file.name;
        let log = |index, message: String| {
            let source = Some((file.path.clone(), file.source_fingerprint, index));
            if logged.lock().unwrap().insert(LogEntry { message: message.clone(), source }) {
                storage::log(&message);
            }
        };
        match &file.load_messages {
            Ok(warnings) => {
                for (index, warning) in warnings.iter().enumerate() {
                    log(index, format!("ext: warning {name}: {warning}"));
                }
            }
            Err(reason) => log(0, format!("ext: could not load {name}: {reason}")),
        }
        if file.meta.as_ref().is_some_and(|meta| meta.ignores_search) {
            log_once(logged, format!("ext: {name} has both items and search; search is ignored"));
        }
    }
}

pub(super) fn log_http(logs: Vec<HttpLog>) {
    for HttpLog { method, url_without_query, status_or_error, elapsed } in logs {
        let ms = elapsed.as_millis();
        match status_or_error {
            Ok(status) => storage::log(&format!("ext: http {method} {url_without_query} {status} {ms}ms")),
            Err(reason) if reason == "cancelled" => storage::log(&format!("ext: http {method} {url_without_query} cancelled {ms}ms")),
            Err(reason) => storage::log(&format!("ext: http {method} {url_without_query} failed: {reason} {ms}ms")),
        }
    }
}

/// 0と1(と空白, `_`)だけで`min`桁以上か. 1000000000000のような数と分けるため, 1が3つ以上あるもの
fn is_bits(text: &str, min: usize) -> bool {
    let t: Vec<char> = text.chars().filter(|c| !c.is_whitespace() && *c != '_').collect();
    min > 0 && t.len() >= min && t.iter().all(|c| matches!(c, '0' | '1')) && t.iter().filter(|c| **c == '1').count() >= 3
}

/// 開いてよいURLか(`https://`, `http://`, `ms-settings:`)
pub fn url_ok(u: &str) -> bool {
    hikidashi_ext::action_url_ok(&u.trim_start().to_ascii_lowercase())
}

impl Ext {
    pub fn new() -> Ext {
        Ext {
            settings: ExtSettings::default(),
            result: Arc::new(Mutex::new(None)),
            active: None,
            calendar_extension: None,
            view: false,
            prev_view: false,
            retaining: false,
            enter_copies: vec![],
            copies: vec![],
            hints: vec![],
            guides: vec![],
            bands: vec![],
            bads: vec![],
            completes: vec![],
            meta: None,
            rows: Vec::new(),
            display: ListOptions::default(),
            shown_input: String::new(),
            search_failed: false,
            log_redactions: LogRedactions::default(),
            setup: None,
            setup_logged: false,
            permission: None,
            file_choice: None,
            previous_file_choice: None,
            previous_ask: None,
            permission_status: None,
            file_choice_status: None,
            input: String::new(),
            input_changed_at: Instant::now(),
            delayed: None,
            pending: None,
            request_id: 0,
            logged: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    /// 読み込みを待つので, 起動を遅らせないよう裏のスレッドで始める
    pub fn start(&self, hwnd: HWND, lists: Lists, services: Arc<dyn hikidashi_ext::Services>) {
        let settings = self.settings.clone();
        let logged = self.logged.clone();
        let window = hwnd.0 as isize;
        let _ = std::thread::Builder::new().name("ext-start".into()).spawn(move || {
            write_agents();
            write_bundled();
            let permissions = settings.permissions.clone();
            let host = Arc::new(ExtHost::start_with_access(
                vec![user_dir(), bundled_dir()], Some(Arc::new(net::Transport)),
                move |meta, path, source| permissions.access(meta, path, source),
            ).with_services(services));
            log_load_messages(&host, &logged);
            let extensions = host.list();
            lists.load_saved_lists(&host, &extensions);
            let options = settings.options.lock().unwrap();
            let mut secrets = settings.secrets.lock().unwrap();
            host.set_options(options.clone());
            host.set_secrets(secrets.get_or_insert_with(secrets::load).clone());
            *settings.host.lock().unwrap() = Some(host.clone());
            settings.permissions.log_off(extensions);
            unsafe { let _ = PostMessageW(Some(HWND(window as *mut _)), WM_APP_EXT_RELOAD, WPARAM(0), LPARAM(0)); }
        });
    }

    pub(super) fn missing_setting(&self, meta: &ExtMeta) -> Option<hikidashi_ext::SettingSpec> {
        let options = self.settings.options.lock().unwrap();
        let secrets = self.settings.secrets.lock().unwrap();
        let empty = Default::default();
        missing_setting(meta, options.get(&meta.name).unwrap_or(&empty),
            secrets.as_ref().and_then(|s| s.get(&meta.name)).unwrap_or(&empty))
    }

    pub(super) fn setup_row(&mut self, meta: &ExtMeta) -> Option<Row> {
        let setting = self.missing_setting(meta)?;
        self.clear_rows();
        self.view = true;
        self.setup = Some((meta.name.clone(), setting.key.clone()));
        if !std::mem::replace(&mut self.setup_logged, true) {
            storage::log(&format!("ext: needs setting {:?} {:?}", meta.name, setting.key));
        }
        Some(Row {
            name: format!("Set up {}", meta.title), sub: format!("{} is not set", setting.label),
            icon: Icon::Symbol(Sym::Settings), tag: "".into(), action: Action::Copy(String::new()),
            kind: None, learn_key: None, warn: false, positions: vec![], sub_bold: vec![],
            sub_full_path: None, score: 0, parts: Default::default(),
        })
    }

    pub(super) fn observe_input(&mut self, input: String) -> bool {
        if self.input == input {
            return false;
        }
        self.input = input;
        self.input_changed_at = Instant::now();
        self.delayed = None;
        self.setup_logged = false;
        self.permission_status = None;
        self.file_choice_status = None;
        true
    }

    pub(super) fn row(&self, index: usize) -> Option<(&ExtMeta, &ActionRow, bool)> {
        let (row, enter, _) = self.rows.get(index)?;
        Some((self.meta.as_ref().filter(|_| self.view)?, row, *enter))
    }

    pub(super) fn detail_row(&self, index: usize) -> Option<(&ExtMeta, &ActionRow)> {
        self.row(index).filter(|(meta, _, _)| meta.detail && !self.search_failed)
            .map(|(meta, row, _)| (meta, row))
    }

    pub(super) fn log_redactions(&self) -> Option<&LogRedactions> {
        self.view.then_some(&self.log_redactions)
    }

    /// 計算のモードで, 打ちかけの語から拡張の名前を補う行(`mi`→`mipi`)
    pub fn hints(&self, text: &str, taken: &[String]) -> Vec<Row> {
        let t = text.trim().to_lowercase();
        if t.is_empty() { return vec![]; }
        self.enabled_list()
            .into_iter()
            .filter(|m| m.calc && m.keyword.to_lowercase().starts_with(&t) && !taken.contains(&m.keyword.to_lowercase()))
            .map(|m| Row { name: m.keyword.clone(), sub: m.title.clone(), sub_bold: vec![], sub_full_path: None, tag: "try".into(), positions: vec![], action: Action::Fill(format!("{} ", m.keyword)), kind: None, learn_key: None, warn: false, icon: Icon::Calc, score: 0, parts: Default::default() })
            .collect()
    }

    /// `?`の一覧に足す, 拡張のキーワード(K62). 計算のモードの中だけで使うものも出す
    pub fn help_rows(&mut self, taken: &[String]) -> Vec<help::Entry> {
        // 拡張を抜けたので, 次に入ったときはクリップボードを読み直す
        self.active = None;
        self.enabled_list()
            .into_iter()
            .filter(|m| !m.keyword.is_empty() && !taken.contains(&m.keyword.to_lowercase()))
            .map(|m| help::help_row(&m.keyword, &m.title, &m.name, "extension"))
            .collect()
    }

    fn clear_rows(&mut self) {
        self.enter_copies.clear();
        self.copies.clear();
        self.hints.clear();
        self.guides.clear();
        self.bands.clear();
        self.bads.clear();
        self.completes.clear();
        self.rows.clear();
        self.display = ListOptions::default();
        self.shown_input.clear();
        self.search_failed = false;
        self.meta = None;
        self.log_redactions = LogRedactions::default();
    }

    pub(super) fn host(&self) -> Option<Arc<ExtHost>> {
        self.settings.host()
    }

    pub(super) fn enabled_list(&self) -> Vec<ExtMeta> {
        let Some(host) = self.host() else { return vec![] };
        host.list().into_iter().filter(|meta| {
            Mode::from_extension_name(&meta.name).is_none() && self.settings.permissions.enabled(&meta.name)
        }).collect()
    }

    pub(super) fn for_mode(&self, mode: Mode) -> Option<ExtMeta> {
        let name = mode.extension_name()?;
        self.host()?.list().into_iter().find(|meta| meta.name == name)
    }

    pub(super) fn access(&self, meta: &ExtMeta) -> Option<Access> {
        self.host()?.access(meta)
    }

    pub(super) fn ask_permission(&mut self, meta: ExtMeta, changes: &PermissionChanges, hwnd: HWND) -> Row {
        self.cancel_delayed_search(hwnd);
        self.pending = None;
        self.clear_rows();
        self.active = None;
        self.view = true;
        if let Some(spec) = meta.next_file_choice(changes) {
            let row = ext_permission::choose_row(&meta, spec);
            let choice = (meta.clone(), spec.clone());
            if self.previous_file_choice.as_ref() != Some(&choice) {
                storage::log(&format!("ext: ask choose {}.{}", meta.name, spec.name));
            }
            self.file_choice = Some(choice);
            return row;
        }
        if self.previous_ask.as_deref() != Some(&meta.name) {
            storage::log(&format!("ext: ask allow {}", meta.name));
        }
        let (prompt, row) = Prompt::new(meta, changes, &self.settings.permissions);
        self.permission = Some(prompt);
        row
    }

    pub(super) fn allow_permission(&mut self) {
        let Some(prompt) = &self.permission else { return };
        self.permission_status = match self.access(&prompt.meta) {
            Some(Access::NeedsPermission(_)) => match self.settings.permissions.allow(&prompt.meta) {
                Ok(()) => (prompt.meta.files.is_empty() || matches!(self.access(&prompt.meta), Some(Access::Allowed)))
                    .then(|| (format!("Allowed {}", prompt.meta.title), false)),
                Err(reason) => Some((format!("Could not save extension permission: {reason}"), true)),
            },
            Some(Access::Allowed) => Some((format!("Allowed {}", prompt.meta.title), false)),
            _ => None,
        };
    }

    /// 窓を出すたびに読み直し(変わったものだけ), 読めないものと名前の重なりをログに書く
    pub fn reload(&self, taken: &[String], hwnd: HWND) {
        let Some(h) = self.host() else { return };
        write_agents();
        log_load_messages(&h, &self.logged);
        for m in h.list() {
            let kw = m.keyword.to_lowercase();
            if Mode::from_extension_name(&m.name).is_none() && taken.contains(&kw) {
                log_once(&self.logged, format!("ext: {} keyword \"{}\" is ignored (a prefix or a script uses it)", m.name, kw));
            }
        }
        let done = h.reload_async();
        let logged = self.logged.clone();
        let permissions = self.settings.permissions.clone();
        let window = hwnd.0 as isize;
        std::thread::spawn(move || {
            if done.recv().is_ok_and(|changed| changed) {
                log_load_messages(&h, &logged);
                permissions.log_off(h.list());
                unsafe { let _ = PostMessageW(Some(HWND(window as *mut _)), WM_APP_EXT_RELOAD, WPARAM(0), LPARAM(0)); }
            }
        });
    }

    /// 一覧を作り直す前に呼ぶ
    pub fn begin_refresh(&mut self) {
        self.retaining = false;
        self.prev_view = std::mem::take(&mut self.view) && self.setup.is_none() && self.permission.is_none() && self.file_choice.is_none();
        self.previous_ask = self.permission.take().map(|prompt| prompt.meta.name);
        self.previous_file_choice = self.file_choice.take();
        if self.delayed.is_none() {
            self.pending = None;
        }
        self.setup = None;
    }

    /// 窓を隠したとき
    pub fn reset(&mut self) {
        self.active = None;
        self.calendar_extension = None;
        self.view = false;
        self.prev_view = false;
        self.retaining = false;
        self.pending = None;
        self.delayed = None;
        self.setup = None;
        self.setup_logged = false;
        self.permission = None;
        self.file_choice = None;
        self.previous_file_choice = None;
        self.previous_ask = None;
        self.permission_status = None;
        self.file_choice_status = None;
        self.input.clear();
        self.clear_rows();
    }

    pub(super) fn enter_calendar(&mut self, meta: &ExtMeta, generation: u64) -> bool {
        if !meta.uses.iter().any(|service| service == "calendar") {
            return false;
        }
        let opening = self.calendar_extension.as_ref().is_none_or(|(name, previous)| {
            name != &meta.name || previous + 1 != generation
        });
        self.calendar_extension = Some((meta.name.clone(), generation));
        opening
    }

    pub(super) fn calendar_search(&self, generation: u64) -> Option<&str> {
        let (name, current) = self.calendar_extension.as_ref()?;
        (self.view && *current == generation).then_some(name.as_str())
    }

    /// 入力が`keyword `で始まる拡張と, そのあとの文字. `ws`はキーワードだけでも一覧を出す.
    /// `taken`(接頭辞とスクリプトのkeyword. 小文字)と重なるものは使わない.
    /// `calc`(計算のモード)なら`meta.calc`のものだけ
    pub(super) fn find(&mut self, text: &str, taken: &[String], calc: bool) -> Option<(ExtMeta, String)> {
        let text = text.trim_start();
        let found = self.enabled_list().into_iter().find_map(|m| {
            let kw = m.keyword.to_lowercase();
            if taken.contains(&kw) || (calc && !m.calc) {
                return None;
            }
            // 計算のモードでは, 長いビット列をそのまま受け, keywordだけでも使い方を出す
            if calc && !m.items && is_bits(text, m.calc_bits) {
                return Some((m.clone(), text.trim().to_string()));
            }
            let head = text.get(..m.keyword.len())?;
            let rest = text.get(m.keyword.len()..)?;
            if head.to_lowercase() == kw && (rest.starts_with(char::is_whitespace)
                || rest.is_empty() && (m.name == "workspace" || calc && !m.items || self.missing_setting(&m).is_some()))
            {
                Some((m.clone(), rest.trim_start().to_string()))
            } else {
                None
            }
        });
        if found.as_ref().is_none_or(|(m, _)| m.items) {
            self.active = None;
        }
        found
    }

    /// 拡張の行を出す入力なら, 検索を予約し, 結果が届くまで出す行を返す.
    pub fn rows(&mut self, meta: ExtMeta, rest: &str, hwnd: HWND, gen: u64, current: &[Row]) -> Option<Vec<Row>> {
        let host = self.host()?;
        let kw = meta.keyword.to_lowercase();
        // クリップボードは, 入力がこの拡張に入った最初に1回だけ読む
        if self.active.as_ref().map(|a| a.0.as_str()) != Some(kw.as_str()) {
            let clip = if meta.clipboard { clipboard::read_text(hwnd) } else { None };
            self.active = Some((kw.clone(), clip));
        }
        self.view = true;
        self.retaining = self.prev_view && self.meta.as_ref().is_some_and(|shown| shown.name == meta.name);
        if meta.wait_ms > 0 {
            // 索引などの更新で同じ入力を描き直しても, 同じ問い合わせを繰り返さない.
            if self.delayed.as_ref().is_none_or(|search| search.meta != meta || search.query != rest) {
                self.pending = Some(gen);
                self.delayed = Some(DelayedSearch { meta, query: rest.into(), generation: gen, sent: false });
            }
            self.advance_search(hwnd);
            if self.retains_rows() {
                return Some(current.to_vec());
            }
            self.clear_rows();
            return Some(vec![]);
        }
        self.cancel_delayed_search(hwnd);
        self.submit_search(&host, meta, rest, hwnd, gen);
        if self.retaining {
            Some(current.to_vec())
        } else {
            self.clear_rows();
            Some(vec![cscripts::loading_row()])
        }
    }

    pub(super) fn retains_rows(&self) -> bool {
        self.view && self.retaining
    }

    pub(super) fn searching(&self) -> Option<(&str, u32)> {
        let search = self.delayed.as_ref().filter(|_| self.view && self.pending.is_some())?;
        Some((&search.meta.title, super::ext_actions::spin_frame(self.input_changed_at)))
    }

    pub(super) fn cancel_delayed_search(&mut self, hwnd: HWND) {
        if self.delayed.take().is_some() {
            self.pending = None;
        }
        unsafe { let _ = KillTimer(Some(hwnd), TIMER_SEARCH); }
    }

    pub(super) fn advance_search(&mut self, hwnd: HWND) {
        unsafe { let _ = KillTimer(Some(hwnd), TIMER_SEARCH); }
        let Some(search) = self.delayed.as_mut().filter(|_| self.view && self.pending.is_some()) else { return };
        let now = Instant::now();
        let remaining = wait_remaining(self.input_changed_at, now, search.meta.wait_ms);
        if !search.sent && remaining.is_none() {
            search.sent = true;
            let (meta, query, gen) = (search.meta.clone(), search.query.clone(), search.generation);
            if let Some(host) = self.host() {
                let ms = now.duration_since(self.input_changed_at).as_millis();
                storage::log(&format!("ext: search \"{}\" after {ms}ms", meta.name));
                self.submit_search(&host, meta, &query, hwnd, gen);
            }
        }
        unsafe { SetTimer(Some(hwnd), TIMER_SEARCH, remaining.unwrap_or(100).min(100), None); }
    }

    fn submit_search(&mut self, host: &ExtHost, meta: ExtMeta, rest: &str, hwnd: HWND, gen: u64) {
        let clip = if meta.clipboard { self.active.as_ref().and_then(|a| a.1.clone()) } else { None };
        let rx = host.search_extension(&meta, rest, clip, gen);
        self.pending = Some(gen);
        self.request_id += 1;
        let request_id = self.request_id;
        let (slot, h) = (self.result.clone(), hwnd.0 as isize);
        let _ = std::thread::Builder::new().name("ext-wait".into()).spawn(move || {
            let result = rx.recv().ok().and_then(|mut result| {
                log_http(std::mem::take(&mut result.http));
                if let (true, Some(elapsed)) = (result.cancelled, result.elapsed) {
                    storage::log(&format!("ext: search \"{}\" cancelled {}ms", meta.name, elapsed.as_millis()));
                }
                if !result.cancelled {
                    for warning in &result.warnings {
                        storage::log(&format!("ext: {} {warning}", meta.name));
                    }
                }
                (!result.cancelled).then_some(result)
            });
            let mut slot = slot.lock().unwrap();
            if slot.as_ref().is_some_and(|(ready, _, _)| *ready > request_id) {
                return;
            }
            *slot = Some((request_id, meta, result));
            unsafe {
                let _ = PostMessageW(Some(HWND(h as *mut _)), WM_APP_EXT, WPARAM(0), LPARAM(0));
            }
        });
    }

    /// 今の世代の結果が届いていれば, 行にして返す(古い世代のものは捨てる)
    pub fn take(&mut self, gen: u64, selected: Option<usize>) -> Option<(Vec<Row>, Option<usize>)> {
        let mut g = self.result.lock().unwrap();
        let (request_id, meta, result) = g.take()?;
        if request_id != self.request_id || !self.view {
            return None;
        }
        let Some(result) = result else {
            if self.delayed.as_ref().is_none_or(|search| search.sent) {
                self.pending = None;
            }
            return None;
        };
        if self.pending != Some(result.generation) || self.delayed.is_none() && result.generation != gen {
            return None;
        }
        drop(g);
        self.pending = None;
        let selected_id = selected.and_then(|index| self.rows.get(index)).map(|(row, _, _)| row.id.as_str());
        let same_search = self.shown_input == self.input && self.meta.as_ref().is_some_and(|shown| shown.name == meta.name);
        let keep = retained_selection(same_search, selected_id, &result.rows);
        self.clear_rows();
        self.meta = Some(meta);
        self.shown_input.clone_from(&self.input);
        self.display = result.options;
        self.search_failed = result.failed;
        self.log_redactions = result.log_redactions;
        let mut rows = Vec::with_capacity(result.rows.len());
        for r in result.rows {
            rows.push(make_row(&r));
            self.rows.push((ActionRow::from(&r), enter_runs_action(&r), r.style));
            self.enter_copies.push(r.copy);
            self.copies.push(r.copies);
            self.hints.push(r.hint);
            self.guides.push(r.guide);
            self.bands.push(r.band);
            self.bads.push(r.bad);
            self.completes.push(r.complete);
        }
        Some((rows, keep))
    }

    pub(super) fn display_options(&self) -> Option<(&ExtMeta, &ListOptions)> {
        self.view.then_some((self.meta.as_ref()?, &self.display))
    }

    pub(super) fn row_style(&self, index: usize) -> Option<&RowStyle> {
        self.view.then_some(&self.rows.get(index)?.2)
    }

    /// 結果を待っている世代. なければNone
    pub fn pending(&self) -> Option<u64> {
        self.pending
    }

    /// 結果が届くまで少し(最大0.3秒)待つ. 届かなければNone
    pub fn wait(&mut self, gen: u64, selected: Option<usize>) -> Option<(Vec<Row>, Option<usize>)> {
        let until = Instant::now() + Duration::from_millis(300);
        loop {
            let ready = self.result.lock().unwrap().as_ref().is_some_and(|(id, _, _)| *id == self.request_id);
            if ready {
                return self.take(gen, selected);
            }
            if Instant::now() >= until {
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// 拡張の1行. urlが開けるものは`url`(Enterでブラウザー), それ以外は`copy`(Enterでコピー). 学習には残さない
fn make_row(r: &ExtRow) -> Row {
    let (tag, action, icon, kind) = match (r.url.as_deref().filter(|u| url_ok(u)), &r.fill) {
        (_, Some(t)) => ("try", Action::Fill(t.clone()), Icon::Calc, None),
        (Some(u), None) => ("url", Action::OpenUrl(u.trim().to_string()), Icon::Web, Some(RowKind::Url)),
        (None, None) => (if r.copy.is_empty() { "" } else { "copy" }, Action::Copy(r.copy.clone()), Icon::Calc, Some(RowKind::Text)),
    };
    let mut row = Row {
        name: r.title.clone(), sub: r.subtitle.clone(), sub_bold: r.style.subtitle_bold.clone(),
        sub_full_path: None, tag: tag.into(), positions: r.style.bold.iter().flat_map(|&(start, end)| start..end).collect(),
        action, kind, learn_key: None, warn: false, icon, score: 0, parts: Default::default(),
    };
    apply_style(&mut row, &r.style);
    row
}

#[cfg(test)]
mod tests {
    use super::Ext;

    #[test]
    fn opening_help_discards_the_cached_clipboard() {
        let mut ext = Ext::new();
        ext.active = Some(("mipi".into(), Some("011001010001110000111000".into())));

        ext.begin_refresh();
        ext.help_rows(&[]);

        assert!(ext.active.is_none());
    }
}
