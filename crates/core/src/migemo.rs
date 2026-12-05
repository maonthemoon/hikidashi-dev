//! ローマ字で日本語の名前を探す(Migemo. B3). 辞書はSKK辞書(UTF-8に変えたもの. K5).
//! `kaigi` → [かいぎ, カイギ, 会議, 回議, …] のように広げ, 名前にそのどれかが含まれれば一致とする.

use crate::romaji;
use crate::userdict::UserDict;
use std::collections::HashMap;

/// 1つの入力から広げる語の上限(多すぎると遅く, 一致もでたらめになる)
const MAX_WORDS: usize = 400;

#[derive(Clone, Copy, Default)]
pub struct Dicts<'a> {
    pub user: Option<&'a UserDict>,
    pub main: Option<&'a Dict>,
}

impl<'a> Dicts<'a> {
    pub fn main(dict: &'a Dict) -> Self {
        Self { user: None, main: Some(dict) }
    }

    pub(crate) fn japanese(self, reading: &'a str) -> impl Iterator<Item = &'a str> {
        self.user.into_iter().flat_map(move |d| d.japanese(reading))
            .chain(self.main.into_iter().flat_map(move |d| d.japanese(reading)))
    }

    pub(crate) fn english(self, word: &'a str) -> impl Iterator<Item = &'a str> {
        self.user.into_iter().flat_map(move |d| d.english(word))
            .chain(self.main.into_iter().flat_map(move |d| d.english(word)))
    }
}

/// SKK辞書. 本文は1つの文字列に置き, 読みと英語の見出しを別々に引けるようにする.
pub struct Dict {
    text: String,
    lines: Vec<Line>,
    english: Vec<Line>,
    /// (カタカナの候補, 英語の見出し). カタカナの候補順に並ぶ.
    katakana: Vec<(Span, Span)>,
}

#[derive(Clone, Copy)]
struct Span {
    start: u32,
    end: u32,
}

impl Span {
    fn get(self, text: &str) -> &str {
        &text[self.start as usize..self.end as usize]
    }
}

struct Line {
    reading: Span,
    candidates_end: u32,
}

impl Line {
    fn words<'a>(&self, text: &'a str) -> impl Iterator<Item = &'a str> + use<'a> {
        text[self.reading.end as usize..self.candidates_end as usize].split('/').filter(|w| !w.is_empty())
    }
}

pub(crate) fn is_katakana(word: &str) -> bool {
    let letter = |c| matches!(c, 'ァ'..='ヺ');
    word.chars().all(|c| letter(c) || matches!(c, '・' | 'ー' | 'ヽ' | 'ヾ')) && word.chars().any(letter)
}

pub(crate) fn is_hiragana(reading: &str) -> bool {
    !reading.is_empty() && reading.chars().all(|c| matches!(c, 'ぁ'..='ゖ' | 'ー'))
}

/// SKKの候補から注釈を取り, 式や空の候補を除く.
pub(crate) fn skk_word(candidate: &str) -> Option<&str> {
    let word = candidate.split(';').next().unwrap_or("");
    (!word.is_empty() && !word.starts_with('(')).then_some(word)
}

impl Dict {
    /// SKK辞書の本文(UTF-8)を読む. `;;`の行は注釈. 送りありの読み(`かえr`)は末尾の英字を取る.
    pub fn parse(src: &str) -> Dict {
        let mut text = String::with_capacity(src.len() / 2);
        let mut lines = Vec::new();
        let mut english = Vec::new();
        let mut katakana = Vec::new();
        for line in src.lines() {
            if line.starts_with(";;") || line.is_empty() {
                continue;
            }
            let Some((reading, cands)) = line.split_once(" /") else { continue };
            // '#'はSKKで数字を表す記号. 空白で区切った1語として引ける英語の見出しを使う.
            let is_english = reading.is_ascii() && reading.bytes().any(|c| c.is_ascii_alphabetic())
                && !reading.bytes().any(|c| c == b'#' || c.is_ascii_whitespace());
            let reading = if is_english {
                reading
            } else {
                let reading = reading.trim_end_matches(|c: char| c.is_ascii_alphabetic());
                if !is_hiragana(reading) {
                    continue;
                }
                reading
            };
            let start = text.len();
            text.push_str(reading);
            if is_english {
                text[start..].make_ascii_lowercase();
            }
            let reading = Span { start: start as u32, end: text.len() as u32 };
            for word in cands.split('/').filter_map(skk_word) {
                // 英字だけの候補は名前探しに使わない
                if word.is_ascii() {
                    continue;
                }
                if is_english && word.chars().all(|c| c.is_ascii() || ('！'..='～').contains(&c) || c == '　') {
                    continue;
                }
                text.push('/');
                let start = text.len() as u32;
                text.push_str(word);
                if is_english && is_katakana(word) {
                    katakana.push((Span { start, end: text.len() as u32 }, reading));
                }
            }
            let entries = if is_english { &mut english } else { &mut lines };
            entries.push(Line { reading, candidates_end: text.len() as u32 });
        }
        for entries in [&mut lines, &mut english] {
            entries.sort_unstable_by_key(|line| (line.reading.get(&text), line.reading.start));
            entries.shrink_to_fit();
        }
        katakana.sort_unstable_by_key(|(word, _)| (word.get(&text), word.start));
        katakana.shrink_to_fit();
        text.shrink_to_fit();
        Dict { text, lines, english, katakana }
    }

