//! スクリプトの引数を宣言順に受け取り, 候補を出す.

use crate::fuzzy::lower_str;
use crate::migemo::Dicts;
use crate::scripts::{ActionArgument, ArgumentKind};
use crate::search::{match_name, Prepared};
use std::collections::HashSet;
use std::ops::Range;

pub struct ArgFlow {
    arguments: Vec<ActionArgument>,
    values: Vec<String>,
    submitted: Vec<String>,
    index: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Advance {
    Required,
    Next,
    Run(Vec<String>),
}

impl ArgFlow {
    pub fn new(arguments: Vec<ActionArgument>) -> Option<Self> {
        if arguments.is_empty() {
            return None;
        }
        let values = vec![String::new(); arguments.len()];
        Some(Self { arguments, submitted: values.clone(), values, index: 0 })
    }

    pub fn current(&self) -> (&ActionArgument, &str) {
        (&self.arguments[self.index], &self.values[self.index])
    }

    /// 続けて打った値を残し, 最初の必須の空欄から聞く.
    pub fn resume(arguments: Vec<ActionArgument>, fields: impl IntoIterator<Item = (String, String)>) -> Option<Self> {
        let mut flow = Self::new(arguments)?;
        for ((draft, submitted), (typed, value)) in flow.values.iter_mut().zip(&mut flow.submitted).zip(fields) {
            *draft = typed;
            *submitted = value;
        }
        flow.index = flow.arguments.iter().zip(&flow.submitted)
            .position(|(argument, value)| !argument.optional && value.is_empty())
            .unwrap_or(0);
        Some(flow)
    }

    pub fn fields(&self) -> impl Iterator<Item = (&ActionArgument, &str)> {
        self.arguments.iter().zip(self.values.iter().map(String::as_str))
    }

    /// 表示用の欄の番号(1から)と欄の数.
    pub fn position(&self) -> (usize, usize) {
        (self.index + 1, self.arguments.len())
    }

    pub fn submit(&mut self, value: String) -> Advance {
        self.submit_value(value.clone(), value)
    }

    pub fn submit_value(&mut self, draft: String, value: String) -> Advance {
        let required_empty = value.is_empty() && !self.arguments[self.index].optional;
        self.values[self.index] = draft;
        self.submitted[self.index] = value;
        if required_empty {
            return Advance::Required;
        }
        if self.index + 1 < self.arguments.len() {
            self.index += 1;
            return Advance::Next;
        }
        // 途中の空は残し, 後ろの空だけ省く.
        let end = self.submitted.iter().rposition(|value| !value.is_empty()).map_or(0, |i| i + 1);
        Advance::Run(self.submitted[..end].to_vec())
    }

    /// 入力中の文字を残して前の欄へ戻る. 最初の欄ではfalseを返す.
    pub fn back(&mut self, value: String) -> bool {
        self.values[self.index] = value;
        if self.index == 0 {
            return false;
        }
        self.index -= 1;
        true
    }

