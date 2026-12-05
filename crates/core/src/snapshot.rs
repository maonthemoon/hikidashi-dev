//! 結果の保存(`snap `). そのときの入力と一覧の結果を行ごと残す.
//! `%APPDATA%\Hikidashi\snapshots.json`に置く. 読み書きは画面の側(アプリ)が行い,
//! ここはデータの型, JSON, 足す・消す・置き換え, 一覧の行と保存時の案内.

use crate::builtin::SysAction;
use crate::clip::{ago, ClipHistory, ClipKind};
use crate::router::{self, Action, Icon, Mode, Row, RowKind, RowLookup, Source, MAX_ROWS};
use crate::userdict::Entry;
use serde::{Deserialize, Serialize};

/// 残す件数の上限(古いものから消す)
pub const MAX_SNAPSHOTS: usize = 100;
/// 一覧の入力と結果それぞれの文字数の上限(越えたら`…`)
const NAME_CHARS: usize = 100;

/// 保存した1行
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapRow {
    pub name: String,
    pub sub: String,
    /// 種類と値を持たない行のコピー文字列
    pub copy: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl SnapRow {
    fn new(name: String, sub: String, copy: String) -> Self {
        Self { name, sub, copy, kind: None, value: None, reading: None, description: None }
    }

    /// 一覧が参照している値を引き, あとで元の一覧がなくても使える形にする.
    pub fn capture(row: &Row, kind: &str, lookup: &dyn RowLookup, clips: &ClipHistory, extension_copy: Option<&str>) -> Option<Self> {
        if row.fallback_name().is_some() || matches!(row.action, Action::ChatGpt(_) | Action::Google { .. }) {
            return None;
        }
        let plain = |copy| Self::new(row.name.clone(), row.sub.clone(), copy);
        if let Action::Dict(entry) = &row.action {
            let mut saved = plain(entry.word.clone());
            saved.kind = Some("dict".into());
            saved.value = Some(entry.word.clone());
            saved.reading = Some(entry.reading.clone());
            saved.description = Some(entry.description.clone());
            return Some(saved);
        }
        let alias = match &row.action {
            Action::Alias { query: false, then, .. } => match **then {
                Action::Item { source, index } => lookup.item(source, index).map(|item| router::catalog_row(source, index, &item)),
                _ => None,
            },
            _ => None,
        };
        let target = alias.as_ref().unwrap_or(row);
        let value = match &target.action {
            Action::Manual(_) | Action::Fill(_) | Action::SaveAiScript => return None,
            Action::Item { source: Source::System, index }
                if lookup.item(Source::System, *index).is_some_and(|it| it.target == SysAction::HikidashiManual.id()) => return None,
            Action::Copy(s) if s.is_empty() && target.kind.is_none() => return None,
            Action::Copy(s) if kind == "calc" || (kind == "search" && target.icon == Icon::Calc) => return Some(plain(s.clone())),
            Action::Appointment { copy, .. } => copy.clone(),
            Action::Clip(id) => match &clips.get(*id)?.kind {
                ClipKind::Text(text) => text.clone(),
                ClipKind::Files(paths) => paths.join("\r\n"),
            },
            Action::Item { source: Source::Commands, .. } if target.kind == Some(RowKind::Url) => {
                crate::config::fill_query(&router::row_value(target, lookup)?, "")
            }
            _ => match target.kind {
                Some(_) => router::row_value(target, lookup)?,
                None => row.name.clone(),
            },
        };
        let mut saved = plain(extension_copy.unwrap_or(&value).to_owned());
        saved.kind = Some(target.kind.unwrap_or(RowKind::Text).as_str().into());
        saved.value = Some(value);
        Some(saved)
    }
}

/// 一覧が保存の対象なら, 保存に使う種類を返す.
pub fn save_kind(mode: Mode, input: &str, extension: bool, script: bool) -> Option<&'static str> {
    if crate::help::filter_words(mode, input).is_some()
        || input.trim() == ":stats"
        || (mode == Mode::All && input.trim().eq_ignore_ascii_case("manual"))
    {
        return None;
    }
    match mode {
        Mode::Kill | Mode::Snapshot | Mode::Google | Mode::ChatGpt => None,
        _ if script => Some("script"),
        _ if extension => Some("ext"),
        Mode::All => Some("search"),
        _ => Some(mode.label()),
    }
}

