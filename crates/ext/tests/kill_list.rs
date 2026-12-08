//! 同梱の`kill.js`から作るkillのモードの行が, 本体が作っていた`k`の行と同じかを比べる.
//! 期待する行は, 本体の行を作るコード(`router.rs`, `kill.rs`)を消す前に, 同じ入力で両方が一致したときの値を書き写したもの.

use hikidashi_core::catalog::Kind;
use hikidashi_core::kill;
use hikidashi_core::learn::Learn;
use hikidashi_core::router::{self, Icon, Row};
use hikidashi_core::scripts::ListCache;
use hikidashi_ext::presentation::{apply_list_style, list_entry};
use hikidashi_ext::{
    ActionEffect, CalendarEvent, CalendarRange, CalendarStatus, ClipboardEntry, ExplorerProcess, ExtHost, ExtItem, ListOptions, Process,
    RunCommand, RunError, RunResult, Services,
};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

const EXPLORER_PATH: &str = r"C:\Windows\explorer.exe";

/// 作り物のPC. `windows`は列挙順の(PID, タイトル). `explorer`はExplorerについて本体が選んだ操作.
struct Machine {
    procs: Vec<(u32, &'static str, String)>,
    windows: Vec<(u32, String)>,
    folders: Vec<(u32, String)>,
    descriptions: Vec<(String, String)>,
    explorer: &'static str,
}

impl Machine {
    fn describe(&self, path: &str) -> Option<String> {
        self.descriptions.iter().find(|(p, _)| p == path).map(|(_, d)| d.clone())
    }

    /// 拡張に渡すプロセス(`winlist::extension_processes`と同じ組み立て)
    fn processes(&self) -> Vec<(Process, Vec<usize>)> {
        let description = |path: &str| kill::description(path, |path| self.describe(path)).unwrap_or_default();
        let mut out: Vec<_> = self.procs.iter().filter(|(pid, exe, _)| kill::listed_process(*pid, exe, 1)).map(|(pid, exe, path)| {
            let (order, titles) = self.windows.iter().enumerate().filter(|(_, (p, _))| p == pid)
                .map(|(i, (_, title))| (i, title.clone())).unzip();
            (Process { pid: *pid, name: exe.to_string(), path: path.clone(), titles, description: description(path),
                explorer: None, started_at: Some(1) }, order)
        }).collect();
        let mut folder_pids: Vec<_> = self.folders.iter().map(|(pid, _)| *pid).collect();
        folder_pids.dedup();
        for pid in folder_pids {
            let (order, titles) = self.folders.iter().enumerate().filter(|(_, (p, _))| *p == pid)
                .map(|(i, (_, title))| (i, title.clone())).unzip();
            out.push((Process { pid, name: "Explorer.EXE".into(), path: EXPLORER_PATH.into(), titles,
                description: description(EXPLORER_PATH),
                explorer: Some(ExplorerProcess { action: self.explorer, folders: self.folders.len() }), started_at: Some(1) }, order));
        }
        out
    }
}

struct FakeServices(Vec<(Process, Vec<usize>)>);

fn copy_process(p: &Process) -> Process {
    Process {
        pid: p.pid, name: p.name.clone(), path: p.path.clone(), titles: p.titles.clone(), description: p.description.clone(),
        explorer: p.explorer.as_ref().map(|e| ExplorerProcess { action: e.action, folders: e.folders }), started_at: p.started_at,
    }
}

impl Services for FakeServices {
    fn clipboard_history(&self, _: usize) -> Vec<ClipboardEntry> {
        vec![]
    }
    fn calendar_events(&self, _: CalendarRange) -> Vec<CalendarEvent> {
        vec![]
    }
    fn calendar_status(&self) -> CalendarStatus {
        CalendarStatus { read_at: 0, reading: false, error: String::new() }
    }
    fn processes(&self) -> Vec<Process> {
        self.0.iter().map(|(p, _)| copy_process(p)).collect()
    }
    fn processes_in_window_order(&self) -> Vec<(Process, Vec<usize>)> {
        self.0.iter().map(|(p, order)| (copy_process(p), order.clone())).collect()
    }
    fn run(&self, _: &RunCommand, _: Instant, _: &AtomicBool) -> Result<RunResult, RunError> {
        Ok(RunResult::default())
    }
    fn local_now(&self) -> i64 {
        0
    }
}

fn kill_host(machine: &Machine) -> ExtHost {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../extensions");
    ExtHost::start(vec![dir], None).with_services(Arc::new(FakeServices(machine.processes())))
}

fn read_items(host: &ExtHost) -> (Vec<ExtItem>, ListOptions) {
    let result = host.items("kill", None).recv().unwrap();
    (result.rows.unwrap(), result.options)
}

/// 見比べる中身(1行目, 2行目, 太字, しるし, アイコン, 学習のキー)
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    name: String,
    sub: String,
    sub_bold: Vec<(u32, u32)>,
    positions: Vec<u32>,
    tag: String,
    warn: bool,
    icon: Icon,
    learn_key: Option<String>,
}

