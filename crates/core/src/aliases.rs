//! 設定画面でエイリアスを種類とグループで絞る. 行の順はエイリアスの格納順に従う.

use crate::config::{CommandKind, Config};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AliasKind {
    #[default]
    App,
    WebPage,
    Command,
    File,
    Folder,
}

impl AliasKind {
    pub const ALL: [Self; 5] = [Self::App, Self::WebPage, Self::Command, Self::File, Self::Folder];
}

impl From<CommandKind> for AliasKind {
    fn from(kind: CommandKind) -> Self {
        match kind {
            CommandKind::Url => Self::WebPage,
            CommandKind::Run => Self::Command,
            CommandKind::File => Self::File,
            CommandKind::Folder => Self::Folder,
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum AliasId {
    App(String),
    Command(usize),
}

pub struct AliasRow<'a> {
    pub id: AliasId,
    pub word: &'a str,
    pub kind: AliasKind,
    pub opens: &'a str,
    pub group: &'a str,
}

pub fn rows(config: &Config) -> impl Iterator<Item = AliasRow<'_>> {
    let apps = config.alias.iter().map(|(word, opens)| AliasRow {
        id: AliasId::App(word.clone()),
        word,
        kind: AliasKind::App,
        opens,
        group: config.alias_group.get(word).map_or("", String::as_str),
    });
    let commands = config.command.iter().enumerate().map(|(index, command)| {
        let (kind, opens) = command.target().unwrap_or((CommandKind::Url, ""));
        AliasRow {
            id: AliasId::Command(index),
            word: &command.name,
            kind: kind.into(),
            opens,
            group: &command.group,
        }
    });
    apps.chain(commands)
}

#[derive(Default)]
pub struct AliasFilter {
    pub kind: Option<AliasKind>,
    /// Noneはすべて, 空文字はグループなし.
    pub group: Option<String>,
}

impl AliasFilter {
    pub fn rows<'a>(&'a self, config: &'a Config) -> impl Iterator<Item = AliasRow<'a>> {
        rows(config).filter(|row| match self.kind {
            None => true,
            Some(kind) => row.kind == kind && self.group.as_deref().is_none_or(|name| row.group == name),
        })
    }
}

pub fn kind_counts(config: &Config) -> [usize; 5] {
    let mut counts = [0; 5];
    for row in rows(config) {
        counts[row.kind as usize] += 1;
    }
    counts
}

/// 名前順. 名前付きのグループがあれば, グループなしの件数を最後に付ける.
pub fn group_counts(config: &Config, kind: AliasKind) -> Vec<(&str, usize)> {
    let mut counts = BTreeMap::new();
    for row in rows(config).filter(|row| row.kind == kind) {
        *counts.entry(row.group).or_default() += 1;
    }
    let ungrouped = counts.remove("").unwrap_or(0);
    let mut groups: Vec<_> = counts.into_iter().collect();
    if !groups.is_empty() && ungrouped != 0 {
        groups.push(("", ungrouped));
    }
    groups
}
