//! 同梱の`calendar.js`と`clipboard.js`が作る行が, 本体が作っていた`cal`と`cb`の行と同じかを比べる.
//! 期待する行は, 本体の行を作るコードを消す前に, 同じ入力で本体の行と拡張の行が一致したときの値を書き写したもの.

use hikidashi_core::calendar::{self, Event};
use hikidashi_core::clip::{ClipHistory, ClipKind};
use hikidashi_core::catalog::Item;
use hikidashi_core::router::{row_value, Action, Icon, Row, RowKind, RowLookup, Source, VISIBLE_ROWS};
use hikidashi_ext::presentation::{enter_runs_action, history_menu_row, menu_action, menu_extras};
use hikidashi_ext::{
    ActionEffect, CalendarEvent, CalendarRange, CalendarStatus, ClipboardEntry, ClipboardHistoryEffect, ExtHost, ExtMeta, ExtRow,
    Process, RowIcon, RunCommand, RunError, RunResult, SearchResult, Services,
};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DAY: i64 = 86_400;
const H: i64 = 3600;
const JST: i64 = 9 * H;
/// 2026-12-02(水)の0時(現地の秒)
const WED: i64 = 20_789 * DAY;
/// 現地の2026-12-02 13:20
const NOW_LOCAL: i64 = WED + 13 * H + 20 * 60;
const NOW: u64 = (NOW_LOCAL - JST) as u64;

/// 作り物のPC
struct Machine {
    events: Vec<Event>,
    status: (u64, bool, String),
    clips: ClipHistory,
}

impl Services for Machine {
    fn clipboard_history(&self, limit: usize) -> Vec<ClipboardEntry> {
        // 本体(`ext_services.rs`)と同じ組み立て
        self.clips.entries().iter().take(limit).map(|entry| {
            let (text, files, available) = match &entry.kind {
                ClipKind::Text(text) => (text.clone(), vec![], true),
                ClipKind::Files(files) => (String::new(), files.clone(), files.iter().all(|path| exists(path))),
            };
            ClipboardEntry { id: entry.id, available, text, files, at: entry.at }
        }).collect()
    }
    fn calendar_events(&self, range: CalendarRange) -> Vec<CalendarEvent> {
        calendar::events_in_range(&self.events, range.from, range.until).into_iter().map(|event| CalendarEvent {
            id: event.entry_id.clone(), subject: event.subject.clone(), location: event.location.clone(),
            start: calendar::local_iso_minute(event.start), end: calendar::local_iso_minute(event.end), all_day: event.all_day,
        }).collect()
    }
    fn calendar_status(&self) -> CalendarStatus {
        let (read_at, reading, error) = self.status.clone();
        CalendarStatus { read_at, reading, error }
    }
    fn processes(&self) -> Vec<Process> {
        vec![]
    }
    fn run(&self, _: &RunCommand, _: Instant, _: &AtomicBool) -> Result<RunResult, RunError> {
        Ok(RunResult::default())
    }
    fn local_now(&self) -> i64 {
        NOW_LOCAL
    }
    fn utc_offset(&self) -> i64 {
        JST
    }
}

fn exists(path: &str) -> bool {
    !path.contains("gone")
}

fn host(machine: Machine) -> ExtHost {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../extensions");
    ExtHost::start(vec![dir], None).with_services(Arc::new(machine))
}

fn meta(host: &ExtHost, name: &str) -> ExtMeta {
    host.list().into_iter().find(|meta| meta.name == name).unwrap()
}

fn search(host: &ExtHost, meta: &ExtMeta, query: &str) -> SearchResult {
    let result = host.search_extension(meta, query, None, 1).recv().unwrap();
    assert!(!result.failed && result.warnings.is_empty(), "{query}: {:?} {:?}", result.warnings, result.rows.first().map(|row| &row.title));
    result
}

/// 見比べる中身(1行目, 2行目, 薄い字, しるし, アイコン, Enterで何かするか, 操作に渡すもの).
/// 操作に渡すものは, 予定なら`OutlookのID|Copyの文`, 履歴なら履歴のID.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    name: String,
    sub: String,
    dim: bool,
    tag: String,
    warn: bool,
    icon: Icon,
    enter: bool,
    key: String,
}