    pub fn len(&self) -> usize {
        self.lines.len() + self.english.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn reading(&self, i: usize) -> &str {
        self.lines[i].reading.get(&self.text)
    }

    fn words(&self, i: usize) -> impl Iterator<Item = &str> {
        self.lines[i].words(&self.text)
    }

    /// 小文字にした英語の見出しから, 一致する行の候補を引く.
    pub(crate) fn japanese<'a>(&'a self, english: &'a str) -> impl Iterator<Item = &'a str> {
        let start = self.english.partition_point(|line| line.reading.get(&self.text) < english);
        self.english[start..].iter()
            .take_while(move |line| line.reading.get(&self.text) == english)
            .flat_map(|line| line.words(&self.text))
    }

    pub(crate) fn english<'a>(&'a self, katakana: &'a str) -> impl Iterator<Item = &'a str> {
        let start = self.katakana.partition_point(|(word, _)| word.get(&self.text) < katakana);
        self.katakana[start..].iter()
            .take_while(move |(word, _)| word.get(&self.text) == katakana)
            .map(|(_, english)| english.get(&self.text))
    }

    /// 読みが`prefix`で始まる行の範囲
    fn prefix_range(&self, prefix: &str) -> std::ops::Range<usize> {
        let start = self.lines.partition_point(|line| line.reading.get(&self.text) < prefix);
        let mut end = start;
        while end < self.lines.len() && self.reading(end).starts_with(prefix) {
            end += 1;
        }
        start..end
    }
}

/// 1つの入力から広げた語の集まり. 名前のどこに含まれるかを速く調べるため, 先頭の文字で引けるようにしてある.
pub struct Expansion {
    words: Vec<String>,
    by_first: HashMap<char, Vec<usize>>,
    pub(crate) has_ascii: bool,
}

impl Expansion {
    pub(crate) fn new(words: Vec<String>) -> Self {
        let has_ascii = words.iter().any(|w| w.is_ascii());
        let mut by_first: HashMap<char, Vec<usize>> = HashMap::new();
        for (i, w) in words.iter().enumerate() {
            if let Some(c) = w.chars().next() {
                by_first.entry(c).or_default().push(i);
            }
        }
        Self { words, by_first, has_ascii }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    pub fn words(&self) -> &[String] {
        &self.words
    }

    /// 名前に広げた語のどれかが含まれれば, 一番長く一致した語の位置(charの番号)を返す.
    pub fn find(&self, name: &str) -> Option<Vec<u32>> {
        let mut best: Option<(usize, usize)> = None; // (charの位置, charの長さ)
        for (ci, (bi, ch)) in name.char_indices().enumerate() {
            let Some(list) = self.by_first.get(&ch) else { continue };
            for &w in list {
                let word = &self.words[w];
                if name[bi..].starts_with(word.as_str()) {
                    let len = word.chars().count();
                    if best.map_or(true, |(_, l)| len > l) {
                        best = Some((ci, len));
                    }
                }
            }
        }
        best.map(|(ci, len)| (ci as u32..(ci + len) as u32).collect())
    }
}

/// ローマ字の入力を, かな・カタカナ・辞書の漢字に広げる. ローマ字として読めなければ空.
/// 辞書がなくても, かなとカタカナには広げる.
pub fn expand(query: &str, dicts: Dicts<'_>) -> Expansion {
    let q: String = query.chars().filter(|c| !c.is_whitespace()).collect();
    let mut words: Vec<String> = Vec::new();
    if q.len() <= 2 && !q.is_empty() && q.is_ascii() && q.chars().all(|c| c.is_ascii_alphabetic()) {
        if let Some(user) = dicts.user {
            let mut readings = vec![q.to_ascii_lowercase()];
            readings.extend(crate::romaji::hiragana_prefixes(&q));
            for reading in readings {
                for word in user.exact_reading(&reading) {
                    push(&mut words, word.to_string());
                    if words.len() == MAX_WORDS { break; }
                }
            }
        }
    }
    // 2文字以下は広げすぎるのでやめる. 英字以外を含むときも広げない
    if q.len() >= 3 && q.chars().all(|c| c.is_ascii_alphabetic() || c == '-' || c == '\'') {
        let prefixes = romaji::hiragana_prefixes(&q);
        for p in &prefixes {
            push(&mut words, p.clone());
            push(&mut words, romaji::to_katakana(p));
        }
        add_candidates(&mut words, &prefixes, dicts);
    }
    Expansion::new(words)
}

fn add_candidates(words: &mut Vec<String>, prefixes: &[String], dicts: Dicts<'_>) {
    enum Candidates<'a> {
        User(&'a UserDict, &'a [usize]),
        Main(&'a Dict, usize),
    }

    let mut lines = Vec::new();
    for p in prefixes {
        let priority = |reading: &str| if reading == p { 0 } else { reading.chars().count() };
        if let Some(d) = dicts.user {
            lines.extend(d.kana_prefix(p).map(|(reading, indexes)| (priority(reading), Candidates::User(d, indexes))));
        }
        if let Some(d) = dicts.main {
            lines.extend(d.prefix_range(p).map(|i| (priority(d.reading(i)), Candidates::Main(d, i))));
        }
    }
    // 完全一致が先で, 前方一致は短いよみから. 同じよみでは上で足した利用者の候補が先になる.
    lines.sort_by_key(|(priority, _)| *priority);
    for (_, line) in lines {
        if words.len() >= MAX_WORDS {
            break;
        }
        let mut add = |candidates: &mut dyn Iterator<Item = &str>| {
            for candidate in candidates {
                if !words.iter().any(|word| word == candidate) {
                    words.push(candidate.to_string());
                    if words.len() == MAX_WORDS {
                        break;
                    }
                }
            }
        };
        match line {
            Candidates::User(d, indexes) => add(&mut d.words(indexes)),
            Candidates::Main(d, i) => add(&mut d.words(i)),
        }
    }
}

fn push(words: &mut Vec<String>, w: String) {
    if !w.is_empty() && !words.contains(&w) {
        words.push(w);
    }
}

/// exeが`dir`にあるときの, 同梱の辞書の場所の候補(読む順). リポジトリとZIPではexe(`bin`)の1つ上の`data`(K82).
/// 前の置き方(v0.2.14までのZIPはexeの隣の`data`, v0.2.15はexeの隣)と, 手元のビルド(`out`の隣)も読む
pub fn bundled_paths(dir: &std::path::Path, file: &str) -> Vec<std::path::PathBuf> {
    let mut v = Vec::new();
    if let Some(up) = dir.parent() {
        v.push(up.join("data").join(file));
    }
    v.push(dir.join("data").join(file));
    v.push(dir.join(file));
    v
}

#[cfg(test)]
mod tests {
    #[test]
    fn bundled_paths_order() {
        let p = super::bundled_paths(std::path::Path::new("/x/hikidashi/bin"), "SKK-JISYO.L");
        let want: Vec<std::path::PathBuf> = ["/x/hikidashi/data/SKK-JISYO.L", "/x/hikidashi/bin/data/SKK-JISYO.L", "/x/hikidashi/bin/SKK-JISYO.L"]
            .iter()
            .map(std::path::PathBuf::from)
            .collect();
        assert_eq!(p, want);
    }