    pub fn entered(&self) -> impl Iterator<Item = (usize, &ActionArgument, &str)> {
        self.arguments.iter().zip(&self.submitted).enumerate()
            .filter(|(_, (_, value))| !value.is_empty())
            .map(|(index, (argument, value))| (index, argument, value.as_str()))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct SplitArgument {
    /// キーワードの後ろの文字列でのバイト範囲. 引用符や外の括弧も含む.
    pub range: Range<usize>,
    pub value: String,
}

/// 区切り空白だけでできた末尾の欄を実行引数から除く.
pub fn trim_trailing_empty_fields(fields: &mut Vec<SplitArgument>) {
    while fields.last().is_some_and(|field| field.range.is_empty()) {
        fields.pop();
    }
}

/// キーワードの後ろを分ける. 最後の要素が入力中の欄で, 添字は0から.
pub fn split_arguments(input: &str, arguments: &[ActionArgument]) -> Vec<SplitArgument> {
    let mut result = Vec::with_capacity(arguments.len());
    let mut rest = input;
    for (index, argument) in arguments.iter().enumerate() {
        rest = rest.trim_start();
        let start = input.len() - rest.len();
        let last = index + 1 == arguments.len();
        let group = if matches!(argument.kind, ArgumentKind::Row { .. }) && rest.starts_with('(') {
            Some(parenthesized(rest))
        } else {
            None
        };
        let (end, value) = match group {
            Some((end, inner)) if !last || end == rest.len() => (end, inner.to_string()),
            _ if last => (rest.len(), unwrap_quotes(rest).to_string()),
            _ => {
                let (end, _) = quoted_word(rest);
                (end, rest[..end].replace('"', ""))
            }
        };
        result.push(SplitArgument { range: start..start + end, value });
        rest = &rest[end..];
        if rest.is_empty() {
            break;
        }
    }
    result
}

/// 空白を含む値を, 後ろに欄がある位置へ入れられる形にする.
pub fn quote_argument(value: &str, last: bool) -> String {
    if !last && value.chars().any(char::is_whitespace) {
        format!("\"{value}\"")
    } else {
        value.to_string()
    }
}

pub fn complete_argument(text: &str, range: Range<usize>, value: &str, has_next: bool) -> String {
    let mut result = text.to_string();
    result.replace_range(range, &quote_argument(value, !has_next));
    result
}

/// 今の欄の値を確定し, 残りの欄があれば区切りを足す.
pub fn enter_argument(text: &str, field: &SplitArgument, suggestion: Option<&str>, has_next: bool) -> String {
    let raw = &text[field.range.clone()];
    let mut result = if let Some(value) = suggestion.filter(|_| !field.value.is_empty()) {
        complete_argument(text, field.range.clone(), value, has_next)
    } else if has_next && raw.is_empty() {
        complete_argument(text, field.range.clone(), "\"\"", true)
    } else {
        let mut result = text.to_string();
        if has_next && !quoted_word(raw).1 {
            result.push('"');
        }
        result
    };
    if has_next {
        result.push(' ');
    }
    result
}

/// Tabで入れた候補を含め, 次に打ち直すまで同じ順で巡回する.
#[derive(Default)]
pub struct ChoiceInput {
    candidates: Vec<(String, String)>,
    accepted: Option<usize>,
    dismissed: bool,
}

impl ChoiceInput {
    pub fn new(text: &str, recent: &[String], choices: &[String], dicts: Dicts<'_>) -> Self {
        let candidates = choice_suggestions(text, recent, choices, dicts).into_iter()
            .map(|item| (item.value.to_string(), item.suffix)).collect();
        Self { candidates, ..Self::default() }
    }

    pub fn len(&self) -> usize {
        self.candidates.len()
    }

    pub fn ghost(&self) -> Option<(&str, &str)> {
        if self.dismissed || self.accepted.is_some() {
            return None;
        }
        let (value, suffix) = self.candidates.first()?;
        (!suffix.is_empty()).then_some((value, suffix))
    }

    pub fn dismiss(&mut self) -> bool {
        let visible = self.ghost().is_some();
        self.dismissed |= visible;
        visible
    }

    pub fn tab(&mut self, backwards: bool) -> Option<&str> {
        let len = self.len();
        if len == 0 {
            return None;
        }
        let index = match (self.accepted, backwards) {
            (None, false) => 0,
            (None, true) => len - 1,
            (Some(i), false) => (i + 1) % len,
            (Some(i), true) => (i + len - 1) % len,
        };
        self.accepted = Some(index);
        Some(&self.candidates[index].0)
    }
}

/// 引用符の外にある空白までの長さと, 引用が閉じているかを返す.
pub(crate) fn quoted_word(text: &str) -> (usize, bool) {
    let mut quoted = false;
    for (index, ch) in text.char_indices() {
        if ch == '"' {
            quoted = !quoted;
        } else if ch.is_whitespace() && !quoted {
            return (index, true);
        }
    }
    (text.len(), !quoted)
}

fn unwrap_quotes(text: &str) -> &str {
    let Some(rest) = text.strip_prefix('"') else { return text };
    match rest.find('"') {
        Some(end) if end + 1 == rest.len() => &rest[..end],
        None => text,
        _ => text,
    }
}

/// 括弧の中の検索式. 式に含まれる引用符は検索に渡す.
fn parenthesized(text: &str) -> (usize, &str) {
    let mut depth = 0;
    let mut quoted = false;
    for (index, ch) in text.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => {
                depth -= 1;
                if depth == 0 {
                    return (index + 1, &text[1..index]);
                }
            }
            _ => {}
        }
    }
    (text.len(), &text[1..])
}

#[derive(Debug, PartialEq, Eq)]
pub struct ChoiceSuggestion<'a> {
    pub value: &'a str,
    pub suffix: String,
}