/// 保存した1件
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// 保存したときの入力. 計算では以前と同じく接頭辞も残す.
    pub input: String,
    /// 種類(`search`, モード名, `ext`, `script`)
    pub kind: String,
    /// 保存した時刻(UNIX秒)
    pub at: u64,
    pub rows: Vec<SnapRow>,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshots {
    /// 新しい順
    items: Vec<Snapshot>,
}

impl Snapshots {
    /// JSONから. 壊れていれば空と, その理由
    pub fn from_json(s: &str) -> (Snapshots, Option<String>) {
        if s.trim().is_empty() {
            return (Snapshots::default(), None);
        }
        match serde_json::from_str::<Snapshots>(s.trim_start_matches('\u{feff}')) {
            Ok(mut v) => {
                v.items.truncate(MAX_SNAPSHOTS);
                (v, None)
            }
            Err(e) => (Snapshots::default(), Some(e.to_string())),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn get(&self, input: &str) -> Option<&Snapshot> {
        self.items.iter().find(|s| s.input == input)
    }

    pub fn get_typed(&self, input: &str, kind: &str) -> Option<&Snapshot> {
        self.items.iter().find(|s| s.input == input && s.kind == kind)
    }

    pub fn get_key(&self, key: &str) -> Option<&Snapshot> {
        let (kind, input) = key.split_once('\0')?;
        self.get_typed(input, kind)
    }

    /// 足す. 行がなければ何もしない(false). 同じ入力があれば消して, 新しい方を先頭にする. 上限を超えた古いものは消す
    pub fn add(&mut self, input: &str, kind: &str, rows: Vec<SnapRow>, now: u64) -> bool {
        if rows.is_empty() || (matches!(kind, "calc" | "ext" | "script") && input.trim().is_empty()) {
            return false;
        }
        self.items.retain(|s| s.input != input || s.kind != kind);
        self.items.insert(0, Snapshot { input: input.to_string(), kind: kind.to_string(), at: now, rows });
        self.items.truncate(MAX_SNAPSHOTS);
        true
    }

    pub fn remove(&mut self, input: &str, kind: &str) {
        self.items.retain(|s| s.input != input || s.kind != kind);
    }

    pub fn remove_key(&mut self, key: &str) {
        if let Some((kind, input)) = key.split_once('\0') {
            self.remove(input, kind);
        }
    }

    /// 入力と最初の結果を, 打った語(空白区切り)で絞る. 大文字小文字は区別せず, 新しい順
    pub fn filter(&self, query: &str) -> Vec<&Snapshot> {
        let words: Vec<String> = query.split_whitespace().map(|w| w.to_lowercase()).collect();
        self.items
            .iter()
            .filter(|s| {
                let input = s.input.to_lowercase();
                let first = s.rows.first().map(|r| r.name.to_lowercase());
                words.iter().all(|w| input.contains(w.as_str())
                    || first.as_ref().is_some_and(|name| name.contains(w.as_str())))
            })
            .collect()
    }

    /// 全部の行を`名前<TAB>2行目`の形で改行でつないだ文字
    pub fn copy_all(rows: &[SnapRow]) -> String {
        rows.iter().map(|r| format!("{}\t{}", r.name, r.sub)).collect::<Vec<_>>().join("\n")
    }
}

/// 入力から計算の印(`=`または設定のキーワード)を除く.
fn calculation_input<'a>(input: &'a str, calc_prefix: &str) -> &'a str {
    [calc_prefix, "="].into_iter()
        .filter(|prefix| !prefix.is_empty())
        .find_map(|prefix| {
            input.get(..prefix.len()).filter(|head| head.eq_ignore_ascii_case(prefix))?;
            input[prefix.len()..].strip_prefix(' ')
        })
        .unwrap_or(input)
}

