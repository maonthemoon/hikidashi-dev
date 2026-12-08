//! v0.2系の設定とデータを, v1がそのまま読めることを確かめる(v1の設計の10章).
//!
//! `v0-configs/v0.2.N.toml`は, 設定の形が変わった版ごとに, その版の`to_toml(&Config::default())`が書いたもの.
//! `v0.2.35-all.toml`は, v0.2.35で読める項目をすべて初期値以外にし, 前の版の書き方も混ぜたもの.

use hikidashi_core::config::{self, CommandKind, Config};
use hikidashi_core::learn::{History, Learn};
use hikidashi_core::snapshot::Snapshots;
use std::path::Path;

fn v0_configs() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/v0-configs");
    let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap()))
        .collect();
    files.sort();
    files
}

#[test]
fn every_v0_config_is_read_and_seen_as_v0() {
    let files = v0_configs();
    // 設定の形が変わった版(0.2.0, 0.2.5, 0.2.7, 0.2.12, 0.2.17, 0.2.21, 0.2.22, 0.2.27, 0.2.28, 0.2.29〜0.2.35)と, 全部の項目の見本
    assert_eq!(files.len(), 11, "{:?}", files.iter().map(|f| &f.0).collect::<Vec<_>>());
    for (name, text) in files {
        let c = Config::parse(&text).unwrap_or_else(|e| panic!("{name}: {}", e.0));
        c.validate().unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(config::is_v0_config(&text), "{name}");
        // v1が保存した形はv0.2系の設定と見なさず, 読み直しても同じ値になる
        let saved = config::to_toml(&c);
        assert!(!config::is_v0_config(&saved), "{name}");
        // `[files] refresh_minutes`は使っていない古い項目で, 読むだけで書き出さない(K24. v0.2系も同じ)
        let mut c = c;
        c.files.refresh_minutes = Config::default().files.refresh_minutes;
        assert_eq!(Config::parse(&saved).unwrap(), c, "{name}");
    }
}