/// 前の値と宣言順を保ちつつ, 先頭が一致する候補を先に返す.
pub fn choice_suggestions<'a>(text: &str, recent: &'a [String], choices: &'a [String], dicts: Dicts<'_>) -> Vec<ChoiceSuggestion<'a>> {
    let prepared = Prepared::new(text, dicts);
    let mut seen = HashSet::new();
    let mut prefixes = Vec::new();
    let mut matches = Vec::new();
    for value in recent.iter().take(crate::argmemo::MAX_VALUES).chain(choices).map(String::as_str) {
        if !value.is_empty() && seen.insert(value) {
            if let Some(suffix) = case_insensitive_suffix(value, text) {
                prefixes.push(ChoiceSuggestion { value, suffix: suffix.to_string() });
            } else if match_name(&prepared, value, &lower_str(value), value.is_ascii()).is_some() {
                matches.push(ChoiceSuggestion { value, suffix: format!(" → {value}") });
            }
        }
    }
    prefixes.extend(matches);
    prefixes
}

fn case_insensitive_suffix<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    let mut chars = value.char_indices();
    for expected in prefix.chars() {
        let (_, actual) = chars.next()?;
        if !actual.to_lowercase().eq(expected.to_lowercase()) {
            return None;
        }
    }
    let end = chars.next().map_or(value.len(), |(index, _)| index);
    Some(&value[end..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migemo::Dict;
    use crate::scripts::Script;

    fn flow(declarations: &[(&str, bool)]) -> ArgFlow {
        ArgFlow::new(declarations.iter().map(|&(name, optional)| {
            ActionArgument { name: name.into(), optional, kind: ArgumentKind::Text { choices: vec![], list: None } }
        }).collect()).unwrap()
    }

    #[test]
    fn required_empty_stays_and_back_preserves_drafts() {
        let mut flow = flow(&[("note", false), ("to", true)]);
        assert_eq!(flow.position(), (1, 2));
        assert!(!flow.back("draft".into()));
        assert_eq!(flow.submit(String::new()), Advance::Required);
        assert_eq!(flow.current().1, "");
        assert_eq!(flow.position(), (1, 2));
        assert_eq!(flow.submit("abc".into()), Advance::Next);
        assert_eq!(flow.position(), (2, 2));
        assert_eq!(flow.current().0.name, "to");
        assert!(flow.back("営業部".into()));
        assert_eq!(flow.current().1, "abc");
        assert_eq!(flow.submit("updated".into()), Advance::Next);
        assert_eq!(flow.current().1, "営業部");
        assert_eq!(flow.submit("営業部".into()), Advance::Run(vec!["updated".into(), "営業部".into()]));
    }

    #[test]
    fn optional_empty_keeps_its_position_until_the_last_value() {
        let mut flow = flow(&[("note", false), ("to", true), ("format", false), ("folder", true), ("cc", true)]);
        assert_eq!(flow.submit("abc".into()), Advance::Next);
        assert_eq!(flow.submit(String::new()), Advance::Next);
        assert_eq!(flow.submit(" PDF ".into()), Advance::Next);
        assert_eq!(flow.submit(String::new()), Advance::Next);
        assert_eq!(flow.submit(String::new()), Advance::Run(vec!["abc".into(), "".into(), " PDF ".into()]));
        assert_eq!(flow.entered().map(|(i, argument, value)| (i, argument.name.as_str(), value)).collect::<Vec<_>>(),
            [(0, "note", "abc"), (2, "format", " PDF ")]);
    }

    #[test]
    fn all_optional_can_be_omitted() {
        assert!(ArgFlow::new(vec![]).is_none());
        let mut flow = flow(&[("to", true)]);
        assert_eq!(flow.submit(String::new()), Advance::Run(vec![]));
    }

    fn split(input: &str, declarations: &[&str]) -> Vec<SplitArgument> {
        let source: String = declarations.iter().map(|name| format!("# @hikidashi.argument {name}\n")).collect();
        split_arguments(input, &Script::from_source("test.py", &source).unwrap().arguments)
    }

    fn values(fields: &[SplitArgument]) -> Vec<&str> {
        fields.iter().map(|field| field.value.as_str()).collect()
    }

    #[test]
    fn splits_quotes_and_preserves_the_last_remainder() {
        let input = "  \"二 語\"\t (literal   tail  with spaces ";
        let fields = split(input, &["Name", "Format", "Note"]);
        assert_eq!(values(&fields), ["二 語", "(literal", "tail  with spaces "]);
        assert_eq!(&input[fields[0].range.clone()], "\"二 語\"");
        assert_eq!(&input[fields[2].range.clone()], "tail  with spaces ");
        assert_eq!(values(&split("one \"\" \"three words\"", &["Name", "Format", "Note"])), ["one", "", "three words"]);
        assert_eq!(values(&split("\"still typing", &["Name", "Note"])), ["still typing"]);
    }

    #[test]
    fn only_row_arguments_unwrap_parenthesized_searches() {
        let decls = ["folder Destination", "Note"];
        assert_eq!(values(&split(r#"(one | (two "literal )")) text here"#, &decls)),
            [r#"one | (two "literal )")"#, "text here"]);
        assert_eq!(values(&split("(one (two ", &decls)), ["one (two "]);
        assert_eq!(values(&split("left (one (two))", &["Note", "file Report"])), ["left", "one (two)"]);
        assert_eq!(values(&split("left (one (two))", &["Note", "Other"])), ["left", "(one (two))"]);
    }

    #[test]
    fn whitespace_advances_only_when_another_argument_remains() {
        let input = "  first   ";
        let fields = split(input, &["Name", "Note", "Format"]);
        assert_eq!(values(&fields), ["first", ""]);
        assert_eq!(fields[1].range, input.len()..input.len());
        assert_eq!(values(&split(input, &["Name"])), ["first   "]);
        assert_eq!(values(&split("   ", &["Name"])), [""]);
        assert_eq!(values(&split("abc def", &["Name"])), ["abc def"]);
        assert_eq!(values(&split("\"abc def\"", &["Name"])), ["abc def"]);
        assert_eq!(values(&split("(abc def)", &["folder"])), ["abc def"]);
        assert!(split("abc def", &[]).is_empty());
        assert_eq!(quote_argument("Sales Dept", false), "\"Sales Dept\"");
        assert_eq!(quote_argument("Sales Dept", true), "Sales Dept");
        assert_eq!(quote_argument("Sales", false), "Sales");
    }

    #[test]
    fn final_unclosed_quote_is_preserved_but_a_closed_pair_is_removed() {
        assert_eq!(values(&split("\"abc def", &["Note"])), ["\"abc def"]);
        assert_eq!(values(&split("\"abc def\"", &["Note"])), ["abc def"]);
    }

    #[test]
    fn trailing_separator_does_not_create_an_argument_but_explicit_empty_does() {
        let mut fields = split("abc ", &["First", "Second?"]);
        trim_trailing_empty_fields(&mut fields);
        assert_eq!(values(&fields), ["abc"]);
        let mut fields = split("abc \"\"", &["First", "Second?"]);
        trim_trailing_empty_fields(&mut fields);
        assert_eq!(values(&fields), ["abc", ""]);
    }

    #[test]
    fn inline_tab_and_enter_keep_earlier_fields_and_quote_only_before_the_last_field() {
        let decls = ["First", "Team", "Note"];
        let input = "一 des";
        let fields = split(input, &decls);
        let field = fields.last().unwrap();
        assert_eq!(complete_argument(input, field.range.clone(), "Design Dept", true), "一 \"Design Dept\"");
        assert_eq!(enter_argument(input, field, Some("Design Dept"), true), "一 \"Design Dept\" ");
        let input = "一 \"Design Dept\" two";
        let fields = split(input, &decls);
        assert_eq!(enter_argument(input, fields.last().unwrap(), Some("two words"), false), "一 \"Design Dept\" two words");
    }

    #[test]
    fn enter_on_empty_does_not_take_recent_and_keeps_the_empty_position() {
        let decls = ["Team?", "Note"];
        let fields = split("", &decls);
        let next = enter_argument("", &fields[0], Some("Design Dept"), true);
        assert_eq!(next, "\"\" ");
        assert_eq!(values(&split(&format!("{next}memo"), &decls)), ["", "memo"]);
        assert_eq!(enter_argument("", &fields[0], Some("Design Dept"), false), "");
    }

    #[test]
    fn tab_cycles_the_original_matches_and_delete_leaves_the_typed_value() {
        let choices = ["beta-two", "beta three", "gamma"].map(str::to_string);
        let mut input = ChoiceInput::new("be", &[], &choices, Dicts::default());
        assert_eq!(input.ghost(), Some(("beta-two", "ta-two")));
        assert!(input.dismiss());
        let fields = split("be", &["Size", "Note"]);
        assert_eq!(enter_argument("be", &fields[0], input.ghost().map(|(value, _)| value), true), "be ");
        assert_eq!(input.tab(false), Some("beta-two"));
        assert_eq!(input.tab(false), Some("beta three"));
        assert_eq!(input.tab(true), Some("beta-two"));
        assert_eq!(input.tab(true), Some("beta three"));
    }

    #[test]
    fn resume_asks_for_the_required_gap_and_keeps_later_values() {
        let initial = flow(&[("first", false), ("second", false), ("note", false)]);
        let fields = [("short", "/long/path"), ("", ""), ("later draft", "later draft")]
            .map(|(typed, value)| (typed.into(), value.into()));
        let mut resumed = ArgFlow::resume(initial.arguments, fields).unwrap();
        assert_eq!(resumed.position(), (2, 3));
        assert_eq!(resumed.submit("two".into()), Advance::Next);
        assert_eq!(resumed.current().1, "later draft");
        assert_eq!(resumed.submit("later draft".into()), Advance::Run(vec!["/long/path".into(), "two".into(), "later draft".into()]));
    }

    #[test]
    fn prompt_keeps_the_draft_and_passes_the_resolved_value() {
        let mut flow = flow(&[("folder", false), ("tag", false)]);
        assert_eq!(flow.submit_value("repo".into(), "/home/me/repository".into()), Advance::Next);
        assert!(flow.back("first".into()));
        assert_eq!(flow.current().1, "repo");
        assert_eq!(flow.submit_value("repo".into(), "/home/me/repository".into()), Advance::Next);
        assert_eq!(flow.current().1, "first");
        assert_eq!(flow.submit("first".into()), Advance::Run(vec!["/home/me/repository".into(), "first".into()]));
    }

    #[test]
    fn choice_prefixes_precede_other_matches_and_keep_recency_and_declaration_order() {
        let recent = ["ember", "be-recent", "unrelated"].map(str::to_string);
        let choices = ["Beta-two", "be-recent", "amber", "BE-tie", "other"].map(str::to_string);
        let suggestions = choice_suggestions("be", &recent, &choices, Dicts::default());
        let actual: Vec<_> = suggestions.iter().map(|item| (item.value, item.suffix.as_str())).collect();
        assert_eq!(actual, [
            ("be-recent", "-recent"), ("Beta-two", "ta-two"), ("BE-tie", "-tie"),
            ("ember", " → ember"), ("amber", " → amber"),
        ]);
    }

    #[test]
    fn empty_choices_show_up_to_five_recent_values_and_romaji_uses_search_dictionary() {
        let recent = ["old-1", "old-2", "old-3", "old-4", "old-5", "old-6"].map(str::to_string);
        let choices = ["設計部", "old-2", "SEKKEI design", "営業部"].map(str::to_string);
        let dict = Dict::parse("せっけい /設計/");
        let dicts = Dicts::main(&dict);
        let result = choice_suggestions("", &recent, &choices, dicts);
        assert_eq!(result.iter().map(|item| (item.value, item.suffix.as_str())).collect::<Vec<_>>(), [
            ("old-1", "old-1"), ("old-2", "old-2"), ("old-3", "old-3"), ("old-4", "old-4"),
            ("old-5", "old-5"), ("設計部", "設計部"), ("SEKKEI design", "SEKKEI design"), ("営業部", "営業部"),
        ]);
        let result = choice_suggestions("sekkei", &recent, &choices, dicts);
        assert_eq!(result.iter().map(|item| (item.value, item.suffix.as_str())).collect::<Vec<_>>(),
            [("SEKKEI design", " design"), ("設計部", " → 設計部")]);
    }
}