/// 保存した最初の結果と, 残りの行数を下の帯に出す.
pub fn saved_message(input: &str, calc_prefix: &str, rows: &[SnapRow]) -> Option<String> {
    message(calculation_input(input, calc_prefix), rows)
}

/// モードの印を取り除いた入力から, 保存時の案内を作る.
pub fn message(input: &str, rows: &[SnapRow]) -> Option<String> {
    let (first, rest) = rows.split_first()?;
    let mut message = format!("Saved: {input} → {}", first.name);
    match rest.len() {
        0 => (),
        1 => message.push_str(" (+1 row)"),
        n => message.push_str(&format!(" (+{n} rows)")),
    }
    Some(message)
}

fn clip_name(s: &str) -> String {
    let line = s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let mut chars = line.chars();
    let head: String = chars.by_ref().take(NAME_CHARS).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// `snap `のあとの語で絞った一覧の行. 保存がなければ案内の1行. 新しい順
pub fn rows(s: &Snapshots, query: &str, calc_prefix: &str, now: u64, tz: i64) -> Vec<Row> {
    if s.is_empty() {
        return vec![Row {
            name: "No saved results".into(),
            sub: "Press Ctrl+S on a result to save it".into(),
            sub_bold: vec![],
            sub_full_path: None,
            tag: "".into(),
            positions: vec![],
            action: Action::Copy(String::new()),
            kind: None,
            learn_key: None,
            warn: false,
            icon: Icon::Calc,
            score: 0,
            parts: Default::default(),
        }];
    }
    s.filter(query)
        .into_iter()
        .take(MAX_ROWS)
        .map(|e| {
            let n = e.rows.len();
            let unit = if n == 1 { "row" } else { "rows" };
            let name = match e.rows.first() {
                Some(first) => {
                    let input = if matches!(e.kind.as_str(), "calc" | "ext" | "script") {
                        calculation_input(&e.input, calc_prefix)
                    } else {
                        &e.input
                    };
                    format!("{} → {}", clip_name(input), clip_name(&first.name))
                }
                None => clip_name(&e.input),
            };
            Row {
                name,
                sub: format!("{} · {} · {n} {unit}", e.kind, when(now, e.at, tz)),
                sub_bold: vec![],
                sub_full_path: None,
                tag: "open".into(),
                positions: vec![],
                action: Action::SnapOpen(format!("{}\0{}", e.kind, e.input)),
                kind: None,
                learn_key: None,
                warn: false,
                icon: Icon::Calc,
                score: 0,
                parts: Default::default(),
            }
        })
        .collect()
}

/// `Today 14:02`, `Yesterday 09:30`, `Nov 21 09:30`, `Oct 20, 2025 09:30`
fn when(now: u64, at: u64, tz: i64) -> String {
    let local = at as i64 + tz;
    let secs = local.rem_euclid(86_400);
    let hm = format!("{:02}:{:02}", secs / 3600, secs % 3600 / 60);
    let day = |t: u64| (t as i64 + tz).div_euclid(86_400);
    let head = if day(now) == day(at) {
        "Today".to_string()
    } else if day(at) + 1 == day(now) {
        "Yesterday".to_string()
    } else {
        // 2日以上前は, クリップボードの履歴の日付の書き方(`Nov 21`)を使う
        ago(now, at, tz)
    };
    format!("{head} {hm}")
}

/// 見返しているときの行. パスが今もあるかを確かめる.
pub fn view_rows(e: &Snapshot, exists: impl Fn(&str) -> bool) -> Vec<Row> {
    e.rows
        .iter()
        .map(|r| {
            let target = r.kind.as_deref().zip(r.value.as_deref());
            if let Some(("dict", word)) = target {
                let mut row = Entry {
                    word: word.into(),
                    reading: r.reading.clone().unwrap_or_default(),
                    description: r.description.clone().unwrap_or_default(),
                }.row(0, vec![]);
                row.name.clone_from(&r.name);
                row.sub.clone_from(&r.sub);
                return row;
            }
            let (kind, action, icon, tag) = match target {
                Some((kind @ ("file" | "folder" | "app"), value)) => {
                    let kind = match kind {
                        "file" => RowKind::File,
                        "folder" => RowKind::Folder,
                        _ => RowKind::App,
                    };
                    (kind, Action::Path(value.into()), Icon::Path(value.into()), kind.as_str())
                }
                Some(("url", value)) => (RowKind::Url, Action::OpenUrl(value.into()), Icon::Web, "url"),
                Some(("text", value)) => (RowKind::Text, Action::Copy(value.into()), Icon::Calc, "copy"),
                _ => (RowKind::Text, Action::Copy(r.copy.clone()), Icon::Calc, "copy"),
            };
            let mut row = Row {
                name: r.name.clone(), sub: r.sub.clone(), sub_bold: vec![], sub_full_path: None,
                tag: tag.into(), positions: vec![], action, kind: Some(kind), learn_key: None,
                warn: false, icon, score: 0, parts: Default::default(),
            };
            if crate::scripts::list_path_missing(&row, &exists) {
                row.sub = "Not found".into();
                row.tag = "".into();
            }
            row
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Item, Kind};

    struct Lookup;

    impl RowLookup for Lookup {
        fn file_path(&self, table: usize, id: u32) -> Option<String> {
            match (table, id) {
                (0, 1) => Some(r"C:\docs\report.txt".into()),
                (0, 2) => Some(r"C:\docs".into()),
                _ => None,
            }
        }

        fn item(&self, source: Source, index: usize) -> Option<Item> {
            match (source, index) {
                (Source::Apps, 0) => Some(Item::new(Kind::App, "Editor", "", r"C:\Editor.lnk")),
                (Source::Bookmarks, 0) => Some(Item::new(Kind::Bookmark, "Board", "", "https://example.com/board")),
                (Source::System, 0) => Some(Item::new(Kind::System, "Hikidashi manual", "", SysAction::HikidashiManual.id())),
                _ => None,
            }
        }

        fn clip_text(&self, _: u64) -> Option<String> {
            None
        }
    }

    fn r(n: &str) -> Vec<SnapRow> {
        vec![SnapRow::new(n.into(), "s".into(), format!("c{n}"))]
    }

    #[test]
    fn save_kind_matches_the_displayed_view() {
        for (mode, query, extension, script, expected) in [
            (Mode::All, "report", false, false, Some("search")),
            (Mode::App, "editor", false, false, Some("app")),
            (Mode::File, "report", false, false, Some("file")),
            (Mode::Bookmark, "board", false, false, Some("bookmark")),
            (Mode::Wsl, "report", false, false, Some("wsl")),
            (Mode::Box, "report", false, false, Some("box")),
            (Mode::Clipboard, "", false, false, Some("clipboard")),
            (Mode::Calendar, "", false, false, Some("calendar")),
            (Mode::Dict, "", false, false, Some("dict")),
            (Mode::Calc, "1+2", false, false, Some("calc")),
            (Mode::Calc, "ext 1+2", true, false, Some("ext")),
            (Mode::All, "list item", true, false, Some("ext")),
            (Mode::All, "run report", false, true, Some("script")),
            (Mode::All, "? file", false, false, None),
            (Mode::All, "manual", false, false, None),
            (Mode::Kill, "editor", false, false, None),
            (Mode::Snapshot, "report", false, false, None),
            (Mode::Google, "report", false, false, None),
            (Mode::ChatGpt, "report", false, false, None),
        ] {
            assert_eq!(save_kind(mode, query, extension, script), expected, "{mode:?} {query}");
        }
    }

    #[test]
    fn guide_and_fallback_rows_do_not_make_a_snapshot() {
        let cfg = crate::config::Config::default();
        let mut rows = router::fallback_rows("no match", &cfg);
        assert!(!rows.is_empty());
        rows.extend([
            crate::scripts::loading_row(),
            crate::calendar::reading_row(),
            router::notice_row("Type a name to search", "Searches files and folders"),
            router::catalog_row(Source::System, 0, &Lookup.item(Source::System, 0).unwrap()),
        ]);
        let rows = rows.iter().filter_map(|row| SnapRow::capture(row, "search", &Lookup, &ClipHistory::default(), None)).collect();
        let mut snapshots = Snapshots::default();
        assert!(!snapshots.add("no match", "search", rows, 0));
        assert!(snapshots.is_empty());
    }

    #[test]
    fn legacy_rows_read_and_calculation_rows_write_only_the_old_fields() {
        let legacy = r#"{"items":[{"input":"= 1+2","kind":"calc","at":3,"rows":[{"name":"3","sub":"","copy":"3"}]}]}"#;
        let (snapshots, error) = Snapshots::from_json(legacy);
        assert!(error.is_none());
        let old = snapshots.get("= 1+2").unwrap();
        assert_eq!(view_rows(old, |_| false)[0].action, Action::Copy("3".into()));

        let mut row = router::notice_row("3", "");
        row.action = Action::Copy("3".into());
        row.kind = Some(RowKind::Text);
        row.icon = Icon::Calc;
        for kind in ["calc", "search"] {
            let saved = SnapRow::capture(&row, kind, &Lookup, &ClipHistory::default(), None).unwrap();
            assert_eq!(serde_json::to_value(&saved).unwrap(), serde_json::json!({"name":"3", "sub":"", "copy":"3"}));
        }
    }

    #[test]
    fn same_input_is_kept_separately_for_each_snapshot_kind() {
        let mut snapshots = Snapshots::default();
        assert!(snapshots.add("report", "search", r("normal"), 1));
        assert!(snapshots.add("report", "file", r("file"), 2));
        assert_eq!(snapshots.len(), 2);
        assert_eq!(snapshots.get_typed("report", "search").unwrap().rows[0].name, "normal");
        assert_eq!(snapshots.get_typed("report", "file").unwrap().rows[0].name, "file");
        assert!(snapshots.add("report", "search", r("updated"), 3));
        assert_eq!(snapshots.len(), 2);
        assert_eq!(snapshots.get_typed("report", "search").unwrap().rows[0].name, "updated");
        snapshots.remove("report", "file");
        assert!(snapshots.get_typed("report", "file").is_none());
        assert!(snapshots.get_typed("report", "search").is_some());
    }

    #[test]
    fn captured_values_survive_json_and_restore_row_actions() {
        let text = "full text\r\nsecond line";
        let mut clips = ClipHistory::default();
        let clip = clips.add(ClipKind::Text(text.into()), 1).unwrap();
        let dict = Entry { word: "低雑音増幅器".into(), reading: "LNA".into(), description: "受信回路".into() };
        let inputs = [
            ("Report", Action::File { table: 0, id: 1 }, RowKind::File),
            ("Docs", Action::File { table: 0, id: 2 }, RowKind::Folder),
            ("Editor", Action::Item { source: Source::Apps, index: 0 }, RowKind::App),
            ("Board", Action::Item { source: Source::Bookmarks, index: 0 }, RowKind::Url),
            ("full text", Action::Clip(clip), RowKind::Text),
        ];
        let rows = inputs.into_iter().map(|(name, action, kind)| Row {
            action, kind: Some(kind), ..router::notice_row(name, "original subtitle")
        }).chain([dict.row(0, vec![])]);
        let saved = rows.map(|row| SnapRow::capture(&row, "search", &Lookup, &clips, None).unwrap()).collect();
        let mut snapshots = Snapshots::default();
        assert!(snapshots.add("report", "search", saved, 1));
        let (back, error) = Snapshots::from_json(&snapshots.to_json());
        assert!(error.is_none());
        assert_eq!(back, snapshots);
        let snapshot = back.get("report").unwrap();
        let rows = view_rows(snapshot, |_| true);
        assert_eq!(rows.iter().map(|row| &row.action).collect::<Vec<_>>(), [
            &Action::Path(r"C:\docs\report.txt".into()),
            &Action::Path(r"C:\docs".into()),
            &Action::Path(r"C:\Editor.lnk".into()),
            &Action::OpenUrl("https://example.com/board".into()),
            &Action::Copy(text.into()),
            &Action::Dict(dict),
        ]);
        assert_eq!(rows[1].kind, Some(RowKind::Folder));
        assert_eq!(rows[2].icon, Icon::Path(r"C:\Editor.lnk".into()));
        assert_eq!(rows[3].icon, Icon::Web);
        let missing = view_rows(snapshot, |_| false);
        assert_eq!((&*missing[0].sub, &*missing[1].sub, &*missing[2].sub), ("Not found", "Not found", "original subtitle"));
        assert_eq!(missing[1].tag(), "");
    }

    #[test]
    fn saved_message_uses_the_first_row_and_counts_the_rest() {
        let rows: Vec<_> = ["13.98 dB", "second", "third", "fourth"].into_iter().flat_map(r).collect();
        assert_eq!(saved_message("= vswr 1.5", "=", &rows).as_deref(), Some("Saved: vswr 1.5 → 13.98 dB (+3 rows)"));
        assert_eq!(saved_message("= 1+2", "=", &r("3")).as_deref(), Some("Saved: 1+2 → 3"));
        assert_eq!(saved_message("math vswr 1.5", "math", &rows[..2]).as_deref(), Some("Saved: vswr 1.5 → 13.98 dB (+1 row)"));
        assert_eq!(saved_message("script arg", "=", &r("output")).as_deref(), Some("Saved: script arg → output"));
        assert_eq!(saved_message("= 1+2", "=", &[]), None);
    }

    #[test]
    fn add_replaces_same_input_and_caps() {
        let mut s = Snapshots::default();
        assert!(s.add("= a", "calc", r("1"), 1));
        assert!(s.add("= b", "calc", r("2"), 2));
        assert!(s.add("= a", "calc", r("3"), 3));
        assert_eq!(s.len(), 2);
        let f = s.filter("");
        assert_eq!(f[0].input, "= a");
        assert_eq!(f[0].rows[0].name, "3");
        assert_eq!(f[1].input, "= b");
        for i in 0..150 {
            s.add(&format!("= x{i}"), "calc", r("x"), 10);
        }
        assert_eq!(s.len(), MAX_SNAPSHOTS);
        assert_eq!(s.filter("")[0].input, "= x149");
        assert!(s.get("= a").is_none());
    }

    #[test]
    fn add_refuses_empty() {
        let mut s = Snapshots::default();
        assert!(!s.add("= a", "calc", vec![], 1));
        assert!(!s.add("  ", "calc", r("1"), 1));
        assert!(s.is_empty());
    }

    #[test]
    fn json_roundtrip_and_broken() {
        let mut s = Snapshots::default();
        s.add("= 日本語", "ext", r("あ"), 5);
        let (back, err) = Snapshots::from_json(&s.to_json());
        assert_eq!(back, s);
        assert!(err.is_none());
        let (e, err) = Snapshots::from_json("壊れた");
        assert!(e.is_empty());
        assert!(err.is_some());
        let (e, err) = Snapshots::from_json("");
        assert!(e.is_empty() && err.is_none());
    }

    #[test]
    fn remove_and_filter() {
        let mut s = Snapshots::default();
        s.add("= vswr 1.5", "calc", r("1"), 1);
        s.add("mipi rffe", "ext", r("2"), 2);
        assert_eq!(s.filter("VSWR").len(), 1);
        assert_eq!(s.filter("= rffe").len(), 0);
        assert_eq!(s.filter("zzz").len(), 0);
        s.remove("= vswr 1.5", "calc");
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn list_rows_text() {
        let day = 86_400u64;
        let now = 20_781 * day + 14 * 3600 + 5 * 60;
        let cfg = crate::config::Config::parse("[prefix]\ncalc = 'math'").unwrap();
        let calc_prefix = &cfg.prefix.calc;
        let mut s = Snapshots::default();
        let calc_rows = |input| crate::calc::evaluate(input).unwrap().rows.into_iter()
            .map(|r| SnapRow::new(r.value, r.note, r.copy)).collect();
        assert!(s.add("= vswr 1.5", "calc", calc_rows("vswr 1.5"), now - 3 * 60));
        assert!(s.add("= 1+2", "calc", calc_rows("1+2"), now));
        assert!(s.add("math 2+3", "calc", calc_rows("2+3"), now));
        assert!(s.add("mipi x", "ext", r("output"), now - day));
        assert!(s.add("run y", "script", r("1"), now - 3 * day));
        let (s, err) = Snapshots::from_json(&s.to_json());
        assert!(err.is_none());
        let list = rows(&s, "", calc_prefix, now, 0);
        let names: Vec<_> = list.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, ["run y → 1", "mipi x → output", "2+3 → 5", "1+2 → 3", "vswr 1.5 → 13.98 dB"]);
        assert_eq!(list[4].sub, "calc · Today 14:02 · 4 rows");
        assert_eq!(list[1].sub, "ext · Yesterday 14:05 · 1 row");
        assert_eq!(list[0].sub, "script · Nov 21 14:05 · 1 row");
        assert!(matches!(&list[4].action, Action::SnapOpen(i) if i == "calc\0= vswr 1.5"));
        for query in ["13.98", "VSWR 13.98 DB"] {
            assert_eq!(rows(&s, query, calc_prefix, now, 0), list[4..]);
        }
    }

    #[test]
    fn list_legacy_snapshot_without_rows_shows_only_input() {
        let (s, err) = Snapshots::from_json(r#"{"items":[{"input":"= 1+2","kind":"calc","at":0,"rows":[]}]}"#);
        assert!(err.is_none());
        let list = rows(&s, "", "=", 0, 0);
        assert_eq!(list[0].name, "= 1+2");
        assert_eq!(list[0].sub, "calc · Today 00:00 · 0 rows");
    }

    #[test]
    fn list_keeps_result_visible_after_clipping_long_input() {
        let input = "x".repeat(NAME_CHARS + 1);
        let mut s = Snapshots::default();
        assert!(s.add(&format!("mipi {input}"), "ext", r("output"), 0));
        assert!(rows(&s, "", "=", 0, 0)[0].name.ends_with("… → output"));
    }

    #[test]
    fn empty_list_guide() {
        let r = rows(&Snapshots::default(), "", "=", 0, 0);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].name, "No saved results");
        assert_eq!(r[0].sub, "Press Ctrl+S on a result to save it");
        assert_eq!(r[0].kind, None);
    }

    #[test]
    fn view_and_copy_all() {
        let mut s = Snapshots::default();
        s.add("= a", "calc", vec![SnapRow::new("n".into(), "s".into(), "cc".into()), SnapRow::new("m".into(), "t".into(), "dd".into())], 1);
        let e = s.get("= a").unwrap();
        let v = view_rows(e, |_| false);
        assert_eq!(v[1].action, Action::Copy("dd".into()));
        assert_eq!(Snapshots::copy_all(&e.rows), "n\ts\nm\tt");
    }
}