    use super::*;

    const SAMPLE: &str = ";; okuri-ari entries.\nかえr /帰/返/\n;; okuri-nasi entries.\nかいぎ /会議/回議;注釈/\nかいぎしつ /会議室/\nかいしゃ /会社/\nしりょう /資料/試料/\nてい /低/\nていれい /定例/\nいんたーねっと /(concat \"x\")/インターネット/\n";

    #[test]
    fn parse_dict() {
        let d = Dict::parse(SAMPLE);
        assert_eq!(d.len(), 8);
        let r = d.prefix_range("かいぎ");
        assert_eq!(r.len(), 2);
    }

    #[test]
    fn expand_and_find() {
        let d = Dict::parse(SAMPLE);
        let e = expand("kaigi", Dicts::main(&d));
        assert!(e.words().contains(&"会議".to_string()));
        assert!(e.words().contains(&"会議室".to_string()));
        assert!(e.words().contains(&"カイギ".to_string()));
        assert_eq!(e.find("定例会議.xlsx"), Some(vec![2, 3]));
        assert_eq!(e.find("会議室の予約"), Some(vec![0, 1, 2]));
        assert_eq!(e.find("report.docx"), None);
    }

    #[test]
    fn partial_input() {
        let d = Dict::parse(SAMPLE);
        let e = expand("kaig", Dicts::main(&d));
        assert!(e.find("定例会議.xlsx").is_some());
        let e = expand("shiryo", Dicts::main(&d));
        assert!(e.find("会議資料.xlsx").is_some());
    }

