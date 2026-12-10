//! 設定ファイル(`%APPDATA%\Hikidashi\config.toml`. K4). 書いていない項目は初期値を使う.

use crate::router::{url_encode, RowKind};
use serde::{de::IgnoredAny, Deserialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub prefix: Prefix,
    /// アプリの別名(J6). `ppt = "PowerPoint"`
    pub alias: BTreeMap<String, String>,
    /// アプリの別名ごとのグループ. 設定画面の整理に使う.
    pub alias_group: BTreeMap<String, String>,
    /// 自作コマンド(H2)
    pub command: Vec<Command>,
    pub apps: Apps,
    pub files: Files,
    pub wsl: Wsl,
    /// ページを開くブラウザー(既定のブラウザー, Chrome, Edge)とブックマーク
    pub browser: Browser,
    /// 前の版の`[chrome]`. 読んだら`browser`に移す(書くときは`[browser]`だけ)
    pub chrome: Option<Chrome>,
    pub chatgpt: ChatGpt,
    pub google: Google,
    /// 一致がないときに出す行. 設定ファイルの順に並べる
    pub fallback: Vec<Fallback>,
    /// Enterに修飾キーを足したときにすること(2026-11-24)
    pub keys: Keys,
    pub tools: Tools,
    /// 操作のメニュー(→)の「〜で開く」(Q5). 入っているものだけ出す
    pub open_with: Vec<OpenWith>,
    pub open: Open,
    pub actions: Actions,
    pub kind: KindSettings,
    /// 操作のメニュー(→)に出すもの(種類ごと. K24)
    pub menu: Menu,
    /// 設定画面とトレイの言語(K24)
    pub ui: Ui,
    /// 検索まわりの入れ切り(最近のもの, クリップボードの履歴)
    pub search: Search,
    /// 設定ファイルで切り替える診断用の設定
    pub debug: DebugConfig,
    /// メインのほかのホットキー(選んだ文字で開く)
    pub hotkeys: Hotkeys,
    /// 拡張ごとの設定(`[ext.mipi] masked_write = "…"`. K52). 中身は拡張に渡すだけ
    pub ext: BTreeMap<String, BTreeMap<String, String>>,
    pub extensions: Extensions,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Extensions {
    pub off: Vec<String>,
}

pub enum ExtensionSetting<'a> {
    Option(&'a str),
    Secret(&'a str),
}

pub enum ExtensionSettingFile {
    Config,
    Secrets,
}

impl Config {
    /// 画面で直した1項目を保存先に振り分ける. 秘密の項目を直したら古い平文のキーも消す.
    pub fn set_extension_setting(
        &mut self,
        secrets: &mut BTreeMap<String, BTreeMap<String, String>>,
        name: &str,
        key: &str,
        value: ExtensionSetting<'_>,
    ) -> Option<ExtensionSettingFile> {
        match value {
            ExtensionSetting::Option(value) => {
                let old = self.ext.get(name).and_then(|values| values.get(key));
                if old.map_or("", String::as_str) == value {
                    return None;
                }
                self.ext.entry(name.into()).or_default().insert(key.into(), value.into());
                Some(ExtensionSettingFile::Config)
            }
            ExtensionSetting::Secret(value) => {
                let removed_plaintext = self.ext.get_mut(name).is_some_and(|values| values.remove(key).is_some());
                let old = secrets.get(name).and_then(|values| values.get(key));
                let desired = (!value.is_empty()).then_some(value);
                if old.map(String::as_str) == desired {
                    return removed_plaintext.then_some(ExtensionSettingFile::Config);
                }
                if value.is_empty() {
                    if let Some(values) = secrets.get_mut(name) {
                        values.remove(key);
                        if values.is_empty() {
                            secrets.remove(name);
                        }
                    }
                } else {
                    secrets.entry(name.into()).or_default().insert(key.into(), value.into());
                }
                Some(ExtensionSettingFile::Secrets)
            }
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Open {
    pub folder: String,
    #[serde(deserialize_with = "open_extensions")]
    pub ext: BTreeMap<String, String>,
}

fn open_extensions<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<String, String>, D::Error> {
    let extensions = BTreeMap::<String, String>::deserialize(d)?;
    validate_open_extensions(&extensions).map_err(serde::de::Error::custom)?;
    Ok(extensions)
}

fn validate_open_extensions(extensions: &BTreeMap<String, String>) -> Result<(), String> {
    if let Some(ext) = extensions.keys().find(|s| !valid_open_extension(s)) {
        return Err(format!("Invalid extension \"{ext}\" in [open.ext] (use lowercase with no dot)"));
    }
    Ok(())
}

pub fn valid_open_extension(ext: &str) -> bool {
    !ext.is_empty() && !ext.contains('.') && !ext.chars().any(char::is_whitespace) && ext == ext.to_lowercase()
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Actions {
    pub builtin: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct KindSettings {
    pub file: KindSettingsEntry,
    pub folder: KindSettingsEntry,
    pub app: KindSettingsEntry,
    pub url: KindSettingsEntry,
    pub text: KindSettingsEntry,
}

impl KindSettings {
    pub fn get(&self, kind: RowKind) -> &KindSettingsEntry {
        match kind {
            RowKind::File => &self.file,
            RowKind::Folder => &self.folder,
            RowKind::App => &self.app,
            RowKind::Url => &self.url,
            RowKind::Text => &self.text,
        }
    }

    pub fn get_mut(&mut self, kind: RowKind) -> &mut KindSettingsEntry {
        match kind {
            RowKind::File => &mut self.file,
            RowKind::Folder => &mut self.folder,
            RowKind::App => &mut self.app,
            RowKind::Url => &mut self.url,
            RowKind::Text => &mut self.text,
        }
    }

    fn invalid_url(&self) -> Option<(RowKind, usize, String)> {
        for kind in RowKind::ALL {
            for (index, action) in self.get(kind).actions.iter().enumerate() {
                if let Err(error) = fill_action_url(kind, &action.url, "") {
                    return Some((kind, index, error));
                }
            }
        }
        None
    }
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct KindSettingsEntry {
    pub actions: Vec<UrlAction>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct UrlAction {
    pub title: String,
    pub url: String,
}

impl UrlAction {
    pub fn from_editor(kind: RowKind, title: &str, url: &str) -> Result<Self, String> {
        let (title, url) = (title.trim(), url.trim());
        if title.is_empty() {
            return Err("Type a name.".into());
        }
        fill_action_url(kind, url, "")?;
        Ok(Self { title: title.into(), url: url.into() })
    }
}

/// 行の値(パス, URL, または文字)を, その種類で使える差し込み欄に入れる.
pub fn fill_action_url(kind: RowKind, template: &str, value: &str) -> Result<String, String> {
    if !(template.starts_with("http://") || template.starts_with("https://")) {
        return Err("Action URL must start with http:// or https://".into());
    }
    let (name, parent) = crate::pathlike::split_name(value);
    let folder = match value.as_bytes().get(parent.len()) {
        // 直下のファイルでは `C:\` や `/` の区切りも親の一部.
        Some(b'\\' | b'/') if parent.is_empty() || (parent.len() == 2 && parent.ends_with(':')) => &value[..parent.len() + 1],
        _ => parent,
    };
    let mut out = String::new();
    let mut rest = template;
    while let Some(i) = rest.find(['{', '}']) {
        out.push_str(&rest[..i]);
        let (field, next) = rest[i..].strip_prefix('{').and_then(|s| s.split_once('}'))
            .ok_or("Unmatched brace in action URL")?;
        let part = match (kind, field) {
            (RowKind::File | RowKind::Folder | RowKind::App, "path") | (RowKind::Url, "url") | (RowKind::Text, "text") => value,
            (RowKind::File | RowKind::Folder | RowKind::App, "name") => name,
            (RowKind::File | RowKind::Folder | RowKind::App, "folder") => folder,
            _ => return Err(format!("Unknown placeholder \"{{{field}}}\" in {} action URL", kind.as_str())),
        };
        out.push_str(&url_encode(part));
        rest = next;
    }
    out.push_str(rest);
    Ok(out)
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct DebugConfig {
    pub search_log: bool,
    pub ai_watch: bool,
}

/// 検索まわりの入れ切り
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Search {
    /// 入力欄が空のとき, 最近開いたものを出す(初めはオフ. K43)
    pub recent: bool,
    /// クリップボードの履歴を記録する(`cb `で呼ぶ)
    pub clipboard_history: bool,
}

impl Default for Search {
    fn default() -> Self {
        Search { recent: false, clipboard_history: true }
    }
}

/// メインのホットキー(`state.txt`)のほかのホットキー. 空なら使わない
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Hotkeys {
    /// 選んでいる文字で窓を開く
    pub selection: String,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Hotkeys { selection: "Ctrl+Alt+Space".into() }
    }
}

/// 操作のメニュー(→)の項目の名前(K24). 並び順はこの順
pub const MENU_ITEMS: [&str; 10] = ["copy_file", "new_window", "open_with", "reveal", "copy_path", "copy_wsl_path", "admin", "explorer", "choose_app", "mail"];

/// 操作のメニュー(→)に出すもの(K24). 種類ごとに`MENU_ITEMS`の名前を並べる. 種類に合わないものは出さない
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Menu {
    pub app: Vec<String>,
    pub file: Vec<String>,
    pub folder: Vec<String>,
}

impl Default for Menu {
    fn default() -> Self {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect();
        Menu {
            app: v(&["new_window", "reveal", "copy_path", "admin"]),
            file: v(&["copy_file", "reveal", "copy_path", "copy_wsl_path", "choose_app", "mail"]),
            folder: v(&["copy_file", "copy_path", "copy_wsl_path"]),
        }
    }
}

impl Menu {
    /// その種類(`app`, `file`, `folder`)で項目を出すか
    pub fn has(&self, kind: RowKind, item: &str) -> bool {
        let list = match kind {
            RowKind::App => &self.app,
            RowKind::File => &self.file,
            RowKind::Folder => &self.folder,
            RowKind::Url | RowKind::Text => return false,
        };
        list.iter().any(|s| s == item)
    }
}

/// 種類ごとに意味のある項目(K24). 設定画面の表の「—」はここにないもの
pub fn menu_item_fits(kind: RowKind, item: &str) -> bool {
    use RowKind::*;
    if matches!(kind, Url | Text) {
        return false;
    }
    match item {
        "new_window" => kind == App,
        "copy_file" | "open_with" | "copy_wsl_path" => kind != App,
        // 「プログラムから開く」「メールに添付」はファイルだけ
        "choose_app" | "mail" => kind == File,
        "admin" => kind != Folder,
        "explorer" => kind == Folder,
        _ => true,
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Ui {
    /// `auto`(Windowsの言語), `ja`, `en`
    pub language: String,
    /// ランチャーの窓と書く窓の色(K39): `auto`(Windowsのアプリのモード), `light`, `dark`
    pub theme: String,
    /// モードボタンに出すモードを, 上から順に並べる(K84)
    pub mode_buttons: Vec<String>,
}

impl Default for Ui {
    fn default() -> Self {
        Ui {
            language: "auto".into(),
            theme: "auto".into(),
            mode_buttons: ["file", "box", "calc", "chatgpt", "calendar"].map(String::from).into(),
        }
    }
}

/// 「〜で開く」の1つ(Q5)
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct OpenWith {
    /// メニューに出す名前(`Open in <name>`)
    pub name: String,
    /// exeの場所. 空なら名前から探す(VS Code, WezTerm, Windows Terminal)
    #[serde(default)]
    pub exe: String,
    /// 渡すもの. `{path}`はファイルかフォルダー, `{dir}`はフォルダー. 空ならアプリごとのいつもの渡し方
    #[serde(default)]
    pub args: String,
}

/// 種類を絞る接頭辞(B1, K3). 先頭にこの文字とスペースを打つ.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Prefix {
    pub app: String,
    pub file: String,
    pub bookmark: String,
    pub kill: String,
    /// WSLのホームだけを探す(K24. 前の版の窓の切り替え`window`は読んでこれに移す)
    #[serde(alias = "window")]
    pub wsl: String,
    /// Boxだけを探す(K20). Boxは件数が多いので, ふだんの検索には混ぜない. `box`はRustの予約語なので名前を変える
    #[serde(rename = "box")]
    pub boxdrive: String,
    /// Google検索(2026-11-24. `g 天気`でEnter)
    pub google: String,
    /// すぐ長い質問の窓にする(K24)
    pub chatgpt: String,
    /// クリップボードの履歴(`cb `)
    pub clipboard: String,
    /// 計算(2026-11-25. `= 0x1F`). 計算の行はこの接頭辞のときだけ出す
    pub calc: String,
    /// 保存した結果(K62. `snap `)
    pub snapshot: String,
    /// Outlookの予定(K62. `cal `)
    pub calendar: String,
    /// 利用者が足した辞書の語(`dic `)
    pub dict: String,
}

/// Enterに修飾キーを足したときにすること. 値は`Ctrl+Enter`のような形. 空ならその操作はキーでは行わない.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Keys {
    /// 一致があっても, 打った文字をChatGPTに聞く
    pub chatgpt: String,
    /// 打った文字をGoogleで検索する
    pub google: String,
    /// 改行して, 長い質問を書く窓にする(K22)
    pub write: String,
    /// 管理者として実行する(C2)
    pub admin: String,
    /// ファイルやフォルダーをターミナルで開く(Q6)
    pub terminal: String,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Fallback {
    pub builtin: Option<String>,
    pub name: Option<String>,
    pub url: Option<String>,
    pub key: Option<String>,
}

impl Fallback {
    /// 自分で足した差し込みの名前と, 検索語を入れたURL
    pub fn search_url(&self, text: &str) -> Option<(&str, String)> {
        let name = self.name.as_deref()?.trim();
        let url = self.url.as_deref()?.replace("{q}", &url_encode(text.trim()));
        Some((name, url))
    }
}

/// 設定画面の一覧と編集窓で使う値
pub struct FallbackFields<'a> {
    pub name: &'a str,
    pub url: Option<&'a str>,
    pub key: &'a str,
}

impl<'a> FallbackFields<'a> {
    pub fn cells(&self) -> [&'a str; 3] {
        [self.name, self.url.unwrap_or("(built in)"), if self.key.trim().is_empty() { "None" } else { self.key }]
    }
}

/// 追加の窓でこの名前を打つと, 同梱の行を戻す
pub fn fallback_builtin_for_name(name: &str) -> Option<&'static str> {
    ["chatgpt", "google"].into_iter().find(|builtin| builtin.eq_ignore_ascii_case(name.trim()))
}

impl Config {
    pub fn fallback_fields<'a>(&'a self, row: &'a Fallback) -> FallbackFields<'a> {
        match row.builtin.as_deref() {
            Some("chatgpt") => FallbackFields { name: "ChatGPT", url: None, key: &self.keys.chatgpt },
            Some("google") => FallbackFields { name: "Google", url: Some(&self.google.url), key: &self.keys.google },
            _ => FallbackFields {
                name: row.name.as_deref().unwrap_or_default().trim(),
                url: row.url.as_deref(),
                key: row.key.as_deref().unwrap_or_default(),
            },
        }
    }

    /// 追加か編集. 確かめに通ったときだけ値を置き換える
    pub fn set_fallback(&mut self, index: Option<usize>, name: &str, url: &str, key: &str) -> Result<usize, String> {
        let mut next = self.clone();
        let selected = if let Some(i) = index {
            let row = next.fallback.get_mut(i).ok_or("The fallback is no longer in the list.")?;
            match row.builtin.as_deref() {
                Some("chatgpt") => next.keys.chatgpt = key.to_string(),
                Some("google") => {
                    if url != next.google.url {
                        validate_fallback_url("Google", url.trim())?;
                        next.google.url = url.trim().to_string();
                    }
                    next.keys.google = key.to_string();
                }
                _ => *row = custom_fallback(name, url, key),
            }
            i
        } else {
            let row = match fallback_builtin_for_name(name) {
                Some(builtin) => Fallback { builtin: Some(builtin.into()), ..Fallback::default() },
                None => custom_fallback(name, url, key),
            };
            next.fallback.push(row);
            next.fallback.len() - 1
        };
        next.validate()?;
        *self = next;
        Ok(selected)
    }

    pub fn move_fallback(&mut self, index: usize, offset: isize) -> Option<usize> {
        let to = index.checked_add_signed(offset)?;
        if index >= self.fallback.len() || to >= self.fallback.len() {
            return None;
        }
        self.fallback.swap(index, to);
        Some(to)
    }

    pub fn remove_fallback(&mut self, index: usize) -> bool {
        if index >= self.fallback.len() {
            return false;
        }
        self.fallback.remove(index);
        true
    }
}

fn custom_fallback(name: &str, url: &str, key: &str) -> Fallback {
    Fallback {
        builtin: None,
        name: Some(name.trim().to_string()),
        url: Some(url.trim().to_string()),
        key: (!key.trim().is_empty()).then(|| key.to_string()),
    }
}

fn default_fallbacks() -> Vec<Fallback> {
    ["chatgpt", "google"].into_iter().map(|name| Fallback {
        builtin: Some(name.into()),
        ..Fallback::default()
    }).collect()
}

impl Default for Keys {
    fn default() -> Self {
        Keys {
            chatgpt: "Ctrl+Enter".into(),
            google: "Ctrl+Alt+Enter".into(),
            write: "Shift+Enter".into(),
            admin: "Ctrl+Shift+Enter".into(),
            terminal: "Alt+Enter".into(),
        }
    }
}

/// Enterに足す修飾キー
pub const KEY_CTRL: u8 = 1;
pub const KEY_SHIFT: u8 = 2;
pub const KEY_ALT: u8 = 4;

/// `Ctrl+Alt+Enter`を修飾キーの組にする. Enterで終わらない, 修飾キーがない, 知らない語があればNone
pub fn parse_enter_key(s: &str) -> Option<u8> {
    let mut mods = 0u8;
    let parts: Vec<&str> = s.split('+').map(str::trim).collect();
    let (last, rest) = parts.split_last()?;
    if !last.eq_ignore_ascii_case("enter") {
        return None;
    }
    for p in rest {
        mods |= match p.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => KEY_CTRL,
            "shift" => KEY_SHIFT,
            "alt" => KEY_ALT,
            _ => return None,
        };
    }
    (mods != 0).then_some(mods)
}

/// 修飾キーの組を`Ctrl+Alt+Enter`の形にする(Ctrl, Shift, Altの順)
pub fn format_enter_key(mods: u8) -> String {
    let mut s = String::new();
    for (bit, name) in [(KEY_CTRL, "Ctrl+"), (KEY_SHIFT, "Shift+"), (KEY_ALT, "Alt+")] {
        if mods & bit != 0 {
            s.push_str(name);
        }
    }
    s + "Enter"
}

/// 選べるキーの組(設定画面の選び. 空は「使わない」)
pub const ENTER_KEY_CHOICES: [&str; 8] = ["", "Ctrl+Enter", "Shift+Enter", "Alt+Enter", "Ctrl+Shift+Enter", "Ctrl+Alt+Enter", "Alt+Shift+Enter", "Ctrl+Alt+Shift+Enter"];

impl Keys {
    fn bindings(&self) -> [(&str, &str, KeyAction); 5] {
        [
            ("ChatGPT", &self.chatgpt, KeyAction::ChatGpt),
            ("Google", &self.google, KeyAction::Google),
            ("Long question", &self.write, KeyAction::Write),
            ("Run as administrator", &self.admin, KeyAction::Admin),
            ("Terminal", &self.terminal, KeyAction::Terminal),
        ]
    }

    /// キーの組に当たる操作
    pub fn action_of(&self, mods: u8) -> Option<KeyAction> {
        self.bindings().into_iter()
            .find_map(|(_, key, action)| (parse_enter_key(key) == Some(mods)).then_some(action))
    }

    /// その操作のキー(案内に出す). 使わないなら空
    pub fn label(&self, a: KeyAction) -> String {
        let k = match a {
            KeyAction::ChatGpt => &self.chatgpt,
            KeyAction::Google => &self.google,
            KeyAction::Write => &self.write,
            KeyAction::Admin => &self.admin,
            KeyAction::Terminal => &self.terminal,
        };
        parse_enter_key(k).map(format_enter_key).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    ChatGpt,
    Google,
    Write,
    Admin,
    Terminal,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Command {
    /// 打つ名前(例: `jira`)
    pub name: String,
    /// 設定画面のグループ. 空ならグループなし.
    #[serde(default)]
    pub group: String,
    /// 前の版の表示名は読み捨てる(K109)
    #[serde(default, rename = "title")]
    _title: IgnoredAny,
    /// URLのひな形. `{q}`に名前の後ろの文字が入る(例: `jira ABC-123`). `{q}`は続きが必須, `{q?}`は空でもよい(K92)
    #[serde(default)]
    pub url: Option<String>,
    /// 実行するコマンド(例: `code "C:\Users\me\dotfile"`). `{q}`も使える
    #[serde(default)]
    pub run: Option<String>,
    /// 開くファイル(K71. 例: `C:\Users\me\Documents\見積.xlsx`)
    #[serde(default)]
    pub file: Option<String>,
    /// 開くフォルダー(K71)
    #[serde(default)]
    pub folder: Option<String>,
}

/// エイリアスの種類(K44, K71). 番号は設定画面の`Kind`の並び(0はアプリの呼び名)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandKind {
    Url = 1,
    Run = 2,
    File = 3,
    Folder = 4,
}

impl Command {
    /// 中身のある欄の種類と値. どれもなければ`None`
    pub fn target(&self) -> Option<(CommandKind, &str)> {
        [(CommandKind::Url, &self.url), (CommandKind::Run, &self.run), (CommandKind::File, &self.file), (CommandKind::Folder, &self.folder)]
            .into_iter()
            .find_map(|(k, v)| v.as_deref().filter(|s| !s.trim().is_empty()).map(|v| (k, v)))
    }

    /// 名前の後ろに文字を取るか(`url`か`run`に`{q}`か`{q?}`がある. K85, K92)
    pub fn takes_query(&self) -> bool {
        [&self.url, &self.run].into_iter().any(|v| v.as_deref().is_some_and(|s| s.contains(QUERY) || s.contains(QUERY_OPT)))
    }

    /// 名前の後ろの文字がないと開かないか(`url`か`run`に`{q}`がある. `{q?}`だけなら空でも開く. K92)
    pub fn requires_query(&self) -> bool {
        [&self.url, &self.run].into_iter().any(|v| v.as_deref().is_some_and(requires_query))
    }
}

/// 名前の後ろの文字が入る印. 続きが必須(K92)
pub const QUERY: &str = "{q}";
/// 名前の後ろの文字が入る印. 空でもよい(K92)
pub const QUERY_OPT: &str = "{q?}";

/// ひな形に`{q}`(続きが必須の印)があるか(K92)
pub fn requires_query(template: &str) -> bool {
    template.contains(QUERY)
}

/// ひな形の`{q}`と`{q?}`を`q`に置き換える(K92)
pub fn fill_query(template: &str, q: &str) -> String {
    template.replace(QUERY_OPT, q).replace(QUERY, q)
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Apps {
    /// exeをアプリとして扱うフォルダー(C1. ポータブルアプリ置き場など)
    pub extra_dirs: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Files {
    /// 走査するフォルダー(D1). `%USERPROFILE%`などの環境変数が使える
    pub roots: Vec<String>,
    /// 除く名前(フォルダー名もファイル名も. 大文字小文字は区別しない)
    pub exclude: Vec<String>,
    /// 除くフォルダー(場所で指定. K16). `%USERPROFILE%\Documents\old`など
    pub skip_dirs: Vec<String>,
    /// Boxのフォルダー(D2). 空ならBox Driveのデータ(`sync_root_folder.txt`)から自動で決める(K18).
    /// ユーザーフォルダーの走査からは外し, 中身は`sync.db`から読む
    pub box_dir: String,
    /// Box Driveのデータ(`sync.db`)の場所(K18). 空なら`%LOCALAPPDATA%\Box\Box\data`の下を探す
    pub box_db: String,
    /// 前の版の間隔(分). 読むだけで使わない(K24. Boxは`sync.db`の日時を見て, WSLは`w `のときに読み直す)
    pub refresh_minutes: u32,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Wsl {
    /// 前の版の「使うかどうか」. 読むだけで使わない(K44. `false`なら`[prefix] wsl`を空にする)
    pub enabled: bool,
    /// ディストリ名. 空なら既定のディストリ. 設定画面には出さない(K44)
    pub distro: String,
    /// 前の版のWSL側で除く名前. 読むだけで使わない(K44. `[files] exclude`に足す)
    pub exclude: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Browser {
    /// `default`: Windowsの既定のブラウザー, `chrome`, `edge`
    pub browser: String,
    /// `window`: 新しい窓で開く, `tab`: 新しいタブで開く
    pub open_in: String,
    /// chrome.exeの場所. 空なら探す
    pub chrome_exe: String,
    /// ChromeのUser Data. 空なら`%LOCALAPPDATA%\Google\Chrome\User Data`
    pub chrome_user_data: String,
    /// Chromeのプロフィールのフォルダー名
    pub chrome_profile: String,
    /// msedge.exeの場所. 空なら探す
    pub edge_exe: String,
    /// Edgeのプロフィールのフォルダー名
    pub edge_profile: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Chrome {
    /// chrome.exeの場所. 空なら探す
    pub exe: String,
    /// User Dataのフォルダー. 空なら`%LOCALAPPDATA%\Google\Chrome\User Data`
    pub user_data: String,
    /// プロフィールのフォルダー名(E1)
    pub profile: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct ChatGpt {
    /// `url`: 先読みして貼るか, 質問を`?q=`に入れて開く. `clipboard`: 質問をコピーして開く
    pub mode: String,
    pub url: String,
    pub home: String,
    pub auto_send: bool,
    // 前の版の設定を読めるように, 廃止した項目は値を捨てる(K105)
    #[serde(rename = "send_enter")]
    _send_enter: IgnoredAny,
    #[serde(rename = "send_delay_ms")]
    _send_delay_ms: IgnoredAny,
    #[serde(rename = "image_wait_ms")]
    _image_wait_ms: IgnoredAny,
    /// 長い質問を書く窓(K22)で, カーソルのない行のMarkdownの記号を隠す. falseなら薄く見せる
    pub hide_marks: bool,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Google {
    pub url: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Tools {
    /// 前の版のVS Codeの場所. 読んだら`[[open_with]]`に移す(書かない)
    pub vscode: String,
    /// 前の版のWezTermの場所. 読んだら`[[open_with]]`に移す(書かない)
    pub wezterm: String,
    /// `Alt+Enter`で入るターミナル(`[[open_with]]`の名前. Q6). 空ならWezTerm, Windows Terminalの順で入っているもの
    pub terminal: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            prefix: Prefix::default(),
            alias: BTreeMap::new(),
            alias_group: BTreeMap::new(),
            command: vec![],
            apps: Apps::default(),
            files: Files::default(),
            wsl: Wsl::default(),
            browser: Browser::default(),
            chrome: None,
            chatgpt: ChatGpt::default(),
            google: Google::default(),
            fallback: default_fallbacks(),
            keys: Keys::default(),
            tools: Tools::default(),
            open_with: crate::openwith::defaults(),
            open: Open::default(),
            actions: Actions::default(),
            kind: KindSettings::default(),
            menu: Menu::default(),
            ui: Ui::default(),
            search: Search::default(),
            debug: DebugConfig::default(),
            hotkeys: Hotkeys::default(),
            ext: BTreeMap::new(),
            extensions: Extensions::default(),
        }
    }
}

impl Default for Prefix {
    fn default() -> Self {
        Prefix { app: "a".into(), file: "f".into(), bookmark: "b".into(), kill: "k".into(), wsl: "w".into(), boxdrive: "bx".into(), google: "g".into(), chatgpt: "c".into(), clipboard: "cb".into(), calc: "=".into(), snapshot: "snap".into(), calendar: "cal".into(), dict: "dic".into() }
    }
}

impl Default for Apps {
    fn default() -> Self {
        Apps { extra_dirs: vec![] }
    }
}

impl Default for Files {
    fn default() -> Self {
        Files {
            roots: vec!["%USERPROFILE%".into()],
            exclude: [
                // `target`, `obj`は入れない(自分で作った同じ名前のフォルダーまで外れるため. K32)
                "AppData", "node_modules", ".git", ".svn", ".hg", "__pycache__", ".venv", "venv", ".cache", ".npm", ".cargo", ".rustup", ".local",
                "$RECYCLE.BIN", "System Volume Information", "NTUSER.DAT*", ".vs",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
            skip_dirs: vec![],
            box_dir: String::new(),
            box_db: String::new(),
            refresh_minutes: 30,
        }
    }
}

impl Default for Wsl {
    fn default() -> Self {
        Wsl {
            enabled: true,
            distro: String::new(),
            exclude: vec![],
        }
    }
}

impl Default for Browser {
    fn default() -> Self {
        Browser {
            browser: "default".into(),
            open_in: "window".into(),
            chrome_exe: String::new(),
            chrome_user_data: String::new(),
            chrome_profile: "Default".into(),
            edge_exe: String::new(),
            edge_profile: "Default".into(),
        }
    }
}

impl Default for Chrome {
    fn default() -> Self {
        Chrome { exe: String::new(), user_data: String::new(), profile: "Default".into() }
    }
}

impl Default for ChatGpt {
    fn default() -> Self {
        ChatGpt { mode: "url".into(), url: "https://chatgpt.com/?q={q}".into(), home: "https://chatgpt.com/".into(), auto_send: true, _send_enter: IgnoredAny, _send_delay_ms: IgnoredAny, _image_wait_ms: IgnoredAny, hide_marks: true }
    }
}

impl Default for Google {
    fn default() -> Self {
        Google { url: "https://www.google.com/search?q={q}".into() }
    }
}

impl Default for Tools {
    fn default() -> Self {
        Tools { vscode: String::new(), wezterm: String::new(), terminal: String::new() }
    }
}

/// 読み取りの失敗. 画面に出す文(英語. K1)
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigError(pub String);

impl ConfigError {
    fn at(src: &str, offset: Option<usize>, message: &str) -> Self {
        Self(match offset {
            Some(n) => {
                let line = src.as_bytes()[..n.min(src.len())].iter().filter(|&&b| b == b'\n').count() + 1;
                format!("config.toml line {line}: {message}")
            }
            None => format!("config.toml: {message}"),
        })
    }
}

/// TOMLとしては読めるURLの間違いには, 該当するURLの行を付ける.
fn action_url_offset(src: &str, kind: RowKind, index: usize) -> Option<usize> {
    #[derive(Deserialize)]
    struct Locations { kind: BTreeMap<String, KindLocations> }
    #[derive(Deserialize)]
    struct KindLocations {
        #[serde(default)]
        actions: Vec<ActionLocation>,
    }
    #[derive(Deserialize)]
    struct ActionLocation { url: toml::Spanned<String> }

    let locations: Locations = toml::from_str(src).ok()?;
    Some(locations.kind.get(kind.as_str())?.actions.get(index)?.url.span().start)
}

impl Config {
    pub fn parse(src: &str) -> Result<Config, ConfigError> {
        let mut c = toml::from_str::<Config>(src).map_err(|e| {
            ConfigError::at(src, e.span().map(|s| s.start), e.message())
        })?;
        let dict_is_explicit = toml::from_str::<toml::Value>(src).ok()
            .and_then(|v| v.get("prefix").and_then(|p| p.get("dict")).cloned())
            .is_some();
        if !dict_is_explicit && c.prefix.dict == "dic" && c.dict_prefix_overlaps() {
            c.prefix.dict.clear();
        }
        if let Some((kind, index, error)) = c.kind.invalid_url() {
            return Err(ConfigError::at(src, action_url_offset(src, kind, index), &error));
        }
        crate::modering::validate_buttons(&c.ui.mode_buttons).map_err(ConfigError)?;
        c.validate_dict_prefix().map_err(ConfigError)?;
        let used = c.keys.bindings().into_iter().filter_map(|(_, key, _)| parse_enter_key(key)).collect();
        c.validate_fallbacks(used).map_err(ConfigError)?;
        c.migrate();
        Ok(c)
    }

    /// 前の版の`[chrome]`を`[browser]`に移す. 開くブラウザーは既定のブラウザーのまま(ユーザーの指示)
    fn migrate(&mut self) {
        // `Share…`は消した(K68). 前の版の設定ファイルの`share`は読み飛ばす
        for l in [&mut self.menu.app, &mut self.menu.file, &mut self.menu.folder] {
            l.retain(|i| i != "share");
        }
        // WSLのオンオフはキーワードが空かどうか, 除く名前はWindowsと1つにした(K44)
        if !std::mem::replace(&mut self.wsl.enabled, true) {
            self.prefix.wsl.clear();
        }
        for n in std::mem::take(&mut self.wsl.exclude) {
            if !self.files.exclude.iter().any(|x| x.eq_ignore_ascii_case(&n)) {
                self.files.exclude.push(n);
            }
        }
        // 前の版の`[tools] vscode`, `wezterm`を「〜で開く」の一覧に移す
        for (old, kind) in [(std::mem::take(&mut self.tools.vscode), crate::openwith::ToolKind::VsCode), (std::mem::take(&mut self.tools.wezterm), crate::openwith::ToolKind::WezTerm)] {
            if old.trim().is_empty() {
                continue;
            }
            match self.open_with.iter_mut().find(|o| crate::openwith::ToolKind::of(o) == kind) {
                Some(o) if o.exe.is_empty() => o.exe = old,
                Some(_) => {}
                None => self.open_with.push(OpenWith { name: if kind == crate::openwith::ToolKind::VsCode { "VS Code" } else { "WezTerm" }.into(), exe: old, args: String::new() }),
            }
        }
        let Some(old) = self.chrome.take() else { return };
        let b = &mut self.browser;
        if b.chrome_exe.is_empty() {
            b.chrome_exe = old.exe;
        }
        if b.chrome_user_data.is_empty() {
            b.chrome_user_data = old.user_data;
        }
        if b.chrome_profile == "Default" {
            b.chrome_profile = old.profile;
        }
    }

    /// 接頭辞とその種類. 長いものから試す
    pub fn prefixes(&self) -> Vec<(String, crate::router::Mode)> {
        let mut v: Vec<_> = crate::help::KEYWORDS.iter()
            .filter(|entry| self.mode_enabled(entry.mode))
            .map(|entry| ((entry.prefix)(&self.prefix), entry.mode))
            .filter(|(p, _)| !p.is_empty())
            .map(|(p, mode)| (p.to_string(), mode))
            .collect();
        v.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
        v
    }

    pub fn mode_enabled(&self, mode: crate::router::Mode) -> bool {
        mode.extension_name().is_none_or(|name| !self.extensions.off.iter().any(|off| off == name))
    }
}

/// 初めて起動したときに作る設定ファイル(初期値を書き出したもの)
pub fn template() -> String {
    to_toml(&Config::default())
}

/// 文字列をTOMLの文字列にする. Windowsのパスの`\`をそのまま書けるよう, なるべく'...'にする
fn q(s: &str) -> String {
    if !s.contains('\'') && !s.chars().any(char::is_control) {
        format!("'{s}'")
    } else {
        toml::Value::String(s.to_string()).to_string()
    }
}

fn list(v: &[String]) -> String {
    let items: Vec<String> = v.iter().map(|s| q(s)).collect();
    let one = format!("[{}]", items.join(", "));
    if one.len() <= 100 {
        return one;
    }
    let mut o = String::from("[\n");
    for it in items {
        o.push_str(&format!("  {it},\n"));
    }
    o.push(']');
    o
}

fn key(k: &str) -> String {
    if !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        k.to_string()
    } else {
        q(k)
    }
}

/// 設定を設定ファイルの文にする(設定画面の保存. K16). 説明の行は毎回付け直す(Q7. 手で書いた`#`の行は残らない).
/// v0.2系が書いた設定か. v1は設定を保存すると必ず`[extensions]`を書き, v0.2系はその節を読めない.
/// そのため, この節がなければv0.2系の設定と見なす(v1が書き換える前に`config.toml.bak-v0`へ控えを取るため).
pub fn is_v0_config(src: &str) -> bool {
    let src = src.trim_start_matches('\u{feff}');
    match src.parse::<toml::Table>() {
        Ok(table) => !table.contains_key("extensions"),
        // 書き間違いで読めないときは, 行の頭の`[extensions]`だけを見る
        Err(_) => !src.lines().any(|l| l.trim_start().starts_with("[extensions]")),
    }
}

pub fn to_toml(c: &Config) -> String {
    let mut o = String::new();
    let mut line = |s: &str| {
        o.push_str(s);
        o.push('\n');
    };
    line("# Hikidashi settings. Change them from Settings in the tray menu, or edit this file.");
    line("# Save this file and Hikidashi reloads it right away. Lines starting with # are comments.");
    line("# Saving from the Settings window rewrites this file, so your own comments are not kept.");
    line("");
    if c.fallback.is_empty() {
        line("fallback = []");
        line("");
    }
    if c.open_with.is_empty() {
        // 一覧を全部消したとき(書かないと初めの一覧に戻るため)
        line("open_with = []");
        line("");
    }
    line("# Keywords to search only one kind. Type the letter and a space, e.g. \"f report\". Leave one empty to turn it off.");
    line("# Box is searched only with its keyword, e.g. \"bx report\" (it has too many files to mix in).");
    line("# wsl searches the home folder in WSL. chatgpt opens the window for a long question right away.");
    line("# clipboard shows the clipboard history.");
    line("# calc is the only place where calculations are shown, e.g. \"= 0x1F\", \"= 10dBm\", \"= (12+3)*4\".");
    line("[prefix]");
    let p = &c.prefix;
    for (k, v) in [("app", &p.app), ("file", &p.file), ("bookmark", &p.bookmark), ("kill", &p.kill), ("wsl", &p.wsl), ("box", &p.boxdrive), ("google", &p.google), ("chatgpt", &p.chatgpt), ("clipboard", &p.clipboard), ("calc", &p.calc), ("snapshot", &p.snapshot), ("calendar", &p.calendar), ("dict", &p.dict)] {
        line(&format!("{k} = {}", q(v)));
    }
    line("");
    line("# Extra names for apps. Type the left side to find the app on the right.");
    line("[alias]");
    if c.alias.is_empty() {
        line("# ppt = \"PowerPoint\"");
    }
    for (k, v) in &c.alias {
        line(&format!("{} = {}", key(k), q(v)));
    }
    line("");
    if !c.alias_group.is_empty() {
        line("[alias_group]");
        for (k, v) in &c.alias_group {
            line(&format!("{} = {}", key(k), q(v)));
        }
        line("");
    }
    line("# Your own commands. \"url\" opens a web page ({q} is what you type after the name.");
    line("# With {q} it waits until you type something; use {q?} if it can be left empty).");
    line("# \"run\" runs a command. \"file\" and \"folder\" open that file or folder.");
    if c.command.is_empty() {
        line("# [[command]]");
        line("# name = \"jira\"");
        line("# url = \"https://jira.example.com/browse/{q}\"");
        line("#");
        line("# [[command]]");
        line("# name = \"dot\"");
        line("# run = 'code \"C:\\Users\\me\\project\\work\\dotfile\"'");
    }
    for cmd in &c.command {
        line("[[command]]");
        line(&format!("name = {}", q(&cmd.name)));
        if let Some(u) = &cmd.url {
            line(&format!("url = {}", q(u)));
        }
        if let Some(r) = &cmd.run {
            line(&format!("run = {}", q(r)));
        }
        if let Some(f) = &cmd.file {
            line(&format!("file = {}", q(f)));
        }
        if let Some(f) = &cmd.folder {
            line(&format!("folder = {}", q(f)));
        }
        if !cmd.group.is_empty() {
            line(&format!("group = {}", q(&cmd.group)));
        }
        line("");
    }
    if c.command.is_empty() {
        line("");
    }
    line("[apps]");
    line("# Folders whose .exe files are listed as apps (portable apps, tools).");
    line(&format!("extra_dirs = {}", list(&c.apps.extra_dirs)));
    line("");
    line("[files]");
    line("# Folders to search.");
    line(&format!("roots = {}", list(&c.files.roots)));
    line("# Folders to skip, by place.");
    line(&format!("skip_dirs = {}", list(&c.files.skip_dirs)));
    line("# Names to skip (folders and files), wherever they are, also in WSL. * matches anything, e.g. \"*.tmp\".");
    line(&format!("exclude = {}", list(&c.files.exclude)));
    line("# Box is read from the data of Box Drive (sync.db), not by scanning the folder.");
    line("# box_dir: the Box folder. Leave empty to find it automatically.");
    line(&format!("box_dir = {}", q(&c.files.box_dir)));
    line("# box_db: sync.db of Box Drive. Leave empty to find it automatically.");
    line(&format!("box_db = {}", q(&c.files.box_db)));
    line("");
    line("# WSL is read when you type its keyword (\"w \"), and again if the list is older than 5 minutes.");
    line("[wsl]");
    line("# Leave empty for the default distro.");
    line(&format!("distro = {}", q(&c.wsl.distro)));
    line("");
    line("[browser]");
    line("# \"default\" uses the default browser of Windows. \"chrome\" or \"edge\" always uses that browser.");
    line(&format!("browser = {}", q(&c.browser.browser)));
    line("# \"window\" opens pages in a new window, \"tab\" in a new tab.");
    line(&format!("open_in = {}", q(&c.browser.open_in)));
    line("# Bookmarks are read from both profiles. Leave exe and user_data empty to find them automatically.");
    line(&format!("chrome_profile = {}", q(&c.browser.chrome_profile)));
    line(&format!("chrome_exe = {}", q(&c.browser.chrome_exe)));
    line(&format!("chrome_user_data = {}", q(&c.browser.chrome_user_data)));
    line(&format!("edge_profile = {}", q(&c.browser.edge_profile)));
    line(&format!("edge_exe = {}", q(&c.browser.edge_exe)));
    line("");
    line("[chatgpt]");
    line("# \"url\" opens ChatGPT and pastes the question with Chrome or Edge. Otherwise it uses the question URL.");
    line("# \"clipboard\" copies the question and opens ChatGPT.");
    line(&format!("mode = {}", q(&c.chatgpt.mode)));
    line(&format!("url = {}", q(&c.chatgpt.url)));
    line(&format!("home = {}", q(&c.chatgpt.home)));
    line("# auto_send: after pasting the question into ChatGPT and checking it is there, press Enter to send it.");
    line(&format!("auto_send = {}", c.chatgpt.auto_send));
    line("# Long questions (Shift+Enter): hide Markdown marks such as ** and # except on the line you are editing. false shows them faintly.");
    line(&format!("hide_marks = {}", c.chatgpt.hide_marks));
    line("");
    line("[google]");
    line(&format!("url = {}", q(&c.google.url)));
    line("");
    if c.fallback != default_fallbacks() {
        for fallback in &c.fallback {
            line("[[fallback]]");
            for (name, value) in [("builtin", &fallback.builtin), ("name", &fallback.name), ("url", &fallback.url), ("key", &fallback.key)] {
                if let Some(value) = value {
                    line(&format!("{name} = {}", q(value)));
                }
            }
            line("");
        }
    }
    line("# What Enter does with Ctrl, Shift or Alt. Write it like \"Ctrl+Alt+Enter\". Leave empty to turn it off.");
    line("# chatgpt: ask ChatGPT even when something matches. google: search Google.");
    line("# write: start a long question (new line). admin: run as administrator. terminal: open the folder in a terminal.");
    line("[keys]");
    let k = &c.keys;
    for (name, v) in [("chatgpt", &k.chatgpt), ("google", &k.google), ("write", &k.write), ("admin", &k.admin), ("terminal", &k.terminal)] {
        line(&format!("{name} = {}", q(v)));
    }
    line("");
    line("[tools]");
    line("# Terminal for Alt+Enter: a name from [[open_with]]. Leave empty to use WezTerm, then Windows Terminal.");
    line(&format!("terminal = {}", q(&c.tools.terminal)));
    line("");
    line("# \"Open in ...\" in the actions menu (the right arrow key). Only apps that are installed are shown.");
    line("# exe: leave empty to find VS Code, WezTerm or Windows Terminal automatically.");
    line("# args: {path} is the file or folder, {dir} is the folder. Leave empty for the usual way.");
    for ow in &c.open_with {
        line("[[open_with]]");
        line(&format!("name = {}", q(&ow.name)));
        line(&format!("exe = {}", q(&ow.exe)));
        line(&format!("args = {}", q(&ow.args)));
    }
    line("");
    line("[open]");
    line("# App from [[open_with]] used when pressing Enter on a folder. Leave empty for Explorer.");
    line(&format!("folder = {}", q(&c.open.folder)));
    line("[open.ext]");
    line("# Apps from [[open_with]] used when pressing Enter on files. Use lowercase extensions without a dot.");
    for (ext, app) in &c.open.ext {
        line(&format!("{} = {}", key(ext), q(app)));
    }
    line("");
    line("[actions]");
    line("# Built-in actions to show. Add 'wsl_here' to enable Open WSL here on folders.");
    line(&format!("builtin = {}", list(&c.actions.builtin)));
    line("");
    for kind in RowKind::ALL {
        for action in &c.kind.get(kind).actions {
            line(&format!("[[kind.{}.actions]]", kind.as_str()));
            line(&format!("title = {}", q(&action.title)));
            line(&format!("url = {}", q(&action.url)));
            line("");
        }
    }
    line("# What the actions menu (the right arrow key) shows for apps, files and folders. Items: copy_file (copy the file itself), new_window (apps), open_with (\"Open in ...\"),");
    line("# reveal (open the folder it is in), copy_path, copy_wsl_path (only when WSL is installed), admin, explorer (folders),");
    line("# choose_app (\"Open with...\" list of apps), mail (attach to a new Outlook mail). These two are for files only.");
    line("[menu]");
    line(&format!("app = {}", list(&c.menu.app)));
    line(&format!("file = {}", list(&c.menu.file)));
    line(&format!("folder = {}", list(&c.menu.folder)));
    line("");
    line("# Language of the Settings window and the tray menu: \"auto\" (the language of Windows), \"ja\" or \"en\".");
    line("[ui]");
    line(&format!("language = {}", q(&c.ui.language)));
    line("# Colors of the launcher window: \"auto\" (follows the app mode of Windows), \"light\" or \"dark\".");
    line(&format!("theme = {}", q(&c.ui.theme)));
    line("# Modes shown as buttons when you click the mode label, from the top (up to 5). Names are the ones in [prefix].");
    line(&format!("mode_buttons = {}", list(&c.ui.mode_buttons)));
    line("");
    line("# recent: show recently opened items when the box is empty. clipboard_history: remember what you copy (type \"cb \" to see it).");
    line("[search]");
    line(&format!("recent = {}", c.search.recent));
    line(&format!("clipboard_history = {}", c.search.clipboard_history));
    line("");
    if c.debug.search_log || c.debug.ai_watch {
        if c.debug.search_log {
            line("# Write search inputs, results and opened actions menus to hikidashi.log.");
        }
        line("[debug]");
        if c.debug.search_log {
            line("search_log = true");
        }
        if c.debug.ai_watch {
            line("ai_watch = true");
        }
        line("");
    }
    line("# selection: open Hikidashi with the text selected in the app in front. Leave empty to turn it off.");
    line("[hotkeys]");
    line(&format!("selection = {}", q(&c.hotkeys.selection)));
    line("");
    line("# off: extensions that are turned off (file names without .js).");
    line("[extensions]");
    let off = c.extensions.off.iter().map(|name| q(name)).collect::<Vec<_>>();
    line(&format!("off = [{}]", off.join(", ")));
    line("");
    line("# Settings for extensions. masked_write: the 8 command bits of Masked Write in MIPI RFFE (not public, so not built in).");
    if !c.ext.contains_key("mipi") {
        line("# [ext.mipi]");
        line("# masked_write = \"xxxxxxxx\"");
    }
    for (name, opts) in &c.ext {
        line(&format!("[ext.{}]", q(name)));
        for (k, v) in opts {
            line(&format!("{} = {}", q(k), q(v)));
        }
    }
    o
}

/// 名前に使えない文字(空白)があるか
fn has_space(s: &str) -> bool {
    s.chars().any(char::is_whitespace)
}

impl Config {
    fn validate_dict_prefix(&self) -> Result<(), String> {
        let dict = &self.prefix.dict;
        if has_space(dict) {
            return Err("Keyword for Dictionary cannot contain spaces.".into());
        }
        if !dict.is_empty() && self.dict_prefix_overlaps() {
            return Err(format!("Keyword \"{dict}\" is used twice."));
        }
        Ok(())
    }

    fn dict_prefix_overlaps(&self) -> bool {
        crate::help::KEYWORDS.iter().any(|entry| {
            entry.mode != crate::router::Mode::Dict && (entry.prefix)(&self.prefix).eq_ignore_ascii_case(&self.prefix.dict)
        })
    }

    /// 設定画面で保存する前の確かめ. 問題があれば画面に出す文(英語)
    pub fn validate(&self) -> Result<(), String> {
        validate_open_extensions(&self.open.ext)?;
        if let Some((_, _, error)) = self.kind.invalid_url() {
            return Err(error);
        }
        let p = &self.prefix;
        let prefixes = [("Apps", &p.app), ("Files", &p.file), ("Bookmarks", &p.bookmark), ("Kill", &p.kill), ("WSL", &p.wsl), ("Box", &p.boxdrive), ("Google", &p.google), ("ChatGPT", &p.chatgpt), ("Clipboard", &p.clipboard), ("Calc", &p.calc)];
        for (i, (label, v)) in prefixes.iter().enumerate() {
            if has_space(v) {
                return Err(format!("Keyword for {label} cannot contain spaces."));
            }
            if !v.is_empty() && prefixes[..i].iter().any(|(_, w)| w.eq_ignore_ascii_case(v)) {
                return Err(format!("Keyword \"{v}\" is used twice."));
            }
        }
        self.validate_dict_prefix()?;
        for (k, v) in &self.alias {
            if k.trim().is_empty() || has_space(k) {
                return Err(format!("Alias \"{k}\" cannot be empty or contain spaces."));
            }
            if v.trim().is_empty() {
                return Err(format!("Alias \"{k}\" needs an app name."));
            }
        }
        for (i, c) in self.command.iter().enumerate() {
            if c.name.trim().is_empty() || has_space(&c.name) {
                return Err(format!("Command name \"{}\" cannot be empty or contain spaces.", c.name));
            }
            if self.command[..i].iter().any(|d| d.name.eq_ignore_ascii_case(&c.name)) {
                return Err(format!("Command \"{}\" is listed twice.", c.name));
            }
            let filled = [&c.url, &c.run, &c.file, &c.folder].iter().filter(|v| v.as_deref().is_some_and(|s| !s.trim().is_empty())).count();
            if filled != 1 {
                return Err(format!("Command \"{}\" needs one of url, run, file or folder.", c.name));
            }
        }
        for (kind, list) in [("app", &self.menu.app), ("file", &self.menu.file), ("folder", &self.menu.folder)] {
            if let Some(bad) = list.iter().find(|i| !MENU_ITEMS.contains(&i.as_str())) {
                return Err(format!("Unknown actions menu item \"{bad}\" for {kind}."));
            }
        }
        let sel = self.hotkeys.selection.trim();
        if !sel.is_empty() && !crate::hotkey::Hotkey::parse(sel).is_some_and(|h| h.is_usable()) {
            return Err("Selection hotkey must look like \"Ctrl+Alt+Space\" (with Ctrl, Alt, Shift or Win).".into());
        }
        if !["auto", "ja", "en"].contains(&self.ui.language.as_str()) {
            return Err("Language must be auto, ja or en.".into());
        }
        if !["auto", "light", "dark"].contains(&self.ui.theme.as_str()) {
            return Err("Theme must be auto, light or dark.".into());
        }
        crate::modering::validate_buttons(&self.ui.mode_buttons)?;
        if !["default", "chrome", "edge"].contains(&self.browser.browser.as_str()) {
            return Err("Browser must be default, chrome or edge.".into());
        }
        if !["window", "tab"].contains(&self.browser.open_in.as_str()) {
            return Err("Open pages in must be window or tab.".into());
        }
        if self.chatgpt.mode != "url" && self.chatgpt.mode != "clipboard" {
            return Err("ChatGPT mode must be url or clipboard.".into());
        }
        for (i, o) in self.open_with.iter().enumerate() {
            if o.name.trim().is_empty() {
                return Err("Each \"Open with\" app needs a name.".into());
            }
            if self.open_with[..i].iter().any(|p| p.name.eq_ignore_ascii_case(&o.name)) {
                return Err(format!("\"Open with\" app \"{}\" is listed twice.", o.name));
            }
        }
        let term = self.tools.terminal.trim();
        if !term.is_empty() && !self.open_with.iter().any(|o| o.name.eq_ignore_ascii_case(term)) {
            return Err(format!("Terminal \"{term}\" is not in the \"Open with\" list."));
        }
        let mut used = Vec::new();
        for (label, key, _) in self.keys.bindings() {
            validate_enter_key(label, key, &mut used)?;
        }
        self.validate_fallbacks(used)
    }

    fn validate_fallbacks(&self, mut used: Vec<u8>) -> Result<(), String> {
        for (i, fallback) in self.fallback.iter().enumerate() {
            let earlier = &self.fallback[..i];
            if let Some(builtin) = fallback.builtin.as_deref() {
                if !matches!(builtin, "chatgpt" | "google") {
                    return Err(format!("Fallback \"{builtin}\" is not built in (use chatgpt or google)."));
                }
                if earlier.iter().any(|f| f.builtin.as_deref() == Some(builtin)) {
                    return Err(format!("Fallback \"{builtin}\" is listed twice."));
                }
                if fallback.name.is_some() || fallback.url.is_some() || fallback.key.is_some() {
                    return Err(format!("Fallback \"{builtin}\" cannot have name, url or key."));
                }
                continue;
            }
            let name = fallback.name.as_deref().unwrap_or_default().trim();
            if name.is_empty() {
                return Err("A fallback needs a name.".into());
            }
            let url = fallback.url.as_deref().unwrap_or_default();
            validate_fallback_url(name, url)?;
            if earlier.iter().filter_map(|f| f.name.as_deref()).any(|n| n.trim().eq_ignore_ascii_case(name)) {
                return Err(format!("Fallback \"{name}\" is listed twice."));
            }
            if let Some(key) = &fallback.key {
                validate_enter_key(name, key, &mut used)?;
            }
        }
        Ok(())
    }

    /// 自分で足した差し込みのうち, キーの組が一致するもの
    pub fn fallback_for_key(&self, mods: u8) -> Option<&Fallback> {
        self.fallback.iter().find(|f| f.key.as_deref().and_then(parse_enter_key) == Some(mods))
    }
}

fn validate_fallback_url(name: &str, url: &str) -> Result<(), String> {
    if (url.starts_with("http://") || url.starts_with("https://")) && url.contains("{q}") {
        Ok(())
    } else {
        Err(format!("Fallback \"{name}\" needs a URL with {{q}}."))
    }
}

fn validate_enter_key(label: &str, key: &str, used: &mut Vec<u8>) -> Result<(), String> {
    if key.trim().is_empty() {
        return Ok(());
    }
    let Some(mods) = parse_enter_key(key) else {
        return Err(format!("Key for {label} must look like \"Ctrl+Enter\" (Ctrl, Shift, Alt and Enter)."));
    };
    if used.contains(&mods) {
        return Err(format!("Key {} is used twice.", format_enter_key(mods)));
    }
    used.push(mods);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIKI_FALLBACK_URL: &str = "https://wiki.example.com/search?q={q}";

    #[test]
    fn fallback_settings_cells_use_the_shared_urls_and_keys() {
        let cfg = Config::parse(r#"
            [google]
            url = 'https://example.com/google?q={q}'
            [keys]
            google = ''
            [[fallback]]
            builtin = 'chatgpt'
            [[fallback]]
            name = ' Wiki '
            url = 'https://wiki.example.com/search?q={q}'
            [[fallback]]
            builtin = 'google'
        "#).unwrap();
        let cells: Vec<_> = cfg.fallback.iter().map(|row| cfg.fallback_fields(row).cells()).collect();
        assert_eq!(cells, [
            ["ChatGPT", "(built in)", "Ctrl+Enter"],
            ["Wiki", WIKI_FALLBACK_URL, "None"],
            ["Google", "https://example.com/google?q={q}", "None"],
        ]);
        let defaults = Config::parse("").unwrap();
        let cells: Vec<_> = defaults.fallback.iter().map(|row| defaults.fallback_fields(row).cells()).collect();
        assert_eq!(cells, [
            ["ChatGPT", "(built in)", "Ctrl+Enter"],
            ["Google", defaults.google.url.as_str(), "Ctrl+Alt+Enter"],
        ]);
    }

    #[test]
    fn fallback_settings_move_remove_and_restore_round_trip() {
        let mut cfg = Config::default();
        assert!(cfg.remove_fallback(1));
        assert!(cfg.remove_fallback(0));
        assert!(!cfg.remove_fallback(0));
        assert!(Config::parse(&to_toml(&cfg)).unwrap().fallback.is_empty());
        assert_eq!(cfg.set_fallback(None, " Wiki ", WIKI_FALLBACK_URL, "").unwrap(), 0);
        assert_eq!(cfg.set_fallback(None, " Google ", "", "").unwrap(), 1);
        assert_eq!(cfg.set_fallback(None, "ChatGPT", "", "").unwrap(), 2);
        assert_eq!(cfg.move_fallback(2, 1), None);
        assert_eq!(cfg.move_fallback(0, -1), None);
        assert_eq!(cfg.move_fallback(1, -1), Some(0));
        assert_eq!(cfg.move_fallback(1, 1), Some(2));
        let reread = Config::parse(&to_toml(&cfg)).unwrap();
        assert_eq!(reread.fallback, cfg.fallback);
        let cells: Vec<_> = reread.fallback.iter().map(|row| reread.fallback_fields(row).cells()).collect();
        assert_eq!(cells, [
            ["Google", reread.google.url.as_str(), "Ctrl+Alt+Enter"],
            ["ChatGPT", "(built in)", "Ctrl+Enter"],
            ["Wiki", WIKI_FALLBACK_URL, "None"],
        ]);
    }

    #[test]
    fn fallback_settings_edits_update_shared_values_only_after_validation() {
        let mut cfg = Config::default();
        let before = cfg.clone();
        assert_eq!(cfg.set_fallback(None, "Wiki", WIKI_FALLBACK_URL, "Ctrl+Enter").unwrap_err(), "Key Ctrl+Enter is used twice.");
        assert_eq!(cfg.set_fallback(None, "chatgpt", "", "").unwrap_err(), "Fallback \"chatgpt\" is listed twice.");
        assert_eq!(cfg.set_fallback(Some(1), "Google", "https://example.com/", "").unwrap_err(), "Fallback \"Google\" needs a URL with {q}.");
        assert_eq!(cfg, before);

        cfg.set_fallback(Some(0), "Different name", "", "").unwrap();
        cfg.set_fallback(Some(1), "Different name", "https://example.com/google?q={q}", "Ctrl+Enter").unwrap();
        cfg.set_fallback(None, "Wiki", WIKI_FALLBACK_URL, "Alt+Shift+Enter").unwrap();
        assert_eq!(cfg.keys.chatgpt, "");
        assert_eq!(cfg.keys.google, "Ctrl+Enter");
        assert_eq!(cfg.google.url, "https://example.com/google?q={q}");
        assert_eq!(cfg.fallback[..2], before.fallback);
        assert_eq!(cfg.fallback[2].key.as_deref(), Some("Alt+Shift+Enter"));
        assert_eq!(Config::parse(&to_toml(&cfg)).unwrap(), cfg);

        // 手で設定した同梱と同じ名前のURLは, 編集しても同梱に変えない
        cfg.set_fallback(Some(2), "Google", WIKI_FALLBACK_URL, "").unwrap();
        assert_eq!(cfg.fallback[2].builtin, None);
        assert_eq!(cfg.fallback[2].name.as_deref(), Some("Google"));
    }

    #[test]
    fn fallback_settings_round_trip_in_order() {
        let defaults = Config::parse("").unwrap();
        assert_eq!(defaults.fallback, default_fallbacks());
        let explicit_defaults = Config::parse("[[fallback]]\nbuiltin = 'chatgpt'\n[[fallback]]\nbuiltin = 'google'").unwrap();
        assert_eq!(explicit_defaults, defaults);
        assert!(!to_toml(&explicit_defaults).contains("[[fallback]]"));

        let cfg = Config::parse(r#"
            [[fallback]]
            name = "Wiki"
            url = "https://wiki.example.com/search?q={q}"
            key = "Ctrl+Alt+Shift+Enter"

            [[fallback]]
            builtin = "google"
        "#).unwrap();
        let saved = to_toml(&cfg);
        assert_eq!(saved.matches("[[fallback]]").count(), 2);
        assert_eq!(Config::parse(&saved).unwrap(), cfg);
        assert_eq!(cfg.fallback[0].name.as_deref(), Some("Wiki"));
        assert_eq!(cfg.fallback[1].builtin.as_deref(), Some("google"));
        assert_eq!(cfg.fallback_for_key(KEY_CTRL | KEY_ALT | KEY_SHIFT), cfg.fallback.first());
        assert_eq!(cfg.fallback_for_key(KEY_CTRL), None);
        assert_eq!(cfg.fallback_for_key(0), None);

        let empty = Config::parse("fallback = []").unwrap();
        assert!(empty.fallback.is_empty());
        assert_eq!(Config::parse(&to_toml(&empty)).unwrap(), empty);
    }

    #[test]
    fn invalid_fallback_settings_are_rejected_on_load_and_save() {
        let wiki = "[[fallback]]\nname = 'Wiki'\nurl = 'https://wiki.example.com/search?q={q}'\n";
        let other = "[[fallback]]\nname = 'Other'\nurl = 'http://example.com/search?q={q}'\n";
        let cases = [
            ("[[fallback]]\nbuiltin = 'other'".into(), "Fallback \"other\" is not built in (use chatgpt or google)."),
            ("[[fallback]]\nbuiltin = 'google'\n[[fallback]]\nbuiltin = 'google'".into(), "Fallback \"google\" is listed twice."),
            ("[[fallback]]\nbuiltin = 'chatgpt'\nname = ''".into(), "Fallback \"chatgpt\" cannot have name, url or key."),
            ("[[fallback]]\nbuiltin = 'chatgpt'\nurl = ''".into(), "Fallback \"chatgpt\" cannot have name, url or key."),
            ("[[fallback]]\nbuiltin = 'chatgpt'\nkey = ''".into(), "Fallback \"chatgpt\" cannot have name, url or key."),
            ("[[fallback]]".into(), "A fallback needs a name."),
            ("[[fallback]]\nname = ' '".into(), "A fallback needs a name."),
            ("[[fallback]]\nname = 'Wiki'".into(), "Fallback \"Wiki\" needs a URL with {q}."),
            ("[[fallback]]\nname = 'Wiki'\nurl = 'ftp://example.com/?q={q}'".into(), "Fallback \"Wiki\" needs a URL with {q}."),
            ("[[fallback]]\nname = 'Wiki'\nurl = 'https://example.com/'".into(), "Fallback \"Wiki\" needs a URL with {q}."),
            (format!("{wiki}{wiki}"), "Fallback \"Wiki\" is listed twice."),
            (format!("{wiki}key = 'Alt+W'"), "Key for Wiki must look like \"Ctrl+Enter\" (Ctrl, Shift, Alt and Enter)."),
            (format!("{wiki}key = 'control+Enter'"), "Key Ctrl+Enter is used twice."),
            (format!("{wiki}key = 'Ctrl+Alt+Shift+Enter'\n{other}key = 'shift+alt+ctrl+enter'"), "Key Ctrl+Shift+Alt+Enter is used twice."),
        ];
        for (src, error) in cases {
            let cfg: Config = toml::from_str(&src).unwrap();
            assert_eq!(cfg.validate().unwrap_err(), error);
            assert_eq!(Config::parse(&src).unwrap_err().0, error);
        }
    }

    #[test]
    fn template_parses() {
        let c = Config::parse(&template()).unwrap();
        assert_eq!(c, Config::default());
        assert_eq!(c.prefix.file, "f");
        assert!(c.files.exclude.contains(&"AppData".to_string()));
        assert_eq!(c.files.exclude.iter().filter(|n| n.to_ascii_lowercase().starts_with("ntuser.dat")).collect::<Vec<_>>(), ["NTUSER.DAT*"]);
        // 普通の言葉の名前は初期値に入れない(K32)
        for w in ["target", "obj"] {
            assert!(!c.files.exclude.iter().any(|n| n == w));
        }
    }

    #[test]
    fn old_wsl_settings_are_merged() {
        // WSLのオンオフと除く名前は, キーワードと`[files] exclude`に移す(K44)
        let c = Config::parse("[files]\nexclude = ['.git']\n[wsl]\nenabled = false\nexclude = ['.GIT', 'old*']\n").unwrap();
        assert_eq!(c.prefix.wsl, "");
        assert_eq!(c.files.exclude, vec![".git", "old*"]);
        assert!(!c.prefixes().iter().any(|(_, m)| *m == crate::router::Mode::Wsl));
        assert_eq!(Config::parse(&to_toml(&c)).unwrap(), c);
    }

    #[test]
    fn search_log_is_opt_in_and_round_trips() {
        for src in ["", "[debug]\n", "[debug]\nsearch_log = false\n", &template()] {
            assert!(!Config::parse(src).unwrap().debug.search_log);
        }
        let c = Config::parse("[debug]\nsearch_log = true\n").unwrap();
        assert!(c.debug.search_log);
        assert_eq!(Config::parse(&to_toml(&c)).unwrap(), c);
    }

    #[test]
    fn ai_watch_is_opt_in_and_round_trips() {
        for src in ["", "[debug]\n", "[debug]\nai_watch = false\n", &template()] {
            assert!(!Config::parse(src).unwrap().debug.ai_watch);
        }
        for src in ["[debug]\nai_watch = true\n", "[debug]\nai_watch = true\nsearch_log = true\n"] {
            let c = Config::parse(src).unwrap();
            assert!(c.debug.ai_watch);
            assert_eq!(Config::parse(&to_toml(&c)).unwrap(), c);
        }
    }

    #[test]
    fn disabled_extensions_default_to_empty_and_round_trip_with_extension_options() {
        assert!(Config::parse("[extensions]\n").unwrap().extensions.off.is_empty());
        let config = Config::parse(r#"
[extensions]
off = ["mipi", "my extension"]
[ext.mipi]
masked_write = "01010101"
"#).unwrap();
        assert_eq!(config.extensions.off, ["mipi", "my extension"]);
        assert_eq!(config.ext["mipi"]["masked_write"], "01010101");
        assert_eq!(Config::parse(&to_toml(&config)).unwrap(), config);
    }

    #[test]
    fn to_toml_round_trips() {
        let mut c = Config::default();
        c.alias.insert("ppt".into(), "PowerPoint".into());
        c.alias.insert("ワード".into(), "Word".into());
        c.command.push(Command { name: "jira".into(), url: Some("https://x/{q}".into()), ..Default::default() });
        c.command.push(Command { name: "dot".into(), run: Some(r#"code "C:\Users\me\dot""#.into()), ..Default::default() });
        c.command.push(Command { name: "mitsumori".into(), file: Some(r"C:\Users\me\見積.xlsx".into()), ..Default::default() });
        c.command.push(Command { name: "anken".into(), folder: Some(r"D:\案件".into()), ..Default::default() });
        c.files.roots.push(r"D:\work".into());
        c.files.skip_dirs.push(r"%USERPROFILE%\Documents\old".into());
        c.files.exclude = vec!["it's".into()];
        c.files.box_dir = r"D:\Box".into();
        c.files.box_db = r"%LOCALAPPDATA%\Box\Box\data\sync.db".into();
        c.prefix.wsl = String::new();
        c.chatgpt.mode = "clipboard".into();
        c.chatgpt.auto_send = false;
        c.browser.browser = "edge".into();
        c.browser.open_in = "tab".into();
        c.browser.edge_profile = "Profile 1".into();
        c.ext.entry("mipi".into()).or_default().insert("masked_write".into(), "0101".into());
        let text = to_toml(&c);
        assert_eq!(Config::parse(&text).unwrap(), c, "{text}");
        assert!(text.contains(r"roots = ['%USERPROFILE%', 'D:\work']"), "{text}");
    }

    #[test]
    fn extension_options_keep_unedited_keys_and_other_extensions() {
        let mut c = Config::parse(r#"
            [ext."issue-tracker"]
            project = "old project"
            custom = "keep me"
            [ext.other]
            project = "other project"
        "#).unwrap();
        c.set_extension_setting(&mut BTreeMap::new(), "issue-tracker", "project", ExtensionSetting::Option("new project"));
        let saved = Config::parse(&to_toml(&c)).unwrap();
        assert_eq!(saved.ext["issue-tracker"]["project"], "new project");
        assert_eq!(saved.ext["issue-tracker"]["custom"], "keep me");
        assert_eq!(saved.ext["other"]["project"], "other project");
    }

    #[test]
    fn extension_secrets_are_saved_outside_toml_and_can_be_cleared() {
        let mut c = Config::parse("[ext.issues]\ntoken = 'old-plaintext-token'\nproject = 'RF'").unwrap();
        let mut secrets = BTreeMap::new();
        c.set_extension_setting(&mut secrets, "issues", "token", ExtensionSetting::Secret("private-token"));
        c.set_extension_setting(&mut secrets, "issues", "backup", ExtensionSetting::Secret("backup-token"));
        let saved = to_toml(&c);
        assert!(!saved.contains("private-token"));
        assert!(!saved.contains("old-plaintext-token"));
        assert!(!saved.contains("backup-token"));
        let saved = Config::parse(&saved).unwrap();
        assert_eq!(saved.ext["issues"]["project"], "RF");
        assert!(!saved.ext["issues"].contains_key("token"));
        assert_eq!(secrets["issues"]["token"], "private-token");

        c.set_extension_setting(&mut secrets, "issues", "token", ExtensionSetting::Secret(""));
        assert!(!secrets["issues"].contains_key("token"));
        assert_eq!(secrets["issues"]["backup"], "backup-token");
    }

    #[test]
    fn legacy_command_title_is_read_and_omitted_on_save() {
        let cfg = Config::parse("[[command]]\nname = 'k91web'\ntitle = 'Search k91'\nurl = 'https://example.com/'\n").unwrap();
        assert_eq!(cfg.command[0].name, "k91web");
        assert_eq!(cfg.command[0].target(), Some((CommandKind::Url, "https://example.com/")));
        let saved = to_toml(&cfg);
        assert!(!saved.contains("title ="));
        assert!(!saved.contains("Search k91"));
        assert!(!template().contains("# title ="));
        assert_eq!(Config::parse(&saved).unwrap(), cfg);
    }

    #[test]
    fn legacy_chatgpt_options_are_read_and_omitted_on_save() {
        let src = "[chatgpt]\nsend_enter = true\nsend_delay_ms = 5000\nimage_wait_ms = 3000\n";
        let c = Config::parse(src).unwrap();
        assert_eq!(c.chatgpt, ChatGpt::default());
        let saved = to_toml(&c);
        for key in ["send_enter", "send_delay_ms", "image_wait_ms"] {
            assert!(!saved.contains(key));
        }
        assert!(Config::parse("[chatgpt]\nunknown_option = true\n").is_err());
    }

    #[test]
    fn old_chatgpt_config_defaults_to_auto_send() {
        let c = Config::parse("[chatgpt]\nmode = 'url'\nhide_marks = false\n").unwrap();
        assert!(c.chatgpt.auto_send);
        assert!(!c.chatgpt.hide_marks);
    }

    #[test]
    fn open_with_round_trips() {
        let mut c = Config::default();
        c.open_with.push(OpenWith { name: "nvim".into(), exe: r"C:\WezTerm\wezterm-gui.exe".into(), args: "start -- nvim {path}".into() });
        c.tools.terminal = "Windows Terminal".into();
        c.chatgpt.hide_marks = false;
        assert_eq!(Config::parse(&to_toml(&c)).unwrap(), c);
        // 全部消したときは空のまま(初めの一覧に戻らない)
        c.open_with.clear();
        c.tools.terminal.clear();
        assert_eq!(Config::parse(&to_toml(&c)).unwrap().open_with, vec![]);
        assert!(c.validate().is_ok());
        c.tools.terminal = "nope".into();
        assert!(c.validate().is_err());
    }

    #[test]
    fn enter_and_builtin_actions_round_trip() {
        let defaults = Config::default();
        assert!(defaults.open.folder.is_empty());
        assert!(defaults.open.ext.is_empty());
        assert!(defaults.actions.builtin.is_empty());
        let source = "[open]\nfolder = 'Windows Terminal'\n[open.ext]\ns2p = 'Missing app'\n[actions]\nbuiltin = ['wsl_here']\n";
        let c = Config::parse(source).unwrap();
        assert_eq!(c.open.folder, "Windows Terminal");
        assert_eq!(c.open.ext.get("s2p").map(String::as_str), Some("Missing app"));
        assert_eq!(c.actions.builtin, ["wsl_here"]);
        assert!(c.validate().is_ok());
        assert_eq!(Config::parse(&to_toml(&c)).unwrap(), c);
        assert!(Config::parse("[open.ext]\n'.S2P' = 'Missing app'\n").unwrap_err().0.starts_with("config.toml line "));
    }

    #[test]
    fn kind_url_actions_round_trip_and_encode_values() {
        let source = "[[kind.file.actions]]\ntitle = 'Send report'\nurl = 'https://example.com/?p={path}&n={name}&f={folder}'";
        let c = Config::parse(source).unwrap();
        let action = &c.kind.file.actions[0];
        assert_eq!(action.title, "Send report");
        assert_eq!(fill_action_url(RowKind::File, &action.url, r"C:\A & B\猫.s2p").unwrap(),
            "https://example.com/?p=C%3A%5CA%20%26%20B%5C%E7%8C%AB.s2p&n=%E7%8C%AB.s2p&f=C%3A%5CA%20%26%20B");
        assert_eq!(fill_action_url(RowKind::Folder, "https://example.com/{folder}?n={name}", r"C:\reports\").unwrap(),
            "https://example.com/C%3A%5C?n=reports");
        assert_eq!(fill_action_url(RowKind::App, "https://example.com/{name}", r"C:\A\my app.exe").unwrap(), "https://example.com/my%20app.exe");
        assert_eq!(fill_action_url(RowKind::Url, "https://example.com/?q={url}", "https://x/?q=猫&x=1").unwrap(),
            "https://example.com/?q=https%3A%2F%2Fx%2F%3Fq%3D%E7%8C%AB%26x%3D1");
        assert_eq!(fill_action_url(RowKind::Text, "http://example.com/?q={text}", "{url}& ").unwrap(), "http://example.com/?q=%7Burl%7D%26%20");
        assert_eq!(Config::parse(&to_toml(&c)).unwrap(), c);
    }

    #[test]
    fn url_action_editor_validates_before_saving() {
        assert_eq!(UrlAction::from_editor(RowKind::Text, " ", "https://example.com/{text}").unwrap_err(), "Type a name.");
        for (url, message) in [
            ("file:///note.txt", "must start with http"),
            ("https://example.com/{text", "Unmatched brace"),
            ("https://example.com/{url}", "Unknown placeholder"),
        ] {
            let error = UrlAction::from_editor(RowKind::Text, "Search", url).unwrap_err();
            assert!(error.contains(message), "{error}");
        }
        let mut c = Config::parse("[open]\nfolder = 'Notepad'\n[open.ext]\ntxt = 'Notepad'\n[actions]\nbuiltin = ['wsl_here']\n").unwrap();
        let search = UrlAction::from_editor(RowKind::Text, " Search ", " https://example.com/?q={text} ").unwrap();
        assert_eq!(search.title, "Search");
        assert_eq!(search.url, "https://example.com/?q={text}");
        c.kind.get_mut(RowKind::Text).actions.push(search);
        assert_eq!(Config::parse(&to_toml(&c)).unwrap(), c);
    }

    #[test]
    fn invalid_kind_urls_report_the_url_line() {
        for (url, message) in [
            ("https://example.com/{x}", "Unknown placeholder \"{x}\""),
            ("https://example.com/{text}", "Unknown placeholder \"{text}\""),
            ("https://example.com/{url", "Unmatched brace"),
            ("file:///example/{url}", "Action URL must start with http:// or https://"),
        ] {
            let cfg = format!("[kind.folder]\n[[kind.url.actions]]\ntitle = 'First'\nurl = 'https://example.com/{{url}}'\n[[kind.url.actions]]\ntitle = '猫'\nurl = '{url}'\n");
            let error = Config::parse(&cfg).unwrap_err().0;
            assert!(error.starts_with("config.toml line 7: ") && error.contains(message), "{error}");
        }
        assert!(Config::parse("[[kind.unknown.actions]]\ntitle = 'Example'\nurl = 'https://example.com/'").is_err());
    }

    #[test]
    fn old_tools_move_to_open_with() {
        let c = Config::parse("[tools]\nvscode = 'D:\\Code\\Code.exe'\nwezterm = 'D:\\wez\\wezterm-gui.exe'\n").unwrap();
        assert_eq!(c.tools.vscode, "");
        assert_eq!(c.open_with[0].exe, r"D:\Code\Code.exe");
        assert_eq!(c.open_with[1].exe, r"D:\wez\wezterm-gui.exe");
        assert_eq!(c.open_with.len(), 3);
        assert_eq!(Config::parse(&to_toml(&c)).unwrap(), c);
    }

    #[test]
    fn old_chrome_section_moves_to_browser() {
        let c = Config::parse("[chrome]\nexe = 'C:\\c.exe'\nprofile = \"Profile 2\"\n").unwrap();
        assert_eq!(c.chrome, None);
        assert_eq!(c.browser.chrome_exe, r"C:\c.exe");
        assert_eq!(c.browser.chrome_profile, "Profile 2");
        assert_eq!(c.browser.browser, "default");
        assert_eq!(Config::parse(&to_toml(&c)).unwrap(), c);
    }

    #[test]
    fn enter_keys() {
        assert_eq!(parse_enter_key("Ctrl+Alt+Enter"), Some(KEY_CTRL | KEY_ALT));
        assert_eq!(parse_enter_key(" alt + shift + enter "), Some(KEY_ALT | KEY_SHIFT));
        assert_eq!(parse_enter_key("Enter"), None);
        assert_eq!(parse_enter_key("Ctrl+K"), None);
        assert_eq!(format_enter_key(KEY_ALT | KEY_SHIFT | KEY_CTRL), "Ctrl+Shift+Alt+Enter");
        let k = Keys::default();
        assert_eq!(k.action_of(KEY_CTRL), Some(KeyAction::ChatGpt));
        assert_eq!(k.action_of(KEY_CTRL | KEY_ALT), Some(KeyAction::Google));
        assert_eq!(k.action_of(KEY_SHIFT), Some(KeyAction::Write));
        assert_eq!(k.action_of(KEY_ALT | KEY_SHIFT), None);
        assert_eq!(k.label(KeyAction::Google), "Ctrl+Alt+Enter");
        for c in ENTER_KEY_CHOICES.iter().skip(1) {
            assert!(parse_enter_key(c).is_some(), "{c}");
        }
        let mut c = Config::default();
        c.keys.google = "Ctrl+Enter".into();
        assert!(c.validate().unwrap_err().contains("twice"));
        c.keys.google = "Ctrl+G".into();
        assert!(c.validate().is_err());
        c.keys.google = String::new();
        assert!(c.validate().is_ok());
        c.keys.chatgpt = "Alt+Shift+Enter".into();
        c.prefix.google = "gg".into();
        assert_eq!(Config::parse(&to_toml(&c)).unwrap(), c);
    }

    #[test]
    fn validate_catches_mistakes() {
        assert!(Config::default().validate().is_ok());
        let mut c = Config::default();
        c.prefix.kill = "f".into();
        assert!(c.validate().unwrap_err().contains("twice"));
        let mut c = Config::default();
        c.command.push(Command { name: "x".into(), ..Default::default() });
        assert!(c.validate().is_err());
        let mut c = Config::default();
        c.alias.insert("a b".into(), "X".into());
        assert!(c.validate().is_err());
        let mut c = Config::default();
        c.menu.file.push("open_in_notepad".into());
        assert!(c.validate().is_err());
        let mut c = Config::default();
        c.ui.language = "fr".into();
        assert!(c.validate().is_err());
        let mut c = Config::default();
        c.ui.theme = "blue".into();
        assert!(c.validate().is_err());
        let mut c = Config::default();
        c.browser.open_in = "popup".into();
        assert!(c.validate().is_err());
    }

    #[test]
    fn theme_is_written_and_read() {
        // 前の版の設定(themeがない)は自動. 書き出して読み直しても残る(K39)
        assert_eq!(Config::parse("[ui]\nlanguage = \"ja\"\n").unwrap().ui.theme, "auto");
        let mut c = Config::default();
        c.ui.theme = "dark".into();
        assert_eq!(Config::parse(&to_toml(&c)).unwrap().ui.theme, "dark");
    }

    #[test]
    fn mode_buttons_default_to_five_when_omitted() {
        let c = Config::parse("[ui]\ntheme = 'dark'\n").unwrap();
        assert_eq!(c.ui.mode_buttons, ["file", "box", "calc", "chatgpt", "calendar"]);
    }

    #[test]
    fn mode_buttons_round_trip_including_empty() {
        for buttons in ["['file', 'box', 'calc', 'chatgpt', 'calendar']", "['calc', 'kill']", "['dict']", "[]"] {
            let c = Config::parse(&format!("[ui]\nmode_buttons = {buttons}\n")).unwrap();
            let written = to_toml(&c);
            assert!(written.contains(&format!(
                "theme = 'auto'\n# Modes shown as buttons when you click the mode label, from the top (up to 5). Names are the ones in [prefix].\nmode_buttons = {buttons}\n"
            )));
            assert_eq!(Config::parse(&written).unwrap(), c);
            assert_eq!(c.ui.mode_buttons.is_empty(), buttons == "[]");
        }
    }

    #[test]
    fn dictionary_prefix_round_trips_and_can_be_disabled() {
        use crate::modering::{ring_items, RingKind};
        use crate::router::{parse, Mode};

        assert_eq!(parse("dic ", &Config::default().prefixes()), (Mode::Dict, ""));
        for prefix in ["lookup", ""] {
            let cfg = Config::parse(&format!("[prefix]\ndict = '{prefix}'\n[ui]\nmode_buttons = ['dict']")).unwrap();
            let saved = to_toml(&cfg);
            assert!(saved.contains(&format!("dict = '{prefix}'")));
            assert_eq!(Config::parse(&saved).unwrap(), cfg);
            let has_button = ring_items(&cfg, true, true).iter().any(|item| item.kind == RingKind::Mode(Mode::Dict));
            assert_eq!(has_button, !prefix.is_empty());
            if prefix.is_empty() {
                assert_eq!(parse("dic term", &cfg.prefixes()), (Mode::All, "dic term"));
            } else {
                assert_eq!(parse("lookup term", &cfg.prefixes()), (Mode::Dict, "term"));
            }
        }
    }

    #[test]
    fn dictionary_prefix_rejects_overlaps_in_file_and_settings() {
        for prefix in ["F", "cal", "snap"] {
            let expected = format!("Keyword \"{prefix}\" is used twice.");
            let cfg = Config { prefix: Prefix { dict: prefix.into(), ..Prefix::default() }, ..Config::default() };
            assert_eq!(cfg.validate().unwrap_err(), expected);
            assert_eq!(Config::parse(&to_toml(&cfg)).unwrap_err().0, expected);
        }
    }

    #[test]
    fn omitted_dictionary_prefix_disables_only_the_conflicting_default() {
        let cfg = Config::parse("[prefix]\nfile = 'dic'\n[google]\nurl = 'https://example.com/?q={q}'\n").unwrap();
        assert_eq!(cfg.prefix.file, "dic");
        assert!(cfg.prefix.dict.is_empty());
        assert_eq!(cfg.google.url, "https://example.com/?q={q}");

        let err = Config::parse("[prefix]\nfile = 'dic'\ndict = 'dic'\n").unwrap_err();
        assert_eq!(err.0, "Keyword \"dic\" is used twice.");
    }

    #[test]
    fn mode_buttons_errors_match_in_file_and_settings() {
        let cases: [(&[&str], &str); 3] = [
            (&["app", "file", "bookmark", "kill", "wsl", "box"], "config.toml: mode_buttons can have up to 5 modes"),
            (&["foo"], "config.toml: mode_buttons has an unknown mode \"foo\". Use app, file, bookmark, kill, wsl, box, google, chatgpt, clipboard, calc, snapshot, dict or calendar"),
            (&["file", "file"], "config.toml: mode_buttons has \"file\" twice"),
        ];
        for (buttons, message) in cases {
            let mut c = Config::default();
            c.ui.mode_buttons = buttons.iter().map(|name| (*name).to_string()).collect();
            assert_eq!(Config::parse(&to_toml(&c)).unwrap_err().0, message);
            assert_eq!(c.validate().unwrap_err(), message);
        }
    }

    #[test]
    fn old_window_prefix_and_refresh_are_read() {
        // 前の版の`[prefix] window`は`wsl`に, `refresh_minutes`は読むだけ(K24)
        let c = Config::parse("[prefix]\nwindow = \"x\"\n[files]\nrefresh_minutes = 10\n").unwrap();
        assert_eq!(c.prefix.wsl, "x");
        assert!(!to_toml(&c).contains("refresh_minutes"));
        assert_eq!(Config::parse(&to_toml(&c)).unwrap().prefix.wsl, "x");
    }

    #[test]
    fn menu_items() {
        let m = Menu::default();
        assert!(m.has(RowKind::App, "admin"));
        assert!(!m.has(RowKind::Folder, "reveal"));
        assert!(menu_item_fits(RowKind::Folder, "explorer"));
        assert!(!menu_item_fits(RowKind::Folder, "admin"));
        assert!(!menu_item_fits(RowKind::App, "copy_wsl_path"));
    }

    #[test]
    fn menu_settings_are_selected_by_row_kind() {
        use RowKind::*;
        let c = Config::parse("[menu]\nfile = [\"choose_app\"]\nfolder = [\"explorer\"]\napp = [\"new_window\"]\n").unwrap();
        for (kind, item) in [(File, "choose_app"), (Folder, "explorer"), (App, "new_window")] {
            for row_kind in [File, Folder, App, Url, Text] {
                assert_eq!(c.menu.has(row_kind, item), row_kind == kind);
                assert_eq!(menu_item_fits(row_kind, item), row_kind == kind);
            }
        }
    }

    #[test]
    fn empty_is_default() {
        assert_eq!(Config::parse("").unwrap(), Config::default());
    }

    #[test]
    fn commands_and_aliases() {
        let c = Config::parse("[alias]\nppt = \"PowerPoint\"\n[[command]]\nname = \"jira\"\nurl = \"https://x/{q}\"\n").unwrap();
        assert_eq!(c.alias.get("ppt").map(String::as_str), Some("PowerPoint"));
        assert_eq!(c.command[0].url.as_deref(), Some("https://x/{q}"));
    }

    #[test]
    fn error_has_line() {
        let e = Config::parse("[prefix]\napp = \"a\"\nfile = \n").unwrap_err();
        assert!(e.0.starts_with("config.toml line 3"), "{}", e.0);
        let e = Config::parse("[prefix]\nunknown = \"a\"\n").unwrap_err();
        assert!(e.0.contains("line 2"), "{}", e.0);
    }

    #[test]
    fn search_and_selection_hotkey_settings() {
        let c = Config::default();
        assert!(!c.search.recent && c.search.clipboard_history);
        assert_eq!(c.hotkeys.selection, "Ctrl+Alt+Space");
        assert_eq!(c.prefix.clipboard, "cb");
        // 書き出して読み直しても残る
        let mut c = Config::default();
        c.search.recent = true;
        c.search.clipboard_history = false;
        c.hotkeys.selection = String::new();
        c.prefix.clipboard = "cl".into();
        let r = Config::parse(&to_toml(&c)).unwrap();
        assert_eq!(r, c);
        let r = Config::parse("[search]\nrecent = true\n[hotkeys]\nselection = \"Ctrl+Shift+K\"\n").unwrap();
        assert!(r.search.recent && r.search.clipboard_history);
        assert_eq!(r.hotkeys.selection, "Ctrl+Shift+K");
        assert!(r.validate().is_ok());
    }

    #[test]
    fn selection_hotkey_is_validated() {
        let mut c = Config::default();
        c.hotkeys.selection = "Space".into();
        assert!(c.validate().is_err());
        c.hotkeys.selection = "Ctrl+Alt+".into();
        assert!(c.validate().is_err());
        c.hotkeys.selection = String::new();
        assert!(c.validate().is_ok());
        // クリップボードの接頭辞も重なりを調べる
        let mut c = Config::default();
        c.prefix.clipboard = "f".into();
        assert!(c.validate().unwrap_err().contains("twice"));
    }

    #[test]
    fn copy_file_is_in_the_default_menu() {
        let m = Menu::default();
        assert!(m.has(RowKind::File, "copy_file"));
        assert!(m.has(RowKind::Folder, "copy_file"));
        assert!(!m.has(RowKind::App, "copy_file"));
        assert!(menu_item_fits(RowKind::File, "copy_file"));
        assert!(menu_item_fits(RowKind::Folder, "copy_file"));
        assert!(!menu_item_fits(RowKind::App, "copy_file"));
        assert_eq!(MENU_ITEMS[0], "copy_file");
        let c = Config::parse("[menu]\nfile = [\"copy_file\", \"reveal\"]\n").unwrap();
        assert!(c.validate().is_ok());
    }

    #[test]
    fn shell_items_are_for_files_and_on_by_default() {
        let m = Menu::default();
        for it in ["choose_app", "mail"] {
            assert!(MENU_ITEMS.contains(&it));
            assert!(m.has(RowKind::File, it));
            assert!(!m.has(RowKind::Folder, it));
            assert!(menu_item_fits(RowKind::File, it));
            assert!(!menu_item_fits(RowKind::Folder, it));
            assert!(!menu_item_fits(RowKind::App, it));
        }
        // 既存の設定ファイルに書いてある一覧には, 新しい項目は勝手に足されない(copy_fileと同じ)
        let c = Config::parse("[menu]\nfile = [\"copy_file\"]\n").unwrap();
        assert!(!c.menu.has(RowKind::File, "mail"));
        // 消した`share`(K68)は, 前の版の設定ファイルに書いてあっても読み飛ばす
        let c = Config::parse("[menu]\nfile = [\"copy_file\", \"share\", \"mail\"]\n").unwrap();
        assert_eq!(c.menu.file, vec!["copy_file", "mail"]);
        assert!(c.validate().is_ok());
    }
}
