//! 利用者が追加した辞書の本文を読み, よみから引けるようにする.

use crate::config::{format_enter_key, parse_enter_key, Config};
use crate::fuzzy::{self, Match};
use crate::migemo::{is_hiragana, is_katakana, skk_word};
use crate::router::{self, Action, Icon, Row, ScoreParts, Sym, MAX_ROWS};
use crate::search::{match_name, match_rank, Prepared, TopK};
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Csv,
    Tsv,
    Skk,
}

impl Format {
    pub fn for_path(path: &Path) -> Self {
        match path.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase).as_deref() {
            Some("csv") => Self::Csv,
            Some("tsv" | "txt") => Self::Tsv,
            _ => Self::Skk,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub reading: String,
    pub word: String,
    pub description: String,
}

impl Entry {
    pub fn lookup_query(&self) -> String {
        if !self.reading.is_empty() && self.reading.is_ascii() {
            format!("{} {}", self.reading, self.word)
        } else {
            self.word.clone()
        }
    }

    pub fn lookup_menu(&self, cfg: &Config) -> LookupMenu {
        let query = self.lookup_query();
        let mut items: Vec<_> = cfg.fallback.iter().filter_map(|fallback| {
            let target = router::fallback_row(&query, cfg, fallback)?;
            let key = parse_enter_key(cfg.fallback_fields(fallback).key).map(format_enter_key).unwrap_or_default();
            Some(LookupItem { label: target.sub.clone(), key, action: LookupAction::Search(target) })
        }).collect();
        let copy_start = (!items.is_empty()).then_some(items.len());
        for (label, value) in [
            ("Copy word", &self.word),
            ("Copy reading", &self.reading),
            ("Copy description", &self.description),
        ] {
            if !value.is_empty() {
                items.push(LookupItem { label: label.into(), key: String::new(), action: LookupAction::Copy(value.clone()) });
            }
        }
        LookupMenu { title: format!("Look up “{query}”"), copy_start, items }
    }

    pub fn lookup_for_key(&self, cfg: &Config, mods: u8) -> Option<Row> {
        let fallback = cfg.fallback.iter().find(|f| parse_enter_key(cfg.fallback_fields(f).key) == Some(mods))?;
        router::fallback_row(&self.lookup_query(), cfg, fallback)
    }

    pub(crate) fn row(&self, score: i32, positions: Vec<u32>) -> Row {
        Row {
            name: self.word.clone(),
            sub: if self.description.is_empty() { self.reading.clone() } else { format!("{} · {}", self.reading, self.description) },
            sub_bold: vec![],
            sub_full_path: None,
            tag: "dict".into(),
            positions,
            action: Action::Dict(self.clone()),
            kind: None,
            learn_key: None,
            warn: false,
            icon: Icon::Symbol(Sym::Dict),
            score,
            parts: ScoreParts { matched: score, ..Default::default() },
        }
    }
}

pub struct LookupMenu {
    pub title: String,
    pub copy_start: Option<usize>,
    pub items: Vec<LookupItem>,
}

pub struct LookupItem {
    pub label: String,
    pub key: String,
    pub action: LookupAction,
}

pub enum LookupAction {
    Search(Row),
    Copy(String),
}

/// 語は利用者のファイルからだけ取り, 表記と説明の照合には本体の辞書も使う.
pub(crate) fn rows(dict: Option<&UserDict>, query: &Prepared) -> Vec<Row> {
    let entries = dict.map_or(&[][..], UserDict::entries);
    if entries.is_empty() {
        return vec![router::notice_row("No dictionary files", r"Put .csv, .tsv or SKK files in extensions\dict")];
    }
    if query.is_empty() {
        return entries.iter().take(MAX_ROWS).map(|entry| entry.row(0, vec![])).collect();
    }
    let reading_query = Prepared::for_readings(&query.text);
    let find = |prep: &Prepared, field: &str| match_name(prep, field, &fuzzy::lower_str(field), field.is_ascii());
    let rank = |hit: &Match| match_rank(hit.tier, hit.score, 0);
    let mut hits = TopK::new(MAX_ROWS);
    for (i, entry) in entries.iter().enumerate() {
        let word = find(query, &entry.word);
        let reading = find(&reading_query, &entry.reading);
        if let Some(hit) = word.iter().chain(&reading).max_by_key(|hit| rank(hit)) {
            hits.push((true, rank(hit), Reverse(i)), (entry, hit.score, word.map_or_else(Vec::new, |m| m.positions)));
        } else if let Some(hit) = find(query, &entry.description) {
            hits.push((false, rank(&hit), Reverse(i)), (entry, hit.score, vec![]));
        }
    }
    let rows: Vec<_> = hits.into_sorted().into_iter().map(|(_, (entry, score, positions))| entry.row(score, positions)).collect();
    if rows.is_empty() {
        return vec![router::notice_row("No words match", r"Searched readings, words and descriptions in extensions\dict")];
    }
    rows
}

#[derive(Debug, PartialEq, Eq)]
pub struct LineError {
    pub file: String,
    pub line: usize,
    pub reason: &'static str,
}

impl LineError {
    pub fn skipped_message(&self) -> String {
        format!("{} line {}: {} (skipped)", self.file, self.line, self.reason)
    }
}

#[derive(Default)]
pub struct UserDict {
    entries: Vec<Entry>,
    errors: Vec<LineError>,
    readings: BTreeMap<String, Vec<usize>>,
    katakana: BTreeMap<String, Vec<usize>>,
}

impl UserDict {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn errors(&self) -> &[LineError] {
        &self.errors
    }