    #[test]
    fn user_candidates_for_the_same_reading_precede_main_candidates_within_the_limit() {
        let mut skk = String::from("かいぎ ");
        for i in 0..MAX_WORDS {
            skk.push_str(&format!("/通常語{i}"));
        }
        let main = Dict::parse(&skk);
        let mut user = UserDict::default();
        user.add_file("a.tsv", crate::userdict::Format::Tsv, "かいぎ\t北棟会議室\n");
        user.add_file("b.tsv", crate::userdict::Format::Tsv, "かいぎ\t南棟会議室\n");
        let result = expand("kaigi", Dicts { user: Some(&user), main: Some(&main) });

        assert_eq!(&result.words()[..5], ["かいぎ", "カイギ", "北棟会議室", "南棟会議室", "通常語0"]);
        assert_eq!(result.words().len(), MAX_WORDS);
        assert!(!result.words().iter().any(|word| word == "通常語399"));
    }

    #[test]
    fn short_romaji_uses_only_exact_user_readings() {
        let mut user = UserDict::default();
        user.add_file("short.tsv", crate::userdict::Format::Tsv, "あい\t愛棟\nあいう\t愛棟会議室\n");
        let result = expand("ai", Dicts { user: Some(&user), main: None });
        assert_eq!(result.words(), &["愛棟"]);
        assert!(expand("a", Dicts { user: Some(&user), main: None }).words().is_empty());
    }

    #[test]
    fn katakana_without_dict() {
        let e = expand("pawa-", Default::default());
        assert_eq!(e.find("パワーポイント"), Some(vec![0, 1, 2]));
        assert!(expand("pw", Default::default()).is_empty());
        assert!(expand("pwpt", Default::default()).is_empty());
    }
}