fn shown(row: &Row) -> Shown {
    Shown {
        name: row.name.clone(), sub: row.sub.clone(), sub_bold: row.sub_bold.clone(), positions: row.positions.clone(),
        tag: row.tag().to_string(), warn: row.warn, icon: row.icon.clone(), learn_key: row.learn_key.clone(),
    }
}

#[allow(clippy::too_many_arguments)]
fn r(name: &str, sub: &str, sub_bold: &[(u32, u32)], positions: &[u32], tag: &str, warn: bool, icon: Icon, learn_key: &str) -> Shown {
    Shown {
        name: name.into(), sub: sub.into(), sub_bold: sub_bold.to_vec(), positions: positions.to_vec(), tag: tag.into(), warn, icon,
        learn_key: Some(learn_key.into()),
    }
}

/// `kill.js`の行を本体の一覧の照合で絞った行と, 開いたときに選ぶ行
fn new_rows(items: &[ExtItem], options: &ListOptions, cache: &ListCache, learn: &Learn, query: &str) -> (Vec<Shown>, Option<usize>) {
    let boost = learn.for_query(query, 0);
    let shown: Vec<_> = cache.rows_with_indices(query, Default::default(), &boost, |_| true).into_iter().map(|(index, mut row)| {
        apply_list_style(&mut row, &items[index].style, true);
        shown(&row)
    }).collect();
    let (_, selected) = options.position(shown.len(), router::VISIBLE_ROWS, query.trim().is_empty(), None);
    (shown, selected)
}

fn sample() -> Machine {
    let notepad = r"C:\Windows\notepad.exe".to_string();
    let word = r"C:\Office\WINWORD.EXE".to_string();
    Machine {
        procs: vec![
            (10, "notepad.exe", notepad.clone()),
            (20, "worker.exe", String::new()),
            (11, "notepad.exe", notepad.clone()),
            (30, "WINWORD.EXE", word.clone()),
            (40, "sync.exe", r"C:\Tools\sync.exe".into()),
            (2, "explorer.exe", EXPLORER_PATH.into()),
            (50, "explorer.exe", EXPLORER_PATH.into()),
        ],
        windows: vec![
            (11, "b.txt - Notepad".into()),
            (30, "てすと結果.docx - Word".into()),
            (10, "a.txt - Notepad".into()),
            (11, "c.txt - Notepad".into()),
        ],
        folders: vec![(50, "ダウンロード".into()), (50, "Documents".into())],
        descriptions: vec![
            (notepad, "Notepad".into()),
            (word, "Microsoft Word".into()),
            (EXPLORER_PATH.into(), "Windows Explorer".into()),
        ],
        explorer: "close",
    }
}

