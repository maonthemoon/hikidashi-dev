//! 入力から一覧の行を作る. 接頭辞(B1, K3), パスの貼り付け(H1), 自作コマンド(H2), 計算(H5, K6),
//! 各一覧の検索と学習(B4), ヒットなしのChatGPT(B5)をまとめる. 窓に見えるのは8行(A4)で, 9行目からはスクロール(C2).

use crate::calc;
use crate::catalog::{Catalog, Hit, Item, Kind};
use crate::config::{self, CommandKind, Config};
use crate::files::{path_key, FileHit, FileQuery, FileTable};
use crate::fuzzy::MatchTier;
use crate::help;
use crate::learn::Learn;
use crate::pathlike::{self, Pasted};
use crate::search::{match_rank, Prepared};
use std::collections::{BTreeMap, HashMap};
use std::fmt;

/// 窓に一度に見える行の数(A4)
pub const VISIBLE_ROWS: usize = 8;
/// 一覧に持つ行の数. 9行目からはスクロールで見る(C2)
pub const MAX_ROWS: usize = 200;

/// 種類の絞り込み
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    All,
    App,
    File,
    Bookmark,
    Kill,
    /// WSLのホームのファイルとフォルダーだけ(K24. 前の版の窓の切り替えをやめた)
    Wsl,
    /// Boxのファイルとフォルダーだけ(K20). Boxはこのときだけ探す
    Box,
    /// Google検索(`g 天気`でEnter. 2026-11-24)
    Google,
    /// ChatGPT(K24). 画面はすぐ長い質問の窓にする. 窓を作れないときだけ, この1行を出す
    ChatGpt,
    /// クリップボードの履歴(`cb `). 行は画面の側が`clip::rows`で作る
    Clipboard,
    /// 計算(`= 0x1F`, `= 10dBm`, `= (12+3)*4`). 計算の行はこのときだけ出す(2026-11-25)
    Calc,
    /// 保存した結果(K62. `snap `). 行は画面の側が作る
    Snapshot,
    /// Outlookの予定(K62. `cal `). 行は画面の側が作る
    Calendar,
    Dict,
}

const MODE_EXTENSIONS: &[(Mode, &str)] = &[(Mode::Kill, "kill")];

impl Mode {
    /// 一覧を受け取る拡張の名前. 接頭辞は設定から取る.
    pub fn extension_name(self) -> Option<&'static str> {
        MODE_EXTENSIONS.iter().find(|(mode, _)| *mode == self).map(|(_, name)| *name)
    }

    pub fn from_extension_name(name: &str) -> Option<Self> {
        MODE_EXTENSIONS.iter().find(|(_, extension)| *extension == name).map(|(mode, _)| *mode)
    }

    /// 入力欄の左に出す印(英語. K1)
    pub fn label(self) -> &'static str {
        match self {
            Mode::All => "",
            Mode::App => "app",
            Mode::File => "file",
            Mode::Bookmark => "bookmark",
            Mode::Kill => "kill",
            Mode::Wsl => "wsl",
            Mode::Box => "box",
            Mode::Google => "google",
            Mode::ChatGpt => "ChatGPT",
            Mode::Clipboard => "clipboard",
            Mode::Calc => "calc",
            Mode::Snapshot => "snap",
            Mode::Calendar => "calendar",
            Mode::Dict => "dict",
        }
    }

    pub fn prefix(self, prefixes: &config::Prefix) -> &str {
        help::KEYWORDS.iter().find(|entry| entry.mode == self).map_or("", |entry| (entry.prefix)(prefixes))
    }

    /// 入力欄の左に出す印の名前と, 薄い色で添えるキーワード.
    pub fn chip_label(self, prefixes: &config::Prefix) -> (&'static str, &str) {
        let name = if self == Mode::All { "All ▾" } else { self.label() };
        let prefix = self.prefix(prefixes);
        (name, if prefix == name { "" } else { prefix })
    }
}

/// 先頭の接頭辞(`f `など)を読み取る. 返り値は(種類, 残りの文字).
pub fn parse<'a>(input: &'a str, prefixes: &[(String, Mode)]) -> (Mode, &'a str) {
    for (p, mode) in prefixes {
        // 日本語などで文字の途中を切らないよう, get で取る
        if let (Some(head), Some(rest)) = (input.get(..p.len()), input.get(p.len()..)) {
            if head.eq_ignore_ascii_case(p) {
                if let Some(r) = rest.strip_prefix(' ') {
                    return (*mode, r.trim_start());
                }
            }
        }
    }
    (Mode::All, input)
}

/// ファイルを探す索引
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileScope {
    User,
    Box,
    Wsl,
}

/// `input`は接頭辞も含む入力, `text`は検索に使う文字.
pub fn file_scope(mode: Mode, input: &str, text: &str) -> Option<FileScope> {
    let text = text.trim();
    let len = text.chars().count();
    match mode {
        Mode::All if (len >= 2 || FileQuery::parse(text).is_structured()) && pathlike::detect(input).is_none() => Some(FileScope::User),
        Mode::File if len >= 1 => Some(FileScope::User),
        Mode::Box if len >= 1 => Some(FileScope::Box),
        Mode::Wsl if len >= 1 => Some(FileScope::Wsl),
        _ => None,
    }
}

/// 行の元になった一覧
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    Apps,
    Bookmarks,
    Processes,
    Settings,
    System,
    Commands,
    /// `%APPDATA%`などのフォルダー(2026-11-24)
    Folders,
}

/// `Enter`で行うこと
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// 一覧の項目(アプリ, ブックマーク, 窓, プロセス, 設定, 操作, 自作コマンド)
    Item { source: Source, index: usize },
    /// 索引のファイルかフォルダー
    File { table: usize, id: u32 },
    /// 貼り付けたパス(環境変数は展開済み)
    Path(String),
    /// BoxのWebのURL. `local`はBox Driveの手元のパス(`sync.db`で引けたとき. K18)
    BoxUrl { url: String, id: String, folder: bool, local: Option<String> },
    /// 計算の結果をコピー
    Copy(String),
    /// 入力欄に入れる(使い方の例. K49)
    Fill(String),
    /// マニュアルを指定のidで開く
    Manual(String),
    ChatGpt(String),
    Google { query: String, config: config::Google },
    /// 自作コマンドのURL
    OpenUrl(String),
    /// 辞書の語を調べる先の一覧を開く
    Dict(crate::userdict::Entry),
    /// 自作コマンドの実行
    Run(String),
    /// 保存した結果の1件(入力). `Enter`で保存した行を出す
    SnapOpen(String),
    /// クリップボードの履歴の1件(番号). `Enter`で貼る
    Clip(u64),
    /// スクリプト(`scripts`の番号)を実行する. `arg`は渡す文字(なければ空)
    ScriptRun { script: usize, arg: String },
    /// スクリプトの出力の1行. `Enter`でその行をコピー
    ScriptLine(String),
    /// クリップボードで受け取った操作をスクリプトのフォルダーに保存する.
    SaveAiScript,
    /// Outlookの予定(K62). `Enter`でOutlookで開く. `copy`は`→`のメニューのCopyで入れる1行
    Appointment { entry_id: String, start: i64, ended: bool, copy: String },
    /// 自分で登録したエイリアスの1件(K91. `? alias`の一覧). `query`なら入力欄を`keyword `にして続きを待つ(`{q}`. K92).
    /// そうでなければ`then`(キーワードを打って`Enter`したのと同じ動き)を行う. `space`は後ろに文字を取るか(`{q}`か`{q?}`. 右端の`␣`と`Tab`)
    Alias { keyword: String, query: bool, space: bool, then: Box<Action> },
}

/// アイコンの手がかり(K2). 画面の側でWindowsのアイコンを引く.
#[derive(Debug, Clone, PartialEq)]
pub enum Icon {
    /// このパスのアイコン(アプリ, ファイル, フォルダー)
    Path(String),
    /// 種類ごとの決まったアイコン
    Kind(Kind),
    Calc,
    ChatGpt,
    Google,
    Web,
    /// ブックマークのサイトのアイコン(favicon. URL). 読めなければブックマークの印
    Favicon(String),
    /// クリップボード
    Clip,
    /// 予定(Outlook)
    Calendar,
    /// 機能ごとの線のアイコン(`?`の一覧とWindowsの操作. K74)
    Symbol(Sym),
}

/// 機能ごとの線のアイコン(K74). 絵は画面の側(Segoe Fluent Icons)で決める
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sym {
    Apps,
    Files,
    Bookmark,
    Kill,
    Wsl,
    Box,
    Globe,
    Chat,
    Clipboard,
    Save,
    Add,
    Calendar,
    Lock,
    Sleep,
    Trash,
    Restart,
    Power,
    SignOut,
    Settings,
    Display,
    Reload,
    Search,
    Help,
    Keyboard,
    Command,
    Extension,
    Dict,
    History,
    Edit,
}

/// 検索結果の点数の内訳
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScoreParts {
    pub matched: i32,
    pub kind: i32,
    pub exact: i32,
    pub learn: i32,
}

impl ScoreParts {
    fn total(self) -> i32 {
        self.matched.saturating_add(self.kind).saturating_add(self.exact).saturating_add(self.learn)
    }
}

impl fmt::Display for ScoreParts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "match {}, kind {}, exact {}, learn {}", self.matched, self.kind, self.exact, self.learn)
    }
}

/// 行が開くものやコピーするものの種類.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    File,
    Folder,
    App,
    Url,
    Text,
}

impl RowKind {
    pub const ALL: [Self; 5] = [Self::File, Self::Folder, Self::App, Self::Url, Self::Text];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Folder => "folder",
            Self::App => "app",
            Self::Url => "url",
            Self::Text => "text",
        }
    }

    pub(crate) fn for_path(is_dir: bool) -> Self {
        if is_dir { Self::Folder } else { Self::File }
    }
}

/// 行の右端に出す文字. 自分で足した差し込みは設定の名前を使う
#[derive(Debug, Clone, PartialEq)]
pub enum RowTag {
    Fixed(&'static str),
    Custom(String),
    Fallback(String),
}

impl From<&'static str> for RowTag {
    fn from(tag: &'static str) -> Self {
        Self::Fixed(tag)
    }
}

/// 一覧の1行
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub name: String,
    pub sub: String,
    /// 2行目の太字の範囲. 文字単位で, 開始位置の順. 終端を含まない.
    pub sub_bold: Vec<(u32, u32)>,
    /// 同名のパスの違いを表示するときに, 省略前の2行目を持つ.
    pub sub_full_path: Option<String>,
    /// 右端の文字(K9)
    pub tag: RowTag,
    /// 太字にする文字の位置(J7)
    pub positions: Vec<u32>,
    pub action: Action,
    pub kind: Option<RowKind>,
    /// 選んだときに学習する鍵(B4)
    pub learn_key: Option<String>,
    /// 右端をクレイ色にする(kill. K9)
    pub warn: bool,
    pub icon: Icon,
    pub score: i32,
    pub parts: ScoreParts,
}

impl Row {
    pub fn tag(&self) -> &str {
        match &self.tag {
            RowTag::Fixed(tag) => tag,
            RowTag::Custom(text) | RowTag::Fallback(text) => text,
        }
    }

    pub fn fallback_name(&self) -> Option<&str> {
        match &self.tag {
            RowTag::Fallback(name) => Some(name),
            RowTag::Fixed(_) | RowTag::Custom(_) => None,
        }
    }
}

/// 行が参照する索引, 一覧, クリップボードの履歴から値を引く.
pub trait RowLookup {
    fn file_path(&self, table: usize, id: u32) -> Option<String>;
    fn item(&self, source: Source, index: usize) -> Option<Item>;
    fn clip_text(&self, id: u64) -> Option<String>;
}

/// 必要なときだけ行のパス, URL, コピーする文字を取り出す.
pub fn row_value(row: &Row, lookup: &dyn RowLookup) -> Option<String> {
    row.kind?;
    match &row.action {
        Action::File { table, id } => lookup.file_path(*table, *id),
        Action::Item { source, index } => lookup.item(*source, *index).map(|it| it.target),
        Action::Path(s) | Action::OpenUrl(s) | Action::Copy(s) | Action::ScriptLine(s) => Some(s.clone()),
        Action::BoxUrl { url, local, .. } => Some(local.as_ref().unwrap_or(url).clone()),
        Action::Google { query, config } => Some(google_url(query, config)),
        Action::Clip(id) => lookup.clip_text(*id),
        Action::ChatGpt(_) | Action::Run(_) | Action::Fill(_) | Action::Manual(_) | Action::SnapOpen(_)
        | Action::ScriptRun { .. } | Action::SaveAiScript | Action::Appointment { .. } | Action::Alias { .. } | Action::Dict(_) => None,
    }
}

/// パスがあるかどうか
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathKind {
    File,
    Dir,
    Missing,
}

/// OSに頼る部分. 画面の側が実装する(テストでは偽物を使う).
pub trait Env {
    /// `%USERPROFILE%`などを展開する
    fn expand(&self, path: &str) -> String;
    fn path_kind(&self, path: &str) -> PathKind;
    /// WSLのパスをWindowsから開ける形にする. WSLが使えなければNone
    fn wsl_unc(&self, path: &str) -> Option<String>;
    /// BoxのIDの, Box Driveの手元のパスとフォルダーか(K18). `folder`はURLが`/folder/`のとき. 引けなければNone
    fn box_path(&self, _box_id: &str, _folder: bool) -> Option<(String, bool)> {
        None
    }
    /// フォルダーの中身(名前, フォルダーか). パスの補完に使う. 読めなければ空
    fn list_dir(&self, _dir: &str) -> Vec<(String, bool)> {
        vec![]
    }
    /// 小文字にしたパス(学習の鍵)から, 実際の綴りのパスとフォルダーか. なければNone(最近のものから外す)
    fn resolve_path(&self, _lower: &str) -> Option<(String, bool)> {
        None
    }
}

/// 検索に使う一覧
pub struct Sources<'a> {
    pub apps: &'a Catalog,
    pub bookmarks: &'a Catalog,
    pub processes: &'a Catalog,
    pub settings: &'a Catalog,
    pub system: &'a Catalog,
    pub commands: &'a Catalog,
    pub folders: &'a Catalog,
}

impl<'a> Sources<'a> {
    pub fn get(&self, s: Source) -> &'a Catalog {
        match s {
            Source::Apps => self.apps,
            Source::Bookmarks => self.bookmarks,
            Source::Processes => self.processes,
            Source::Settings => self.settings,
            Source::System => self.system,
            Source::Commands => self.commands,
            Source::Folders => self.folders,
        }
    }

    pub fn item(&self, s: Source, index: usize) -> Option<&'a Item> {
        self.get(s).items.get(index)
    }
}

/// 一覧を作る材料
pub struct Ctx<'a> {
    pub config: &'a Config,
    pub sources: Sources<'a>,
    pub tables: &'a [&'a FileTable],
    pub learn: &'a Learn,
    pub now: u64,
    pub env: &'a dyn Env,
    pub user_dict: Option<&'a crate::userdict::UserDict>,
}

pub(crate) fn item_icon(it: &Item) -> Icon {
    match it.kind {
        Kind::App | Kind::File | Kind::Folder => Icon::Path(it.target.clone()),
        Kind::Window | Kind::Process if !it.args.is_empty() => Icon::Path(it.args.clone()),
        Kind::Bookmark => Icon::Favicon(it.target.clone()),
        Kind::System => crate::builtin::SysAction::from_id(&it.target).map_or(Icon::Kind(Kind::System), |a| Icon::Symbol(a.sym())),
        k => Icon::Kind(k),
    }
}

pub(crate) fn item_row_kind(it: &Item) -> Option<RowKind> {
    match it.kind {
        Kind::App => Some(RowKind::App),
        Kind::File => Some(RowKind::File),
        Kind::Folder => Some(RowKind::Folder),
        Kind::Bookmark => Some(RowKind::Url),
        Kind::Command if it.args == "url" => Some(RowKind::Url),
        Kind::Command | Kind::Window | Kind::Process | Kind::Setting | Kind::System => None,
    }
}

/// コマンド(設定のページ, Windowsの操作, 自作コマンド)の名前か別名に, 打った文字がぴったり一致したときの加点.
/// `lock`でLockをファイルより上に出す(C2).
fn exact_command_bonus(it: &Item, query: &str) -> i32 {
    if !matches!(it.kind, Kind::Setting | Kind::System | Kind::Command) && it.args != ALIAS_ARG {
        return 0;
    }
    let q = query.trim();
    if it.name.eq_ignore_ascii_case(q) || it.keys.iter().any(|k| k.eq_ignore_ascii_case(q)) {
        200
    } else {
        0
    }
}

pub(crate) fn catalog_row(src: Source, index: usize, it: &Item) -> Row {
    // ファイルとフォルダーのエイリアス(K71)は, 貼ったパスと同じ行にする(`→`のメニューも同じ)
    let alias_path = matches!(it.kind, Kind::File | Kind::Folder) && it.args == ALIAS_ARG;
    Row {
        name: it.name.clone(),
        sub: it.sub.clone(),
        sub_bold: vec![],
        sub_full_path: None,
        tag: (if it.kind == Kind::Process {
            crate::kill::ExplorerAction::from_target(&it.target).map_or(it.kind.tag(), crate::kill::ExplorerAction::tag)
        } else {
            it.kind.tag()
        }).into(),
        positions: vec![],
        action: if alias_path { Action::Path(it.target.clone()) } else { Action::Item { source: src, index } },
        kind: item_row_kind(it),
        learn_key: Some(it.learn_key()),
        warn: it.kind == Kind::Process,
        icon: item_icon(it),
        score: 0,
        parts: Default::default(),
    }
}

