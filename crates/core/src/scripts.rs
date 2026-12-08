//! スクリプトのフォルダー(`%APPDATA%\Hikidashi\scripts`). 先頭の見出し(`@hikidashi.title`など)の読み取りと,
//! 出力の行の読み取り. ファイルの読み込みとプロセスの実行は画面の側(アプリ)が行う.

use crate::argflow::quoted_word;
use crate::catalog::{Catalog, Item, Kind};
use crate::learn::LearnBoost;
use crate::router::{Action, Icon, Row, RowKind, ScoreParts, MAX_ROWS};
use crate::search::{match_rank, Prepared};

/// 見出しを探す行数
pub const HEADER_LINES: usize = 30;
/// 出力の行の数の上限(`run`)
pub const MAX_OUTPUT_ROWS: usize = 50;
/// `list`の件数の上限
pub const MAX_LIST_ENTRIES: usize = 5000;
/// 実行を打ち切る秒数
pub const TIMEOUT_SECS: u64 = 30;
/// `refresh`の既定(秒)
pub const DEFAULT_REFRESH_SECS: u64 = 30 * 60;

/// スクリプトの言語(拡張子で決める)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    PowerShell,
    Batch,
    Python,
}

impl Lang {
    pub fn of(file_name: &str) -> Option<Lang> {
        let ext = file_name.rsplit_once('.')?.1.to_ascii_lowercase();
        match ext.as_str() {
            "ps1" => Some(Lang::PowerShell),
            "bat" | "cmd" => Some(Lang::Batch),
            "py" => Some(Lang::Python),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptMode {
    Run,
    List,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ScriptWait {
    Start,
    None,
    #[default]
    Output,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionTarget {
    pub kind: RowKind,
    /// 小文字で, 先頭の`.`なし. 空ならその種類のすべての行に出す
    pub extensions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionArgument {
    pub name: String,
    pub optional: bool,
    pub kind: ArgumentKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgumentKind {
    Text { choices: Vec<String>, list: Option<String> },
    Row { kind: RowKind, place: Option<ArgumentPlace>, extensions: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgumentPlace {
    Windows(String),
    Wsl(String),
}

impl ArgumentPlace {
    fn expanded(path: String) -> Self {
        if path.starts_with("~/") || path.starts_with('/') {
            Self::Wsl(path)
        } else {
            Self::Windows(path)
        }
    }
}

/// 先頭の見出し
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Header {
    pub title: Option<String>,
    pub keyword: Option<String>,
    /// `run`か`list`(書いていなければNone)
    pub mode: Option<String>,
    pub refresh: Option<String>,
    pub python: Option<String>,
    pub file: Option<String>,
    keyword_declared: bool,
    action_targets: Vec<String>,
    arguments: Vec<String>,
    waits: Vec<String>,
}

impl Header {
    pub fn action_target(&self) -> Result<Option<ActionTarget>, String> {
        let value = match self.action_targets.as_slice() {
            [] => return Ok(None),
            [value] => value,
            _ => return Err("@hikidashi.for can appear only once".into()),
        };
        let mut fields = value.split_whitespace();
        let word = fields.next().unwrap_or_default();
        let kind = RowKind::ALL.into_iter().find(|k| k.as_str() == word)
            .ok_or_else(|| format!("unknown kind \"{word}\" in @hikidashi.for (use file, folder, app, url or text)"))?;
        let extensions: Vec<_> = fields.map(normalize_extension).collect();
        if kind != RowKind::File && !extensions.is_empty() {
            return Err("only file can have extensions in @hikidashi.for".into());
        }
        if extensions.iter().any(String::is_empty) {
            return Err("empty extension in @hikidashi.for".into());
        }
        Ok(Some(ActionTarget { kind, extensions }))
    }

    fn arguments(&self, file: &str, allow_empty: bool, expand: &impl Fn(&str) -> String, log: &mut impl FnMut(&str)) -> Result<Vec<ActionArgument>, String> {
        if self.arguments.len() > 5 {
            return Err("an action script can have up to 5 @hikidashi.argument lines".into());
        }
        self.arguments.iter().map(|value| {
            if allow_empty && value.trim().is_empty() {
                return Ok(ActionArgument { name: String::new(), optional: false, kind: ArgumentKind::Text { choices: vec![], list: None } });
            }
            parse_argument(value, file, expand, log)
        }).collect()
    }

    fn script_wait(&self) -> Result<ScriptWait, String> {
        let mut wait = ScriptWait::default();
        for value in &self.waits {
            wait = match value.as_str() {
                "start" => ScriptWait::Start,
                "none" => ScriptWait::None,
                "output" => ScriptWait::Output,
                _ => return Err(format!("unknown wait \"{value}\" in @hikidashi.wait (use start, none or output)")),
            };
        }
        Ok(wait)
    }
}

fn argument_row_kind(word: &str) -> Option<RowKind> {
    RowKind::ALL.into_iter().find(|kind| *kind != RowKind::Text && word.eq_ignore_ascii_case(kind.as_str()))
}

fn parse_argument(source: &str, file: &str, expand: &impl Fn(&str) -> String, log: &mut impl FnMut(&str)) -> Result<ActionArgument, String> {
    let first_word = source.split_whitespace().next().unwrap_or_default();
    let kind = argument_row_kind(first_word.strip_suffix('?').unwrap_or(first_word));
    let mut fields = source;
    while !fields.is_empty() {
        // csv= は未対応の設定として警告する.
        if ["in=", "choices=", "list=", "csv="].iter().any(|prefix| fields.starts_with(prefix))
            || (kind.is_some() && fields.starts_with('.'))
        {
            break;
        }
        let (end, _) = quoted_word(fields);
        fields = fields[end..].trim_start();
    }
    let label = source[..source.len() - fields.len()].trim_end();
    let optional = label.ends_with('?');
    let label = label.strip_suffix('?').unwrap_or(label).trim_end();
    let Some(first_word) = label.split_whitespace().next() else {
        return Err("@hikidashi.argument needs a name".into());
    };
    let row_kind = argument_row_kind(first_word);
    let name = if row_kind.is_some() {
        let display = label[first_word.len()..].trim_start();
        if display.is_empty() { first_word } else { display }
    } else {
        label
    };
    let mut kind = match row_kind {
        Some(kind) => ArgumentKind::Row { kind, place: None, extensions: vec![] },
        None => ArgumentKind::Text { choices: vec![], list: None },
    };
    while !fields.is_empty() {
        let (mut end, closed) = quoted_word(fields);
        if !closed {
            // 引用が閉じていない設定を飛ばし, 後ろの設定は引き続き読む.
            end = fields.find(char::is_whitespace).unwrap_or(end);
        }
        let word = &fields[..end];
        fields = fields[end..].trim_start();
        if let Err(reason) = read_argument_option(&mut kind, word, closed, expand) {
            log(&format!("scripts: {file}: argument \"{name}\": {reason} (ignored)"));
        }
    }
    Ok(ActionArgument { name: name.into(), optional, kind })
}

fn read_argument_option(kind: &mut ArgumentKind, word: &str, closed: bool, expand: &impl Fn(&str) -> String) -> Result<(), String> {
    let unknown = || format!("unknown option \"{word}\"");
    if !closed {
        return Err(unknown());
    }
    let (option, value) = word.split_at(word.find('=').map_or(word.len(), |index| index + 1));
    let value = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(value);
    if value.contains('"') {
        return Err(unknown());
    }
    match (kind, option) {
        (ArgumentKind::Row { place, .. }, "in=") => {
            if value.trim().is_empty() {
                return Err("in= needs a place".into());
            }
            *place = Some(ArgumentPlace::expanded(expand(value)));
        }
        (ArgumentKind::Row { kind, .. }, "choices=" | "list=") => {
            return Err(format!("{} cannot have choices or list", kind.as_str()));
        }
        (ArgumentKind::Row { kind, extensions, .. }, _) if word.starts_with('.') => {
            if *kind != RowKind::File {
                return Err("extensions are only for file".into());
            }
            let extension = normalize_extension(word);
            if extension.is_empty() {
                return Err(unknown());
            }
            extensions.push(extension);
        }
        (ArgumentKind::Text { choices, .. }, "choices=") => {
            let mut new = Vec::new();
            for choice in value.split(',').map(str::trim).filter(|choice| !choice.is_empty()) {
                if !new.iter().any(|existing| existing == choice) {
                    new.push(choice.to_string());
                }
            }
            if new.is_empty() {
                return Err("choices is empty".into());
            }
            *choices = new;
        }
        (ArgumentKind::Text { list, .. }, "list=") => {
            if value.trim().is_empty() {
                return Err("list needs a keyword".into());
            }
            *list = Some(value.to_string());
        }
        _ => return Err(unknown()),
    }
    Ok(())
}

pub(crate) fn normalize_extension(ext: &str) -> String {
    ext.strip_prefix('.').unwrap_or(ext).to_lowercase()
}

/// 先頭の30行から`@hikidashi.<名前> <値>`を読む. コメントの記号は問わず, 行のどこにあってもよい
pub fn parse_header(text: &str) -> Header {
    let mut h = Header::default();
    for line in text.lines().take(HEADER_LINES) {
        let Some(at) = line.find("@hikidashi.") else { continue };
        let rest = &line[at + "@hikidashi.".len()..];
        let (name, value) = match rest.find(char::is_whitespace) {
            Some(i) => (&rest[..i], rest[i..].trim()),
            None => (rest, ""),
        };
        // `<# ... #>`や`/* ... */`の閉じる記号を除く
        let value = value.trim_end_matches("#>").trim_end_matches("*/").trim().to_string();
        match name.to_ascii_lowercase().as_str() {
            "title" if !value.is_empty() => h.title = Some(value),
            "keyword" => {
                h.keyword_declared = true;
                if !value.is_empty() {
                    h.keyword = Some(value);
                }
            }
            "argument" => h.arguments.push(value),
            "mode" if !value.is_empty() => h.mode = Some(value.to_ascii_lowercase()),
            "refresh" if !value.is_empty() => h.refresh = Some(value),
            "for" => h.action_targets.push(value),
            "wait" => h.waits.push(value),
            "python" if !value.is_empty() => h.python = Some(value),
            "file" if !value.is_empty() => h.file = Some(value),
            _ => {}
        }
    }
    h
}

/// `30m`, `2h`, `90s`(単位なしは分)を秒にする. 最低1分
pub fn parse_refresh(s: &str) -> Option<u64> {
    let s = s.trim().to_ascii_lowercase();
    let (num, unit) = match s.char_indices().find(|(_, c)| !c.is_ascii_digit()) {
        Some((i, _)) => (&s[..i], s[i..].trim()),
        None => (s.as_str(), "m"),
    };
    let n: u64 = num.parse().ok()?;
    let secs = match unit {
        "s" | "sec" => n,
        "m" | "min" => n * 60,
        "h" | "hour" => n * 3600,
        _ => return None,
    };
    Some(secs.max(60))
}

/// 読み込んだスクリプト
#[derive(Debug, Clone, PartialEq)]
pub struct Script {
    /// フルパス
    pub path: String,
    /// ファイル名(拡張子なし)
    pub stem: String,
    pub title: String,
    pub keyword: Option<String>,
    pub action_target: Option<ActionTarget>,
    pub arguments: Vec<ActionArgument>,
    pub wait: ScriptWait,
    pub python: Option<String>,
    pub mode: ScriptMode,
    pub refresh_secs: u64,
    pub lang: Lang,
}

impl Script {
    /// ファイルの名前と中身から作る. 使えなければ理由(ログに書く)を返す
    pub fn from_source(path: &str, text: &str) -> Result<Script, String> {
        Self::from_source_with_options(path, text, str::to_owned, |_| {})
    }

    /// `in=`の環境変数の展開と, 無視した設定のログ出力は呼び出し側が行う.
    pub fn from_source_with_options(
        path: &str,
        text: &str,
        expand: impl Fn(&str) -> String,
        mut log: impl FnMut(&str),
    ) -> Result<Script, String> {
        let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
        let lang = Lang::of(name).ok_or_else(|| format!("{name}: not a script"))?;
        let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name).to_string();
        let h = parse_header(text);
        let at_file = |error| format!("{name}: {error}");
        let action_target = h.action_target().map_err(at_file)?;
        if action_target.is_some() && h.keyword_declared {
            return Err(format!("{name}: an action script cannot have @hikidashi.keyword"));
        }
        let arguments = h.arguments(name, action_target.is_none(), &expand, &mut log).map_err(at_file)?;
        let wait = h.script_wait().map_err(at_file)?;
        let mode = match h.mode.as_deref() {
            None | Some("run") => ScriptMode::Run,
            Some("list") => ScriptMode::List,
            Some(m) => return Err(format!("{name}: unknown mode \"{m}\" (use run or list)")),
        };
        if mode == ScriptMode::List && h.keyword.is_none() {
            return Err(format!("{name}: a list script needs @hikidashi.keyword"));
        }
        let refresh_secs = match &h.refresh {
            None => DEFAULT_REFRESH_SECS,
            Some(r) => parse_refresh(r).ok_or_else(|| format!("{name}: bad @hikidashi.refresh \"{r}\" (use 30m or 2h)"))?,
        };
        Ok(Script {
            path: path.to_string(), stem: stem.clone(), title: h.title.unwrap_or(stem),
            keyword: h.keyword, action_target, arguments, wait, python: h.python,
            mode, refresh_secs, lang,
        })
    }
}

/// `run`のスクリプトを, ふだんの検索の一覧(自作コマンドと同じ`Kind::Command`)の項目にする. `data`はスクリプトの番号
pub fn run_items(scripts: &[Script]) -> Vec<Item> {
    scripts
        .iter()
        .enumerate()
        .filter(|(_, s)| s.mode == ScriptMode::Run && s.action_target.is_none())
        .map(|(i, s)| {
            let mut it = Item::new(Kind::Command, s.title.clone(), s.path.clone(), s.path.clone());
            it.keys = s.keyword.iter().cloned().chain(std::iter::once(s.stem.clone())).collect();
            it.args = "script".into();
            it.data = i as u64;
            it
        })
        .collect()
}

fn starts_with_word<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let head = text.get(..name.len())?;
    let rest = text.get(name.len()..)?;
    if head.eq_ignore_ascii_case(name) && rest.starts_with(char::is_whitespace) {
        Some(rest.trim_start())
    } else {
        None
    }
}

fn plain_row(name: &str, sub: &str, tag: &'static str, action: Action, icon: Icon, warn: bool) -> Row {
    let kind = match &action {
        Action::Copy(s) if !s.is_empty() => Some(RowKind::Text),
        Action::ScriptLine(_) => Some(RowKind::Text),
        _ => None,
    };
    Row { name: name.to_string(), sub: sub.to_string(), sub_bold: vec![], sub_full_path: None, tag: tag.into(), positions: vec![], action, kind, learn_key: None, warn, icon, score: 0, parts: Default::default() }
}

/// 引数を取る`run`のスクリプトの名前(キーワード, ファイル名, タイトル)のあとに文字があれば, 実行の行を作る
pub fn arg_row(scripts: &[Script], text: &str) -> Option<Row> {
    let text = text.trim_start();
    for (i, s) in scripts.iter().enumerate() {
        if s.mode != ScriptMode::Run || s.action_target.is_some() || s.arguments.is_empty() {
            continue;
        }
        let names = s.keyword.iter().map(String::as_str).chain([s.stem.as_str(), s.title.as_str()]);
        // 名前が長いものを優先する(`find`より`Find a file`)
        let best = names.filter_map(|n| starts_with_word(text, n).map(|rest| (n.len(), rest))).filter(|(_, rest)| !rest.is_empty()).max_by_key(|(l, _)| *l);
        if let Some((_, rest)) = best {
            let action = Action::ScriptRun { script: i, arg: rest.to_string() };
            return Some(plain_row(rest, &s.title, "run", action, Icon::Kind(Kind::Command), false));
        }
    }
    None
}

/// `list`のスクリプトのキーワード(`wiki `)で始まっていれば(スクリプトの番号, あとの文字)
pub fn list_target<'a>(scripts: &[Script], text: &'a str) -> Option<(usize, &'a str)> {
    let text = text.trim_start();
    scripts.iter().enumerate().find_map(|(i, s)| {
        if s.mode != ScriptMode::List {
            return None;
        }
        starts_with_word(text, s.keyword.as_deref()?).map(|rest| (i, rest.trim_end()))
    })
}

/// 出力の文字にする. UTF-8として読み, 不正なら`fallback`(システムのコードページ)で読む. 先頭のBOMは除く
pub fn decode(bytes: &[u8], fallback: impl Fn(&[u8]) -> String) -> String {
    let s = match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => fallback(bytes),
    };
    s.trim_start_matches('\u{feff}').to_string()
}

/// 出力を行にする(空行は除く. 行末の空白と`\r`も除く)
pub fn output_lines(text: &str) -> Vec<String> {
    text.lines().map(|l| l.trim_end().to_string()).filter(|l| !l.trim().is_empty()).collect()
}

/// プロセスの結果
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunOutcome {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    /// 起動できなかった理由
    pub spawn_error: Option<String>,
}

/// `Running…`の行
pub fn running_row(title: &str) -> Row {
    plain_row("Running…", title, "", Action::Copy(String::new()), Icon::Kind(Kind::Command), false)
}

fn line_row(line: &str, sub: &str) -> Row {
    plain_row(line, sub, "copy", Action::ScriptLine(line.to_string()), Icon::Calc, false)
}

/// 実行の結果の行と, `Copy all`で写す全部の文
pub fn outcome_rows(title: &str, o: &RunOutcome) -> (Vec<Row>, String) {
    let fail = |name: String, lines: Vec<String>| {
        let mut rows = vec![plain_row(&name, title, "", Action::Copy(String::new()), Icon::Kind(Kind::Command), true)];
        rows.extend(lines.iter().map(|l| line_row(l, "stderr")));
        (rows, lines.join("\n"))
    };
    if let Some(e) = &o.spawn_error {
        return fail(format!("Could not run: {e}"), vec![]);
    }
    if o.timed_out {
        return fail(format!("Stopped after {TIMEOUT_SECS} seconds"), tail(&o.stderr, 5));
    }
    if let Some(c) = o.exit_code.filter(|c| *c != 0) {
        return fail(format!("Failed (exit code {c})"), tail(&o.stderr, 5));
    }
    let lines = output_lines(&o.stdout);
    if lines.is_empty() {
        return (vec![plain_row("Done (no output)", title, "", Action::Copy(String::new()), Icon::Kind(Kind::Command), false)], String::new());
    }
    let all = lines.join("\n");
    let rows = lines.iter().take(MAX_OUTPUT_ROWS).map(|l| line_row(l, title)).collect();
    (rows, all)
}

/// 最後の数行(空行を除く)
fn tail(s: &str, n: usize) -> Vec<String> {
    let v = output_lines(s);
    let skip = v.len().saturating_sub(n);
    v.into_iter().skip(skip).collect()
}

/// `list`の1件
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ListEntry {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub words: Vec<String>,
    pub word_subtitles: Vec<(String, String)>,
    pub subtitle_bold: Vec<(u32, u32)>,
    pub target: Option<(RowKind, String)>,
    pub url: Option<String>,
    pub path: Option<String>,
    pub copy: Option<String>,
}

fn looks_like_url(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    l.starts_with("mailto:") || l.contains("://")
}

fn looks_like_path(s: &str) -> bool {
    let b = s.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')) || s.starts_with("\\\\") || s.starts_with('%')
}

/// 出力の1行を1件にする. `title<TAB>subtitle<TAB>target`か, JSONの1行. 読めなければNone
pub fn parse_list_line(line: &str) -> Option<ListEntry> {
    let line = line.trim_end_matches(['\r', '\n']);
    if line.trim().is_empty() {
        return None;
    }
    if line.trim_start().starts_with('{') {
        let v: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
        let get = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let title = get("title")?;
        let words = v.get("words").and_then(|words| {
            words.as_array()?.iter().map(|word| word.as_str().map(str::to_owned)).collect()
        }).unwrap_or_default();
        let target = v.get("kind").and_then(|kind| {
            let kind = RowKind::ALL.into_iter().find(|k| Some(k.as_str()) == kind.as_str())?;
            let value = v.get("value")?.as_str()?;
            Some((kind, value.to_string()))
        });
        return Some(ListEntry {
            id: v.get("id").and_then(|id| id.as_str()).unwrap_or_default().to_string(),
            title, subtitle: get("subtitle").unwrap_or_default(),
            words, target, url: get("url"), path: get("path"), copy: get("copy"), ..Default::default()
        });
    }
    let mut it = line.split('\t');
    let title = it.next()?.trim().to_string();
    if title.is_empty() {
        return None;
    }
    let subtitle = it.next().unwrap_or("").trim().to_string();
    let target = it.next().unwrap_or("").trim().to_string();
    let mut e = ListEntry { title, subtitle, ..Default::default() };
    if looks_like_url(&target) {
        e.url = Some(target);
    } else if looks_like_path(&target) {
        e.path = Some(target);
    } else if !target.is_empty() {
        e.copy = Some(target);
    }
    Some(e)
}

pub fn parse_list(text: &str) -> Vec<ListEntry> {
    text.lines().filter_map(parse_list_line).take(MAX_LIST_ENTRIES).collect()
}

impl ListEntry {
    pub fn kind_value(&self) -> (RowKind, &str) {
        if let Some((kind, value)) = &self.target {
            (*kind, value)
        } else if let Some(url) = &self.url {
            (RowKind::Url, url)
        } else if let Some(path) = &self.path {
            (RowKind::File, path)
        } else {
            (RowKind::Text, self.copy.as_deref().unwrap_or(&self.title))
        }
    }
}

/// 行の種類に応じて開くかコピーする. 以前の出力はurl, path, copyの順に使う.
pub fn entry_action(e: &ListEntry) -> Action {
    let (kind, value) = e.kind_value();
    match kind {
        RowKind::File | RowKind::Folder | RowKind::App => Action::Path(value.into()),
        RowKind::Url => Action::OpenUrl(value.into()),
        RowKind::Text => Action::Copy(value.into()),
    }
}

pub fn list_path_missing(row: &Row, exists: impl Fn(&str) -> bool) -> bool {
    matches!(row.kind, Some(RowKind::File | RowKind::Folder))
        && matches!(&row.action, Action::Path(path) if !exists(path))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListMenu {
    Standard,
    WithRefresh,
    RefreshOnly,
}

pub fn list_menu(row: &Row, in_list: bool, exists: impl Fn(&str) -> bool) -> ListMenu {
    if !in_list {
        ListMenu::Standard
    } else if list_path_missing(row, exists) {
        ListMenu::RefreshOnly
    } else {
        ListMenu::WithRefresh
    }
}

/// `list`の結果の一覧(あいまい一致で絞るための)
pub struct ListCache {
    pub entries: Vec<ListEntry>,
    catalog: Catalog,
    processes: bool,
}

impl ListCache {
    pub fn new(entries: Vec<ListEntry>, key_prefix: &str) -> ListCache {
        Self::build(entries, key_prefix, false)
    }

    pub fn for_processes(entries: Vec<ListEntry>) -> ListCache {
        Self::build(entries, Kind::Process.key_prefix(), true)
    }

    fn build(entries: Vec<ListEntry>, key_prefix: &str, processes: bool) -> ListCache {
        let items = entries.iter().map(|e| {
            let id = if e.id.is_empty() { &e.title } else { &e.id };
            let key = if processes { format!("{key_prefix}:{}", id.to_lowercase()) } else { format!("{key_prefix}:{id}") };
            let mut item = Item::new(Kind::Command, e.title.clone(), e.subtitle.clone(), key);
            item.keys.clone_from(&e.words);
            item
        }).collect();
        ListCache { catalog: Catalog::new(items), entries, processes }
    }

    /// `query`で絞った行(点数順). 空なら先頭から
    pub fn rows(&self, query: &str, dict: crate::migemo::Dicts<'_>, boost: &LearnBoost<'_>, exists: impl Fn(&str) -> bool) -> Vec<Row> {
        self.rows_with_indices(query, dict, boost, exists).into_iter().map(|(_, row)| row).collect()
    }

    /// 並べ替えた行と, 元の一覧での番号を返す.
    pub fn rows_with_indices(&self, query: &str, dict: crate::migemo::Dicts<'_>, boost: &LearnBoost<'_>, exists: impl Fn(&str) -> bool) -> Vec<(usize, Row)> {
        let q = query.trim();
        let order: Vec<_> = if q.is_empty() {
            let len = if self.processes { self.entries.len() } else { self.entries.len().min(MAX_ROWS) };
            (0..len).map(|i| (i, vec![], None, ScoreParts::default())).collect()
        } else {
            let p = Prepared::new(q, dict);
            let mut hits = self.catalog.search_with_learning(&p, MAX_ROWS, |_| true, |item| boost.boost(&item.target));
            if self.processes {
                hits.sort_by_key(|(h, learn)| (std::cmp::Reverse(match_rank(h.tier, h.score + learn, *learn)), self.entries[h.index].title.len()));
            }
            hits.into_iter().map(|(h, learn)| (h.index, h.positions, h.via, ScoreParts { matched: h.score, learn, ..Default::default() })).collect()
        };
        order
            .into_iter()
            .map(|(i, positions, via, parts)| {
                let e = &self.entries[i];
                let (kind, value) = e.kind_value();
                let (tag, icon) = match kind {
                    RowKind::Url => ("url", Icon::Web),
                    RowKind::File | RowKind::Folder | RowKind::App => (kind.as_str(), Icon::Path(value.into())),
                    RowKind::Text => ("copy", Icon::Calc),
                };
                let exe = self.processes.then(|| e.words.first()).flatten();
                let (sub, sub_bold) = match via.as_deref().filter(|via| exe.is_none_or(|exe| exe != via))
                    .and_then(|via| e.word_subtitles.iter().find(|(word, _)| word == via)) {
                    Some((word, subtitle)) => {
                        // killではexe名の後ろにある, 先頭の窓のタイトルを太字にする.
                        let title_start = exe.and_then(|exe| {
                            let tail = subtitle.strip_prefix(exe)?;
                            let (_, title) = tail.split_once(" · ")?;
                            Some(subtitle.len() - title.len())
                        }).unwrap_or(0);
                        let bold = subtitle[title_start..].find(word).filter(|_| !word.is_empty()).map(|byte| {
                            let byte = title_start + byte;
                            let start = subtitle[..byte].chars().count() as u32;
                            (start, start + word.chars().count() as u32)
                        });
                        (subtitle.clone(), bold.into_iter().collect())
                    }
                    None => (e.subtitle.clone(), e.subtitle_bold.clone()),
                };
                let mut row = Row {
                    name: e.title.clone(), sub, sub_bold, sub_full_path: None,
                    tag: tag.into(), positions, action: entry_action(e), kind: Some(kind),
                    learn_key: Some(self.catalog.items[i].target.clone()), warn: false, icon, score: parts.matched + parts.learn, parts,
                };
                if list_path_missing(&row, &exists) {
                    row.sub = "Not found".into();
                    row.sub_bold.clear();
                }
                (i, row)
            })
            .collect()
    }
}

/// `Loading…`の行
pub fn loading_row() -> Row {
    plain_row("Loading…", "", "", Action::Copy(String::new()), Icon::Calc, false)
}

/// 一覧を作れなかったときの行(理由を2行目に)
pub fn error_row(msg: &str) -> Row {
    plain_row("Could not read the list", msg, "", Action::Copy(String::new()), Icon::Calc, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "# @hikidashi.title 社内Wikiを探す\n:: other\n// @hikidashi.keyword wiki\nREM @hikidashi.argument 語\n' @hikidashi.mode list\n<# @hikidashi.refresh 2h #>\n";

    #[test]
    fn header_is_read_from_any_comment() {
        let h = parse_header(SRC);
        assert_eq!(h.title.as_deref(), Some("社内Wikiを探す"));
        assert_eq!(h.keyword.as_deref(), Some("wiki"));
        assert_eq!(h.arguments, ["語"]);
        assert_eq!(h.mode.as_deref(), Some("list"));
        assert_eq!(h.refresh.as_deref(), Some("2h"));
    }

    #[test]
    fn header_ignores_after_30_lines() {
        let text = format!("{}# @hikidashi.title late\n", "x\n".repeat(30));
        assert_eq!(parse_header(&text).title, None);
        let text = format!("{}# @hikidashi.title ok\n", "x\n".repeat(29));
        assert_eq!(parse_header(&text).title.as_deref(), Some("ok"));
    }

    #[test]
    fn refresh_units() {
        assert_eq!(parse_refresh("30m"), Some(1800));
        assert_eq!(parse_refresh("2h"), Some(7200));
        assert_eq!(parse_refresh("10"), Some(600));
        assert_eq!(parse_refresh("1s"), Some(60));
        assert_eq!(parse_refresh("x"), None);
        assert_eq!(parse_refresh("5d"), None);
    }

    #[test]
    fn script_defaults_and_errors() {
        let s = Script::from_source(r"C:\s\hello.ps1", "# nothing\n").unwrap();
        assert_eq!(s.title, "hello");
        assert_eq!(s.mode, ScriptMode::Run);
        assert_eq!(s.refresh_secs, DEFAULT_REFRESH_SECS);
        assert_eq!(s.lang, Lang::PowerShell);
        let s = Script::from_source(r"C:\s\wiki.py", SRC).unwrap();
        assert_eq!(s.mode, ScriptMode::List);
        assert_eq!(s.refresh_secs, 7200);
        assert!(Script::from_source(r"C:\s\x.bat", "REM @hikidashi.mode list\n").is_err());
        assert!(Script::from_source(r"C:\s\x.txt", "").is_err());
        assert!(Script::from_source(r"C:\s\x.bat", "REM @hikidashi.mode odd\n").is_err());
        assert_eq!(Lang::of("A.CMD"), Some(Lang::Batch));
    }

    #[test]
    fn run_items_and_arg_rows() {
        let a = Script::from_source(r"C:\s\find.ps1", "# @hikidashi.title Find a file\n# @hikidashi.keyword ff\n# @hikidashi.argument word\n").unwrap();
        let b = Script::from_source(r"C:\s\wiki.py", SRC).unwrap();
        let c = Script::from_source(r"C:\s\plain.bat", "").unwrap();
        let all = vec![a, b, c];
        let items = run_items(&all);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].name, "Find a file");
        assert_eq!(items[0].data, 0);
        assert_eq!(items[1].data, 2);
        assert!(items[0].keys.contains(&"ff".to_string()));
        let r = arg_row(&all, "ff report 2024").unwrap();
        assert_eq!(r.name, "report 2024");
        assert_eq!(r.action, Action::ScriptRun { script: 0, arg: "report 2024".into() });
        assert!(arg_row(&all, "ff").is_none());
        assert!(arg_row(&all, "plain x").is_none());
        let r = arg_row(&all, "Find a file x").unwrap();
        assert_eq!(r.name, "x");
        assert_eq!(list_target(&all, "wiki  foo"), Some((1, "foo")));
        assert_eq!(list_target(&all, "wiki"), None);
        assert_eq!(list_target(&all, "ff foo"), None);
    }

    #[test]
    fn action_script_reads_kinds_extensions_and_ordered_arguments() {
        for kind in RowKind::ALL {
            let source = format!("# @hikidashi.for {}\n", kind.as_str());
            let script = Script::from_source("action.ps1", &source).unwrap();
            assert_eq!(script.action_target, Some(ActionTarget { kind, extensions: vec![] }));
        }
        let source = "# @hikidashi.argument Output folder\n# @hikidashi.for file .S2P s2p\n# @hikidashi.argument Note?\n";
        let script = Script::from_source("action.ps1", source).unwrap();
        assert_eq!(script.action_target, Some(ActionTarget { kind: RowKind::File, extensions: vec!["s2p".into(), "s2p".into()] }));
        assert_eq!(script.arguments, [
            ActionArgument { name: "Output folder".into(), optional: false, kind: ArgumentKind::Text { choices: vec![], list: None } },
            ActionArgument { name: "Note".into(), optional: true, kind: ArgumentKind::Text { choices: vec![], list: None } },
        ]);
        assert!(run_items(std::slice::from_ref(&script)).is_empty());
        assert!(arg_row(&[script], "action value").is_none());
    }

    #[test]
    fn action_script_rejects_invalid_declarations() {
        let bad = |source| Script::from_source(r"C:\scripts\action.ps1", source).unwrap_err();
        assert_eq!(bad("# @hikidashi.for unknown"), "action.ps1: unknown kind \"unknown\" in @hikidashi.for (use file, folder, app, url or text)");
        assert_eq!(bad("# @hikidashi.for file\n# @hikidashi.keyword test"), "action.ps1: an action script cannot have @hikidashi.keyword");
        assert_eq!(bad("# @hikidashi.keyword\n# @hikidashi.for text"), "action.ps1: an action script cannot have @hikidashi.keyword");
        assert!(bad("# @hikidashi.for file\n# @hikidashi.for file").contains("only once"));
        assert!(bad("# @hikidashi.for folder txt").contains("only file"));
        let args = "# @hikidashi.argument Name\n".repeat(6);
        let source = format!("# @hikidashi.for file\n{args}");
        assert!(Script::from_source("action.ps1", &source).unwrap_err().contains("up to 5"));
    }

    #[test]
    fn script_wait_and_python_apply_with_or_without_action_target() {
        let script = Script::from_source("simple.py", "").unwrap();
        assert_eq!(script.wait, ScriptWait::Output);
        assert_eq!(script.python, None);
        for (value, wait) in [("start", ScriptWait::Start), ("none", ScriptWait::None), ("output", ScriptWait::Output)] {
            let action = format!("# @hikidashi.for text\n# @hikidashi.wait {value}\n# @hikidashi.python C:\\My Tools\\venv\\python.exe");
            let script = Script::from_source("action.py", &action).unwrap();
            assert_eq!(script.wait, wait);
            assert_eq!(script.python.as_deref(), Some(r"C:\My Tools\venv\python.exe"));
        }
        assert!(Script::from_source("action.py", "# @hikidashi.wait later").is_err());
        assert!(Script::from_source("action.py", "# @hikidashi.wait").is_err());

        let script = Script::from_source("simple.py", "# @hikidashi.keyword test\n# @hikidashi.python python.exe\n# @hikidashi.argument First\n# @hikidashi.argument Last?").unwrap();
        let names: Vec<_> = script.arguments.iter().map(|arg| (arg.name.as_str(), arg.optional)).collect();
        assert_eq!(names, [("First", false), ("Last", true)]);
        assert_eq!(script.python.as_deref(), Some("python.exe"));
    }

    #[test]
    fn keyword_script_accepts_legacy_argument_without_a_name() {
        let script = Script::from_source("legacy.py", "# @hikidashi.keyword ff\n# @hikidashi.argument\n").unwrap();
        assert_eq!(script.arguments, [ActionArgument {
            name: String::new(), optional: false, kind: ArgumentKind::Text { choices: vec![], list: None },
        }]);
        assert!(arg_row(&[script], "ff value").is_some());
    }

    #[test]
    fn keyword_arguments_read_row_kinds_and_search_places() {
        let source = r#"# @hikidashi.keyword reports
# @hikidashi.argument FoLdEr 送り先? in="%USERPROFILE%\My Docs"
# @hikidashi.argument file in=~/reports .CSV .Xlsx
# @hikidashi.argument APP? in=/opt/tools
# @hikidashi.argument url Documentation
# @hikidashi.argument Output folder"#;
        let mut warnings = Vec::new();
        let script = Script::from_source_with_options("reports.py", source,
            |value| value.replace("%USERPROFILE%", r"C:\Users\me"),
            |warning| warnings.push(warning.to_string())).unwrap();
        assert!(warnings.is_empty());
        assert_eq!(script.arguments, [
            ActionArgument {
                name: "送り先".into(), optional: true,
                kind: ArgumentKind::Row { kind: RowKind::Folder, place: Some(ArgumentPlace::Windows(r"C:\Users\me\My Docs".into())), extensions: vec![] },
            },
            ActionArgument {
                name: "file".into(), optional: false,
                kind: ArgumentKind::Row { kind: RowKind::File, place: Some(ArgumentPlace::Wsl("~/reports".into())), extensions: vec!["csv".into(), "xlsx".into()] },
            },
            ActionArgument {
                name: "APP".into(), optional: true,
                kind: ArgumentKind::Row { kind: RowKind::App, place: Some(ArgumentPlace::Wsl("/opt/tools".into())), extensions: vec![] },
            },
            ActionArgument {
                name: "Documentation".into(), optional: false,
                kind: ArgumentKind::Row { kind: RowKind::Url, place: None, extensions: vec![] },
            },
            ActionArgument { name: "Output folder".into(), optional: false, kind: ArgumentKind::Text { choices: vec![], list: None } },
        ]);
        let extra = format!("{source}\n# @hikidashi.argument Sixth");
        assert_eq!(Script::from_source("reports.py", &extra).unwrap_err(),
            "reports.py: an action script can have up to 5 @hikidashi.argument lines");
    }

    #[test]
    fn argument_options_keep_order_and_ignore_only_the_invalid_setting() {
        let source = r#"# @hikidashi.for file .csv
# @hikidashi.argument Team name? choices=" Sales Dept, Design Dept,,Sales Dept, QA " choices=" , " surprise=on
# @hikidashi.argument Contact list=contacts list=""
# @hikidashi.argument file Report in= .CSV choices=a,b . list=entries
# @hikidashi.argument folder Destination .csv in="C:\My Docs"
# @hikidashi.argument Column csv=example.csv"#;
        let mut warnings = Vec::new();
        let script = Script::from_source_with_options(r"C:\scripts\send.ps1", source, str::to_owned,
            |warning| warnings.push(warning.to_string())).unwrap();
        assert_eq!(warnings, [
            r#"scripts: send.ps1: argument "Team name": choices is empty (ignored)"#,
            r#"scripts: send.ps1: argument "Team name": unknown option "surprise=on" (ignored)"#,
            r#"scripts: send.ps1: argument "Contact": list needs a keyword (ignored)"#,
            r#"scripts: send.ps1: argument "Report": in= needs a place (ignored)"#,
            r#"scripts: send.ps1: argument "Report": file cannot have choices or list (ignored)"#,
            r#"scripts: send.ps1: argument "Report": unknown option "." (ignored)"#,
            r#"scripts: send.ps1: argument "Report": file cannot have choices or list (ignored)"#,
            r#"scripts: send.ps1: argument "Destination": extensions are only for file (ignored)"#,
            r#"scripts: send.ps1: argument "Column": unknown option "csv=example.csv" (ignored)"#,
        ]);
        assert_eq!(script.arguments[0], ActionArgument { name: "Team name".into(), optional: true,
            kind: ArgumentKind::Text { choices: vec!["Sales Dept".into(), "Design Dept".into(), "QA".into()], list: None },
        });
        assert_eq!(script.arguments[1].kind, ArgumentKind::Text { choices: vec![], list: Some("contacts".into()) });
        assert_eq!(script.arguments[2].kind, ArgumentKind::Row { kind: RowKind::File, place: None, extensions: vec!["csv".into()] });
        assert_eq!(script.arguments[3].kind, ArgumentKind::Row { kind: RowKind::Folder,
            place: Some(ArgumentPlace::Windows(r"C:\My Docs".into())), extensions: vec![],
        });
        assert_eq!(script.arguments[4].name, "Column");
    }

    #[test]
    fn an_unclosed_option_quote_does_not_hide_the_next_setting() {
        let mut warnings = Vec::new();
        let script = Script::from_source_with_options("report.py", r#"# @hikidashi.argument file in="unclosed .CSV"#,
            str::to_owned, |warning| warnings.push(warning.to_string())).unwrap();
        assert_eq!(script.arguments[0].kind, ArgumentKind::Row { kind: RowKind::File,
            place: None, extensions: vec!["csv".into()],
        });
        assert_eq!(warnings, [r#"scripts: report.py: argument "file": unknown option "in="unclosed" (ignored)"#]);
    }

    #[test]
    fn empty_copy_status_rows_have_no_kind() {
        assert_eq!(running_row("Example").kind, None);
        assert_eq!(loading_row().kind, None);
        assert_eq!(error_row("unavailable").kind, None);
        let (rows, _) = outcome_rows("Example", &RunOutcome { exit_code: Some(0), ..Default::default() });
        assert_eq!(rows[0].kind, None);
    }

    #[test]
    fn decode_falls_back() {
        assert_eq!(decode("あ".as_bytes(), |_| "x".into()), "あ");
        assert_eq!(decode(&[0xff, 0xfe, 0x41], |_| "fallback".into()), "fallback");
        assert_eq!(decode("\u{feff}abc".as_bytes(), |_| String::new()), "abc");
    }

    #[test]
    fn outcome_rows_cases() {
        let ok = RunOutcome { exit_code: Some(0), stdout: "a\r\n\r\nb\n".into(), ..Default::default() };
        let (rows, all) = outcome_rows("T", &ok);
        assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), vec!["a", "b"]);
        assert_eq!(rows[0].action, Action::ScriptLine("a".into()));
        assert_eq!(all, "a\nb");
        let empty = RunOutcome { exit_code: Some(0), ..Default::default() };
        assert_eq!(outcome_rows("T", &empty).0[0].name, "Done (no output)");
        let many = RunOutcome { exit_code: Some(0), stdout: (0..80).map(|i| format!("l{i}\n")).collect(), ..Default::default() };
        let (rows, all) = outcome_rows("T", &many);
        assert_eq!(rows.len(), 50);
        assert_eq!(all.lines().count(), 80);
        let bad = RunOutcome { exit_code: Some(2), stderr: (0..9).map(|i| format!("e{i}\n")).collect(), ..Default::default() };
        let (rows, _) = outcome_rows("T", &bad);
        assert_eq!(rows[0].name, "Failed (exit code 2)");
        assert!(rows[0].warn);
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[5].name, "e8");
        let to = RunOutcome { timed_out: true, ..Default::default() };
        assert!(outcome_rows("T", &to).0[0].name.starts_with("Stopped after 30"));
    }

    #[test]
    fn list_lines() {
        let e = parse_list_line("Top page\tMain\thttps://wiki.example/").unwrap();
        assert_eq!(e.title, "Top page");
        assert_eq!(e.subtitle, "Main");
        assert_eq!(e.url.as_deref(), Some("https://wiki.example/"));
        let e = parse_list_line("Report\t\tC:\\docs\\r.xlsx").unwrap();
        assert_eq!(e.path.as_deref(), Some("C:\\docs\\r.xlsx"));
        let e = parse_list_line("Snippet\tmail\thello there").unwrap();
        assert_eq!(e.copy.as_deref(), Some("hello there"));
        let e = parse_list_line("Only title").unwrap();
        assert_eq!(entry_action(&e), Action::Copy("Only title".into()));
        let e = parse_list_line(r#"{"title":"T","subtitle":"S","url":"https://x/","copy":"c"}"#).unwrap();
        assert_eq!((e.subtitle.as_str(), e.url.as_deref(), e.copy.as_deref()), ("S", Some("https://x/"), Some("c")));
        assert_eq!(entry_action(&e), Action::OpenUrl("https://x/".into()));
        assert!(parse_list_line(r#"{"subtitle":"no title"}"#).is_none());
        assert!(parse_list_line("{broken").is_none());
        assert!(parse_list_line("   ").is_none());
        assert!(parse_list_line("\tonly tab").is_none());
    }

    #[test]
    fn list_cache_filters_by_title() {
        let c = ListCache::new(parse_list("Release notes\t\t\nBudget 2024\t\t\nOnboarding\t\t\n"), "list:docs");
        let learn = crate::learn::Learn::default();
        let rows = |q| c.rows(q, Default::default(), &learn.for_query(q, 0), |_| true);
        assert_eq!(rows("").len(), 3);
        let r = rows("bud");
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].name, "Budget 2024");
        assert!(rows("zzz").is_empty());
    }

    #[test]
    fn list_uses_the_subtitle_and_first_character_range_of_the_winning_alias() {
        let c = ListCache::new(vec![ListEntry {
            title: "Editor".into(),
            subtitle: "editor.exe · Ready".into(),
            words: vec!["editor.exe".into(), "資料😀".into(), "Hidden".into()],
            word_subtitles: vec![
                ("資料😀".into(), "編集中😀 · 資料😀, 資料😀".into()),
                ("Hidden".into(), "No window".into()),
            ],
            subtitle_bold: vec![(13, 18)],
            ..ListEntry::default()
        }], "ext:windows");
        let learn = crate::learn::Learn::default();
        let row = |query| c.rows(query, Default::default(), &learn.for_query(query, 0), |_| true).remove(0);
        let matched = row("資料😀");
        assert_eq!(matched.sub, "編集中😀 · 資料😀, 資料😀");
        assert_eq!(matched.sub_bold, [(7, 10)]);
        let hidden = row("Hidden");
        assert_eq!(hidden.sub, "No window");
        assert!(hidden.sub_bold.is_empty());
        for query in ["", "editor.exe", "Editor"] {
            let plain = row(query);
            assert_eq!(plain.sub, "editor.exe · Ready");
            assert_eq!(plain.sub_bold, [(13, 18)]);
        }
    }

    #[test]
    fn list_json_prefers_typed_values_and_uses_words_and_ids() {
        let entries = parse_list(r#"
{"id":"minutes-2026","title":"北棟の議事録","subtitle":"Team notes","words":["minutes"],"kind":"url","value":"https://example.com/minutes","path":"C:\\legacy.txt"}
{"title":"Project folder","kind":"folder","value":"C:\\Project"}
{"id":"editor","title":"Editor","kind":"app","value":"editor.exe"}
{"title":"Template","kind":"text","value":"new text","url":"https://example.com/old","copy":"old text"}
Legacy file	Report	C:\docs\report.xlsx
"#);
        let c = ListCache::new(entries, "list:docs");
        let learn = crate::learn::Learn::default();
        let rows = c.rows("", Default::default(), &learn.for_query("", 0), |_| true);
        let expected = [
            (RowKind::Url, "url", Icon::Web, Action::OpenUrl("https://example.com/minutes".into()), "list:docs:minutes-2026"),
            (RowKind::Folder, "folder", Icon::Path(r"C:\Project".into()), Action::Path(r"C:\Project".into()), "list:docs:Project folder"),
            (RowKind::App, "app", Icon::Path("editor.exe".into()), Action::Path("editor.exe".into()), "list:docs:editor"),
            (RowKind::Text, "copy", Icon::Calc, Action::Copy("new text".into()), "list:docs:Template"),
            (RowKind::File, "file", Icon::Path(r"C:\docs\report.xlsx".into()), Action::Path(r"C:\docs\report.xlsx".into()), "list:docs:Legacy file"),
        ];
        assert_eq!(rows.len(), expected.len());
        for (row, (kind, tag, icon, action, key)) in rows.iter().zip(expected) {
            assert_eq!((row.kind, row.tag(), &row.icon, &row.action, row.learn_key.as_deref()),
                (Some(kind), tag, &icon, &action, Some(key)));
        }
        let hits = c.rows("minutes", Default::default(), &learn.for_query("docs minutes", 0), |_| true);
        assert_eq!(hits.len(), 1);
        assert_eq!((&*hits[0].name, &*hits[0].sub), ("北棟の議事録", "Team notes"));
    }

    #[test]
    fn list_uses_user_dict_and_learning_for_matching_rows() {
        let c = ListCache::new(parse_list(
            "Zeta 開発\nAlpha 開発\nOther\n"
        ), "ext:project");
        let mut user = crate::userdict::UserDict::default();
        user.add_file("words.tsv", crate::userdict::Format::Tsv, "dev\t開発");
        let dicts = crate::migemo::Dicts { user: Some(&user), main: None };
        let mut learn = crate::learn::Learn::default();
        learn.record("project dev", "ext:project:Alpha 開発", 0);
        let rows = c.rows("dev", dicts, &learn.for_query("project dev", 0), |_| true);
        let names: Vec<_> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, ["Alpha 開発", "Zeta 開発"]);
    }

    #[test]
    fn missing_list_paths_keep_only_refresh_in_the_menu() {
        let c = ListCache::new(parse_list(r#"
{"id":"missing-file","title":"Reference","subtitle":"Attachment","kind":"file","value":"lost.txt"}
{"title":"Archive","kind":"folder","value":"archive"}
{"title":"Project","subtitle":"Current work","kind":"folder","value":"project"}
{"title":"Editor","kind":"app","value":"editor.exe"}
"#), "ext:docs");
        let exists = |path: &str| path == "project";
        let learn = crate::learn::Learn::default();
        let rows = c.rows("", Default::default(), &learn.for_query("", 0), exists);
        assert_eq!((&*rows[0].sub, rows[0].kind, rows[0].learn_key.as_deref()),
            ("Not found", Some(RowKind::File), Some("ext:docs:missing-file")));
        assert_eq!(rows[1].sub, "Not found");
        assert_eq!(rows[2].sub, "Current work");
        assert_eq!(rows[3].sub, "");
        let menus: Vec<_> = rows.iter().map(|row| list_menu(row, true, exists)).collect();
        assert_eq!(menus, [ListMenu::RefreshOnly, ListMenu::RefreshOnly, ListMenu::WithRefresh, ListMenu::WithRefresh]);
    }
}