/// 本体が作っていた`k`の行(打った語ごと). 開いたとき(空欄)は選ばず(K87), 打ったら先頭を選ぶ.
fn expected() -> Vec<(&'static str, Vec<Shown>, Option<usize>)> {
    let word = || Icon::Path(r"C:\Office\WINWORD.EXE".into());
    let notepad = || Icon::Path(r"C:\Windows\notepad.exe".into());
    let explorer = || Icon::Path(EXPLORER_PATH.into());
    let notepad_sub = "notepad.exe ×2 · b.txt - Notepad, a.txt - Notepad +1";
    let explorer_sub = "Closes 2 folder windows · desktop and taskbar stay";
    let word_sub = "WINWORD.EXE · てすと結果.docx - Word";
    vec![
        ("", vec![
            r("Microsoft Word", word_sub, &[], &[], "kill", true, word(), "proc:winword.exe"),
            r("Notepad", notepad_sub, &[], &[], "kill 2", true, notepad(), "proc:notepad.exe"),
            r("Windows Explorer", explorer_sub, &[], &[], "close", true, explorer(), "proc:explorer.exe"),
            r("sync.exe", "sync.exe · No window", &[], &[], "kill", true, Icon::Path(r"C:\Tools\sync.exe".into()), "proc:sync.exe"),
            r("worker.exe", "worker.exe · No window", &[], &[], "kill", true, Icon::Kind(Kind::Process), "proc:worker.exe"),
        ], None),
        ("no", vec![
            r("Notepad", notepad_sub, &[], &[0, 1], "kill 2", true, notepad(), "proc:notepad.exe"),
            r("Microsoft Word", word_sub, &[], &[], "kill", true, word(), "proc:winword.exe"),
            r("Windows Explorer", explorer_sub, &[], &[2, 4], "close", true, explorer(), "proc:explorer.exe"),
        ], Some(0)),
        ("ntp", vec![
            r("Notepad", notepad_sub, &[], &[0, 2, 4], "kill 2", true, notepad(), "proc:notepad.exe"),
        ], Some(0)),
        // 窓のタイトルの一致と日本語のタイトルのローマ字は, 2行目の先頭にそのタイトルを太字で出す.
        ("c.txt", vec![
            r("Notepad", "notepad.exe ×2 · c.txt - Notepad, b.txt - Notepad +1", &[(17, 32)], &[], "kill 2", true, notepad(), "proc:notepad.exe"),
        ], Some(0)),
        ("tesuto", vec![
            r("Microsoft Word", word_sub, &[(14, 31)], &[], "kill", true, word(), "proc:winword.exe"),
        ], Some(0)),
    ]
}

#[test]
fn kill_extension_rows_match_the_built_in_kill_rows() {
    let machine = sample();
    let host = kill_host(&machine);
    let (items, options) = read_items(&host);
    let cache = ListCache::for_processes(items.iter().map(list_entry).collect());
    let mut learned = Learn::default();
    learned.record("t", "proc:sync.exe", 0);
    for learn in [Learn::default(), learned] {
        for (query, rows, selected) in expected() {
            assert_eq!(new_rows(&items, &options, &cache, &learn, query), (rows, selected), "{query}");
        }
    }
}

#[test]
fn explorer_rows_keep_their_action_tag_and_subtitle() {
    for (action, tag, subtitle) in [
        ("close", "close", "Closes 1 folder window · desktop and taskbar stay"),
        ("kill", "kill", "Not responding · ends folder windows only · desktop and taskbar stay"),
        ("restart", "restart", "Not responding · restarts Explorer · desktop and taskbar disappear for a few seconds"),
    ] {
        let machine = Machine {
            procs: vec![], windows: vec![], folders: vec![(11, "ダウンロード".into())],
            descriptions: vec![(EXPLORER_PATH.into(), "エクスプローラー".into())], explorer: action,
        };
        let host = kill_host(&machine);
        let (items, options) = read_items(&host);
        let cache = ListCache::for_processes(items.iter().map(list_entry).collect());
        for query in ["", "ダウンロード", "explorer.exe"] {
            let (rows, _) = new_rows(&items, &options, &cache, &Learn::default(), query);
            let expected = r("エクスプローラー", subtitle, &[], &[], tag, true, Icon::Path(EXPLORER_PATH.into()), "proc:explorer.exe");
            assert_eq!(rows.len(), 1, "{action} {query}");
            assert_eq!(Shown { positions: vec![], ..rows[0].clone() }, expected, "{action} {query}");
        }
    }
}