/// 一覧と, 開いたときの(上の行, 選ぶ行)と, 下の帯(文, 警告の色か)
#[derive(Debug, PartialEq)]
struct View {
    rows: Vec<Shown>,
    position: Option<(usize, usize)>,
    status: Option<(String, bool)>,
}

#[allow(clippy::too_many_arguments)]
fn r(name: impl Into<String>, sub: impl Into<String>, dim: bool, tag: &str, warn: bool, icon: Icon, enter: bool, key: impl Into<String>) -> Shown {
    Shown { name: name.into(), sub: sub.into(), dim, tag: tag.into(), warn, icon, enter, key: key.into() }
}

fn view(rows: Vec<Shown>, position: Option<(usize, usize)>, status: Option<(&str, bool)>) -> View {
    View { rows, position, status: status.map(|(text, warn)| (text.into(), warn)) }
}

fn new_shown(name: &str, row: &ExtRow) -> Shown {
    let icon = match &row.style.icon {
        Some(RowIcon::Calendar) => Icon::Calendar,
        Some(RowIcon::Clipboard) => Icon::Clip,
        Some(RowIcon::File(path)) => Icon::Path(path.clone()),
        Some(RowIcon::Window) => Icon::Kind(hikidashi_core::catalog::Kind::Window),
        Some(RowIcon::Add) => Icon::Symbol(hikidashi_core::router::Sym::Add),
        Some(RowIcon::Calc) | None => Icon::Calc,
    };
    // 本体(`ext.rs`の`make_row`)と同じく, しるしを書かなければコピーの`copy`か空
    let (tag, warn) = row.style.tag.as_ref().map_or_else(
        || ((if row.copy.is_empty() { "" } else { "copy" }).to_string(), false),
        |tag| (tag.text.clone(), tag.warn),
    );
    let key = match name {
        "calendar" if !row.actions.is_empty() => {
            let (_, id) = row.id.split_once(' ').unwrap();
            format!("{id}|{}", row.copies[0].text)
        }
        "clipboard" => row.id.clone(),
        _ => String::new(),
    };
    Shown {
        name: row.title.clone(), sub: row.subtitle.clone(), dim: row.style.dim, tag, warn, icon,
        enter: enter_runs_action(row), key,
    }
}

fn new_view(name: &str, result: &SearchResult) -> View {
    let rows: Vec<_> = result.rows.iter().map(|row| new_shown(name, row)).collect();
    let position = (!rows.is_empty()).then(|| {
        let (top, selected) = result.options.position(rows.len(), VISIBLE_ROWS, true, None);
        (top, selected.unwrap())
    });
    let status = result.options.status.clone().map(|text| (text, result.options.status_warn));
    View { rows, position, status }
}

/// 全角の空白(U+3000)
fn wide_space() -> String {
    char::from_u32(0x3000).unwrap().to_string()
}

fn room_c() -> String {
    format!("Ｒｏｏｍ{}Ｃ", wide_space())
}

fn ev(subject: &str, location: &str, start: i64, minutes: i64) -> Event {
    Event { subject: subject.into(), location: location.into(), start, end: start + minutes * 60, all_day: false, entry_id: format!("id-{subject}") }
}

/// 終わった予定, 終日, 場所なし, 日本語, 前の日から続く予定, 同じIDの繰り返し, 件名なしで長さ0
fn events() -> Vec<Event> {
    let mut weekly = ev("Weekly sync", "", WED - 7 * DAY + 11 * H, 30);
    weekly.entry_id = "id-weekly".into();
    let mut weekly_today = ev("Weekly sync", "", WED + 11 * H, 30);
    weekly_today.entry_id = "id-weekly".into();
    vec![
        ev("Yesterday review", "会議室B", WED - DAY + 9 * H, 60),
        ev("朝会", "", WED + 9 * H, 15),
        ev("Design review", "Room A", WED + 13 * H, 60),
        Event { subject: "休み".into(), location: String::new(), start: WED, end: WED + DAY, all_day: true, entry_id: "id-休み".into() },
        ev("定例 Design", "会議室A", WED + DAY + 10 * H, 90),
        ev("Old design", "Room B", WED - 8 * DAY + 10 * H, 30),
        ev("Planning", &room_c(), WED + 10 * DAY + 14 * H, 120),
        ev("Night shift", "  ", WED - 2 * H, 240),
        weekly,
        weekly_today,
        ev("  ", "Lobby", WED + 3 * DAY + 8 * H, 0),
    ]
}