fn item_row(src: Source, it: &Item, hit: &Hit, learn: i32, query: &str) -> Row {
    let mut row = catalog_row(src, hit.index, it);
    row.parts = ScoreParts {
        matched: hit.score,
        kind: it.kind.search_weight(),
        exact: exact_command_bonus(it, query),
        learn,
    };
    row.score = row.parts.total();
    row.positions.clone_from(&hit.positions);
    if it.kind == Kind::Process {
        if crate::kill::ExplorerAction::from_target(&it.target).is_none() {
            if let Some((exe, titles)) = it.keys.split_first() {
                let (sub, bold) = crate::kill::sub_line(exe, it.data as usize, titles, hit.via.as_deref());
                row.sub = sub;
                row.sub_bold.extend(bold);
            }
        }
    } else if let Some(v) = hit.via.as_ref().filter(|v| it.args != ALIAS_ARG && !v.eq_ignore_ascii_case(&it.name)) {
        // 別名で一致したときは2行目にその語を出す(なぜ出たかがわかるように)
        row.sub = if it.sub.is_empty() { v.clone() } else { format!("{} · {}", v, it.sub) };
    }
    row
}

/// 貼り付けたパスの行(H1, K9: 普通のファイルと同じ見た目)
fn path_row(p: Pasted, ctx: &Ctx) -> Row {
    match p {
        Pasted::WinPath(raw) => {
            let full = ctx.env.expand(&raw);
            let kind = ctx.env.path_kind(&full);
            path_like_row(full, kind)
        }
        Pasted::WslPath(raw) => match ctx.env.wsl_unc(&raw) {
            Some(unc) => {
                let kind = ctx.env.path_kind(&unc);
                path_like_row(unc, kind)
            }
            None => Row {
                name: raw.clone(),
                sub: "WSL is not available".into(),
                sub_bold: vec![],
                sub_full_path: None,
                tag: "file".into(),
                positions: vec![],
                action: Action::Path(raw),
                kind: Some(RowKind::File),
                learn_key: None,
                warn: false,
                icon: Icon::Kind(Kind::File),
                score: 0,
                parts: Default::default(),
            },
        },
        Pasted::Url(url) => Row {
            name: url.clone(),
            sub: "Open in browser".into(),
            sub_bold: vec![],
            sub_full_path: None,
            tag: "url".into(),
            positions: vec![],
            action: Action::OpenUrl(url),
            kind: Some(RowKind::Url),
            learn_key: None,
            warn: false,
            icon: Icon::Web,
            score: 0,
            parts: Default::default(),
        },
        Pasted::BoxUrl { url, id, folder } => match ctx.env.box_path(&id, folder) {
            // Box Driveの手元のファイルに引けたら, 普通のファイルと同じ見た目にする(Enterで既定のアプリ)
            Some((local, is_dir)) => {
                let (name, parent) = pathlike::split_name(&local);
                Row {
                    name: if name.is_empty() { local.clone() } else { name.to_string() },
                    sub: parent.to_string(),
                    sub_bold: vec![],
                    sub_full_path: None,
                    tag: (if is_dir { "folder" } else { "file" }).into(),
                    positions: vec![],
                    action: Action::BoxUrl { url, id, folder: is_dir, local: Some(local.clone()) },
                    kind: Some(RowKind::for_path(is_dir)),
                    learn_key: None,
                    warn: false,
                    icon: if is_dir { Icon::Kind(Kind::Folder) } else { Icon::Path(local) },
                    score: 0,
                    parts: Default::default(),
                }
            }
            None => Row {
                name: format!("Box {} {}", if folder { "folder" } else { "file" }, id),
                sub: "Not found in Box Drive · Open in browser".into(),
                sub_bold: vec![],
                sub_full_path: None,
                tag: "url".into(),
                positions: vec![],
                action: Action::BoxUrl { url, id, folder, local: None },
                kind: Some(RowKind::Url),
                learn_key: None,
                warn: false,
                icon: Icon::Web,
                score: 0,
                parts: Default::default(),
            },
        },
    }
}

fn path_like_row(full: String, kind: PathKind) -> Row {
    let (name, parent) = pathlike::split_name(&full);
    let name = if name.is_empty() { full.clone() } else { name.to_string() };
    let (tag, sub) = match kind {
        PathKind::Dir => ("folder", parent.to_string()),
        PathKind::File => ("file", parent.to_string()),
        PathKind::Missing => ("file", format!("Not found · {}", parent)),
    };
    Row {
        name,
        sub,
        sub_bold: vec![],
        sub_full_path: None,
        tag: tag.into(),
        positions: vec![],
        action: Action::Path(full.clone()),
        kind: Some(RowKind::for_path(kind == PathKind::Dir)),
        learn_key: None,
        warn: false,
        icon: if kind == PathKind::Dir { Icon::Kind(Kind::Folder) } else { Icon::Path(full) },
        score: 0,
        parts: Default::default(),
    }
}

/// 自作コマンドの検索用の一覧(H2). ファイルとフォルダーは対象の名前でも探せる.
pub fn command_items(cfg: &Config) -> Vec<Item> {
    cfg.command
        .iter()
        .map(|c| {
            let (kind, target) = c.target().unwrap_or((CommandKind::Run, ""));
            let target = target.trim().to_string();
            match kind {
                CommandKind::File | CommandKind::Folder => {
                    let base = target.trim_end_matches('\\').rsplit('\\').next().unwrap_or(&target).to_string();
                    let mut it = Item::new(if kind == CommandKind::File { Kind::File } else { Kind::Folder }, &c.name, target.clone(), target);
                    it.args = ALIAS_ARG.into();
                    if !base.eq_ignore_ascii_case(&c.name) {
                        it.keys.push(base);
                    }
                    it
                }
                _ => {
                    let mut it = Item::new(Kind::Command, &c.name, target.clone(), target);
                    it.args = if kind == CommandKind::Url { "url".into() } else { "run".into() };
                    it
                }
            }
        })
        .collect()
}

/// ファイルとフォルダーのエイリアス(K71)の行の印(`Item::args`)
pub const ALIAS_ARG: &str = "alias";

/// アプリの別名(J6)を足す. `ppt = "PowerPoint"`ならPowerPointに`ppt`で一致させる.
pub fn apply_aliases(apps: &mut [Item], alias: &BTreeMap<String, String>) {
    for (a, target) in alias {
        for it in apps.iter_mut().filter(|it| it.name.eq_ignore_ascii_case(target)) {
            if !it.keys.iter().any(|k| k.eq_ignore_ascii_case(a)) {
                it.keys.push(a.clone());
            }
        }
    }
}

/// `jira ABC-123`のように, 自作コマンドの名前の後ろに文字があれば, そのコマンドの行を作る.
fn command_with_arg(text: &str, cfg: &Config) -> Option<Row> {
    let (head, rest) = text.trim().split_once(char::is_whitespace)?;
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let c = cfg.command.iter().find(|c| c.name.eq_ignore_ascii_case(head))?;
    if matches!(c.target(), Some((CommandKind::File | CommandKind::Folder, _))) {
        return None;
    }
    let (target, action, tag, icon, kind) = if let Some(u) = &c.url {
        let url = config::fill_query(u, &url_encode(rest));
        (url.clone(), Action::OpenUrl(url), "url", Icon::Web, Some(RowKind::Url))
    } else {
        let r = c.run.clone().unwrap_or_default();
        let cmd = if c.takes_query() { config::fill_query(&r, rest) } else { format!("{r} {rest}") };
        (cmd.clone(), Action::Run(cmd), "run", Icon::Kind(Kind::Command), None)
    };
    Some(Row { name: c.name.clone(), sub: target, sub_bold: vec![], sub_full_path: None, tag: tag.into(), positions: vec![], action, kind, learn_key: None, warn: false, icon, score: 0, parts: Default::default() })
}

/// `{q}`のある自作コマンドの行は, 名前の後ろの文字がないと開かない(K92).
/// `Enter`で入力欄を`jira `にして続きを待つ. もう`jira `と打ってあれば何もせず, 続きを打つよう2行目で促す
fn wait_for_query(rows: &mut [Row], text: &str, cfg: &Config) {
    let typed = text.trim_start();
    for r in rows.iter_mut() {
        let Action::Item { source: Source::Commands, index } = r.action else { continue };
        let Some(c) = cfg.command.get(index).filter(|c| c.requires_query()) else { continue };
        let waiting = typed.get(..c.name.len()).is_some_and(|head| head.eq_ignore_ascii_case(&c.name))
            && typed.get(c.name.len()..).is_some_and(|rest| !rest.is_empty() && rest.trim().is_empty());
        if waiting {
            r.sub = format!("Type what goes after {}", c.name);
            r.action = Action::Copy(String::new());
            r.kind = None;
        } else {
            r.action = Action::Fill(format!("{} ", c.name));
            r.kind = None;
        }
    }
}

/// URLに入れる文字の変換(英数字と一部の記号以外を%XXにする)
pub fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Google検索を開くURL. 設定のひな形に検索語を入れる.
pub fn google_url(query: &str, config: &config::Google) -> String {
    config.url.replace("{q}", &url_encode(query))
}

fn calc_rows(c: &calc::Calc) -> Vec<Row> {
    c.rows
        .iter()
        .map(|r| Row {
            name: r.value.clone(),
            sub: r.note.clone(),
            sub_bold: vec![],
            sub_full_path: None,
            tag: "copy".into(),
            positions: vec![],
            action: Action::Copy(r.copy.clone()),
            kind: Some(RowKind::Text),
            learn_key: None,
            warn: false,
            icon: Icon::Calc,
            score: 0,
            parts: Default::default(),
        })
        .collect()
}

/// `Enter`でChatGPTに質問する行
pub fn chatgpt_row(text: &str) -> Row {
    Row {
        name: text.trim().to_string(),
        sub: "Ask ChatGPT".into(),
        sub_bold: vec![],
        sub_full_path: None,
        tag: "ChatGPT".into(),
        positions: vec![],
        action: Action::ChatGpt(text.trim().to_string()),
        kind: None,
        learn_key: None,
        warn: false,
        icon: Icon::ChatGpt,
        score: 0,
        parts: Default::default(),
    }
}

/// `Enter`でGoogle検索する行
pub fn google_row(text: &str, cfg: &Config) -> Row {
    Row {
        name: text.trim().to_string(),
        sub: "Search Google".into(),
        sub_bold: vec![],
        sub_full_path: None,
        tag: "Google".into(),
        positions: vec![],
        action: Action::Google { query: text.trim().to_string(), config: cfg.google.clone() },
        kind: Some(RowKind::Url),
        learn_key: None,
        warn: false,
        icon: Icon::Google,
        score: 0,
        parts: Default::default(),
    }
}

/// 一致がないときの行を, 設定の順に出す
pub fn fallback_rows(text: &str, cfg: &Config) -> Vec<Row> {
    cfg.fallback.iter().filter_map(|fallback| fallback_row(text, cfg, fallback)).collect()
}

pub(crate) fn fallback_row(text: &str, cfg: &Config, fallback: &config::Fallback) -> Option<Row> {
    match fallback.builtin.as_deref() {
        Some("chatgpt") => Some(chatgpt_row(text)),
        Some("google") => Some(google_row(text, cfg)),
        Some(_) => None,
        None => url_fallback_row(text, fallback),
    }
}

/// 引数を取るスクリプトの行を上に足すときは, 一致がないときの行を外す(X27).
/// スクリプトを動かすつもりで打った文字なので, 差し込みの行は使わないため
pub fn drop_fallback_rows(rows: &mut Vec<Row>, text: &str, cfg: &Config) {
    let fallbacks = fallback_rows(text.trim(), cfg);
    rows.retain(|row| !fallbacks.contains(row));
}

/// 自分で足した差し込みの行
fn url_fallback_row(text: &str, fallback: &config::Fallback) -> Option<Row> {
    let text = text.trim();
    let (name, url) = fallback.search_url(text)?;
    Some(Row {
        name: text.into(),
        sub: format!("Search {name}"),
        sub_bold: vec![],
        sub_full_path: None,
        tag: RowTag::Fallback(name.into()),
        positions: vec![],
        action: Action::OpenUrl(url),
        kind: Some(RowKind::Url),
        learn_key: None,
        warn: false,
        icon: Icon::Symbol(Sym::Globe),
        score: 0,
        parts: Default::default(),
    })
}

/// パスの補完(2026-11-24): `%APPDATA%\`や`C:\Users\`のように`\`のあとに, そのフォルダーの中身を出す.
/// `\`のあとに打った文字で絞る(頭が一致するもの → 途中に含むもの, それぞれフォルダーが先).
/// 共有フォルダーとWSL(`\\`で始まる)は, 届かないと待たされるので出さない
fn child_rows(raw: &str, ctx: &Ctx) -> Vec<Row> {
    if raw.starts_with("\\\\") {
        return vec![];
    }
    let Some(i) = raw.rfind('\\') else { return vec![] };
    let (dir_raw, filter) = (&raw[..=i], &raw[i + 1..]);
    let dir = ctx.env.expand(dir_raw);
    let f = filter.to_lowercase();
    let flen = f.chars().count();
    let mut v: Vec<(u8, bool, String, Vec<u32>)> = ctx
        .env
        .list_dir(&dir)
        .into_iter()
        .filter_map(|(name, is_dir)| {
            let l = name.to_lowercase();
            if !f.is_empty() && l == f {
                // 打った名前そのものは1行目(パスの行)に出ている
                return None;
            }
            if f.is_empty() || l.starts_with(&f) {
                Some((0, is_dir, name, (0..flen as u32).collect()))
            } else {
                let at = l.find(&f)?;
                let start = l[..at].chars().count() as u32;
                Some((1, is_dir, name, (start..start + flen as u32).collect()))
            }
        })
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)).then_with(|| a.2.to_lowercase().cmp(&b.2.to_lowercase())));
    v.truncate(MAX_ROWS - 1);
    let parent = dir.trim_end_matches('\\').to_string();
    v.into_iter()
        .map(|(_, is_dir, name, positions)| {
            let full = format!("{parent}\\{name}");
            Row {
                name,
                sub: parent.clone(),
                sub_bold: vec![],
                sub_full_path: None,
                tag: (if is_dir { "folder" } else { "file" }).into(),
                positions,
                action: Action::Path(full.clone()),
                kind: Some(RowKind::for_path(is_dir)),
                learn_key: None,
                warn: false,
                icon: if is_dir { Icon::Kind(Kind::Folder) } else { Icon::Path(full) },
                score: 0,
                parts: Default::default(),
            }
        })
        .collect()
}

/// 補完で入力欄に入れる文字(`Tab`. K52. 前は`→`). `%APPDATA%`の行は`%APPDATA%\`, パスの中身の行は打ったフォルダー+名前(フォルダーなら`\`も)
pub fn completion(input: &str, row: &Row, is_dir: bool) -> Option<String> {
    if row.name.starts_with('%') && row.name.ends_with('%') && row.name.len() > 2 {
        return Some(format!("{}\\", row.name));
    }
    let Some(Pasted::WinPath(raw)) = pathlike::detect(input) else { return None };
    let Action::Path(p) = &row.action else { return None };
    // `\`で終わる行は打ったフォルダーそのもの(1行目). 足す名前はない(続けて→を押すと名前が重なっていた. 確認8のP5)
    if p.ends_with('\\') {
        return None;
    }
    let i = raw.rfind('\\')?;
    let text = format!("{}{}{}", &raw[..=i], row.name, if is_dir { "\\" } else { "" });
    (text != raw).then_some(text)
}

#[derive(Debug, PartialEq, Eq)]
pub enum RightArrow {
    MoveCaret,
    OpenMenu,
    Ignore,
}

/// `→`は入力欄の終わりにいるときだけ, 選んだ行の操作に使う.
pub fn right_arrow(caret_at_end: bool, action: Option<&Action>) -> RightArrow {
    match (caret_at_end, action) {
        (false, _) => RightArrow::MoveCaret,
        (true, Some(Action::Manual(_) | Action::SaveAiScript)) => RightArrow::Ignore,
        (true, _) => RightArrow::OpenMenu,
    }
}

/// 検索先が使えないか, 検索する名前がまだないときの案内.
pub fn search_notice(mode: Mode, text: &str, available: bool) -> Option<Row> {
    let (name, sub) = match (mode, available) {
        (Mode::Wsl, false) => ("WSL is not installed", "Install WSL to search your WSL home"),
        (Mode::Box, false) => ("Box Drive was not found", "Box Drive's sync folder is needed to search Box"),
        _ if !text.trim().is_empty() => return None,
        _ => {
            let sub = match mode {
                Mode::Wsl => "Searches your WSL home",
                Mode::Box => "Searches Box Drive",
                Mode::App => "Searches apps",
                Mode::File => "Searches files and folders",
                Mode::Bookmark => "Searches Chrome and Edge bookmarks",
                _ => return None,
            };
            ("Type a name to search", sub)
        }
    };
    Some(notice_row(name, sub))
}

