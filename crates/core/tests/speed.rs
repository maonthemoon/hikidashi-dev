//! 2026-12-02にRaspberry Piの`cargo test`の設定(`profile.test`)で測った基準は,
//! 9回の最小値で2文字が11.3〜25.5ms, 3文字が11.1〜35.1ms. 上限はその約1.3倍.
//! 検索が遅くなったことに気づくためのテスト. 会社PCの目標(1文字打ってから30ms以内)は直接測らない.

use hikidashi_core::files::{FileQuery, FileTable};
use hikidashi_core::learn::Learn;
use hikidashi_core::router;
use hikidashi_core::sim::load_dict;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const WORDS: &[&str] = &[
    "report", "会議資料", "定例会議", "proposal", "budget", "定例", "design", "spec", "テスト", "image",
    "data", "schematic", "layout", "測定結果", "memo", "plan", "議事録", "フロアプラン", "仕様書", "見積",
    "発注", "評価", "アンテナ", "フィルター", "回路図", "summary", "minutes", "review", "draft", "final",
    "backup", "検討", "報告書", "週報", "月報", "手順書",
];
const EXTENSIONS: &[&str] = &["docx", "xlsx", "pptx", "pdf", "txt", "png", "csv", "s2p", "zip", "msg"];

fn make_table(base: &str, count: usize, random: &mut impl FnMut(usize) -> usize) -> FileTable {
    let mut table = FileTable::new('\\');
    let mut dirs = Vec::new();
    for i in 0..count {
        let word1 = WORDS[random(WORDS.len())];
        let word2 = WORDS[random(WORDS.len())];
        let year = 2020 + random(7);
        let month = 1 + random(12);
        let day = 1 + random(28);
        let ext = EXTENSIONS[random(EXTENSIONS.len())];
        let mut name = format!("{word1}_{word2}_{year}{month:02}{day:02}.{ext}");
        let parent = if i == 0 {
            name = format!("{base}\\{name}");
            None
        } else {
            Some(dirs[random(dirs.len())])
        };
        let is_dir = i % 15 == 0;
        let id = table.push(parent, &name, is_dir, 0);
        if is_dir {
            dirs.push(id);
        }
    }
    table.shrink();
    table
}

#[test]
fn ranked_file_search_speed() {
    let mut seed = 88172645463325252_u64;
    let mut random = |len: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % len as u64) as usize
    };
    let tables = [make_table(r"C:\Users\me", 50_000, &mut random), make_table(r"C:\Users\me\Box", 100_000, &mut random)];
    let dict_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/SKK-JISYO.L");
    let dict = load_dict(&dict_path).unwrap();
    let cancel = AtomicBool::new(false);
    let learn = Learn::default();

    for attempt in 1..=3 {
        let mut passed = true;
        let mut report = String::new();
        for (queries, limit_ms) in [(["ka", "re", "te", "mi"], 34), (["kai", "rep", "tei", "spe"], 46)] {
            for q in queries {
                let mut times = [Duration::ZERO; 9];
                for time in &mut times {
                    let start = Instant::now();
                    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
                    let query = FileQuery::parse(q).prepare(hikidashi_core::migemo::Dicts::main(&dict), now.min(u64::from(u32::MAX)) as u32);
                    let boost = learn.for_query(q, now);
                    let mut hits = Vec::new();
                    for (i, table) in tables.iter().enumerate() {
                        for hit in table.search_ranked(&query, router::MAX_ROWS, &cancel, false, &boost) {
                            hits.push((i, hit));
                        }
                    }
                    *time = start.elapsed();
                    assert!(!hits.is_empty(), "{q}: 1件以上ヒットすること");
                }
                times.sort_unstable();
                let min = times[0].as_secs_f64() * 1000.0;
                let median = times[times.len() / 2].as_secs_f64() * 1000.0;
                report.push_str(&format!("{q} 最小値 {min:.2}ms, 中央値 {median:.2}ms, 上限 {limit_ms}ms\n"));
                passed &= times[0] <= Duration::from_millis(limit_ms);
            }
        }
        print!("{attempt}回目\n{report}");
        if passed {
            return;
        }
        assert!(attempt < 3, "検索時間が上限を超えました. Raspberry Piがほかの作業で忙しくないときにもう一度\n{report}");
    }
}