/// 文字, 複数行, 長い文字, ファイル1つと複数, 消えたファイル, 去年の文字
fn clips() -> ClipHistory {
    let mut history = ClipHistory::default();
    let at = |ago: i64| (NOW as i64 - ago) as u64;
    history.add(ClipKind::Text("Last year note".into()), at(400 * DAY));
    history.add(ClipKind::Files(vec![r"C:\gone\x.txt".into()]), at(5 * DAY));
    history.add(ClipKind::Text(format!("\n  {}", "あ".repeat(150))), at(DAY + 2 * H));
    history.add(ClipKind::Files(vec![r"C:\work\見積.xlsx".into(), r"C:\work\b.txt".into(), r"C:\work\c.txt".into()]), at(13 * H + 25 * 60));
    history.add(ClipKind::Files(vec![r"C:\work\docs\".into()]), at(2 * H));
    history.add(ClipKind::Text("first line\r\nsecond\r\n".into()), at(3 * 60));
    history.add(ClipKind::Text("E2E-CB-7716 クリップ".into()), at(10));
    history
}

/// `cal `だけのときの一覧(全部の予定を読めたとき)
fn listed() -> Vec<Shown> {
    let c = Icon::Calendar;
    vec![
        r("11:00 Weekly sync", "Wed 11/25 · 30 min", true, "Outlook", false, c.clone(), true, "id-weekly|11/25 (Wed) 11:00-11:30 Weekly sync"),
        r("9:00 Yesterday review", "Yesterday · 会議室B · 60 min", true, "Outlook", false, c.clone(), true, "id-Yesterday review|12/1 (Tue) 9:00-10:00 Yesterday review @ 会議室B"),
        r("22:00 Night shift", "Yesterday · 4 h", true, "Outlook", false, c.clone(), true, "id-Night shift|12/1 (Tue) 22:00-2:00 Night shift"),
        r("All day 休み", "Today", false, "Outlook", false, c.clone(), true, "id-休み|12/2 (Wed) All day 休み"),
        r("9:00 朝会", "Today · 15 min", true, "Outlook", false, c.clone(), true, "id-朝会|12/2 (Wed) 9:00-9:15 朝会"),
        r("11:00 Weekly sync", "Today · 30 min", true, "Outlook", false, c.clone(), true, "id-weekly|12/2 (Wed) 11:00-11:30 Weekly sync"),
        r("13:00 Design review", "Today · Room A · 60 min", false, "Outlook", false, c.clone(), true, "id-Design review|12/2 (Wed) 13:00-14:00 Design review @ Room A"),
        r("10:00 定例 Design", "Tomorrow · 会議室A · 1 h 30 min", false, "Outlook", false, c.clone(), true, "id-定例 Design|12/3 (Thu) 10:00-11:30 定例 Design @ 会議室A"),
        r("8:00", "12/5 (Sat) · Lobby", false, "Outlook", false, c.clone(), true, "id-  |12/5 (Sat) 8:00-8:00 @ Lobby"),
        r("14:00 Planning", format!("12/12 (Sat) · {} · 2 h", room_c()), false, "Outlook", false, c, true, format!("id-Planning|12/12 (Sat) 14:00-16:00 Planning @ {}", room_c())),
    ]
}

/// `cal design`の一覧(終わったものも出し, 始まる順)
fn design() -> Vec<Shown> {
    let c = Icon::Calendar;
    vec![
        r("10:00 Old design", "Tue 11/24 · Room B · 30 min", true, "Outlook", false, c.clone(), true, "id-Old design|11/24 (Tue) 10:00-10:30 Old design @ Room B"),
        r("13:00 Design review", "Today · Room A · 60 min", false, "Outlook", false, c.clone(), true, "id-Design review|12/2 (Wed) 13:00-14:00 Design review @ Room A"),
        r("10:00 定例 Design", "Tomorrow · 会議室A · 1 h 30 min", false, "Outlook", false, c, true, "id-定例 Design|12/3 (Thu) 10:00-11:30 定例 Design @ 会議室A"),
    ]
}

fn note(name: &str, sub: &str, warn: bool) -> Vec<Shown> {
    vec![r(name, sub, false, "", warn, Icon::Calendar, false, "")]
}

fn calendar_cases() -> Vec<(&'static str, Machine, Vec<(String, View)>)> {
    let machine = |events: Vec<Event>, status: (u64, bool, &str)| Machine {
        events, status: (status.0, status.1, status.2.into()), clips: ClipHistory::default(),
    };
    let read_today = (WED + 9 * H + 5 * 60 - JST) as u64;
    let read_yesterday = (WED - DAY + 18 * H - JST) as u64;
    let updating = Some(("Updating from Outlook…", false));
    let failed_today = Some(("Could not read Outlook · showing appointments read at 09:05", true));
    let failed_yesterday = Some(("Could not read Outlook · showing appointments read at 12/1 18:00", true));
    let all = listed();
    let c = Icon::Calendar;
    vec![
        ("normal", machine(events(), (read_today, false, "")), vec![
            ("".into(), view(all.clone(), Some((3, 3)), None)),
            ("design".into(), view(design(), Some((0, 0)), None)),
            ("会議室 a".into(), view(vec![all[1].clone(), all[7].clone()], Some((0, 0)), None)),
            (format!("ＤＥＳＩＧＮ{}ｒｅｖｉｅｗ", wide_space()), view(vec![all[6].clone()], Some((0, 0)), None)),
            ("room c".into(), view(vec![all[9].clone()], Some((0, 0)), None)),
            ("zzz".into(), view(vec![], None, None)),
        ]),
        ("updating", machine(events(), (read_today, true, "")), vec![
            ("".into(), view(all.clone(), Some((3, 3)), updating)),
            ("design".into(), view(design(), Some((0, 0)), updating)),
        ]),
        ("failed today", machine(events(), (read_today, false, "Could not start or connect to Outlook")), vec![
            ("".into(), view(all.clone(), Some((3, 3)), failed_today)),
        ]),
        ("failed yesterday", machine(events(), (read_yesterday, false, "Could not start or connect to Outlook")), vec![
            ("".into(), view(all.clone(), Some((3, 3)), failed_yesterday)),
            ("zzz".into(), view(vec![], None, failed_yesterday)),
        ]),
        // 全部終わっていれば最後の予定を選ぶ
        ("all ended", machine(events()[..2].to_vec(), (read_today, false, "")), vec![
            ("".into(), view(vec![all[1].clone(), r("9:00 朝会", "Today · 15 min", true, "Outlook", false, c, true, "id-朝会|12/2 (Wed) 9:00-9:15 朝会")], Some((1, 1)), None)),
        ]),
        ("reading", machine(vec![], (0, true, "")), vec![
            ("".into(), view(note("Reading Outlook…", "", false), Some((0, 0)), None)),
            ("design".into(), view(note("Reading Outlook…", "", false), Some((0, 0)), None)),
        ]),
        ("not available", machine(vec![], (0, false, "Outlook is not installed")), vec![
            ("".into(), view(note("Outlook is not available", "Outlook is not installed", true), Some((0, 0)), None)),
        ]),
        ("empty", machine(vec![], (read_today, false, "")), vec![
            ("".into(), view(note("No appointments in the past 7 days or the next 14 days", "", false), Some((0, 0)), None)),
            ("design".into(), view(vec![], None, None)),
        ]),
    ]
}

fn clipboard_cases() -> Vec<(&'static str, View)> {
    let clip = || Icon::Clip;
    let text = r("E2E-CB-7716 クリップ", "Text · just now", false, "paste", false, clip(), true, "7");
    let lines = r("first line", "Text · 3 min ago · 2 lines", false, "paste", false, clip(), true, "6");
    let folder = r("docs", r"File · 2 h ago · C:\work", false, "paste", false, Icon::Path(r"C:\work\docs\".into()), true, "5");
    let files = r("見積.xlsx +2", r"File · yesterday · C:\work", false, "paste", false, Icon::Path(r"C:\work\見積.xlsx".into()), true, "4");
    let long = r(format!("{}…", "あ".repeat(100)), "Text · yesterday", false, "paste", false, clip(), true, "3");
    let gone = r("x.txt", r"Unavailable · Nov 27 · C:\gone", false, "paste", false, clip(), true, "2");
    let old = r("Last year note", "Text · Oct 28, 2025", false, "paste", false, clip(), true, "1");
    vec![
        ("", view(vec![text.clone(), lines.clone(), folder, files.clone(), long, gone.clone(), old], Some((0, 0)), None)),
        ("first", view(vec![lines], Some((0, 0)), None)),
        ("見積 WORK", view(vec![files], Some((0, 0)), None)),
        (r"c:\gone", view(vec![gone], Some((0, 0)), None)),
        ("e2e-cb-7716", view(vec![text], Some((0, 0)), None)),
        ("zzz", view(vec![], None, None)),
    ]
}

#[test]
fn calendar_and_clipboard_extension_rows_match_the_built_in_rows() {
    for (label, machine, cases) in calendar_cases() {
        let host = host(machine);
        let meta = meta(&host, "calendar");
        for (query, expected) in cases {
            assert_eq!(new_view("calendar", &search(&host, &meta, &query)), expected, "{label} {query:?}");
        }
    }
    let host = host(Machine { events: vec![], status: (0, false, String::new()), clips: clips() });
    let meta = meta(&host, "clipboard");
    for (query, expected) in clipboard_cases() {
        assert_eq!(new_view("clipboard", &search(&host, &meta, query)), expected, "clipboard {query:?}");
    }
}

#[test]
fn calendar_and_clipboard_rows_run_the_same_operations() {
    let machine = Machine { events: events(), status: (0, false, String::new()), clips: clips() };
    let host = host(machine);
    let calendar = search(&host, &meta(&host, "calendar"), "design review");
    let row = &calendar.rows[0];
    let outcome = host.run_action("calendar", 0, row).recv().unwrap().result.unwrap();
    assert_eq!(outcome.effect, Some(ActionEffect::CalendarOpen("id-Design review".into())));
    // →のメニュー: 本体のときと同じくOpen in OutlookとCopyだけ
    let mut menu: Vec<_> = row.actions.iter().enumerate()
        .filter_map(|(i, action)| menu_action("calendar", i, &action.title)).map(|(title, _)| title.to_string()).collect();
    menu.extend(row.copies.iter().map(|copy| copy.label.clone()));
    assert_eq!(menu, ["Open in Outlook", "Copy"]);
    assert_eq!(menu_extras("calendar"), (false, false));

    let clipboard = search(&host, &meta(&host, "clipboard"), "first");
    let row = &clipboard.rows[0];
    let id: u64 = row.id.parse().unwrap();
    for (index, effect) in [ClipboardHistoryEffect::Paste(id), ClipboardHistoryEffect::Copy(id), ClipboardHistoryEffect::Delete(id)].into_iter().enumerate() {
        let outcome = host.run_action("clipboard", index, row).recv().unwrap().result.unwrap();
        assert_eq!(outcome.effect, Some(ActionEffect::ClipboardHistory(effect)));
    }
    // Enterの貼り付けはメニューに出さない
    let menu: Vec<_> = row.actions.iter().enumerate().filter_map(|(i, action)| menu_action("clipboard", i, &action.title)).map(|(title, _)| title).collect();
    assert_eq!(menu, ["Copy", "Delete from history"]);
    assert_eq!(menu_extras("clipboard"), (false, true));
}

/// 本体の履歴から値を引く(画面の側の`RowLookup`の代わり)
struct History(ClipHistory);

impl RowLookup for History {
    fn file_path(&self, _: usize, _: u32) -> Option<String> {
        None
    }

    fn item(&self, _: Source, _: usize) -> Option<Item> {
        None
    }

    fn clip_text(&self, id: u64) -> Option<String> {
        match &self.0.get(id)?.kind {
            ClipKind::Text(text) => Some(text.clone()),
            ClipKind::Files(_) => None,
        }
    }
}

/// 拡張の行から画面の行を作る(本体の`make_row`と同じく, `copy`は題名でコピーの行)
fn screen_row(row: &ExtRow) -> Row {
    Row {
        name: row.title.clone(), sub: row.subtitle.clone(), sub_bold: vec![], sub_full_path: None, tag: "copy".into(),
        positions: vec![], action: Action::Copy(row.copy.clone()), kind: Some(RowKind::Text), learn_key: None, warn: false,
        icon: Icon::Calc, score: 0, parts: Default::default(),
    }
}

/// 履歴のモードの→のメニューの種類ごとの操作には, 1行目(100字で切った題名)ではなく履歴の全文を渡す.
/// ファイルの項目と, 履歴にもう無い項目は値なし(種類ごとの操作を出さない).
#[test]
fn clipboard_menu_actions_get_the_full_text_from_the_history() {
    let history = History(clips());
    let host = host(Machine { events: events(), status: (0, false, String::new()), clips: clips() });
    let rows = search(&host, &meta(&host, "clipboard"), "").rows;
    let value = |title: &str| {
        let ext_row = rows.iter().find(|row| row.title.contains(title)).unwrap();
        let mut row = screen_row(ext_row);
        history_menu_row("clipboard", &ext_row.id, &mut row, &history);
        (row.kind, row_value(&row, &history))
    };
    assert_eq!(value("first line"), (Some(RowKind::Text), Some("first line\r\nsecond\r\n".into())));
    assert_eq!(value("あ"), (Some(RowKind::Text), Some(format!("\n  {}", "あ".repeat(150)))));
    assert_eq!(value("見積.xlsx"), (None, None));
    assert_eq!(value("x.txt"), (None, None));

    // 履歴にもう無いidは値なし
    let ext_row = rows.iter().find(|row| row.title.starts_with("first line")).unwrap();
    let mut row = screen_row(ext_row);
    history_menu_row("clipboard", &ext_row.id, &mut row, &History(ClipHistory::default()));
    assert_eq!((row.kind, row_value(&row, &history)), (None, None));

    // ほかの拡張の行は変えない
    let mut row = screen_row(ext_row);
    history_menu_row("mipi", &ext_row.id, &mut row, &history);
    assert_eq!(row, screen_row(ext_row));
}

fn median(mut times: [Duration; 9]) -> Duration {
    times.sort_unstable();
    times[times.len() / 2]
}

/// 予定200件と履歴200件
fn many() -> Machine {
    const WORDS: &[&str] = &["report", "会議資料", "定例", "budget", "design", "見積", "memo", "plan", "検討", "summary"];
    let mut events = Vec::new();
    for i in 0..200i64 {
        let start = WED - 7 * DAY + i * 2 * H + (i % 4) * 15 * 60;
        events.push(ev(&format!("{} {} {i}", WORDS[i as usize % 10], WORDS[(i as usize * 7) % 10]), WORDS[(i as usize * 3) % 10], start, 30 + (i % 5) * 30));
    }
    let mut clips = ClipHistory::default();
    for i in 0..200u64 {
        let kind = if i % 4 == 0 {
            ClipKind::Files(vec![format!(r"C:\work\{}_{i}.xlsx", WORDS[i as usize % 10]), format!(r"C:\work\b{i}.txt")])
        } else {
            ClipKind::Text(format!("{} {} {i}\nline two\n{}", WORDS[i as usize % 10], WORDS[(i as usize * 7) % 10], "x".repeat(i as usize)))
        };
        clips.add(kind, NOW - 7 * DAY as u64 + i * 600);
    }
    Machine { events, status: (NOW, false, String::new()), clips }
}

/// 打つたびに呼ぶので, 1回の`search`が1コマ(16ms)に収まること.
/// 本体が行を作っていたときの時間(消す前に測った中央値)は, 予定の空欄が0.8ms, 履歴の空欄が0.4ms.
#[test]
fn calendar_and_clipboard_searches_are_fast_enough() {
    const FRAME: Duration = Duration::from_millis(16);
    let mut report = String::new();
    for attempt in 1..=3 {
        report.clear();
        let mut passed = true;
        let host = host(many());
        for (name, query) in [("calendar", ""), ("calendar", "design"), ("clipboard", ""), ("clipboard", "plan")] {
            let meta = meta(&host, name);
            let mut times = [Duration::ZERO; 9];
            for time in &mut times {
                let start = Instant::now();
                let result = search(&host, &meta, query);
                *time = start.elapsed();
                assert!(!result.rows.is_empty(), "{name} {query}");
            }
            let new = median(times);
            let _ = writeln!(report, "{name} {query:?}: {:.2}ms", new.as_secs_f64() * 1000.0);
            passed &= new <= FRAME;
        }
        print!("{attempt}回目\n{report}");
        if passed {
            return;
        }
    }
    panic!("予定か履歴の検索が1コマ(16ms)を超えました. Raspberry Piがほかの作業で忙しくないときにもう一度\n{report}");
}