#[test]
fn v0_values_keep_their_meaning() {
    let c = Config::parse(include_str!("v0-configs/v0.2.35-all.toml")).unwrap();
    let p = &c.prefix;
    assert_eq!(
        [&p.app, &p.file, &p.bookmark, &p.kill, &p.wsl, &p.boxdrive, &p.google, &p.chatgpt, &p.clipboard, &p.calc, &p.snapshot, &p.calendar],
        ["ap", "fi", "bm", "kl", "ws", "bo", "gg", "cg", "cl", "+", "sn", "ca"]
    );
    assert_eq!(c.alias["ppt"], "PowerPoint");
    let commands: Vec<_> = c.command.iter().map(|x| (x.name.as_str(), x.target())).collect();
    assert_eq!(commands, [
        ("wiki", Some((CommandKind::Url, "https://example.com/wiki?q={q}"))),
        ("build", Some((CommandKind::Run, "cmd /c echo build"))),
        ("memo", Some((CommandKind::File, r"C:\Users\me\memo.txt"))),
        ("work", Some((CommandKind::Folder, r"D:\work"))),
    ]);
    assert_eq!(c.apps.extra_dirs, [r"D:\tools"]);
    assert_eq!(c.files.roots, [r"D:\data", r"E:\share"]);
    // `[wsl] exclude`は`[files] exclude`に移る(K44)
    assert_eq!(c.files.exclude, ["node_modules", "tmp*", "snap"]);
    assert_eq!(c.files.skip_dirs, [r"D:\data\big"]);
    assert_eq!(c.files.box_dir, r"C:\Users\me\Box");
    assert_eq!(c.wsl.distro, "Ubuntu-24.04");
    assert_eq!((c.browser.browser.as_str(), c.browser.open_in.as_str()), ("edge", "tab"));
    // `[chrome]`は`[browser]`に移る
    assert_eq!(c.browser.chrome_exe, r"C:\Program Files\Chrome\chrome.exe");
    assert_eq!(c.browser.chrome_user_data, r"C:\Users\me\ChromeData");
    assert_eq!(c.browser.chrome_profile, "Profile 1");
    assert_eq!(c.browser.edge_profile, "Profile 2");
    assert_eq!(c.chatgpt.mode, "clipboard");
    assert_eq!(c.chatgpt.url, "https://chatgpt.com/?model=gpt-5&q={q}");
    assert_eq!(c.chatgpt.home, "https://chatgpt.com/g/my-gpt");
    assert!(!c.chatgpt.auto_send);
    assert!(!c.chatgpt.hide_marks);
    assert_eq!(c.google.url, "https://www.google.co.jp/search?q={q}");
    let k = &c.keys;
    assert_eq!([&k.chatgpt, &k.google, &k.write, &k.admin, &k.terminal], ["Ctrl+Shift+Enter", "", "Ctrl+Enter", "Ctrl+Alt+Enter", "Shift+Enter"]);
    assert_eq!(c.tools.terminal, "WezTerm");
    // `[tools] vscode`, `wezterm`は「〜で開く」の一覧に移る
    let open_with: Vec<_> = c.open_with.iter().map(|o| (o.name.as_str(), o.exe.as_str(), o.args.as_str())).collect();
    assert_eq!(open_with, [
        ("VS Code", r"C:\VSCode\Code.exe", ""),
        ("Notepad++", r"C:\Program Files\Notepad++\notepad++.exe", "-multiInst"),
        ("WezTerm", r"C:\WezTerm\wezterm-gui.exe", ""),
    ]);
    // 消した`share`は読み飛ばす(K68)
    assert_eq!(c.menu.app, ["reveal", "admin"]);
    assert_eq!(c.menu.file, ["open_with", "copy_path", "mail"]);
    assert_eq!(c.menu.folder, ["explorer", "copy_path"]);
    assert_eq!((c.ui.language.as_str(), c.ui.theme.as_str()), ("ja", "dark"));
    assert_eq!(c.ui.mode_buttons, ["calc", "kill"]);
    assert!(c.search.recent);
    assert!(!c.search.clipboard_history);
    assert!(c.debug.search_log);
    assert_eq!(c.hotkeys.selection, "Ctrl+Shift+Space");
    assert_eq!(c.ext["mipi"]["masked_write"], "0x19");
    assert_eq!(c.ext["issues"]["token"], "plain-token");
    // v1で足した項目は初期値
    let d = Config::default();
    assert_eq!(c.fallback, d.fallback);
    assert_eq!(c.open, d.open);
    assert_eq!(c.actions, d.actions);
    assert_eq!(c.kind, d.kind);
    assert_eq!(c.extensions, d.extensions);
    assert_eq!(c.prefix.dict, d.prefix.dict);
}

#[test]
fn v0_config_with_mistake_is_still_seen_as_v0() {
    // 書き間違いで読めない設定も, v1の節がなければ控えを取る
    assert!(config::is_v0_config("[prefix]\napp = \n"));
    assert!(!config::is_v0_config("[prefix]\napp = \n[extensions]\noff = []\n"));
    // メモ帳で保存したBOM付き
    assert!(!config::is_v0_config("\u{feff}[extensions]\noff = []\n"));
    assert!(!config::is_v0_config("extensions = { off = [] }\n"));
}

#[test]
fn v0_learn_history_and_snapshots_are_read() {
    // v0.2.35の`learn.tsv`(K22), `history.txt`, `snapshots.json`の形
    let learn_text = "# Hikidashi learn v1\nq\trep\tC:\\Users\\me\\report.docx\nu\tC:\\Users\\me\\report.docx\t3\t1765000000\n";
    let learn = Learn::from_text(learn_text);
    assert_eq!(learn.query_count(), 1);
    assert_eq!(learn.to_text(), learn_text);
    let history = History::from_text("report\n= 1+2\n");
    assert_eq!(history.to_text(), "report\n= 1+2\n");
    let (snaps, err) = Snapshots::from_json(r#"{
  "items": [
    {
      "input": "= 10dBm",
      "kind": "calc",
      "at": 1765000000,
      "rows": [
        { "name": "10 mW", "sub": "10dBm", "copy": "10 mW" }
      ]
    }
  ]
}"#);
    assert_eq!(err, None);
    let s = snaps.get("= 10dBm").unwrap();
    assert_eq!((s.kind.as_str(), s.rows[0].copy.as_str(), s.rows[0].kind.as_deref()), ("calc", "10 mW", None));
}