    /// 文字コードを変換したファイルを, ファイルと行の順を保って足す.
    pub fn add_file(&mut self, file: &str, format: Format, text: &str) {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        for (index, line) in text.lines().enumerate() {
            let start = line.trim_start();
            if start.is_empty() || start.starts_with('#') || format == Format::Skk && start.starts_with(";;") {
                continue;
            }
            let result = match format {
                Format::Csv => {
                    let mut rest = line;
                    let reading = csv_cell(&mut rest);
                    let word = csv_cell(&mut rest);
                    let description = csv_cell(&mut rest);
                    self.add_columns(index, &reading, &word, &description)
                }
                Format::Tsv => {
                    let mut columns = line.split('\t');
                    let reading = columns.next().unwrap_or("");
                    let word = columns.next().unwrap_or("");
                    let description = columns.next().unwrap_or("");
                    self.add_columns(index, reading, word, description)
                }
                Format::Skk => self.add_skk(line),
            };
            if let Err(reason) = result {
                self.errors.push(LineError { file: file.to_string(), line: index + 1, reason });
            }
        }
    }

    fn add_columns(&mut self, index: usize, reading: &str, word: &str, description: &str) -> Result<(), &'static str> {
        let (reading, word) = (reading.trim(), word.trim());
        if index == 0 && (reading == "よみ" || reading.eq_ignore_ascii_case("reading")) {
            return Ok(());
        }
        let key = reading_key(reading, word.is_empty())?;
        self.add_entry(&key, reading, word, description.trim());
        Ok(())
    }

    fn add_skk(&mut self, line: &str) -> Result<(), &'static str> {
        let (reading, candidates) = line.split_once(" /").unwrap_or((line, ""));
        let reading = reading.trim();
        // SKKの送りありの読みでは, ひらがなの後ろの送り仮名の印を取る.
        let kana = reading.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        let reading = if is_hiragana(kana) { kana } else { reading };
        let mut words = candidates.split('/').map(str::trim).filter_map(skk_word)
            .map(str::trim).filter(|w| !w.is_empty()).peekable();
        let key = reading_key(reading, words.peek().is_none())?;
        for word in words {
            self.add_entry(&key, reading, word, "");
        }
        Ok(())
    }

    fn add_entry(&mut self, key: &str, reading: &str, word: &str, description: &str) {
        let index = self.entries.len();
        self.entries.push(Entry { reading: reading.to_string(), word: word.to_string(), description: description.to_string() });
        self.readings.entry(key.to_string()).or_default().push(index);
        if key.is_ascii() && is_katakana(word) {
            self.katakana.entry(word.to_string()).or_default().push(index);
        }
    }

    pub(crate) fn words<'a>(&'a self, indexes: &'a [usize]) -> impl Iterator<Item = &'a str> {
        indexes.iter().map(|&i| self.entries[i].word.as_str())
    }

    pub(crate) fn kana_prefix<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = (&'a str, &'a [usize])> {
        self.readings.range::<str, _>((std::ops::Bound::Included(prefix), std::ops::Bound::Unbounded))
            .take_while(move |(reading, _)| reading.starts_with(prefix))
            .map(|(reading, indexes)| (reading.as_str(), indexes.as_slice()))
    }

    pub(crate) fn japanese(&self, reading: &str) -> impl Iterator<Item = &str> {
        self.words(self.readings.get(reading).map(Vec::as_slice).unwrap_or_default())
    }

    pub(crate) fn exact_reading(&self, reading: &str) -> impl Iterator<Item = &str> + '_ {
        let key = if reading.is_ascii() { reading.to_ascii_lowercase() } else { reading.to_string() };
        self.japanese_key(&key)
    }

    fn japanese_key(&self, key: &str) -> impl Iterator<Item = &str> + '_ {
        self.words(self.readings.get(key).map(Vec::as_slice).unwrap_or_default())
    }

    pub(crate) fn english(&self, katakana: &str) -> impl Iterator<Item = &str> {
        self.katakana.get(katakana).into_iter().flatten().map(|&i| self.entries[i].reading.as_str())
    }
}