#[test]
fn kill_extension_returns_every_pid_of_the_row() {
    let machine = sample();
    let host = kill_host(&machine);
    let (items, _) = read_items(&host);
    let notepad = items.iter().find(|item| item.id == "notepad.exe").unwrap();
    let outcome = host.run_action("kill", 0, notepad).recv().unwrap().result.unwrap();
    assert_eq!(outcome.effect, Some(ActionEffect::Kill(vec![10, 11])));
    assert!(outcome.close);
}

/// 300個のプロセス(それぞれ窓のタイトル0〜3個)
fn many() -> Machine {
    const WORDS: &[&str] = &["report", "会議資料", "定例", "budget", "design", "見積", "memo", "plan", "検討", "summary"];
    let mut seed = 88172645463325252_u64;
    let mut random = |len: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % len as u64) as usize
    };
    let mut machine = Machine { procs: vec![], windows: vec![], folders: vec![], descriptions: vec![], explorer: "close" };
    for i in 0..300u32 {
        let pid = 100 + i;
        // 同じexeのプロセスも混ぜる.
        let exe: &'static str = Box::leak(format!("app{:03}.exe", i % 240).into_boxed_str());
        let path = format!(r"C:\Apps\{exe}");
        if i % 3 != 0 {
            machine.descriptions.push((path.clone(), format!("{} Tool {i}", WORDS[random(WORDS.len())])));
        }
        machine.procs.push((pid, exe, path));
        for n in 0..random(4) {
            machine.windows.push((pid, format!("{}_{}_{n}.docx - {exe}", WORDS[random(WORDS.len())], WORDS[random(WORDS.len())])));
        }
    }
    machine
}

fn median(mut times: [Duration; 9]) -> Duration {
    times.sort_unstable();
    times[times.len() / 2]
}

/// 本体が`k`の行を作っていたときは, 同じ絞り込みが0.3〜0.7msだった(消す前に測った中央値).
/// 前は「本体の1.5倍か2msまで」を見ていたので, 本体の時間がそのくらいのときの上限の2msを見る.
#[test]
fn kill_extension_list_is_fast_enough() {
    let machine = many();
    let host = kill_host(&machine);
    let learn = Learn::default();
    for attempt in 1..=3 {
        let mut report = String::new();
        let mut passed = true;
        let mut items_times = [Duration::ZERO; 9];
        let mut read = None;
        for time in &mut items_times {
            let start = Instant::now();
            read = Some(read_items(&host));
            *time = start.elapsed();
        }
        let (items, _) = read.unwrap();
        assert_eq!(items.len(), 240);
        let items_median = median(items_times);
        report.push_str(&format!("items 中央値 {:.2}ms, 上限 50ms\n", items_median.as_secs_f64() * 1000.0));
        passed &= items_median <= Duration::from_millis(50);
        let cache = ListCache::for_processes(items.iter().map(list_entry).collect());
        for query in ["re", "me", "rep", "kai"] {
            let mut new_times = [Duration::ZERO; 9];
            for new_time in &mut new_times {
                let start = Instant::now();
                let boost = learn.for_query(query, 0);
                let new: Vec<_> = cache.rows_with_indices(query, Default::default(), &boost, |_| true).into_iter()
                    .map(|(index, mut row)| {
                        apply_list_style(&mut row, &items[index].style, true);
                        row
                    }).collect();
                *new_time = start.elapsed();
                std::hint::black_box(new);
            }
            let new = median(new_times);
            report.push_str(&format!("{query} kill.js {:.3}ms\n", new.as_secs_f64() * 1000.0));
            passed &= new <= Duration::from_millis(2);
        }
        print!("{attempt}回目\n{report}");
        if passed {
            return;
        }
        assert!(attempt < 3, "killの一覧が遅くなりました. Raspberry Piがほかの作業で忙しくないときにもう一度\n{report}");
    }
}