pub(crate) fn notice_row(name: &str, sub: &str) -> Row {
    Row {
        name: name.into(),
        sub: sub.into(),
        sub_bold: vec![],
        sub_full_path: None,
        tag: "".into(),
        positions: vec![],
        action: Action::Copy(String::new()),
        kind: None,
        learn_key: None,
        warn: false,
        icon: Icon::Symbol(Sym::Search),
        score: 0,
        parts: Default::default(),
    }
}

/// 一覧の行を作る. `file_hits`はファイルの検索の結果(まだなら空. 遅い検索は見つかった分から足す. J1).
pub fn build(input: &str, ctx: &Ctx, prep: &Prepared, file_hits: &[(usize, FileHit)]) -> (Mode, Vec<Row>) {
    let prefixes = ctx.config.prefixes();
    let (mode, text) = parse(input, &prefixes);
    (mode, build_for_mode(mode, text, ctx, prep, file_hits))
}

/// 選んだモードと入力欄の文字から行を作る. 文字の先頭にあるキーワードは読み直さない.
pub fn build_for_mode(mode: Mode, text: &str, ctx: &Ctx, prep: &Prepared, file_hits: &[(usize, FileHit)]) -> Vec<Row> {
    let mut rows = build_rows(mode, text, ctx, prep, file_hits);
    distinguish_catalog_rows(&mut rows, &ctx.sources);
    shorten_duplicate_paths(rows)
}

fn build_rows(mode: Mode, text: &str, ctx: &Ctx, prep: &Prepared, file_hits: &[(usize, FileHit)]) -> Vec<Row> {
    if mode == Mode::Dict {
        return crate::userdict::rows(ctx.user_dict, prep);
    }
    // `alias`(`エイリアス`)と打つと, 自分で登録したエイリアスを先頭に並べ, その下にふつうの結果(K91. モックの1=B).
    // `alias mitsu`のように続けたら, エイリアスの中で絞って, 合うものだけ. 合うものがなければふつうの検索
    if mode == Mode::All {
        if let Some(rest) = help::alias_words(text) {
            let src = help::HelpSources { system: ctx.sources.system, apps: ctx.sources.apps, commands: ctx.sources.commands };
            let mut rows = help::alias_rows(ctx.config, &src, rest);
            if !rows.is_empty() {
                if rest.is_empty() {
                    rows.extend(build_normal(mode, text, ctx, prep, file_hits));
                }
                return rows;
            }
        }
    }
    build_normal(mode, text, ctx, prep, file_hits)
}

/// 名前を先頭と末尾に分ける. 末尾がSomeなら, その前に「…」を1文字置く.
pub fn split_display_name(name: &str, max_chars: usize) -> (&str, Option<&str>) {
    let len = name.chars().count();
    if len <= max_chars {
        return (name, None);
    }
    if max_chars == 0 {
        return ("", None);
    }
    let tail_len = 12.min(max_chars - 1);
    let head_len = max_chars - 1 - tail_len;
    let byte_at = |i| name.char_indices().nth(i).map_or(name.len(), |(byte, _)| byte);
    (&name[..byte_at(head_len)], Some(&name[byte_at(len - tail_len)..]))
}

pub(crate) fn distinguish_catalog_rows(rows: &mut [Row], sources: &Sources<'_>) {
    let mut groups = HashMap::<(Source, String), Vec<(usize, &Item)>>::new();
    for (i, row) in rows.iter().enumerate() {
        let Action::Item { source: source @ (Source::Bookmarks | Source::Apps), index } = row.action else { continue };
        if let Some(it) = sources.item(source, index) {
            groups.entry((source, row.name.to_lowercase())).or_default().push((i, it));
        }
    }
    for ((source, _), group) in groups.into_iter().filter(|(_, group)| group.len() > 1) {
        if source == Source::Bookmarks {
            let locations: Vec<_> = group.iter().filter_map(|&(i, it)| {
                bookmark_host_path(&it.target).map(|(host, path)| (i, host, path))
            }).collect();
            for &(i, host, path) in &locations {
                if !rows[i].sub.is_empty() {
                    rows[i].sub.push_str(" · ");
                }
                rows[i].sub.push_str(host);
                if locations.iter().any(|&(j, other, _)| i != j && other.eq_ignore_ascii_case(host)) {
                    rows[i].sub.push_str(path);
                }
            }
        } else {
            for &(i, it) in &group {
                let folder = pathlike::split_name(&it.target).1;
                let location = if let Some(id) = it.target.strip_prefix(r"shell:AppsFolder\") {
                    id
                } else if folder.is_empty() || group.iter().any(|&(j, other)| {
                    i != j && pathlike::split_name(&other.target).1.eq_ignore_ascii_case(folder)
                }) {
                    &it.target
                } else if folder.len() == 2 && folder.ends_with(':') {
                    &it.target[..3]
                } else {
                    folder
                };
                let sub = &mut rows[i].sub;
                if *sub == it.sub {
                    *sub = location.to_string();
                } else if it.sub.is_empty() {
                    sub.push_str(" · ");
                    sub.push_str(location);
                } else if let Some(alias) = sub.strip_suffix(&it.sub) {
                    *sub = format!("{alias}{location}");
                }
            }
        }
    }
}

