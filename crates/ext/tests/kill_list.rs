//! 同梱の`kill.js`から作るkillのモードの行が, 本体が作る今の`k`の行と同じかを比べる.
//! 今の`k`の行を作るコード(`router.rs`, `kill.rs`)を消すまで, 両方を同じ入力で動かす.

use hikidashi_core::catalog::{Catalog, Item};
use hikidashi_core::config::Config;
use hikidashi_core::kill::{self, ExplorerFolder, Proc, WinInfo};
use hikidashi_core::learn::Learn;
use hikidashi_core::router::{self, Action, Ctx, Env, Icon, Mode, PathKind, Row, Source, Sources};
use hikidashi_core::scripts::ListCache;
use hikidashi_core::search::Prepared;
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

/// 作り物のPC. `windows`は列挙順の(PID, タイトル).
struct Machine {
    procs: Vec<(u32, &'static str, String)>,
    windows: Vec<(u32, String)>,
    folders: Vec<(u32, String)>,
    descriptions: Vec<(String, String)>,
}

impl Machine {
    fn describe(&self, path: &str) -> Option<String> {
        self.descriptions.iter().find(|(p, _)| p == path).map(|(_, d)| d.clone())
    }

    /// 今の`k`の一覧(`winlist::process_items`と同じ組み立て)
    fn old_catalog(&self) -> Catalog {
        let procs = self.procs.iter().map(|(pid, exe, path)| Proc { pid: *pid, exe: exe.to_string(), path: path.clone() }).collect();
        let wins = self.windows.iter().map(|(pid, title)| WinInfo { pid: *pid, title: title.clone() }).collect();
        let mut items = kill::items(procs, wins, 1, |path| self.describe(path));
        let folders: Vec<_> = self.folders.iter().map(|(pid, title)| ExplorerFolder { pid: *pid, title: title.clone(), hung: false }).collect();
        kill::add_explorer(&mut items, &folders, Some(2), false, EXPLORER_PATH.into(), |path| self.describe(path));
        Catalog::new(items)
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
                explorer: Some(ExplorerProcess { action: "close", folders: self.folders.len() }), started_at: Some(1) }, order));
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

struct NoEnv;

