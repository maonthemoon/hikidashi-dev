//! 操作用のスクリプトに前に入れた値を覚える.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArgMemo {
    values: BTreeMap<String, BTreeMap<String, String>>,
}

impl ArgMemo {
    pub fn get(&self, path: &str, name: &str) -> Option<&str> {
        self.values.get(path)?.get(name).map(String::as_str)
    }

    pub fn set(&mut self, path: &str, name: &str, value: &str) {
        let value = value.replace("\r\n", " ").replace(['\r', '\n', '\t'], " ");
        self.values.entry(path.to_string()).or_default().insert(name.to_string(), value);
    }

    pub fn parse(text: &str) -> Self {
        let mut memo = Self::default();
        for line in text.lines() {
            // 名前にタブがあっても, パスと値にはタブがないので両端から分けられる.
            if let Some((path, rest)) = line.split_once('\t') {
                if let Some((name, value)) = rest.rsplit_once('\t') {
                    memo.set(path, name, value);
                }
            }
        }
        memo
    }

    pub fn to_text(&self) -> String {
        let mut text = String::new();
        for (path, args) in &self.values {
            for (name, value) in args {
                text.push_str(&format!("{path}\t{name}\t{value}\n"));
            }
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memo_round_trips_latest_values_by_path_and_name() {
        let mut memo = ArgMemo::default();
        assert_eq!(memo.get("a.py", "Note"), None);
        memo.set("a.py", "Note", "old");
        memo.set("a.py", "Note", "猫\r\n犬\t鳥\n魚");
        memo.set("a.py", "Output\tfolder", r"C:\Reports");
        memo.set("b.py", "Note", "");
        assert_eq!(memo.get("a.py", "Note"), Some("猫 犬 鳥 魚"));
        assert_eq!(memo.get("a.py", "Output\tfolder"), Some(r"C:\Reports"));
        assert_eq!(memo.get("b.py", "Note"), Some(""));
        assert_eq!(memo.to_text(), "a.py\tNote\t猫 犬 鳥 魚\na.py\tOutput\tfolder\tC:\\Reports\nb.py\tNote\t\n");
        assert_eq!(ArgMemo::parse(&format!("broken\na.py\tNote\told\n{}", memo.to_text())), memo);
    }
}
