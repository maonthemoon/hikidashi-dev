//! 操作用スクリプトの引数を宣言順に受け取る.

use crate::scripts::ActionArgument;

pub struct ArgFlow {
    arguments: Vec<ActionArgument>,
    values: Vec<String>,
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
        Some(Self { arguments, values, index: 0 })
    }

    pub fn current(&self) -> (&ActionArgument, &str) {
        (&self.arguments[self.index], &self.values[self.index])
    }

    /// 表示用の欄の番号(1から)と欄の数.
    pub fn position(&self) -> (usize, usize) {
        (self.index + 1, self.arguments.len())
    }

    pub fn submit(&mut self, value: String) -> Advance {
        let required_empty = value.is_empty() && !self.arguments[self.index].optional;
        self.values[self.index] = value;
        if required_empty {
            return Advance::Required;
        }
        if self.index + 1 < self.arguments.len() {
            self.index += 1;
            return Advance::Next;
        }
        // 途中の空は残し, 後ろの空だけ省く.
        let end = self.values.iter().rposition(|value| !value.is_empty()).map_or(0, |i| i + 1);
        Advance::Run(self.values[..end].to_vec())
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

    pub fn entered(&self) -> impl Iterator<Item = (&str, &str)> {
        self.arguments.iter().zip(&self.values)
            .filter(|(_, value)| !value.is_empty())
            .map(|(argument, value)| (argument.name.as_str(), value.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(declarations: &[(&str, bool)]) -> ArgFlow {
        ArgFlow::new(declarations.iter().map(|&(name, optional)| {
            ActionArgument { name: name.into(), optional }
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
        assert_eq!(flow.entered().collect::<Vec<_>>(), [("note", "abc"), ("format", " PDF ")]);
    }

    #[test]
    fn all_optional_can_be_omitted() {
        assert!(ArgFlow::new(vec![]).is_none());
        let mut flow = flow(&[("to", true)]);
        assert_eq!(flow.submit(String::new()), Advance::Run(vec![]));
    }
}