impl Env for NoEnv {
    fn expand(&self, path: &str) -> String {
        path.into()
    }
    fn path_kind(&self, _: &str) -> PathKind {
        PathKind::Missing
    }
    fn wsl_unc(&self, _: &str) -> Option<String> {
        None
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
#[derive(Debug, PartialEq)]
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

fn shown(row: &Row, tag: String) -> Shown {
    Shown {
        name: row.name.clone(), sub: row.sub.clone(), sub_bold: row.sub_bold.clone(), positions: row.positions.clone(),
        tag, warn: row.warn, icon: row.icon.clone(), learn_key: row.learn_key.clone(),
    }
}

/// 今の`k`の行と, 開いたときに選ぶ行
fn old_rows(catalog: &Catalog, learn: &Learn, query: &str) -> (Vec<Shown>, Option<usize>) {
    let (config, empty) = (Config::default(), Catalog::new(vec![]));
    let ctx = Ctx {
        config: &config,
        sources: Sources { apps: &empty, bookmarks: &empty, processes: catalog, settings: &empty, system: &empty, commands: &empty, folders: &empty },
        tables: &[], learn, now: 0, env: &NoEnv, user_dict: None,
    };
    let prep = Prepared::new(query.trim(), Default::default());
    let rows = router::build_for_mode(Mode::Kill, query, &ctx, &prep, &[]);
    let shown = rows.iter().map(|row| {
        let item: &Item = match row.action {
            Action::Item { source: Source::Processes, index } => &catalog.items[index],
            _ => panic!("{row:?}"),
        };
        // 右端の数は描くときに足す(`paint.rs`)
        shown(row, kill::counted_tag(item).unwrap_or_else(|| row.tag().to_string()))
    }).collect::<Vec<_>>();
    // `k `だけのときは選ばない(K87). 打ったら先頭を選ぶ.
    let selected = (!query.trim().is_empty() && !shown.is_empty()).then_some(0);
    (shown, selected)
}

/// `kill.js`の行を本体の一覧の照合で絞った行と, 開いたときに選ぶ行
fn new_rows(items: &[ExtItem], options: &ListOptions, cache: &ListCache, learn: &Learn, query: &str) -> (Vec<Shown>, Option<usize>) {
    let boost = learn.for_query(query, 0);
    let shown: Vec<_> = cache.rows_with_indices(query, Default::default(), &boost, |_| true).into_iter().map(|(index, mut row)| {
        apply_list_style(&mut row, &items[index].style, true);
        let tag = row.tag().to_string();
        shown(&row, tag)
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
    }
}

#[test]
fn kill_extension_rows_match_the_built_in_kill_rows() {
    let machine = sample();
    let catalog = machine.old_catalog();
    let host = kill_host(&machine);
    let (items, options) = read_items(&host);
    let cache = ListCache::for_processes(items.iter().map(list_entry).collect());
    let mut learned = Learn::default();
    learned.record("t", "proc:sync.exe", 0);
    for learn in [Learn::default(), learned] {
        for query in ["", "no", "ntp", "c.txt", "tesuto"] {
            let (old, old_selected) = old_rows(&catalog, &learn, query);
            let (new, new_selected) = new_rows(&items, &options, &cache, &learn, query);
            if !query.is_empty() {
                assert!(!old.is_empty(), "{query}: 1行以上出ること");
            }
            assert_eq!(new, old, "{query}");
            assert_eq!(new_selected, old_selected, "{query}");
        }
    }
    // 窓のタイトルの一致と日本語のタイトルのローマ字は, 2行目の先頭にそのタイトルを太字で出す.
    let (title, _) = old_rows(&catalog, &Learn::default(), "c.txt");
    assert_eq!(title[0].sub, "notepad.exe ×2 · c.txt - Notepad, b.txt - Notepad +1");
    assert_eq!(title[0].sub_bold, [(17, 32)]);
    let (romaji, _) = old_rows(&catalog, &Learn::default(), "tesuto");
    assert_eq!(romaji[0].sub, "WINWORD.EXE · てすと結果.docx - Word");
    assert_eq!(romaji[0].sub_bold, [(14, 31)]);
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
    let mut machine = Machine { procs: vec![], windows: vec![], folders: vec![], descriptions: vec![] };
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

#[test]
fn kill_extension_list_is_fast_enough() {
    let machine = many();
    let catalog = machine.old_catalog();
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
            let (mut old_times, mut new_times) = ([Duration::ZERO; 9], [Duration::ZERO; 9]);
            for (old_time, new_time) in old_times.iter_mut().zip(&mut new_times) {
                let start = Instant::now();
                let old = old_rows(&catalog, &learn, query).0;
                *old_time = start.elapsed();
                let start = Instant::now();
                let boost = learn.for_query(query, 0);
                let new: Vec<_> = cache.rows_with_indices(query, Default::default(), &boost, |_| true).into_iter()
                    .map(|(index, mut row)| {
                        apply_list_style(&mut row, &items[index].style, true);
                        row
                    }).collect();
                *new_time = start.elapsed();
                assert_eq!(new.len(), old.len(), "{query}");
            }
            let (old, new) = (median(old_times), median(new_times));
            report.push_str(&format!("{query} 今の`k` {:.3}ms, kill.js {:.3}ms\n", old.as_secs_f64() * 1000.0, new.as_secs_f64() * 1000.0));
            passed &= new.as_secs_f64() <= old.as_secs_f64() * 1.5 || new <= Duration::from_millis(2);
        }
        print!("{attempt}回目\n{report}");
        if passed {
            return;
        }
        assert!(attempt < 3, "killの一覧が遅くなりました. Raspberry Piがほかの作業で忙しくないときにもう一度\n{report}");
    }
}