/// ユーザー名, ポート, クエリ, フラグメントを除いてホストとパスを取り出す.
fn bookmark_host_path(url: &str) -> Option<(&str, &str)> {
    let (_, rest) = url.split_once("://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    let host_port = authority.rsplit('@').next()?;
    let host = if host_port.starts_with('[') {
        &host_port[..=host_port.find(']')?]
    } else {
        host_port.split(':').next()?
    };
    let path = tail.split(['?', '#']).next()?;
    (!host.is_empty()).then_some((host, path))
}

/// UNCのホスト名は先頭の2つの区切りと合わせて1部分にする.
fn path_parts(path: &str) -> impl Iterator<Item = &str> {
    let start = if path.starts_with(r"\\") { 2 } else { 0 };
    let end = path[start..].find('\\').map_or(path.len(), |i| start + i);
    std::iter::once(&path[..end]).chain(path.get(end + 1..).into_iter().flat_map(|tail| tail.split('\\')))
}

fn shorten_duplicate_paths(mut rows: Vec<Row>) -> Vec<Row> {
    let mut groups = BTreeMap::<String, Vec<usize>>::new();
    for (i, row) in rows.iter().enumerate() {
        let is_parent = match &row.action {
            Action::File { .. } => true,
            Action::Path(path) | Action::BoxUrl { local: Some(path), .. } => row.sub == pathlike::split_name(path).1,
            _ => false,
        };
        if is_parent && !row.sub.is_empty() {
            groups.entry(row.name.to_lowercase()).or_default().push(i);
        }
    }
    for group in groups.values().filter(|g| g.len() > 1) {
        let paths: Vec<Vec<_>> = group.iter().map(|&i| {
            path_parts(rows[i].sub.trim_end_matches('\\')).map(str::to_lowercase).collect()
        }).collect();
        let mut depths = BTreeMap::<usize, Vec<usize>>::new();
        for (i, parts) in paths.iter().enumerate() {
            depths.entry(parts.len()).or_default().push(i);
        }
        for (depth, same_depth) in depths {
            let first = same_depth[0];
            let mut differs = vec![false; depth];
            if same_depth.len() == 1 {
                // ほかのどのパスとも区別できる最初の位置は, 最長の共通部分の直後.
                let shared = paths.iter().enumerate().filter(|&(i, _)| i != first)
                    .map(|(_, other)| paths[first].iter().zip(other).take_while(|(a, b)| a == b).count())
                    .max().unwrap_or(0);
                if let Some(part) = differs.get_mut(shared) {
                    *part = true;
                }
            } else {
                for &i in &same_depth[1..] {
                    for (j, different) in differs.iter_mut().enumerate() {
                        *different |= paths[first][j] != paths[i][j];
                    }
                }
                if !differs.contains(&true) {
                    continue;
                }
            }
            for i in same_depth {
                let row = &mut rows[group[i]];
                let (sub, bold) = compact_path(&row.sub, &differs);
                if sub == row.sub && bold.is_empty() {
                    continue;
                }
                row.sub_full_path = Some(std::mem::replace(&mut row.sub, sub));
                row.sub_bold = bold;
            }
        }
    }
    rows
}

fn compact_path(full: &str, differs: &[bool]) -> (String, Vec<(u32, u32)>) {
    let path = full.trim_end_matches('\\');
    let mut parts = path_parts(path).peekable();
    let mut sub = String::new();
    let mut bold = Vec::new();
    let mut offset = 0;
    let mut omitted = false;
    for (j, &different) in differs.iter().enumerate() {
        let Some(part) = parts.next() else { break };
        let keep = j == 0 || different || parts.peek().is_none();
        if !keep && omitted {
            continue;
        }
        if j != 0 {
            sub.push('\\');
            offset += 1;
        }
        let shown = if keep { part } else { "…" };
        sub.push_str(shown);
        let end = offset + shown.chars().count() as u32;
        if different && offset < end {
            bold.push((offset, end));
        }
        offset = end;
        omitted = !keep;
    }
    sub.push_str(&full[path.len()..]);
    (sub, bold)
}

fn build_normal(mode: Mode, text: &str, ctx: &Ctx, prep: &Prepared, file_hits: &[(usize, FileHit)]) -> Vec<Row> {
    let text_trim = text.trim();
    // 計算モードでは, 答えが出ないときは何も出さない(K50)
    if mode == Mode::Calc {
        return calc::evaluate(text_trim).map(|c| calc_rows(&c)).unwrap_or_default();
    }
    if text_trim.is_empty() {
        if mode == Mode::Kill {
            return ctx.sources.processes.items.iter().enumerate().map(|(i, it)| catalog_row(Source::Processes, i, it)).collect();
        }
        return search_notice(mode, text_trim, true).into_iter().collect();
    }
    if let Some(words) = help::filter_words(mode, text_trim) {
        return help::rows(ctx.config, &help::HelpSources { system: ctx.sources.system, apps: ctx.sources.apps, commands: ctx.sources.commands }, vec![], words);
    }
    if mode == Mode::Google {
        return vec![google_row(text_trim, ctx.config)];
    }
    if mode == Mode::ChatGpt {
        return vec![chatgpt_row(text_trim)];
    }
    if mode == Mode::All {
        if let Some(p) = pathlike::detect(text) {
            let mut out = vec![path_row(p.clone(), ctx)];
            if let Pasted::WinPath(raw) = &p {
                let kids = child_rows(raw, ctx);
                // 打ちかけの名前(まだないパス)より, 中身の候補を出す
                if !kids.is_empty() && out[0].sub.starts_with("Not found") {
                    out.clear();
                }
                out.extend(kids);
            }
            return out;
        }
    }
    let query = FileQuery::parse(text_trim);
    let filtered = matches!(mode, Mode::All | Mode::File | Mode::Box | Mode::Wsl) && query.is_structured();
    let mut out = Vec::new();
    if mode == Mode::All && (!filtered || query.is_implicit_and_only()) {
        out.extend(command_with_arg(text_trim, ctx.config));
    }
    let mut rows = ranked_rows(mode, text_trim, filtered, ctx, prep, file_hits, None);
    if mode == Mode::All {
        wait_for_query(&mut rows, text, ctx.config);
    }
    out.extend(rows);
    out.truncate(MAX_ROWS);
    if out.is_empty() && mode == Mode::All {
        // `*`や括弧でファイルを探した場合も, 一致がなければ式として試す.
        if text_trim.contains(['+', '-', '*', '/', '%', '^'])
            && text_trim.chars().all(|c| c.is_ascii_digit() || c.is_whitespace() || "+-*/().,%^".contains(c))
        {
            if let Some(result) = calc::evaluate(text_trim) {
                return calc_rows(&result);
            }
        }
        if !filtered {
            out.extend(fallback_rows(text_trim, ctx.config));
        }
    }
    out
}

pub fn argument_rows(
    text: &str, ctx: &Ctx, prep: &Prepared, file_hits: &[(usize, FileHit)],
    filter: &crate::argrows::RowFilter, wsl: bool,
) -> Vec<Row> {
    let text = text.trim();
    let query = FileQuery::parse(text);
    let filtered = text.is_empty() || query.is_structured();
    if !wsl {
        if let Some(pasted) = pathlike::detect(text) {
            let row = path_row(pasted, ctx);
            let value = match &row.action {
                Action::Path(value) | Action::OpenUrl(value) => Some(value),
                Action::BoxUrl { url, local, .. } => Some(local.as_ref().unwrap_or(url)),
                _ => None,
            };
            let allowed = row.kind.zip(value).is_some_and(|(kind, value)| filter.allows(kind, value));
            return if allowed { vec![row] } else { vec![] };
        }
    }
    let mode = if wsl { Mode::Wsl } else { Mode::All };
    let mut rows = ranked_rows(mode, text, filtered, ctx, prep, file_hits, Some(filter));
    if text.is_empty() {
        rows.sort_by_cached_key(|row| row.name.to_lowercase());
    } else if !wsl && (!filtered || query.is_implicit_and_only()) {
        if let Some(row) = command_with_arg(text, ctx.config).filter(|row| {
            matches!(&row.action, Action::OpenUrl(value) if filter.allows(RowKind::Url, value))
        }) {
            rows.insert(0, row);
        }
    }
    rows
}

fn ranked_rows(
    mode: Mode, text: &str, filtered: bool, ctx: &Ctx, prep: &Prepared, file_hits: &[(usize, FileHit)],
    argument: Option<&crate::argrows::RowFilter>,
) -> Vec<Row> {
    let mut ranked = Vec::new();
    let sources: &[Source] = match mode {
        _ if filtered => &[],
        Mode::All => &[Source::Apps, Source::Bookmarks, Source::Settings, Source::System, Source::Commands, Source::Folders],
        Mode::App => &[Source::Apps],
        Mode::Bookmark => &[Source::Bookmarks],
        Mode::Kill => &[Source::Processes],
        Mode::File => &[Source::Folders],
        Mode::Wsl | Mode::Box | Mode::Google | Mode::ChatGpt | Mode::Clipboard | Mode::Calc | Mode::Snapshot | Mode::Calendar | Mode::Dict => &[],
    };
    let boost = ctx.learn.for_query(text, ctx.now);
    let learn = |it: &Item| {
        if boost.is_empty() { 0 } else { boost.boost(&it.learn_key()) }
    };
    for &s in sources {
        let cat = ctx.sources.get(s);
        for (h, learned) in cat.search_with_learning(prep, MAX_ROWS, |it| {
            argument.is_none_or(|filter| {
                item_row_kind(it).is_some_and(|kind| filter.allows(kind, &it.target))
                    && !(s == Source::Commands && ctx.config.command.iter().any(|command| {
                        command.name == it.name && command.requires_query()
                    }))
            })
        }, learn) {
            let item = &cat.items[h.index];
            let row = item_row(s, item, &h, learned, text);
            // 空白を含む名前でも, コマンド全体に一致したらそのままの一致として扱う.
            let tier = if row.parts.exact > 0 { MatchTier::Direct } else { h.tier };
            ranked.push((match_rank(tier, row.score, learned), row));
        }
    }
    // `file_scope`で選んだ索引の検索結果を画面の側から受け取る.
    if matches!(mode, Mode::All | Mode::File | Mode::Box | Mode::Wsl) {
        // アプリとして出したショートカット(デスクトップのものなど. K30)は, ファイルの行には出さない
        let mut app_paths: std::collections::HashSet<String> = ranked
            .iter()
            .map(|(_, row)| row)
            .filter(|r| r.tag() == "app")
            .filter_map(|r| if let Icon::Path(p) = &r.icon { Some(p.to_lowercase()) } else { None })
            .collect();
        if !filtered && !file_hits.is_empty() && argument.is_some_and(|filter| filter.kind == RowKind::File) {
            let apps = ctx.sources.apps;
            app_paths.extend(apps.search_with_learning(prep, MAX_ROWS, |_| true, learn).into_iter()
                .map(|(hit, _)| apps.items[hit.index].target.to_lowercase()));
        }
        for (t, h) in file_hits {
            let Some(table) = ctx.tables.get(*t) else { continue };
            let path = table.path(h.id);
            if app_paths.contains(&path.to_lowercase()) {
                continue;
            }
            let kind = table.kind(h.id);
            let key = path_key(&path);
            let parts = ScoreParts {
                matched: h.score,
                kind: kind.search_weight(),
                exact: 0,
                learn: h.learn,
            };
            let row = Row {
                name: table.name(h.id).to_string(),
                sub: table.parent_path(h.id),
                sub_bold: vec![],
                sub_full_path: None,
                tag: kind.tag().into(),
                positions: h.positions.clone(),
                action: Action::File { table: *t, id: h.id },
                kind: Some(RowKind::for_path(kind == Kind::Folder)),
                learn_key: Some(key),
                warn: false,
                icon: if kind == Kind::Folder { Icon::Kind(Kind::Folder) } else { Icon::Path(path) },
                score: parts.total(),
                parts,
            };
            ranked.push((match_rank(h.tier, row.score, h.learn), row));
        }
    }
    ranked.sort_by(|(a, a_row), (b, b_row)| b.cmp(a).then_with(|| a_row.name.len().cmp(&b_row.name.len())));
    // 同じものが2回出ないようにする(アプリの一覧とファイルの索引の両方にあるなど)
    let mut seen = std::collections::HashSet::new();
    ranked.into_iter()
        .map(|(_, row)| row)
        .filter(|row| row.learn_key.as_ref().map_or(true, |k| seen.insert(k.clone())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_arrow_on_manual_row_moves_caret_until_end() {
        let manual = Action::Manual("keys".into());
        assert_eq!(right_arrow(false, Some(&manual)), RightArrow::MoveCaret);
        assert_eq!(right_arrow(true, Some(&manual)), RightArrow::Ignore);
        let copy = Action::Copy("result".into());
        assert_eq!(right_arrow(true, Some(&copy)), RightArrow::OpenMenu);
    }

    #[test]
    fn help_lists_keywords_and_commands() {
        let mut cfg = Config::parse("[[command]]\nname = \"jira\"\nurl = \"https://jira.example.com/browse/{q}\"\n").unwrap();
        cfg.prefix.wsl = String::new();
        let (sys, none) = (Catalog::new(builtin::system_items()), Catalog::new(vec![]));
        let rows = help::rows(&cfg, &help::HelpSources { system: &sys, apps: &none, commands: &none }, vec![], "");
        assert_eq!(rows[0].name, "Apps");
        assert_eq!(rows[0].sub, "Search only apps");
        assert_eq!(rows[0].action, Action::Fill("a ".into()));
        // キーワードは右端のタグ(K74)
        assert_eq!(help::keyword_chip(&rows[0]), Some(("a", true)));
        assert_eq!(rows[0].icon, Icon::Symbol(Sym::Apps));
        // 空にしたキーワード(WSL)は出さない
        assert!(!rows.iter().any(|r| r.name == "WSL"));
        let saved = rows.iter().find(|r| r.name == "Saved calculations").unwrap();
        assert_eq!(saved.sub, "Calculation results saved with Ctrl+S");
        assert_eq!(help::keyword_chip(saved), Some(("snap", true)));
        let save_key = rows.iter().find(|r| r.name == "Ctrl+S").unwrap();
        assert_eq!(save_key.sub, "Save the calculation result (see snap)");
        let lock = rows.iter().find(|r| r.name == "Lock").unwrap();
        assert_eq!((lock.tag(), lock.icon.clone(), help::keyword_chip(lock)), ("system", Icon::Symbol(Sym::Lock), None));
        let key = rows.iter().find(|r| r.tag() == "key").unwrap();
        assert_eq!((key.icon.clone(), help::keyword_chip(key)), (Icon::Symbol(Sym::Keyboard), None));
        let command = rows.iter().find(|r| r.tag() == "command").unwrap();
        assert_eq!(command.name, "jira");
        assert_eq!(command.action, Action::Fill("jira ".into()));
        assert_eq!((help::keyword_chip(command), command.icon.clone()), (Some(("jira", true)), Icon::Symbol(Sym::Globe)));
        // キーワードで絞れる
        let none = Catalog::new(vec![]);
        let snap = help::rows(&cfg, &help::HelpSources { system: &none, apps: &none, commands: &none }, vec![], "snap");
        assert_eq!(snap[0].name, "Saved calculations");
    }
    use crate::builtin;
    use crate::kill::{self, ExplorerFolder, Proc, WinInfo};
    use std::sync::atomic::AtomicBool;

    struct FakeEnv;
    impl Env for FakeEnv {
        fn expand(&self, p: &str) -> String {
            p.replace("%USERPROFILE%", r"C:\Users\me").replace("%APPDATA%", r"C:\Users\me\AppData\Roaming")
        }
        fn path_kind(&self, p: &str) -> PathKind {
            if p.ends_with(".docx") { PathKind::File } else if p.ends_with("Missing") || p.ends_with("hiki") { PathKind::Missing } else { PathKind::Dir }
        }
        fn wsl_unc(&self, p: &str) -> Option<String> {
            Some(pathlike::wsl_to_unc(p, "Ubuntu", Some("/home/me")))
        }
        fn box_path(&self, id: &str, folder: bool) -> Option<(String, bool)> {
            match (id, folder) {
                ("123", false) => Some((r"C:\Users\me\Box\Team\plan.xlsx".into(), false)),
                ("123", true) => Some((r"C:\Users\me\Box\Team".into(), true)),
                _ => None,
            }
        }
        fn list_dir(&self, dir: &str) -> Vec<(String, bool)> {
            if dir == r"C:\Users\me\AppData\Roaming\" {
                vec![("Hikidashi".into(), true), ("Code".into(), true), ("my-hikidashi.txt".into(), false), ("Microsoft".into(), true)]
            } else {
                vec![]
            }
        }
    }

    struct World {
        cfg: Config,
        apps: Catalog,
        bms: Catalog,
        procs: Catalog,
        sets: Catalog,
        sys: Catalog,
        cmds: Catalog,
        folders: Catalog,
        table: FileTable,
        learn: Learn,
    }

    impl World {
        fn sources(&self) -> Sources<'_> {
            Sources { apps: &self.apps, bookmarks: &self.bms, processes: &self.procs, settings: &self.sets, system: &self.sys, commands: &self.cmds, folders: &self.folders }
        }
    }

    impl RowLookup for World {
        fn file_path(&self, table: usize, id: u32) -> Option<String> {
            (table == 0 && (id as usize) < self.table.len()).then(|| self.table.path(id))
        }

        fn item(&self, source: Source, index: usize) -> Option<Item> {
            self.sources().item(source, index).cloned()
        }

        fn clip_text(&self, id: u64) -> Option<String> {
            (id == 1).then(|| "行1\n行2".into())
        }
    }

    fn world() -> World {
        let cfg = Config::parse("[alias]\nppt = \"PowerPoint\"\n[[command]]\nname = \"jira\"\nurl = \"https://jira.example.com/browse/{q}\"\n[[command]]\nname = \"dot\"\ntitle = \"Open dotfile\"\nrun = 'code C:\\dot'\n").unwrap();
        let powerpoint = r"C:\ProgramData\Start Menu\PowerPoint.lnk";
        let mut apps = vec![
            Item::new(Kind::App, "PowerPoint", powerpoint, powerpoint).with_keys(&["powerpnt"]),
            Item::new(Kind::App, "Notepad", "", r"C:\Start Menu\Notepad.lnk").with_keys(&["notepad"]),
        ];
        apply_aliases(&mut apps, &cfg.alias);
        let mut table = FileTable::new('\\');
        let root = table.push(None, r"C:\Users\me", true, 0);
        let docs = table.push(Some(root), "Documents", true, 0);
        table.push(Some(docs), "proposal.docx", false, 0);
        table.push(Some(docs), "2024_budget.xlsx", false, 0);
        table.push(Some(docs), "定例会議.xlsx", false, 0);
        World {
            apps: Catalog::new(apps),
            bms: Catalog::new(vec![Item::new(Kind::Bookmark, "Project board", "Bookmarks bar", "https://example.com/board")]),
            procs: Catalog::new(kill::items(vec![process(5, "chrome.exe", "")], vec![], 0, |_| None)),
            sets: Catalog::new(builtin::settings_items()),
            sys: Catalog::new(builtin::system_items()),
            cmds: Catalog::new(command_items(&cfg)),
            folders: Catalog::new(builtin::folder_items(&[("APPDATA".into(), r"C:\Users\me\AppData\Roaming".into()), ("LOCALAPPDATA".into(), r"C:\Users\me\AppData\Local".into())])),
            cfg,
            table,
            learn: Learn::default(),
        }
    }

    #[test]
    fn argument_catalog_search_takes_the_requested_kind_before_applying_the_limit() {
        let mut w = world();
        w.apps = Catalog::new((0..MAX_ROWS + 1).map(|i| {
            Item::new(Kind::App, "Project", "", format!(r"C:\Apps\Project {i}.lnk"))
        }).collect());
        let ctx = Ctx {
            config: &w.cfg, user_dict: None, sources: w.sources(), tables: &[],
            learn: &w.learn, now: 0, env: &FakeEnv,
        };
        let query = "Project";
        let prep = Prepared::new(query, Default::default());
        let filter = crate::argrows::RowFilter::new(RowKind::Url, None, vec![]);
        let rows = argument_rows(query, &ctx, &prep, &[], &filter, false);
        assert_eq!(rows.iter().map(|row| row_value(row, &w).unwrap()).collect::<Vec<_>>(), ["https://example.com/board"]);
    }

    fn run(w: &World, input: &str) -> (Mode, Vec<Row>) {
        run_query(w, input, None)
    }

    fn run_query(w: &World, input: &str, selected: Option<Mode>) -> (Mode, Vec<Row>) {
        run_query_with_dict(w, input, selected, Default::default())
    }

    fn run_query_with_dict(w: &World, input: &str, selected: Option<Mode>, dict: crate::migemo::Dicts<'_>) -> (Mode, Vec<Row>) {
        let tables = [&w.table];
        let ctx = Ctx {
            user_dict: dict.user,
            config: &w.cfg,
            sources: w.sources(),
            tables: &tables,
            learn: &w.learn,
            now: 0,
            env: &FakeEnv,
        };
        let text = selected.map_or_else(|| parse(input, &w.cfg.prefixes()).1, |_| input);
        let prep = Prepared::new(text.trim(), dict);
        let query = FileQuery::parse(text.trim()).prepare(dict, 0);
        let cancel = AtomicBool::new(false);
        let boost = w.learn.for_query(text, ctx.now);
        let hits: Vec<(usize, FileHit)> = w.table.search_ranked(&query, MAX_ROWS, &cancel, false, &boost).into_iter().map(|h| (0, h)).collect();
        match selected {
            Some(mode) => (mode, build_for_mode(mode, text, &ctx, &prep, &hits)),
            None => build(input, &ctx, &prep, &hits),
        }
    }

    fn names(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.name.as_str()).collect()
    }

    #[test]
    fn dictionary_lists_entries_in_file_order_up_to_max_rows() {
        use crate::userdict::{Format, UserDict};

        let mut user = UserDict::default();
        user.add_file("a.csv", Format::Csv, "ぴよぴよ,検収係,納品物を確かめる係");
        user.add_file("b.tsv", Format::Tsv, "QZLNA\t低雑音増幅器");
        let rest: String = (2..=MAX_ROWS).map(|i| format!("WORD{i}\tWord {i}\n")).collect();
        user.add_file("c.tsv", Format::Tsv, &rest);
        let dicts = crate::migemo::Dicts { user: Some(&user), main: None };
        let (mode, rows) = run_query_with_dict(&world(), "dic ", None, dicts);
        assert_eq!(mode, Mode::Dict);
        assert_eq!(rows.len(), MAX_ROWS);
        assert_eq!(names(&rows[..3]), ["検収係", "低雑音増幅器", "Word 2"]);
        assert_eq!(rows.last().unwrap().name, format!("Word {}", MAX_ROWS - 1));
        assert_eq!(rows[0].sub, "ぴよぴよ · 納品物を確かめる係");
        assert_eq!(rows[1].sub, "QZLNA");
        assert!(rows.iter().all(|row| row.tag() == "dict" && row.learn_key.is_none()));
    }

    #[test]
    fn dictionary_search_checks_readings_and_words_before_descriptions() {
        use crate::migemo::{Dict, Dicts};
        use crate::userdict::{Format, UserDict};

        let mut user = UserDict::default();
        user.add_file("words.tsv", Format::Tsv, concat!(
            "てすと\t説明の行\tkaigi\n",
            "かいぎ\t会議室\n",
            "ROOM1\tKaigi\n",
            "QZLNA\t低雑音増幅器\t受信の最初の増幅器\n",
            "ぴよぴよ\t検収係\n",
            "あい\t連絡札\n",
            "WORD1\t会議室の鍵\n",
            "はこ\t鍵付き箱\n",
        ));
        let main = Dict::parse("けんしゅう /検収/\nじゅしん /受信/\nほん /本/");
        let dicts = Dicts { user: Some(&user), main: Some(&main) };
        let w = world();
        let search = |input| run_query_with_dict(&w, input, None, dicts).1;
        assert_eq!(names(&search("dic kaigi")), ["Kaigi", "会議室", "会議室の鍵", "説明の行"]);
        assert_eq!(names(&search("dic ai")), ["Kaigi", "連絡札", "説明の行"]);
        assert_eq!(names(&search("dic かいぎ")), ["会議室"]);
        assert_eq!(names(&search("dic qzlna")), ["低雑音増幅器"]);
        assert_eq!(names(&search("dic jushin")), ["低雑音増幅器"]);
        assert_eq!(names(&search("dic kenshu")), ["検収係"]);
        assert_eq!(names(&search("dic 受信")), ["低雑音増幅器"]);
        assert_eq!(names(&search("dic hon")), ["No words match"]);
        assert_eq!(names(&run_query_with_dict(&w, "dic hon", None, Dicts::main(&main)).1), ["No dictionary files"]);
    }

    #[test]
    fn dictionary_lookup_uses_fallback_order_keys_and_the_entry_query() {
        use crate::config::{KEY_ALT, KEY_CTRL, KEY_SHIFT};
        use crate::migemo::Dicts;
        use crate::userdict::{Format, LookupAction, UserDict};

        let mut w = world();
        w.cfg = Config::parse(concat!(
            "[keys]\ngoogle = ''\n",
            "[[fallback]]\nbuiltin = 'chatgpt'\n",
            "[[fallback]]\nbuiltin = 'google'\n",
            "[[fallback]]\nname = 'Wiki'\nurl = 'https://wiki.example.com/?q={q}'\nkey = 'Shift+Alt+Enter'\n",
        )).unwrap();
        let mut user = UserDict::default();
        user.add_file("words.tsv", Format::Tsv, "QZLNA\t低雑音増幅器\t受信の増幅器\nかいぎ\t会議室\n");
        let (_, rows) = run_query_with_dict(&w, "dic ", None, Dicts { user: Some(&user), main: None });
        let Action::Dict(entry) = &rows[0].action else { panic!("a dictionary row must open its lookup menu") };
        let menu = entry.lookup_menu(&w.cfg);
        assert_eq!(menu.title, "Look up “QZLNA 低雑音増幅器”");
        assert_eq!(menu.copy_start, Some(3));
        assert_eq!(
            crate::searchlog::menu(&rows[0], menu.items.iter().map(|item| item.label.as_str())),
            r#"menu: "低雑音増幅器" kind=none items=Ask ChatGPT | Search Google | Search Wiki | Copy word | Copy reading | Copy description"#,
        );
        assert_eq!(menu.items[0].key, "Ctrl+Enter");
        assert!(menu.items[1].key.is_empty());
        assert_eq!(menu.items[2].key, "Shift+Alt+Enter");
        let LookupAction::Search(wiki) = &menu.items[2].action else { panic!("Wiki must open a URL") };
        assert_eq!(wiki.action, Action::OpenUrl("https://wiki.example.com/?q=QZLNA%20%E4%BD%8E%E9%9B%91%E9%9F%B3%E5%A2%97%E5%B9%85%E5%99%A8".into()));
        assert_eq!(entry.lookup_for_key(&w.cfg, KEY_SHIFT | KEY_ALT).as_ref(), Some(wiki));
        assert_eq!(entry.lookup_for_key(&w.cfg, KEY_CTRL).unwrap().action, Action::ChatGpt("QZLNA 低雑音増幅器".into()));
        assert!(entry.lookup_for_key(&w.cfg, KEY_CTRL | KEY_ALT).is_none());
        let copies: Vec<_> = menu.items.iter().filter_map(|item| match &item.action {
            LookupAction::Copy(text) => Some(text.as_str()),
            LookupAction::Search(_) => None,
        }).collect();
        assert_eq!(copies, ["低雑音増幅器", "QZLNA", "受信の増幅器"]);
        let Action::Dict(kana) = &rows[1].action else { panic!("a dictionary row must open its lookup menu") };
        assert_eq!(kana.lookup_for_key(&w.cfg, KEY_CTRL).unwrap().action, Action::ChatGpt("会議室".into()));
        assert_eq!(kana.lookup_menu(&w.cfg).items.last().unwrap().label, "Copy reading");
    }

    #[test]
    fn search_rows_expose_kind_and_value() {
        let mut w = world();
        w.cfg.google.url = "https://example.com/google?q={q}&lang=ja".into();
        for (input, kind, value) in [
            ("f proposal", RowKind::File, r"C:\Users\me\Documents\proposal.docx"),
            ("f Documents", RowKind::Folder, r"C:\Users\me\Documents"),
            (r"%USERPROFILE%\Documents", RowKind::Folder, r"C:\Users\me\Documents"),
            (r"%USERPROFILE%\Documents\proposal.docx", RowKind::File, r"C:\Users\me\Documents\proposal.docx"),
            (r"C:\Users\me\Missing", RowKind::File, r"C:\Users\me\Missing"),
            ("b Project board", RowKind::Url, "https://example.com/board"),
            ("a PowerPoint", RowKind::App, r"C:\ProgramData\Start Menu\PowerPoint.lnk"),
            ("(3+4)/2", RowKind::Text, "3.5"),
            ("g 雨 & wind", RowKind::Url, "https://example.com/google?q=%E9%9B%A8%20%26%20wind&lang=ja"),
            ("https://example.com/", RowKind::Url, "https://example.com/"),
            ("https://example.ent.box.com/file/123", RowKind::File, r"C:\Users\me\Box\Team\plan.xlsx"),
            ("https://example.ent.box.com/folder/123", RowKind::Folder, r"C:\Users\me\Box\Team"),
            ("https://example.ent.box.com/folder/999", RowKind::Url, "https://example.ent.box.com/folder/999"),
        ] {
            let (_, rows) = run(&w, input);
            let row = &rows[0];
            assert_eq!(row.kind, Some(kind), "{input}");
            assert_eq!(row_value(row, &w).as_deref(), Some(value), "{input}");
        }
    }

    #[test]
    fn catalog_rows_use_item_kind_and_target() {
        let mut w = world();
        let cases = [
            (Kind::App, "", Some("app")),
            (Kind::File, "", Some("file")),
            (Kind::Folder, "", Some("folder")),
            (Kind::Bookmark, "", Some("url")),
            (Kind::Command, "url", Some("url")),
            (Kind::Command, "run", None),
            (Kind::Window, "", None),
            (Kind::Process, "", None),
            (Kind::Setting, "", None),
            (Kind::System, "", None),
        ];
        w.cmds = Catalog::new(cases.iter().map(|&(kind, args, _)| {
            let mut item = Item::new(kind, "表示名", "説明", "target");
            item.args = args.into();
            item
        }).collect());
        for (index, (item, (kind, args, expected))) in w.cmds.items.iter().zip(cases).enumerate() {
            let row = catalog_row(Source::Commands, index, item);
            assert_eq!(row.kind.map(RowKind::as_str), expected, "{kind:?} {args}");
            assert_eq!(row_value(&row, &w).as_deref(), expected.map(|_| "target"), "{kind:?} {args}");
        }
    }

    #[test]
    fn row_value_handles_text_and_unavailable_values() {
        use crate::{clip, scripts};

        let w = world();
        let mut history = clip::ClipHistory::default();
        history.add(clip::ClipKind::Text("行1\n行2".into()), 0).unwrap();
        let clips = clip::rows(&history, "", 0, 0, |_| false);
        assert_eq!(clips[0].kind, Some(RowKind::Text));
        assert_eq!(row_value(&clips[0], &w).as_deref(), Some("行1\n行2"));

        let output = scripts::RunOutcome { exit_code: Some(0), stdout: "行1\n行2".into(), ..Default::default() };
        let (lines, _) = scripts::outcome_rows("Example", &output);
        assert_eq!(lines[0].kind, Some(RowKind::Text));
        assert_eq!(row_value(&lines[0], &w).as_deref(), Some("行1"));

        let mut row = chatgpt_row("query");
        assert_eq!(row.kind, None);
        assert_eq!(row_value(&row, &w), None);

        for (action, kind, expected) in [
            (Action::Clip(2), Some(RowKind::Text), None),
            (Action::File { table: 1, id: 0 }, Some(RowKind::Folder), None),
            (Action::Item { source: Source::Apps, index: 99 }, Some(RowKind::App), None),
            (Action::Path(r"C:\work".into()), None, None),
            (Action::Run("command".into()), None, None),
            (Action::Fill("example".into()), None, None),
            (Action::Manual("help".into()), None, None),
            (Action::SnapOpen("query".into()), None, None),
            (Action::ScriptRun { script: 0, arg: "query".into() }, None, None),
            (Action::Appointment { entry_id: "id".into(), start: 0, ended: false, copy: "event".into() }, None, None),
            (Action::Alias { keyword: "alias".into(), query: false, space: false, then: Box::new(Action::OpenUrl("https://example.com/".into())) }, None, None),
        ] {
            row.action = action;
            row.kind = kind;
            assert_eq!(row_value(&row, &w).as_deref(), expected, "{:?}", row.action);
        }
    }

    #[test]
    fn display_name_omits_the_middle_and_keeps_the_last_twelve_chars() {
        assert_eq!(
            split_display_name("Long project review 2026-12-02.xlsx", 17),
            ("Long", Some("6-12-02.xlsx")),
        );
        assert_eq!(
            split_display_name("議事録・翌日の打ち合わせに使う資料とその修正版", 15),
            ("議事", Some("せに使う資料とその修正版")),
        );
        assert_eq!(split_display_name("資料.txt", 6), ("資料.txt", None));
        assert_eq!(split_display_name("Long name.txt", 5), ("", Some(".txt")));
        assert_eq!(split_display_name("Long name.txt", 1), ("", Some("")));
        assert_eq!(split_display_name("Long name.txt", 0), ("", None));
    }

    #[test]
    fn file_search_shortens_duplicate_unc_parents_and_bolds_each_difference() {
        let mut w = world();
        let paths = [
            (r"\\nas01\design\共通\案件\ALPHA\2025年度\03_評価\測定結果\週次報告", r"\\nas01\…\ALPHA\2025年度\…\週次報告"),
            (r"\\nas01\design\共通\案件\BRAVO\2025年度\03_評価\測定結果\週次報告", r"\\nas01\…\BRAVO\2025年度\…\週次報告"),
            (r"\\nas01\design\共通\案件\ALPHA\2024年度\03_評価\測定結果\週次報告", r"\\nas01\…\ALPHA\2024年度\…\週次報告"),
            (r"\\nas01\design\共通\案件\BRAVO\2025年度\03_評価\測定結果\月次報告", r"\\nas01\…\BRAVO\2025年度\…\月次報告"),
        ];
        for (parent, _) in paths {
            let parent = w.table.push(None, parent, true, 0);
            w.table.push(Some(parent), "k102dup.txt", false, 0);
        }

        let (_, rows) = run(&w, "k102dup");
        assert_eq!(rows.len(), paths.len());
        for (full, shown) in paths {
            let row = rows.iter().find(|r| r.sub_full_path.as_deref() == Some(full)).unwrap();
            assert_eq!(row.sub, shown);
            assert_eq!(row.sub_bold, [(10, 15), (16, 22), (25, 29)]);
        }
    }

    #[test]
    fn duplicate_paths_ignore_case_and_handle_different_depths() {
        let short = path_like_row(r"C:\Shared\First\Same.txt".into(), PathKind::File);
        let mut deep = path_like_row(r"c:\shared\SECOND\Nested\same.TXT".into(), PathKind::File);
        deep.action = Action::BoxUrl {
            url: "https://example.com/file/1".into(),
            id: "1".into(),
            folder: false,
            local: Some(r"c:\shared\SECOND\Nested\same.TXT".into()),
        };
        let rows = shorten_duplicate_paths(vec![short, deep]);
        assert_eq!(rows[0].sub, r"C:\…\First");
        assert_eq!(rows[0].sub_bold, [(5, 10)]);
        assert_eq!(rows[0].sub_full_path.as_deref(), Some(r"C:\Shared\First"));
        assert_eq!(rows[1].sub, r"c:\…\SECOND\Nested");
        assert_eq!(rows[1].sub_bold, [(5, 11)]);
        assert_eq!(rows[1].sub_full_path.as_deref(), Some(r"c:\shared\SECOND\Nested"));
    }

    #[test]
    fn unique_paths_same_parents_and_non_path_rows_stay_unchanged() {
        let path = |p: &str| path_like_row(p.into(), PathKind::File);
        let rows = vec![
            path(r"C:\Top\Shared\same.txt"),
            path(r"c:\TOP\shared\SAME.TXT"),
            path(r"C:\Top\Shared\solo.txt"),
            catalog_row(Source::Apps, 0, &Item::new(Kind::App, "solo.txt", r"C:\Other\Folder", r"C:\Other\Folder\solo.exe")),
            catalog_row(Source::Bookmarks, 0, &Item::new(Kind::Bookmark, "same.txt", r"Other\Bookmarks", "https://example.com")),
        ];
        assert_eq!(shorten_duplicate_paths(rows.clone()), rows);
    }

    #[test]
    fn different_roots_and_adjacent_folders_still_get_bold_ranges() {
        let a = path_like_row(r"C:\Alpha\same.txt".into(), PathKind::File);
        let b = path_like_row(r"\\nas01\Bravo\same.txt".into(), PathKind::File);
        let rows = shorten_duplicate_paths(vec![a, b]);
        assert_eq!(rows[0].sub, r"C:\Alpha");
        assert_eq!(rows[0].sub_bold, [(0, 2), (3, 8)]);
        assert_eq!(rows[1].sub, r"\\nas01\Bravo");
        assert_eq!(rows[1].sub_bold, [(0, 7), (8, 13)]);
    }

    #[test]
    fn a_shallower_parent_with_no_omitted_or_different_parts_stays_unchanged() {
        let shallow = path_like_row(r"C:\Shared\same.txt".into(), PathKind::File);
        let deep = path_like_row(r"C:\Shared\Extra\same.txt".into(), PathKind::File);
        let rows = shorten_duplicate_paths(vec![shallow.clone(), deep]);
        assert_eq!(rows[0], shallow);
        assert_eq!(rows[1].sub, r"C:\…\Extra");
        assert_eq!(rows[1].sub_bold, [(5, 10)]);
    }

    #[test]
    fn a_different_depth_does_not_bold_shared_folders_in_the_other_paths() {
        let mut w = world();
        let paths = [
            (r"C:\Users\me\Documents\Projects\tools", r"C:\…\tools", "tools"),
            (r"C:\Users\me\Documents\Projects\ClientB", r"C:\…\ClientB", "ClientB"),
            (r"C:\Users\me\Documents\Projects\ClientA", r"C:\…\ClientA", "ClientA"),
            (r"C:\Users\me\.dotnet\tools\.store\nbgv\3.10.94\nbgv\3.10.94", r"C:\…\.dotnet\…\3.10.94", ".dotnet"),
        ];
        for (parent, _, _) in paths {
            let parent = w.table.push(None, parent, true, 0);
            w.table.push(Some(parent), "readme.txt", false, 0);
        }

        let (_, rows) = run(&w, "readme");
        assert_eq!(rows.len(), paths.len());
        for (full, shown, bold) in paths {
            let row = rows.iter().find(|r| r.sub_full_path.as_deref() == Some(full)).unwrap();
            assert_eq!(row.sub, shown);
            let start = shown[..shown.find(bold).unwrap()].chars().count() as u32;
            assert_eq!(row.sub_bold, [(start, start + bold.chars().count() as u32)]);
        }
    }

    #[test]
    fn same_bookmark_titles_show_hosts_in_the_search_log() {
        let mut w = world();
        w.bms = Catalog::new(vec![
            Item::new(Kind::Bookmark, "Dashboard", "Chrome · Bookmarks bar", "https://team-a.example.com/dashboard"),
            Item::new(Kind::Bookmark, "Dashboard", "Chrome · Bookmarks bar", "https://team-b.example.com/dashboard"),
            Item::new(Kind::Bookmark, "Dashboard help", "Chrome · Bookmarks bar", "https://team-a.example.com/help"),
        ]);
        let (mode, rows) = run(&w, "dashboard");
        assert_eq!(mode, Mode::All);
        assert_eq!(rows.len(), 3);
        let log = crate::searchlog::event("dashboard", crate::searchlog::Event::Left, Default::default(), &rows).unwrap();
        let mut ranked = log.lines().skip(2);
        assert!(ranked.next().unwrap().starts_with(r#"#1 bookmark "Dashboard" Chrome · Bookmarks bar · team-a.example.com  "#));
        assert!(ranked.next().unwrap().starts_with(r#"#2 bookmark "Dashboard" Chrome · Bookmarks bar · team-b.example.com  "#));
        assert_eq!(rows[2].sub, "Chrome · Bookmarks bar");
    }

    #[test]
    fn same_bookmark_titles_and_hosts_show_paths() {
        let mut w = world();
        w.bms = Catalog::new(vec![
            Item::new(Kind::Bookmark, "Dashboard", "Chrome · Bookmarks bar", "https://example.com/team-a/dashboard?view=1"),
            Item::new(Kind::Bookmark, "DASHBOARD", "Chrome · Bookmarks bar", "https://user@EXAMPLE.COM:8443/team-b/dashboard#main"),
            Item::new(Kind::Bookmark, "Dashboard", "Edge · Favorites bar", "https://other.example.com/dashboard"),
        ]);
        let (_, rows) = run_query(&w, "dashboard", Some(Mode::Bookmark));
        let mut subtitles: Vec<_> = rows.iter().map(|r| r.sub.as_str()).collect();
        subtitles.sort_unstable();
        assert_eq!(subtitles, [
            "Chrome · Bookmarks bar · EXAMPLE.COM/team-b/dashboard",
            "Chrome · Bookmarks bar · example.com/team-a/dashboard",
            "Edge · Favorites bar · other.example.com",
        ]);
    }

    #[test]
    fn same_app_names_show_the_shortcut_or_exe_folder() {
        let mut w = world();
        let shortcut = Item::new(Kind::App, "Editor", "Tools", r"C:\Start Menu\Programs\Tools\Editor.lnk");
        let mut shortcut = shortcut.with_keys(&["editor-alt"]);
        shortcut.args = r"C:\Install\Editor.exe".into();
        w.apps = Catalog::new(vec![
            shortcut,
            Item::new(Kind::App, "EDITOR", r"D:\Portable", r"D:\Portable\editor.exe"),
            Item::new(Kind::App, "Editor notes", "App", r"C:\Start Menu\Programs\Editor notes.lnk"),
        ]);
        let (_, rows) = run_query(&w, "editor", Some(Mode::App));
        assert_eq!(rows.len(), 3);
        let subtitle = |name| rows.iter().find(|r| r.name == name).unwrap().sub.as_str();
        assert_eq!(subtitle("Editor"), r"C:\Start Menu\Programs\Tools");
        assert_eq!(subtitle("EDITOR"), r"D:\Portable");
        assert_eq!(subtitle("Editor notes"), "App");

        let (_, rows) = run_query(&w, "editor-alt", Some(Mode::App));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].sub, "editor-alt · Tools");
    }

    #[test]
    fn same_app_names_in_one_folder_show_the_distinct_files() {
        let mut w = world();
        w.apps = Catalog::new(vec![
            Item::new(Kind::App, "Editor", "Tools", r"C:\Tools\Editor.lnk"),
            Item::new(Kind::App, "Editor", "Tools", r"C:\Tools\Editor.exe"),
        ]);
        let (_, rows) = run_query(&w, "editor", Some(Mode::App));
        let subtitles: Vec<_> = rows.iter().map(|r| r.sub.as_str()).collect();
        assert_eq!(subtitles, [r"C:\Tools\Editor.lnk", r"C:\Tools\Editor.exe"]);
    }

    #[test]
    fn kaigi_ranks_direct_then_expanded_then_scattered_matches() {
        let dict = crate::migemo::Dict::parse("かいぎ /会議/");
        let mut w = world();
        w.apps = Catalog::new(vec![Item::new(Kind::App, "Zoom", "", r"C:\Zoom.lnk").with_keys(&["web会議"])]);
        let root = w.table.push(None, r"C:\work", true, 0);
        w.table.push(Some(root), "議事録_kaigi.docx", false, 0);
        w.table.push(Some(root), "K_A_I_G_I.docx", false, 0);

        let (_, rows) = run_query_with_dict(&w, "kaigi", None, crate::migemo::Dicts::main(&dict));
        assert_eq!(names(&rows), ["議事録_kaigi.docx", "Zoom", "定例会議.xlsx", "K_A_I_G_I.docx"]);
        assert_eq!(rows[1].sub, "web会議");
        assert!(rows[3].parts.matched > rows[1].parts.matched);

        w.learn.record("kai", r"path:c:\work\k_a_i_g_i.docx", 0);
        let (_, rows) = run_query_with_dict(&w, "kaigi", None, crate::migemo::Dicts::main(&dict));
        assert_eq!(rows[0].name, "K_A_I_G_I.docx");
    }

    #[test]
    fn english_dictionary_matches_and_ranks_file_names() {
        let dict = crate::migemo::Dict::parse("floorplan /フロアプラン/\ntest /テスト/試験/\nmeeting /ミーティング/会議/\nてすと /テスト/");
        let mut w = world();
        let root = w.table.push(None, r"C:\work", true, 0);
        for name in [
            "試験結果.xlsx", "結合テスト.xlsx", "unit_test.py", "テスト仕様書.xlsx", "test_plan.xlsx",
            "フロアプラン.pdf", "floorplan_v2.pdf", "会議メモ.docx", "meeting.txt", "test.xlsx",
        ] {
            w.table.push(Some(root), name, false, 0);
        }

        let search = |w: &World, query, dict| run_query_with_dict(w, query, Some(Mode::File), dict).1;
        let rows = search(&w, "test", crate::migemo::Dicts::main(&dict));
        assert_eq!(names(&rows), [
            "test.xlsx", "test_plan.xlsx", "unit_test.py", "テスト仕様書.xlsx", "結合テスト.xlsx", "試験結果.xlsx",
        ]);
        assert_eq!(rows[4].positions, [2, 3, 4]);
        for (query, name) in [
            ("floorplan", "フロアプラン.pdf"),
            ("meeting", "会議メモ.docx"),
            ("テスト", "test_plan.xlsx"),
            ("フロアプラン", "floorplan_v2.pdf"),
        ] {
            assert!(names(&search(&w, query, crate::migemo::Dicts::main(&dict))).contains(&name), "{query}");
            assert!(!names(&search(&w, query, Default::default())).contains(&name), "{query}");
        }
        for (query, name) in [
            ("floo", "フロアプラン.pdf"),
            ("会議", "meeting.txt"),
            ("tesuto", "test.xlsx"),
        ] {
            assert!(!names(&search(&w, query, crate::migemo::Dicts::main(&dict))).contains(&name), "{query}");
        }
        w.learn.record("test", r"path:c:\work\試験結果.xlsx", 0);
        assert_eq!(search(&w, "test", crate::migemo::Dicts::main(&dict))[0].name, "試験結果.xlsx");
    }

    #[test]
    fn english_dictionary_matches_catalog_names() {
        let dict = crate::migemo::Dict::parse("floorplan /フロアプラン/\ntest /テスト/試験/\nmeeting /ミーティング/会議/");
        let mut w = world();
        w.apps = Catalog::new(vec![Item::new(Kind::App, "フロアプラン作成", "", r"C:\Floorplan.lnk")]);
        w.bms = Catalog::new(vec![Item::new(Kind::Bookmark, "Test dashboard", "", "https://example.com/test")]);
        w.cfg = Config::parse("[[command]]\nname = '会議メモ'\nrun = 'notepad'\n").unwrap();
        w.cmds = Catalog::new(command_items(&w.cfg));
        for (query, name, tag) in [
            ("floorplan", "フロアプラン作成", "app"),
            ("テスト", "Test dashboard", "bookmark"),
            ("meeting", "会議メモ", "run"),
        ] {
            let (_, rows) = run_query_with_dict(&w, query, None, crate::migemo::Dicts::main(&dict));
            assert!(rows.iter().any(|row| row.name == name && row.tag() == tag), "{query}");
        }
    }

    #[test]
    fn mitsu_ranks_the_exact_folder_above_a_longer_file() {
        let dict = crate::migemo::Dict::parse("みつもり /見積/");
        let mut w = world();
        let root = w.table.push(None, r"C:\work", true, 0);
        w.table.push(Some(root), "見積", true, 0);
        w.table.push(Some(root), "見積_v3.xlsx", false, 0);

        let (_, rows) = run_query_with_dict(&w, "mitsu", None, crate::migemo::Dicts::main(&dict));
        assert_eq!(names(&rows), ["見積", "見積_v3.xlsx"]);
        assert_eq!(rows[0].tag(), "folder");
        assert_eq!(rows[1].tag(), "file");
    }

    #[test]
    fn file_ranks_above_folder_when_names_match_equally() {
        let mut w = world();
        let root = w.table.push(None, r"C:\work", true, 0);
        w.table.push(Some(root), "quota_a", true, 0);
        w.table.push(Some(root), "quota_b", false, 0);

        let (_, rows) = run_query(&w, "quota", None);
        assert_eq!(names(&rows)[..2], ["quota_b", "quota_a"]);
        assert_eq!(rows[0].tag(), "file");
    }

    #[test]
    fn many_similar_files_do_not_hide_an_exact_folder() {
        let mut w = world();
        let root = w.table.push(None, r"C:\work", true, 0);
        for i in 0..120 {
            w.table.push(Some(root), &format!("report_{i:03}.txt"), false, 0);
        }
        w.table.push(Some(root), "reports", true, 0);

        let (_, rows) = run_query(&w, "report", None);
        assert!(rows.iter().take(3).any(|row| row.name == "reports" && row.tag() == "folder"), "{:?}", names(&rows));
    }

    #[test]
    fn exact_app_names_rank_above_files_with_the_same_prefix() {
        let mut w = world();
        w.apps = Catalog::new(["Excel", "Teams"].into_iter()
            .map(|name| Item::new(Kind::App, name, "", format!(r"C:\{name}.lnk"))).collect());
        let root = w.table.push(None, r"C:\work", true, 0);
        for app in ["Excel", "Teams"] {
            let input = app.to_ascii_lowercase();
            let file = format!("{input}_手順.xlsx");
            w.table.push(Some(root), &file, false, 0);

            let (_, rows) = run(&w, &input);
            assert_eq!(names(&rows[..2]), [app, &file]);
            assert_eq!(rows[0].tag(), "app");
        }
    }

    #[test]
    fn note_ranks_notepad_above_a_file_with_the_same_prefix() {
        let mut w = world();
        w.apps = Catalog::new(vec![Item::new(Kind::App, "Notepad", "", r"C:\Notepad.lnk")]);
        let root = w.table.push(None, r"C:\work", true, 0);
        w.table.push(Some(root), "note_手順.xlsx", false, 0);

        let (_, rows) = run(&w, "note");
        assert_eq!(names(&rows[..2]), ["Notepad", "note_手順.xlsx"]);
    }

    #[test]
    fn visual_studio_with_a_space_ranks_the_app_first_and_highlights_the_space() {
        let mut w = world();
        w.apps = Catalog::new(vec![Item::new(Kind::App, "Visual Studio", "", r"C:\Visual Studio.lnk")]);
        let root = w.table.push(None, r"C:\work", true, 0);
        w.table.push(Some(root), "visualstudio.txt", false, 0);

        let (_, rows) = run(&w, "Visual Studio");
        assert_eq!(names(&rows[..2]), ["Visual Studio", "visualstudio.txt"]);
        assert_eq!(rows[0].positions, (0..13).collect::<Vec<_>>());
    }

    #[test]
    fn kai_ranks_direct_match_at_a_script_boundary_above_learned_expansion() {
        let dict = crate::migemo::Dict::parse("かいぎ /会議/");
        let mut w = world();
        let root = w.table.push(None, r"C:\work", true, 0);
        for name in ["議事録kai.xlsx", "foo会議.xlsx"] {
            w.table.push(Some(root), name, false, 0);
            w.learn.record("ka", &format!(r"path:c:\work\{name}"), 0);
        }

        let (_, rows) = run_query_with_dict(&w, "kai", None, crate::migemo::Dicts::main(&dict));
        assert_eq!(names(&rows[..2]), ["議事録kai.xlsx", "foo会議.xlsx"]);
        assert!(rows[0].parts.learn > 0);
        assert_eq!(rows[0].parts.learn, rows[1].parts.learn);
        assert!(rows[0].parts.matched > rows[1].parts.matched);
    }

    fn process(pid: u32, exe: &str, path: &str) -> Proc {
        Proc { pid, exe: exe.into(), path: path.into() }
    }

    fn excel_world() -> World {
        let mut w = world();
        let procs = vec![process(5, "EXCEL.EXE", r"C:\EXCEL.EXE"), process(6, "excel.exe", "")];
        let wins = ["見積.xlsx - Excel", "請求.xlsx - Excel", "明細.xlsx - Excel"]
            .into_iter().map(|title| WinInfo { pid: 5, title: title.into() }).collect();
        w.procs = Catalog::new(kill::items(procs, wins, 0, |_| Some("Microsoft Excel".into())));
        w
    }

    #[test]
    fn empty_kill_query_shows_all_process_rows() {
        let mut w = world();
        let procs = (0..MAX_ROWS + 10).map(|i| process(5 + i as u32, &format!("app{i:03}.exe"), "")).collect();
        let wins = vec![WinInfo { pid: 5 + MAX_ROWS as u32, title: "App with window".into() }];
        w.procs = Catalog::new(kill::items(procs, wins, 0, |_| None));
        let (mode, rows) = run(&w, "k ");
        assert_eq!(mode, Mode::Kill);
        assert_eq!(rows.len(), MAX_ROWS + 10);
        assert_eq!(rows[0].name, format!("app{MAX_ROWS:03}.exe"));
        assert_eq!(rows[1].name, "app000.exe");
        assert_eq!(rows.last().unwrap().name, format!("app{:03}.exe", MAX_ROWS + 9));
        assert_eq!(rows[0].icon, Icon::Kind(Kind::Process));
    }

    #[test]
    fn kill_title_match_moves_title_and_marks_it_bold() {
        let (_, rows) = run(&excel_world(), "k 明細");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "Microsoft Excel");
        assert_eq!(rows[0].sub, "EXCEL.EXE ×2 · 明細.xlsx - Excel, 見積.xlsx - Excel +1");
        assert_eq!(rows[0].sub_bold, [(15, 30)]);
        assert_eq!(rows[0].icon, Icon::Path(r"C:\EXCEL.EXE".into()));
    }

    #[test]
    fn kill_exe_match_keeps_subtitle() {
        let w = excel_world();
        let (_, rows) = run(&w, "k excel.exe");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].sub, "EXCEL.EXE ×2 · 見積.xlsx - Excel, 請求.xlsx - Excel +1");
        assert!(rows[0].sub_bold.is_empty());
    }

    #[test]
    fn explorer_kill_row_keeps_its_action_tag_and_subtitle_when_searching() {
        let path = r"C:\Windows\explorer.exe";
        for (hung, taskbar_pid, tag, subtitle) in [
            (false, 10, "close", "Closes 1 folder window · desktop and taskbar stay"),
            (true, 10, "kill", "Not responding · ends folder windows only · desktop and taskbar stay"),
            (true, 11, "restart", "Not responding · restarts Explorer · desktop and taskbar disappear for a few seconds"),
        ] {
            let mut w = world();
            let folders = [ExplorerFolder { pid: 11, title: "ダウンロード".into(), hung }];
            let mut items = Vec::new();
            kill::add_explorer(&mut items, &folders, Some(taskbar_pid), false, path.into(), |_| Some("エクスプローラー".into()));
            w.procs = Catalog::new(items);
            for query in ["k ", "k ダウンロード", "k explorer.exe"] {
                let (mode, rows) = run(&w, query);
                assert_eq!(mode, Mode::Kill);
                assert_eq!(rows.len(), 1);
                let row = &rows[0];
                assert_eq!(row.name, "エクスプローラー");
                assert_eq!(row.tag(), tag);
                assert!(row.warn);
                assert_eq!(row.sub, subtitle);
                assert!(row.sub_bold.is_empty());
                assert_eq!(row.icon, Icon::Path(path.into()));
                assert_eq!(row.action, Action::Item { source: Source::Processes, index: 0 });
            }
        }
    }

    #[test]
    fn kill_search_keeps_different_exes_with_the_same_description() {
        let mut w = world();
        let procs = vec![process(5, "first.exe", r"C:\first.exe"), process(6, "second.exe", r"C:\second.exe")];
        w.procs = Catalog::new(kill::items(procs, vec![], 0, |_| Some("Editor".into())));
        let (_, rows) = run(&w, "k editor");
        assert_eq!(names(&rows), ["Editor", "Editor"]);
    }

    #[test]
    fn google_and_chatgpt_modes_keep_their_own_rows() {
        let w = world();
        let (m, rows) = run(&w, "g 明日の天気");
        assert_eq!(m, Mode::Google);
        assert_eq!(rows.len(), 1);
        assert!(matches!(&rows[0].action, Action::Google { query, .. } if query == "明日の天気"));
        let (m, rows) = run(&w, "c 明日の天気");
        assert_eq!(m, Mode::ChatGpt);
        assert_eq!(rows, [chatgpt_row("明日の天気")]);
    }

    #[test]
    fn fallback_rows_follow_configuration_and_encode_the_query() {
        let mut w = world();
        w.cfg = Config::parse(r#"
            [google]
            url = "https://example.com/go?q={q}"

            [[fallback]]
            builtin = "chatgpt"

            [[fallback]]
            name = "Wiki"
            url = "https://wiki.example.com/search?q={q}"

            [[fallback]]
            builtin = "google"
        "#).unwrap();
        let query = "  日本語 rust  ";
        let (_, rows) = run(&w, query);
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|row| row.name == "日本語 rust" && row.learn_key.is_none()));
        assert_eq!(rows.iter().map(Row::tag).collect::<Vec<_>>(), ["ChatGPT", "Wiki", "Google"]);
        assert_eq!(rows[0].sub, "Ask ChatGPT");
        assert_eq!(rows[0].action, Action::ChatGpt("日本語 rust".into()));
        assert_eq!(rows[0].kind, None);
        assert_eq!(rows[0].icon, Icon::ChatGpt);
        assert_eq!(rows[1].sub, "Search Wiki");
        assert_eq!(rows[1].kind, Some(RowKind::Url));
        assert_eq!(rows[1].icon, Icon::Symbol(Sym::Globe));
        assert_eq!(rows[2], google_row("日本語 rust", &w.cfg));
        // `&`は検索欄では絞り込みに使う. URLの組み立てはキーからも使う.
        let rows = fallback_rows("  日本語 & rust  ", &w.cfg);
        assert_eq!(rows[1].action, Action::OpenUrl("https://wiki.example.com/search?q=%E6%97%A5%E6%9C%AC%E8%AA%9E%20%26%20rust".into()));
    }

    #[test]
    fn script_argument_rows_drop_fallbacks() {
        let mut w = world();
        w.cfg = Config::parse("[[fallback]]\nbuiltin = 'chatgpt'\n[[fallback]]\nname = 'Wiki'\nurl = 'https://wiki.example.com/?q={q}'\n[[fallback]]\nbuiltin = 'google'").unwrap();
        let (_, mut rows) = run(&w, "note abc");
        assert_eq!(rows.len(), 3);
        drop_fallback_rows(&mut rows, "note abc", &w.cfg);
        assert!(rows.is_empty());
        w.apps = Catalog::new(vec![Item::new(Kind::App, "Notepad", "", r"C:\notepad.lnk")]);
        let (_, mut rows) = run(&w, "Notepad");
        drop_fallback_rows(&mut rows, "Notepad", &w.cfg);
        assert_eq!(names(&rows), ["Notepad"]);
    }

    #[test]
    fn fallbacks_only_appear_for_searches_without_results() {
        let mut w = world();
        w.cfg = Config::parse("[[fallback]]\nbuiltin = 'google'").unwrap();
        w.apps = Catalog::new(vec![Item::new(Kind::App, "Notepad", "", r"C:\notepad.lnk")]);
        let (_, rows) = run(&w, "unmatched search");
        assert_eq!(rows, [google_row("unmatched search", &w.cfg)]);
        assert!(!crate::chatgpt::preload_for_search("unmatched search", Some(&rows[0].action)));
        let (_, rows) = run(&w, "Notepad");
        assert_eq!(names(&rows), ["Notepad"]);
        let (_, rows) = run(&w, "1200*1.1");
        assert!(!rows.is_empty());
        assert!(rows.iter().all(|row| row.icon == Icon::Calc));
        assert_eq!(rows[0].action, Action::Copy("1320".into()));
        w.cfg = Config::parse("fallback = []").unwrap();
        assert!(run(&w, "unmatched search").1.is_empty());
    }

    #[test]
    fn selected_mode_keeps_keyword_text_in_app_and_file_searches() {
        let mut w = world();
        w.apps = Catalog::new(vec![Item::new(Kind::App, "c notes", "", r"C:\notes.lnk")]);
        let root = w.table.push(None, r"C:\notes", true, 0);
        let file = w.table.push(Some(root), "c notes.txt", false, 0);
        assert_eq!(run(&w, "c notes").0, Mode::ChatGpt);
        let (_, rows) = run_query(&w, "c notes", Some(Mode::All));
        assert!(names(&rows).contains(&"c notes"));
        assert!(rows.iter().any(|r| r.action == Action::File { table: 0, id: file }));
        let (_, rows) = run_query(&w, "c notes", Some(Mode::File));
        assert!(!names(&rows).contains(&"c notes"));
        assert!(rows.iter().any(|r| r.action == Action::File { table: 0, id: file }));
    }

    #[test]
    fn env_folders_and_completion() {
        let w = world();
        // %なしでも, 途中までの%でも出る
        let (_, rows) = run(&w, "appdata");
        assert!(names(&rows).contains(&"%APPDATA%"), "{:?}", names(&rows));
        assert!(names(&rows).contains(&"%LOCALAPPDATA%"), "{:?}", names(&rows));
        let (_, rows) = run(&w, "%app");
        assert_eq!(rows[0].name, "%APPDATA%");
        assert_eq!(completion("%app", &rows[0], true).as_deref(), Some(r"%APPDATA%\"));
        // \のあとに中身. フォルダーが先
        let (_, rows) = run(&w, r"%APPDATA%\");
        assert_eq!(names(&rows), vec!["Roaming", "Code", "Hikidashi", "Microsoft", "my-hikidashi.txt"]);
        // 打ちかけの名前で絞る. まだないパスの行は出さない
        let (_, rows) = run(&w, r"%APPDATA%\hiki");
        assert_eq!(names(&rows), vec!["Hikidashi", "my-hikidashi.txt"]);
        assert_eq!(rows[0].action, Action::Path(r"C:\Users\me\AppData\Roaming\Hikidashi".into()));
        assert_eq!(rows[0].positions, vec![0, 1, 2, 3]);
        assert_eq!(rows[1].positions, vec![3, 4, 5, 6]);
        assert_eq!(completion(r"%APPDATA%\hiki", &rows[0], true).as_deref(), Some(r"%APPDATA%\Hikidashi\"));
        assert_eq!(completion(r"%APPDATA%\hiki", &rows[1], false).as_deref(), Some(r"%APPDATA%\my-hikidashi.txt"));
        // 補完したあと(1行目はそのフォルダー自身)に→を続けて押しても, 名前は重ならない
        let (_, rows) = run(&w, r"%APPDATA%\Hikidashi\");
        assert_eq!(completion(r"%APPDATA%\Hikidashi\", &rows[0], true), None);
        // \なしでフォルダー名まで打ったときは\を足す
        let (_, rows) = run(&w, r"%APPDATA%\Hikidashi");
        assert_eq!(completion(r"%APPDATA%\Hikidashi", &rows[0], true).as_deref(), Some(r"%APPDATA%\Hikidashi\"));
    }

    #[test]
    fn prefixes() {
        let p = Config::default().prefixes();
        assert_eq!(parse("f report", &p), (Mode::File, "report"));
        assert_eq!(parse("k chrome", &p), (Mode::Kill, "chrome"));
        assert_eq!(parse("fo", &p), (Mode::All, "fo"));
        assert_eq!(parse("f", &p), (Mode::All, "f"));
        assert_eq!(parse("f ", &p), (Mode::File, ""));
        // Boxは`bx`. `b`(ブックマーク)とぶつからない(K20)
        assert_eq!(parse("bx report", &p), (Mode::Box, "report"));
        assert_eq!(parse("b report", &p), (Mode::Bookmark, "report"));
        assert_eq!(parse("bxreport", &p), (Mode::All, "bxreport"));
        assert_eq!(parse("会議", &p), (Mode::All, "会議"));
        assert_eq!(parse("é x", &p), (Mode::All, "é x"));
    }

    #[test]
    fn changed_kill_prefix_opens_the_kill_extension_mode() {
        let cfg = Config::parse("[prefix]\nkill = \"pk\"\n").unwrap();
        let (mode, text) = parse("pk note", &cfg.prefixes());
        assert_eq!((mode, text, mode.extension_name()), (Mode::Kill, "note", Some("kill")));
        // 拡張の`meta.keyword`(`k`)ではモードに入らない.
        assert_eq!(parse("k note", &cfg.prefixes()), (Mode::All, "k note"));
        // 設定画面でkillの拡張をオフにしたら, 接頭辞を打ってもふつうの検索になる.
        let off = Config::parse("[prefix]\nkill = \"pk\"\n[extensions]\noff = [\"kill\"]\n").unwrap();
        assert_eq!(parse("pk note", &off.prefixes()), (Mode::All, "pk note"));
    }

    #[test]
    fn file_scope_selects_the_index_from_mode_and_input() {
        let prefixes = Config::default().prefixes();
        for (input, expected) in [
            ("b", None),
            (" 見 ", None),
            ("b0", Some(FileScope::User)),
            ("kind:pdf", Some(FileScope::User)),
            (r"C:\work\", None),
            ("f b", Some(FileScope::User)),
            ("f  ", None),
            ("bx 見積", Some(FileScope::Box)),
            ("w a", Some(FileScope::Wsl)),
            ("= 1+2", None),
        ] {
            let (mode, text) = parse(input, &prefixes);
            assert_eq!(file_scope(mode, input, text), expected, "{input}");
        }
    }

    #[test]
    fn mode_chip_labels_follow_prefix_settings() {
        let mut cfg = Config::default();
        assert_eq!(Mode::All.chip_label(&cfg.prefix), ("All ▾", ""));
        assert_eq!(Mode::Calc.chip_label(&cfg.prefix), ("calc", "="));
        assert_eq!(Mode::Calendar.chip_label(&cfg.prefix), ("calendar", "cal"));
        assert_eq!(Mode::Kill.chip_label(&cfg.prefix), ("kill", "k"));
        assert_eq!(Mode::File.chip_label(&cfg.prefix), ("file", "f"));
        assert_eq!(Mode::Snapshot.chip_label(&cfg.prefix), ("snap", ""));
        cfg.prefix.file = "docs".into();
        assert_eq!(Mode::File.chip_label(&cfg.prefix), ("file", "docs"));
        cfg.prefix.file.clear();
        assert_eq!(Mode::File.chip_label(&cfg.prefix), ("file", ""));
    }

    #[test]
    fn scoped_search_prompts_for_input_and_explains_missing_apps() {
        let w = world();
        for (input, mode, sub) in [
            ("w ", Mode::Wsl, "Searches your WSL home"),
            ("bx ", Mode::Box, "Searches Box Drive"),
            ("a ", Mode::App, "Searches apps"),
            ("f ", Mode::File, "Searches files and folders"),
            ("b ", Mode::Bookmark, "Searches Chrome and Edge bookmarks"),
        ] {
            let (parsed, rows) = run_query(&w, input, None);
            assert_eq!(parsed, mode);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].name, "Type a name to search");
            assert_eq!(rows[0].sub, sub);
            assert_eq!(rows[0].action, Action::Copy(String::new()));
            assert_eq!(rows[0].kind, None);
            assert_eq!(row_value(&rows[0], &w), None);
            assert!(search_notice(mode, "file", true).is_none());
        }
        for (mode, name, sub) in [
            (Mode::Wsl, "WSL is not installed", "Install WSL to search your WSL home"),
            (Mode::Box, "Box Drive was not found", "Box Drive's sync folder is needed to search Box"),
        ] {
            for text in ["", "file"] {
                let row = search_notice(mode, text, false).unwrap();
                assert_eq!(row.name, name);
                assert_eq!(row.sub, sub);
                assert_eq!(row.action, Action::Copy(String::new()));
                assert_eq!(row.kind, None);
                assert_eq!(row_value(&row, &w), None);
            }
        }
    }

    #[test]
    fn empty_copy_guidance_rows_have_no_kind_or_value() {
        use crate::scripts;

        let w = world();
        let (_, prompt) = run_query(&w, "f ", None);
        let missing = search_notice(Mode::Wsl, "", false).unwrap();
        let help = help::rows(&w.cfg, &help::HelpSources {
            system: &w.sys,
            apps: &w.apps,
            commands: &w.cmds,
        }, vec![], "zzz");
        let script = scripts::running_row("Example");
        for row in [&prompt[0], &missing, &help[0], &script] {
            assert_eq!(row.action, Action::Copy(String::new()));
            assert_eq!(row.kind, None);
            assert_eq!(row_value(row, &w), None);
        }
    }

    #[test]
    fn pasted_path_is_only_row() {
        let w = world();
        let (_, rows) = run(&w, r#""%USERPROFILE%\Documents\報告書.docx""#);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "報告書.docx");
        assert_eq!(rows[0].sub, r"C:\Users\me\Documents");
        assert_eq!(rows[0].tag(), "file");
        assert_eq!(rows[0].action, Action::Path(r"C:\Users\me\Documents\報告書.docx".into()));
        let (_, rows) = run(&w, r"C:\Users\me\Missing");
        assert!(rows[0].sub.starts_with("Not found"));
        let (_, rows) = run(&w, "https://example.box.com/s/abc");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].action, Action::OpenUrl("https://example.box.com/s/abc".into()));
        assert_eq!(rows[0].sub, "Open in browser");
        // BoxのURLは, Box Driveの手元のパスに引けたらファイルの行(K18)
        let (_, rows) = run(&w, "https://example.ent.box.com/file/123");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "plan.xlsx");
        assert_eq!(rows[0].sub, r"C:\Users\me\Box\Team");
        assert_eq!(rows[0].tag(), "file");
        assert!(matches!(&rows[0].action, Action::BoxUrl { local: Some(p), .. } if p.ends_with("plan.xlsx")));
        let (_, rows) = run(&w, "https://example.ent.box.com/file/999");
        assert_eq!(rows[0].tag(), "url");
        assert!(matches!(&rows[0].action, Action::BoxUrl { local: None, .. }));
        let (_, rows) = run(&w, "~/project");
        assert_eq!(rows[0].action, Action::Path(r"\\wsl.localhost\Ubuntu\home\me\project".into()));
    }

    #[test]
    fn mixed_search_and_tags() {
        let w = world();
        let (_, rows) = run(&w, "pwpt");
        assert_eq!(rows[0].name, "PowerPoint");
        assert_eq!(rows[0].tag(), "app");
        let (_, rows) = run(&w, "ppt");
        assert_eq!(rows[0].name, "PowerPoint");
        assert_eq!(rows[0].sub, r"ppt · C:\ProgramData\Start Menu\PowerPoint.lnk");
        let (_, rows) = run(&w, "prop");
        assert_eq!(rows[0].name, "proposal.docx");
        assert_eq!(rows[0].tag(), "file");
        // 窓とプロセスは混ぜない
        assert!(!rows.iter().any(|r| r.tag() == "window" || r.tag() == "kill"));
    }

    #[test]
    fn modes() {
        let w = world();
        let (m, rows) = run(&w, "k chr");
        assert_eq!(m, Mode::Kill);
        assert_eq!(rows[0].tag(), "kill");
        assert!(rows[0].warn);
        // `w `はWSLのファイルだけ(K24. どの索引を渡すかは画面の側). 窓の切り替えはもうない
        let (m, rows) = run(&w, "w prop");
        assert_eq!(m, Mode::Wsl);
        assert!(rows.iter().all(|r| r.tag() == "file" || r.tag() == "folder"), "{:?}", names(&rows));
        // `c `はChatGPT(画面ではすぐ書く窓になる. 窓がないときの1行)
        let (m, rows) = run(&w, "c rebaseとmergeの違い");
        assert_eq!(m, Mode::ChatGpt);
        assert_eq!(rows[0].action, Action::ChatGpt("rebaseとmergeの違い".into()));
        assert_eq!(rows[0].sub, "Ask ChatGPT");
        let (_, rows) = run(&w, "f doc");
        assert!(rows.iter().all(|r| r.tag() == "file" || r.tag() == "folder"));
        let (_, rows) = run(&w, "b proj");
        assert_eq!(names(&rows), vec!["Project board"]);
        // Boxのときはファイルとフォルダーだけ(渡された索引から). アプリやChatGPTの行は出さない(K20)
        let (m, rows) = run(&w, "bx budget");
        assert_eq!(m, Mode::Box);
        assert_eq!(names(&rows), vec!["2024_budget.xlsx"]);
        let (_, rows) = run(&w, "bx zzzz");
        assert!(rows.is_empty());
    }

    #[test]
    fn numbers_and_calc() {
        let w = world();
        let (_, rows) = run(&w, "2024");
        assert_eq!(rows[0].name, "2024_budget.xlsx");
        assert!(rows.iter().all(|r| r.tag() != "copy"));
        for query in ["x29", "3dB", "0x1F", "report", "1187", "12/0"] {
            let (_, rows) = run(&w, query);
            assert_eq!(rows, [chatgpt_row(query), google_row(query, &w.cfg)], "{query}");
        }
        for (query, answer) in [("1200*1.1", "1320"), ("(3+4)/2", "3.5")] {
            let (mode, rows) = run(&w, query);
            assert_eq!(mode, Mode::All);
            assert_eq!(names(&rows), [answer]);
            assert_eq!(rows, run_query(&w, query, Some(Mode::Calc)).1);
        }
    }

    #[test]
    fn matching_file_takes_priority_over_arithmetic() {
        let mut w = world();
        let root = w.table.push(None, r"C:\calculations", true, 0);
        let id = w.table.push(Some(root), "1200x1.1", false, 0);
        let (_, rows) = run(&w, "1200*1.1");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].action, Action::File { table: 0, id });
    }

    #[test]
    fn calc_mode() {
        let w = world();
        let (m, rows) = run(&w, "= 0x1F");
        assert_eq!(m, Mode::Calc);
        assert_eq!(Mode::Calc.label(), "calc");
        assert_eq!(names(&rows), vec!["31", "0001 1111"]);
        let (_, rows) = run(&w, "= 10nH@2.4GHz");
        assert_eq!(names(&rows), vec!["150.8 Ω"]);
        assert_eq!(rows[0].action, Action::Copy("150.8 Ω".into()));
        let (_, rows) = run(&w, "= (12+3)*4");
        assert_eq!(names(&rows), vec!["60"]);
        // 1文字から. アプリやファイルは出さない(`doc`はファイルに一致するが出ない)
        let (_, rows) = run(&w, "= 5");
        assert_eq!(names(&rows), vec!["0x5", "0101"]);
        let (_, rows) = run(&w, "= doc");
        assert!(rows.is_empty(), "{:?}", names(&rows));
        // 空のときも例は出さない(K50)
        assert!(run(&w, "= ").1.is_empty());
    }

    #[test]
    fn commands_and_chatgpt() {
        let w = world();
        let (_, rows) = run(&w, "jira ABC-123");
        assert_eq!((rows[0].name.as_str(), rows[0].sub.as_str()), ("jira", "https://jira.example.com/browse/ABC-123"));
        assert_eq!(rows[0].action, Action::OpenUrl("https://jira.example.com/browse/ABC-123".into()));
        let (_, rows) = run(&w, "dot");
        assert_eq!((rows[0].name.as_str(), rows[0].sub.as_str()), ("dot", r"code C:\dot"));
        assert_eq!(rows[0].tag(), "run");
        assert_eq!(rows[0].action, Action::Item { source: Source::Commands, index: 1 });
        assert!(!names(&run(&w, "Open dotfile").1).contains(&"dot"));
        let (_, rows) = run(&w, "dot a.txt");
        assert_eq!((rows[0].name.as_str(), rows[0].sub.as_str()), ("dot", r"code C:\dot a.txt"));
        assert_eq!(rows[0].action, Action::Run(r"code C:\dot a.txt".into()));
        let (_, rows) = run(&w, "how to rename a branch");
        assert_eq!(rows.iter().map(Row::tag).collect::<Vec<_>>(), ["ChatGPT", "Google"]);
        assert_eq!(rows[0].sub, "Ask ChatGPT");
        assert_eq!(rows[0].action, Action::ChatGpt("how to rename a branch".into()));
    }

    #[test]
    fn file_and_folder_aliases() {
        let mut w = world();
        let cfg = Config::parse(concat!(
            "[[command]]\nname = 'mitsumori'\nfile = 'C:\\work\\見積.xlsx'\n",
            "[[command]]\nname = 'anken'\ntitle = '案件'\nfolder = 'D:\\案件\\'\n",
            "[[command]]\nname = 'proj'\nfolder = 'D:\\project\\hikidashi'\n",
        )).unwrap();
        w.cfg.command.extend(cfg.command);
        w.cmds = Catalog::new(command_items(&w.cfg));
        for query in ["mitsumori", "見積.xlsx"] {
            let (_, rows) = run(&w, query);
            assert_eq!((rows[0].name.as_str(), rows[0].sub.as_str(), rows[0].tag()), ("mitsumori", r"C:\work\見積.xlsx", "file"));
            assert_eq!(rows[0].action, Action::Path(r"C:\work\見積.xlsx".into()));
            assert_eq!(rows[0].kind, Some(RowKind::File));
            assert_eq!(rows[0].icon, Icon::Path(r"C:\work\見積.xlsx".into()));
        }
        for query in ["anken", "案件"] {
            let (_, rows) = run(&w, query);
            assert_eq!((rows[0].name.as_str(), rows[0].sub.as_str(), rows[0].tag()), ("anken", r"D:\案件\", "folder"));
            assert_eq!(rows[0].action, Action::Path(r"D:\案件\".into()));
            assert_eq!(rows[0].kind, Some(RowKind::Folder));
        }
        let (_, rows) = run(&w, "proj");
        assert_eq!((rows[0].name.as_str(), rows[0].sub.as_str(), rows[0].tag()), ("proj", r"D:\project\hikidashi", "folder"));
        assert_eq!(rows[0].action, Action::Path(r"D:\project\hikidashi".into()));
        // 名前の後ろに文字があっても, コマンドの行にはしない
        let (_, rows) = run(&w, "mitsumori 2026");
        assert!(rows.iter().all(|r| !matches!(r.action, Action::Run(_))));
    }

    #[test]
    fn command_with_file_filter_argument_stays_first() {
        let mut w = world();
        let cfg = Config::parse("[[command]]\nname = 'gh'\nurl = 'https://example.com/search?q={q}'\n").unwrap();
        w.cfg.command.extend(cfg.command);
        w.cmds = Catalog::new(command_items(&w.cfg));
        let title = w.table.push(Some(0), "title", true, 0);
        w.table.push(Some(title), "gh.pdf", false, 0);

        for (arg, encoded) in [("in:title", "in%3Atitle"), ("*.pdf", "%2A.pdf")] {
            let (mode, rows) = run(&w, &format!("gh {arg}"));
            assert_eq!(mode, Mode::All);
            assert_eq!(names(&rows), vec!["gh", "gh.pdf"]);
            assert_eq!(rows[0].action, Action::OpenUrl(format!("https://example.com/search?q={encoded}")));
        }
    }

    #[test]
    fn query_required_or_optional_k92() {
        let mut w = world();
        let cfg = Config::parse("[[command]]\nname = 'tk'\nurl = 'https://tk.example.com/browse/{q}'\n[[command]]\nname = 'repos'\nurl = 'https://example.com/repos?q=me+{q?}'\n[[command]]\nname = 'ed'\nrun = 'notepad {q}'\n").unwrap();
        w.cfg.command.extend(cfg.command);
        w.cmds = Catalog::new(command_items(&w.cfg));
        // `{q}`: 名前だけなら開かずに`tk `にして待つ. `tk `のままなら何もしない
        let (_, rows) = run(&w, "tk");
        assert_eq!(rows[0].name, "tk");
        assert_eq!(rows[0].action, Action::Fill("tk ".into()));
        let (_, rows) = run(&w, "tk ");
        assert_eq!((rows[0].name.as_str(), rows[0].sub.as_str()), ("tk", "Type what goes after tk"));
        assert_eq!(rows[0].action, Action::Copy(String::new()));
        assert_eq!(rows[0].kind, None);
        assert_eq!(row_value(&rows[0], &w), None);
        let (_, rows) = run(&w, "tk ABC-1");
        assert_eq!(rows[0].action, Action::OpenUrl("https://tk.example.com/browse/ABC-1".into()));
        // `run`の`{q}`も同じ
        let (_, rows) = run(&w, "ed");
        assert_eq!(rows[0].action, Action::Fill("ed ".into()));
        let (_, rows) = run(&w, "ed a.txt");
        assert_eq!((rows[0].name.as_str(), rows[0].sub.as_str()), ("ed", "notepad a.txt"));
        assert_eq!(rows[0].action, Action::Run("notepad a.txt".into()));
        // `{q?}`: 名前だけでもすぐ開く(空で開くのは画面の側). 続けば入れて開く
        let (_, rows) = run(&w, "repos");
        assert!(matches!(rows[0].action, Action::Item { source: Source::Commands, .. }), "{:?}", rows[0].action);
        let (_, rows) = run(&w, "repos ");
        assert!(matches!(rows[0].action, Action::Item { source: Source::Commands, .. }), "{:?}", rows[0].action);
        let (_, rows) = run(&w, "repos admin");
        assert_eq!(rows[0].action, Action::OpenUrl("https://example.com/repos?q=me+admin".into()));
    }

    #[test]
    fn explicit_file_expression_takes_precedence_over_a_command() {
        let mut w = world();
        let cfg = Config::parse("[[command]]\nname = 'report'\nurl = 'https://example.com/search?q={q}'\n").unwrap();
        w.cfg.command.extend(cfg.command);
        w.cmds = Catalog::new(command_items(&w.cfg));
        w.table.push(Some(0), "annual_report.pdf", false, 0);
        w.table.push(Some(0), "annual_report.docx", false, 0);

        let (_, rows) = run(&w, "report & ext:pdf");
        assert_eq!(names(&rows), vec!["annual_report.pdf"]);
        assert_eq!(rows[0].tag(), "file");

        let (_, rows) = run(&w, "report ext:pdf");
        assert_eq!(names(&rows), vec!["report", "annual_report.pdf"]);
        assert_eq!(rows[0].action, Action::OpenUrl("https://example.com/search?q=ext%3Apdf".into()));
    }

    #[test]
    fn settings_and_system() {
        let w = world();
        let (_, rows) = run(&w, "display");
        assert_eq!(rows[0].name, "Display");
        assert_eq!(rows[0].tag(), "setting");
        let (_, rows) = run(&w, "shut");
        assert_eq!(rows[0].name, "Shut down");
        assert_eq!(rows[0].tag(), "system");
    }

    #[test]
    fn odd_inputs_do_not_panic() {
        let w = world();
        let samples = [
            "", " ", "f", "f ", "k ", "a  b", "会議", "ｆ ", "é", "😀", "😀 x", "\\", "\\\\", "C:", "C:\\", "%", "%%", "%A%", "0x", "0b", "0xZZ", "h", "1h",
            "@", "@GHz", "nH@", "1nH@", "vswr", "vswr 0.5", "rl", "g 2", "x", "x0", "-", "--", "/mnt/", "/mnt/c", "~/", "file://", "file:///", "https://app.box.com/file/",
            "jira", "jira ", "jira 日本", "dot x", "\u{0}", "a\nb", "　", "ｆｏｏ", "kaig", "n", "nn", "xtu", "ー", "1e999dBm", "99999999999999999999999999999999999999999",
        ];
        for s in samples {
            let _ = run(&w, s);
            for i in 0..s.len() {
                if let Some(p) = s.get(..i) {
                    let _ = run(&w, p);
                }
            }
        }
    }

    #[test]
    fn exact_command_beats_files() {
        let mut w = world();
        // `lock`を名前に含むファイルがたくさんあっても, Lockの操作が1行目
        let mut table = FileTable::new('\\');
        let root = table.push(None, r"C:\Users\me", true, 0);
        for i in 0..30 {
            table.push(Some(root), &format!("lock{i}.txt"), false, 0);
        }
        table.push(Some(root), "lock", false, 0);
        w.table = table;
        let (_, rows) = run(&w, "lock");
        assert_eq!(rows[0].name, "Lock");
        assert_eq!(rows[0].tag(), "system");
        let (_, rows) = run(&w, "settings");
        assert_eq!(rows[0].name, "Hikidashi settings");
        let (_, rows) = run(&w, "hikidashi");
        assert_eq!(rows[0].name, "Hikidashi settings");
        // K91: `manual`, `マニュアル`でマニュアルの行が先頭
        for q in ["manual", "マニュアル", "manyuaru"] {
            let (_, rows) = run(&w, q);
            assert_eq!(rows[0].name, "Hikidashi manual", "{q}");
        }
        // K91: `alias`で登録したエイリアスが先頭に並び, その下にふつうの結果. 続けた語ではエイリアスだけを絞る
        for q in ["alias", "aliases", "エイリアス", "eiriasu"] {
            let (_, rows) = run(&w, q);
            assert_eq!(names(&rows[..3]), ["ppt → PowerPoint", "jira", "dot"], "{q}");
            assert!(rows[..3].iter().all(|r| r.tag() == "alias"));
        }
        let (_, rows) = run(&w, "alias dot");
        assert_eq!(names(&rows), ["dot"]);
        assert_eq!(rows[0].sub, r"code C:\dot");
        let (_, rows) = run(&w, "alias ppt");
        assert_eq!(names(&rows), ["ppt → PowerPoint"]);
        let Action::Alias { query: false, then, .. } = &rows[0].action else { panic!("{:?}", rows[0].action) };
        assert!(matches!(**then, Action::Item { source: Source::Apps, .. }));
        // `aliasx`や, 合うエイリアスがないときはふつうの検索
        let (_, rows) = run(&w, "alias budget");
        assert!(rows.iter().all(|r| r.tag() != "alias"));
    }

    #[test]
    fn filters_show_only_files() {
        let w = world();
        // 絞り込みだけでも出る. アプリや計算は混ぜない
        let (_, rows) = run(&w, "ext:xlsx");
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.tag() == "file"));
        let (_, rows) = run(&w, "budget & ext:xlsx");
        assert_eq!(names(&rows), vec!["2024_budget.xlsx"]);
        let (_, rows) = run(&w, "f (*.docx | *.xlsx) & !budget");
        assert_eq!(names(&rows), vec!["proposal.docx", "定例会議.xlsx"]);
        let (_, rows) = run(&w, "*.xlsx & !in:Documents");
        assert!(rows.is_empty());
        let (_, rows) = run(&w, "budget ext:xlsx");
        assert_eq!(names(&rows), vec!["2024_budget.xlsx"]);
        assert_eq!(rows[0].tag(), "file");
        let (_, rows) = run(&w, "g budget & ext:xlsx");
        assert!(matches!(&rows[0].action, Action::Google { query, .. } if query == "budget & ext:xlsx"));
        // 値のない`ext:`は普通の語
        let (_, rows) = run(&w, "ext:");
        assert!(rows.iter().all(|r| r.tag() != "file"));
    }

    #[test]
    fn keeps_more_than_visible_rows() {
        let mut w = world();
        let mut table = FileTable::new('\\');
        let root = table.push(None, r"C:\Users\me", true, 0);
        for i in 0..80 {
            table.push(Some(root), &format!("report{i}.txt"), false, 0);
        }
        w.table = table;
        let (_, rows) = run(&w, "report");
        assert!(rows.len() > VISIBLE_ROWS, "{}", rows.len());
        assert!(rows.len() <= MAX_ROWS);
    }

    #[test]
    fn learning_moves_item_up() {
        let mut w = world();
        let (_, rows) = run(&w, "no");
        let first = rows[0].name.clone();
        let other = rows.iter().find(|r| r.name != first).unwrap().clone();
        w.learn.record("no", other.learn_key.as_ref().unwrap(), 0);
        let (_, rows) = run(&w, "no");
        assert_eq!(rows[0].name, other.name);
    }

    #[test]
    fn bookmark_learning_promotes_matches_before_taking_50_hits() {
        let mut w = world();
        let mut bookmarks: Vec<_> = (0..MAX_ROWS)
            .map(|i| Item::new(Kind::Bookmark, format!("Report {i:02}"), "", format!("https://example.com/{i}")))
            .collect();
        let prior = Item::new(Kind::Bookmark, "Old weekly report", "", "https://example.com/old");
        let exact = Item::new(Kind::Bookmark, "Old monthly report", "", "https://example.com/monthly");
        let unmatched = Item::new(Kind::Bookmark, "Meeting notes", "", "https://example.com/notes");
        let prior_key = prior.learn_key();
        let exact_key = exact.learn_key();
        w.learn.record("re", &unmatched.learn_key(), 0);
        bookmarks.extend([prior, exact, unmatched]);
        w.bms = Catalog::new(bookmarks);

        let prep = Prepared::new("rep", Default::default());
        let base = w.bms.search(&prep, MAX_ROWS + 2, |_| true);
        assert_eq!(base.len(), MAX_ROWS + 2);
        assert_eq!(base[MAX_ROWS].index, MAX_ROWS);

        w.learn.record("re", &prior_key, 0);
        let (_, rows) = run(&w, "b rep");
        assert_eq!(rows.len(), MAX_ROWS);
        assert_eq!(rows[0].name, "Old weekly report");
        assert_eq!(rows[0].parts.matched, base[MAX_ROWS].score);
        assert_eq!(rows[0].parts.learn, w.learn.boost("rep", &prior_key, 0));
        assert!(rows.iter().all(|row| row.name != "Meeting notes"));

        w.learn.record("rep", &exact_key, 0);
        let (_, rows) = run(&w, "b rep");
        assert_eq!(names(&rows[..2]), ["Old monthly report", "Old weekly report"]);
    }

    #[test]
    fn item_score_parts_include_exact_command_and_learning() {
        let mut w = world();
        let key = w.cmds.items.iter().find(|it| it.name == "dot").unwrap().learn_key();
        w.learn.record("dot", &key, 0);

        let (_, rows) = run(&w, "dot");
        let row = &rows[0];
        assert_eq!(row.name, "dot");
        let ScoreParts { matched, kind, exact, learn } = row.parts;
        assert!(matched > 0);
        assert_eq!(kind, 2);
        assert_eq!(exact, 200);
        assert_eq!(learn, w.learn.boost("dot", &key, 0));
        assert_eq!(row.score, matched + kind + exact + learn);
    }

    #[test]
    fn indexed_folder_score_parts_include_kind_and_learning() {
        let mut w = world();
        let key = r"path:c:\users\me\documents";
        w.learn.record("doc", key, 0);

        let (_, rows) = run(&w, "f doc");
        let row = &rows[0];
        assert!(matches!(row.action, Action::File { .. }));
        assert_eq!(row.name, "Documents");
        let ScoreParts { matched, kind, exact, learn } = row.parts;
        assert!(matched > 0);
        assert_eq!(kind, 1);
        assert_eq!(exact, 0);
        assert_eq!(learn, w.learn.boost("doc", key, 0));
        assert_eq!(row.score, matched + kind + exact + learn);
    }

    #[test]
    fn indexed_exact_learning_promotes_a_file_outside_the_base_top_50() {
        let mut w = world();
        let mut table = FileTable::new('\\');
        let root = table.push(None, r"C:\Users\me\DÉPÔT", true, 0);
        for i in 0..90_000 {
            let word = if i % 3 == 0 { "notes" } else { "report" };
            table.push(Some(root), &format!("{word}_{i:05}.txt"), false, 0);
        }
        let name = "old_weekly_status_report_memo.txt";
        let id = table.push(Some(root), name, false, 0);
        let query = FileQuery::parse("report").prepare(Default::default(), 0);
        let base = table.search_query(&query, MAX_ROWS, &AtomicBool::new(false), false);
        assert_eq!(base.len(), MAX_ROWS);
        assert!(base.iter().all(|hit| hit.id != id));

        let key = r"path:c:\users\me\dépôt\old_weekly_status_report_memo.txt";
        w.table = table;
        w.learn.record("report", key, 0);
        w.learn.record("report", r"path:c:\users\me\dépôt\notes_00000.txt", 0);
        let (_, rows) = run(&w, "f report");
        assert_eq!(rows[0].name, name);
        assert_eq!(rows[0].learn_key.as_deref(), Some(key));
        assert_eq!(rows[0].parts.learn, w.learn.boost("report", key, 0));
        assert_eq!(rows[0].parts.kind, 3);
        assert_eq!(rows[0].score, rows[0].parts.matched + rows[0].parts.kind + rows[0].parts.learn);
        assert!(rows.iter().all(|row| row.name != "notes_00000.txt"));
    }

    #[test]
    fn indexed_prefix_learning_promotes_only_matching_files_before_taking_top_hits() {
        let mut w = world();
        let root = w.table.push(None, r"C:\work", true, 0);
        // b0_pacと同じ長さで, 一致の点数が同じ名前を上限より多く置く(b0_p0a, b0_p0b, ...)
        for i in 0..MAX_ROWS + 10 {
            w.table.push(Some(root), &format!("b0_p{}{}", i / 26, (b'a' + (i % 26) as u8) as char), false, 0);
        }
        let pac = w.table.push(Some(root), "b0_pac", false, 0);
        w.table.push(Some(root), "b0_note", false, 0);
        let key = r"path:c:\work\b0_pac";

        for input in ["b0_", "b0_p"] {
            let query = FileQuery::parse(input).prepare(Default::default(), 0);
            let base = w.table.search_query(&query, MAX_ROWS, &AtomicBool::new(false), false);
            assert_eq!(base.len(), MAX_ROWS);
            assert!(base.iter().all(|hit| hit.id != pac), "{input}");
        }

        w.learn.record("b0", key, 0);
        w.learn.record("b0", r"path:c:\work\b0_note", 0);
        for input in ["b0_", "b0_p"] {
            let (_, rows) = run_query(&w, input, Some(Mode::File));
            assert_eq!(rows[0].name, "b0_pac", "{input}");
            assert_eq!(rows[0].parts.learn, w.learn.boost(input, key, 0));
            if input == "b0_p" {
                assert!(rows.iter().all(|row| row.name != "b0_note"));
            }
        }

        w.learn.record("b0_", r"path:c:\work\b0_p0a", 0);
        let (_, rows) = run_query(&w, "b0_", Some(Mode::File));
        assert_eq!(rows[0].name, "b0_p0a");
    }

    #[test]
    fn indexed_longer_prefix_outweighs_more_uses_of_a_shorter_prefix() {
        let mut w = world();
        let root = w.table.push(None, r"C:\work", true, 0);
        w.table.push(Some(root), "b0_pac", false, 0);
        w.table.push(Some(root), "b0_pad", false, 0);
        w.learn.record("b0", r"path:c:\work\b0_pac", 0);
        w.learn.record("b0", r"path:c:\work\b0_pac", 0);
        w.learn.record("b0_", r"path:c:\work\b0_pad", 0);

        let (_, rows) = run_query(&w, "b0_p", Some(Mode::File));
        assert_eq!(names(&rows), ["b0_pad", "b0_pac"]);
        assert_eq!(rows[0].parts.matched, rows[1].parts.matched);
    }

    #[test]
    fn indexed_usage_breaks_ties_before_taking_top_hits() {
        let mut w = world();
        let mut table = FileTable::new('\\');
        let root = table.push(None, r"C:\reports", true, 0);
        let last = MAX_ROWS + 70;
        for i in 1..=last {
            table.push(Some(root), &format!("report_{i:03}.txt"), false, 0);
        }
        let name = format!("report_{last:03}.txt");
        let key = format!(r"path:c:\reports\{name}");
        let query = FileQuery::parse("report").prepare(Default::default(), 0);
        let base = table.search_query(&query, last, &AtomicBool::new(false), false);
        assert!(base.iter().all(|hit| hit.score == base[0].score));
        assert!(base[..MAX_ROWS].iter().all(|hit| table.name(hit.id) != name));

        w.table = table;
        w.learn.record("report_001", r"path:c:\reports\report_001.txt", 0);
        for _ in 0..5 {
            w.learn.record("report_x", &key, 0);
        }
        let (_, rows) = run(&w, "f report");
        assert_eq!(rows.len(), MAX_ROWS);
        assert_eq!(rows[0].name, name);
        assert_eq!(rows[0].parts.learn, w.learn.boost("report", &key, 0));
        assert!(rows[0].parts.learn > rows[1].parts.learn);
    }

    #[test]
    fn unscored_rows_have_zero_parts() {
        let w = world();
        for input in ["= 1+2", "c hello", r"C:\work\"] {
            let (_, rows) = run(&w, input);
            assert!(!rows.is_empty(), "{input}");
            assert!(rows.iter().all(|row| row.score == 0 && row.parts == ScoreParts::default()), "{input}");
        }
    }

    #[test]
    fn score_parts_display_uses_log_format() {
        let parts = ScoreParts { matched: 126, kind: 2, exact: 0, learn: 0 };
        assert_eq!(parts.to_string(), "match 126, kind 2, exact 0, learn 0");
    }

    #[test]
    fn clipboard_prefix_is_a_mode() {
        let w = world();
        let (m, rows) = run(&w, "cb report");
        assert_eq!(m, Mode::Clipboard);
        // 行は画面の側が`clip::rows`で作る. ふだんの検索の結果は混ぜない
        assert!(rows.is_empty());
        assert_eq!(Mode::Clipboard.label(), "clipboard");
        // `c `(ChatGPT)とは別
        let (m, _) = run(&w, "c hello");
        assert_eq!(m, Mode::ChatGpt);
    }
}
