//! 設定ファイル(`%APPDATA%\Hikidashi\config.toml`. K4). 書いていない項目は初期値を使う.

use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub prefix: Prefix,
    /// アプリの別名(J6). `ppt = "PowerPoint"`
    pub alias: BTreeMap<String, String>,
    /// 自作コマンド(H2)
    pub command: Vec<Command>,
    pub apps: Apps,
    pub files: Files,
    pub wsl: Wsl,
    pub chrome: Chrome,
    pub chatgpt: ChatGpt,
    pub google: Google,
    pub tools: Tools,
}

/// 種類を絞る接頭辞(B1, K3). 先頭にこの文字とスペースを打つ.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Prefix {
    pub app: String,
    pub file: String,
    pub bookmark: String,
    pub kill: String,
    pub window: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Command {
    /// 打つ名前(例: `jira`)
    pub name: String,
    /// 一覧に出す名前. 省略すると`name`
    #[serde(default)]
    pub title: Option<String>,
    /// URLのひな形. `{q}`に名前の後ろの文字が入る(例: `jira ABC-123`)
    #[serde(default)]
    pub url: Option<String>,
    /// 実行するコマンド(例: `code "C:\Users\me\dotfile"`). `{q}`も使える
    #[serde(default)]
    pub run: Option<String>,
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
    /// Boxのフォルダー(D2). 空なら使わない. ユーザーフォルダーの走査からは外し, 定期更新にする
    pub box_dir: String,
    /// BoxとWSLを作り直す間隔(分. D6)
    pub refresh_minutes: u32,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Wsl {
    /// 使うかどうか
    pub enabled: bool,
    /// ディストリ名. 空なら既定のディストリ
    pub distro: String,
    /// WSL側で除く名前
    pub exclude: Vec<String>,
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
    /// `url`: `?q=`で開いて自動送信. `clipboard`: 質問をコピーしてChatGPTを開く(F2)
    pub mode: String,
    pub url: String,
    pub home: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Google {
    pub url: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Tools {
    /// VS Code(`code`コマンドかexeの場所). 空なら探す
    pub vscode: String,
    /// WezTerm(`wezterm-gui.exe`の場所). 空なら探す
    pub wezterm: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            prefix: Prefix::default(),
            alias: BTreeMap::new(),
            command: vec![],
            apps: Apps::default(),
            files: Files::default(),
            wsl: Wsl::default(),
            chrome: Chrome::default(),
            chatgpt: ChatGpt::default(),
            google: Google::default(),
            tools: Tools::default(),
        }
    }
}

impl Default for Prefix {
    fn default() -> Self {
        Prefix { app: "a".into(), file: "f".into(), bookmark: "b".into(), kill: "k".into(), window: "w".into() }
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
                "AppData", "node_modules", ".git", ".svn", ".hg", "__pycache__", ".venv", "venv", ".cache", ".npm", ".cargo", ".rustup",
                "target", "$RECYCLE.BIN", "System Volume Information", "NTUSER.DAT", "ntuser.dat.LOG1", "ntuser.dat.LOG2", ".vs", "obj",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
            box_dir: "%USERPROFILE%\\Box".into(),
            refresh_minutes: 30,
        }
    }
}

impl Default for Wsl {
    fn default() -> Self {
        Wsl {
            enabled: true,
            distro: String::new(),
            exclude: ["node_modules", ".git", ".cache", ".npm", ".cargo", ".rustup", "target", "__pycache__", ".venv", "venv", ".local"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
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
        ChatGpt { mode: "url".into(), url: "https://chatgpt.com/?q={q}".into(), home: "https://chatgpt.com/".into() }
    }
}

impl Default for Google {
    fn default() -> Self {
        Google { url: "https://www.google.com/search?q={q}".into() }
    }
}

impl Default for Tools {
    fn default() -> Self {
        Tools { vscode: String::new(), wezterm: String::new() }
    }
}

/// 読み取りの失敗. 画面に出す文(英語. K1)
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigError(pub String);

impl Config {
    pub fn parse(src: &str) -> Result<Config, ConfigError> {
        toml::from_str::<Config>(src).map_err(|e| {
            let line = e.span().map(|s| src.get(..s.start.min(src.len())).unwrap_or(src).matches('\n').count() + 1);
            let msg = e.message().to_string();
            ConfigError(match line {
                Some(l) => format!("config.toml line {l}: {msg}"),
                None => format!("config.toml: {msg}"),
            })
        })
    }

    /// 接頭辞とその種類. 長いものから試す
    pub fn prefixes(&self) -> Vec<(String, crate::router::Mode)> {
        use crate::router::Mode;
        let mut v = vec![
            (self.prefix.app.clone(), Mode::App),
            (self.prefix.file.clone(), Mode::File),
            (self.prefix.bookmark.clone(), Mode::Bookmark),
            (self.prefix.kill.clone(), Mode::Kill),
            (self.prefix.window.clone(), Mode::Window),
        ];
        v.retain(|(p, _)| !p.is_empty());
        v.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
        v
    }
}

/// 初めて起動したときに作る設定ファイル. 説明はコメントで書く.
pub const TEMPLATE: &str = r#"# Hikidashi settings. Save this file and Hikidashi reloads it right away.
# Lines starting with # are comments. Remove the # to use a setting.

# Prefixes to search only one kind. Type the letter and a space, e.g. "f report".
[prefix]
app = "a"
file = "f"
bookmark = "b"
kill = "k"
window = "w"

# Extra names for apps. Type the left side to find the app on the right.
[alias]
# ppt = "PowerPoint"

# Your own commands. "url" opens a web page ({q} is what you type after the name).
# "run" runs a command.
# [[command]]
# name = "jira"
# title = "Open Jira issue"
# url = "https://jira.example.com/browse/{q}"
#
# [[command]]
# name = "dot"
# title = "Open dotfile in VS Code"
# run = 'code "C:\Users\me\project\work\dotfile"'

[apps]
# Folders whose .exe files are listed as apps (portable apps, tools).
extra_dirs = []

[files]
roots = ['%USERPROFILE%']
# Box is scanned separately every refresh_minutes. Leave empty if you do not use Box.
box_dir = '%USERPROFILE%\Box'
refresh_minutes = 30
# Names to skip (folders and files). Writing this list replaces the default list.
# exclude = ["AppData", "node_modules", ".git"]

[wsl]
enabled = true
# Leave empty for the default distro.
distro = ""

[chrome]
# Leave empty to find chrome.exe automatically.
exe = ""
profile = "Default"

[chatgpt]
# "url" opens chatgpt.com/?q=... and sends the question.
# "clipboard" copies the question and opens ChatGPT (use this if "url" stops working).
mode = "url"

[tools]
# Leave empty to find them automatically.
vscode = ""
wezterm = ""
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_parses() {
        let c = Config::parse(TEMPLATE).unwrap();
        assert_eq!(c.prefix.file, "f");
        assert_eq!(c.files.refresh_minutes, 30);
        assert!(c.files.exclude.contains(&"AppData".to_string()));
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
}
