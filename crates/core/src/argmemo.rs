//! スクリプトの入力ごとに, 前に使った値を新しい順で覚える.

use crate::scripts::{ActionArgument, ArgumentKind};
use std::collections::BTreeMap;

pub const MAX_VALUES: usize = 5;
const VERSION: &str = "# argmemo 2";

pub enum ArgumentValue<'a> {
    Typed(&'a str),
    Selected(&'a str),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArgMemo {
    values: BTreeMap<String, BTreeMap<usize, Vec<String>>>,
    // 以前のファイルには入力の番号がない. 宣言の名前で引けるように残す.
    legacy: BTreeMap<String, BTreeMap<String, String>>,
}

impl ArgMemo {
    pub fn get(&self, path: &str, index: usize, name: &str) -> &[String] {
        self.values.get(path).and_then(|args| args.get(&index)).map(Vec::as_slice)
            .or_else(|| self.legacy.get(path)?.get(name).map(std::slice::from_ref))
            .unwrap_or_default()
    }

    /// 種類のある入力は, 検索の行から選んだ値だけを残す.
    pub fn record(&mut self, path: &str, index: usize, argument: &ActionArgument, input: ArgumentValue<'_>) -> bool {
        let value = match input {
            ArgumentValue::Selected(value) => value,
            ArgumentValue::Typed(value) if matches!(argument.kind, ArgumentKind::Text { .. }) => value,
            ArgumentValue::Typed(_) => return false,
        };
        if value.is_empty() {
            return false;
        }
        let prior = self.legacy.get(path).and_then(|args| args.get(&argument.name));
        let values = self.values.entry(path.to_string()).or_default().entry(index)
            .or_insert_with(|| prior.filter(|value| !value.is_empty()).cloned().into_iter().collect());
        Self::push(values, clean_value(value));
        true
    }

    fn push(values: &mut Vec<String>, value: String) {
        values.retain(|previous| previous != &value);
        values.insert(0, value);
        values.truncate(MAX_VALUES);
    }

    pub fn parse(text: &str) -> Self {
        let mut memo = Self::default();
        let mut lines = text.lines();
        if lines.next() == Some(VERSION) {
            for line in lines.rev() {
                let Some((path, rest)) = line.split_once('\t') else { continue };
                let Some((key, value)) = rest.rsplit_once('\t') else { continue };
                if let Some(index) = key.strip_prefix("index:").and_then(|n| n.parse::<usize>().ok()) {
                    let values = memo.values.entry(path.to_string()).or_default().entry(index).or_default();
                    Self::push(values, clean_value(value));
                } else if let Some(name) = key.strip_prefix("name:") {
                    memo.set_legacy(path, name, value);
                }
            }
        } else {
            for line in text.lines() {
                // 名前にタブがあっても, パスと値にはタブがないので両端から分けられる.
                if let Some((path, rest)) = line.split_once('\t') {
                    if let Some((name, value)) = rest.rsplit_once('\t') {
                        memo.set_legacy(path, name, value);
                    }
                }
            }
        }
        memo
    }

    fn set_legacy(&mut self, path: &str, name: &str, value: &str) {
        self.legacy.entry(path.to_string()).or_default().insert(name.to_string(), clean_value(value));
    }

    pub fn to_text(&self) -> String {
        use std::fmt::Write;

        let mut text = format!("{VERSION}\n");
        for (path, args) in &self.values {
            for (index, values) in args {
                for value in values {
                    let _ = writeln!(text, "{path}\tindex:{index}\t{value}");
                }
            }
        }
        for (path, args) in &self.legacy {
            for (name, value) in args {
                let _ = writeln!(text, "{path}\tname:{name}\t{value}");
            }
        }
        text
    }
}

fn clean_value(value: &str) -> String {
    value.replace("\r\n", " ").replace(['\r', '\n', '\t'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripts::Script;

    #[test]
    fn reads_old_history_and_preserves_it_when_writing_new_entries() {
        let mut memo = ArgMemo::parse(concat!(
            "broken\na.py\tNote\tolder\na.py\tNote\t猫 犬 鳥 魚\n",
            "a.py\tOutput\tfolder\tC:\\Reports\nb.py\tNote\t\n",
        ));
        assert_eq!(memo.get("a.py", 1, "Note"), ["猫 犬 鳥 魚"]);
        assert_eq!(memo.get("a.py", 0, "Output\tfolder"), [r"C:\Reports"]);
        assert_eq!(memo.get("b.py", 0, "Note"), [""]);
        assert!(memo.get("b.py", 0, "Unknown").is_empty());

        let script = Script::from_source("a.py", "# @hikidashi.argument Note").unwrap();
        memo.record(&script.path, 1, &script.arguments[0], ArgumentValue::Typed("new\r\nvalue\there"));
        let reloaded = ArgMemo::parse(&memo.to_text());
        assert_eq!(reloaded.get("a.py", 1, "Renamed"), ["new value here", "猫 犬 鳥 魚"]);
        assert_eq!(reloaded.get("a.py", 0, "Output\tfolder"), [r"C:\Reports"]);
    }

    #[test]
    fn history_keeps_five_distinct_values_per_script_and_position() {
        let source = "# @hikidashi.keyword run\n# @hikidashi.argument Note\n# @hikidashi.argument Note";
        let script = Script::from_source("a.py", source).unwrap();
        let other = Script::from_source("b.py", source).unwrap();
        let mut memo = ArgMemo::default();
        for value in ["one", "two", "three", "four", "five", "six", "three"] {
            memo.record(&script.path, 0, &script.arguments[0], ArgumentValue::Typed(value));
        }
        memo.record(&script.path, 1, &script.arguments[1], ArgumentValue::Typed("second"));
        memo.record(&other.path, 0, &other.arguments[0], ArgumentValue::Typed("other"));
        let reloaded = ArgMemo::parse(&memo.to_text());
        assert_eq!(reloaded.get("a.py", 0, "Note"), ["three", "six", "five", "four", "two"]);
        assert_eq!(reloaded.get("a.py", 1, "Note"), ["second"]);
        assert_eq!(reloaded.get("b.py", 0, "Note"), ["other"]);
    }

    #[test]
    fn row_history_uses_the_selected_value_and_ignores_typed_queries() {
        let source = "# @hikidashi.keyword folder\n# @hikidashi.argument folder\n# @hikidashi.argument url";
        let script = Script::from_source("open.py", source).unwrap();
        let mut memo = ArgMemo::default();
        memo.record(&script.path, 0, &script.arguments[0], ArgumentValue::Selected(r"C:\Reports"));
        memo.record(&script.path, 0, &script.arguments[0], ArgumentValue::Typed("reports draft"));
        memo.record(&script.path, 1, &script.arguments[1], ArgumentValue::Selected("https://example.com/"));
        let reloaded = ArgMemo::parse(&memo.to_text());
        assert_eq!(reloaded.get("open.py", 0, "folder"), [r"C:\Reports"]);
        assert_eq!(reloaded.get("open.py", 1, "url"), ["https://example.com/"]);
    }
}