fn reading_key(reading: &str, no_word: bool) -> Result<String, &'static str> {
    if reading.is_empty() || no_word {
        Err("needs a reading and a word")
    } else if is_hiragana(reading) {
        Ok(reading.to_string())
    } else if reading.bytes().all(|c| c.is_ascii_alphanumeric()) && reading.bytes().any(|c| c.is_ascii_alphabetic()) {
        Ok(reading.to_ascii_lowercase())
    } else {
        Err("the reading must be hiragana or letters")
    }
}

/// CSVの欄を1つ読み, 次の欄へ進む. 引用符を閉じられない欄は読めない.
fn csv_cell(rest: &mut &str) -> String {
    let Some(mut quoted) = rest.trim_start().strip_prefix('"') else {
        let (cell, tail) = rest.split_once(',').unwrap_or((rest, ""));
        *rest = tail;
        return cell.to_string();
    };
    let mut cell = String::new();
    while let Some((before, after)) = quoted.split_once('"') {
        cell.push_str(before);
        if let Some(tail) = after.strip_prefix('"') {
            cell.push('"');
            quoted = tail;
            continue;
        }
        let after = after.trim_start();
        if let Some(tail) = after.strip_prefix(',') {
            *rest = tail;
            return cell;
        }
        if after.is_empty() {
            *rest = "";
            return cell;
        }
        break;
    }
    *rest = "";
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_quoted_csv_columns_and_header() {
        let mut dict = UserDict::default();
        dict.add_file("terms.CSV", Format::for_path(Path::new("terms.CSV")), concat!(
            "\u{feff}ReAdInG,Word,Description\r\n",
            "  # 注釈\r\n",
            " ふがほげ , \" 北棟,会議室 \" ,\"予約は\"\"共用\"\"\",無視する列\r\n",
            "QzLNA2,低雑音増幅器\r\n",
        ));

        assert!(dict.errors().is_empty());
        assert_eq!(dict.entries().iter().map(|e| (e.reading.as_str(), e.word.as_str(), e.description.as_str())).collect::<Vec<_>>(), [
            ("ふがほげ", "北棟,会議室", "予約は\"共用\""),
            ("QzLNA2", "低雑音増幅器", ""),
        ]);
        assert_eq!(dict.japanese("qzlna2").collect::<Vec<_>>(), ["低雑音増幅器"]);
    }

    #[test]
    fn reads_tab_separated_columns_and_reports_physical_lines() {
        let mut dict = UserDict::default();
        dict.add_file("glossary.txt", Format::for_path(Path::new("glossary.txt")), concat!(
            "よみ\t表記\t説明\n",
            "\n",
            "# 注釈\n",
            "\t表記だけ\n",
            "カタカナ\t表記\n",
            " かいぎ \t 会議 \t 毎週月曜 \t 無視する列\n",
            "よみだけ\t \n",
            "123\t数字\n",
        ));

        assert_eq!(dict.entries(), &[Entry { reading: "かいぎ".into(), word: "会議".into(), description: "毎週月曜".into() }]);
        let errors: Vec<_> = dict.errors().iter().map(|e| (e.file.as_str(), e.line, e.reason)).collect();
        assert_eq!(errors, [
            ("glossary.txt", 4, "needs a reading and a word"),
            ("glossary.txt", 5, "the reading must be hiragana or letters"),
            ("glossary.txt", 7, "needs a reading and a word"),
            ("glossary.txt", 8, "the reading must be hiragana or letters"),
        ]);
    }

    #[test]
    fn reads_each_skk_candidate_without_its_annotation() {
        let mut dict = UserDict::default();
        dict.add_file("SKK-JISYO.L", Format::for_path(Path::new("SKK-JISYO.L")), concat!(
            ";; okuri-ari entries.\n",
            "かえr /帰/返;注釈/\n",
            ";; okuri-nasi entries.\n",
            "かいぎ /会議/(concat \"x\")/会議室/\n",
        ));

        assert!(dict.errors().is_empty());
        assert_eq!(dict.entries().iter().map(|e| (e.reading.as_str(), e.word.as_str(), e.description.as_str())).collect::<Vec<_>>(), [
            ("かえ", "帰", ""), ("かえ", "返", ""), ("かいぎ", "会議", ""), ("かいぎ", "会議室", ""),
        ]);
    }
}
