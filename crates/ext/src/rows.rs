//! 拡張が返す行の装飾と一覧の指定.

use crate::{ExtItem, ExtRow, Failure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum RowIcon {
    Calendar,
    Clipboard,
    Calc,
    Window,
    Add,
    File(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct RowTag {
    pub text: String,
    pub warn: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct RowStyle {
    pub icon: Option<RowIcon>,
    pub tag: Option<RowTag>,
    pub dim: bool,
    pub bold: Vec<(u32, u32)>,
    pub subtitle_bold: Vec<(u32, u32)>,
    pub enter_none: bool,
}

pub(super) const STYLE_FIELDS: [&str; 6] = ["icon", "tag", "dim", "bold", "subtitleBold", "enter"];

impl RowStyle {
    pub(super) fn read(row: &Value, title: &str, subtitle: &str, items: bool, warn: &mut impl FnMut(String)) -> Self {
        let read = |key, parser: fn(&Value) -> Option<bool>, warn: &mut _| {
            optional(row, key, parser, warn).unwrap_or_default()
        };
        Self {
            icon: optional(row, "icon", |value| {
                match value.as_str() {
                    Some("calendar") => Some(RowIcon::Calendar),
                    Some("clipboard") => Some(RowIcon::Clipboard),
                    Some("calc") => Some(RowIcon::Calc),
                    Some("window") => Some(RowIcon::Window),
                    Some("add") => Some(RowIcon::Add),
                    _ => value.get("file")?.as_str().map(|path| RowIcon::File(path.into())),
                }
            }, &mut |message| {
                if let Some(name) = row["icon"].as_str() {
                    warn(format!("unknown icon {name:?}"));
                } else {
                    warn(message);
                }
            }),
            tag: optional(row, "tag", |value| {
                let (text, warn) = if let Some(text) = value.as_str() {
                    (text, false)
                } else {
                    let warn = value.get("warn").map_or(Some(false), Value::as_bool)?;
                    (value.get("text")?.as_str()?, warn)
                };
                Some(RowTag { text: text.chars().take(16).collect(), warn })
            }, warn),
            dim: read("dim", Value::as_bool, warn),
            bold: if items { vec![] } else { ranges(row, "bold", title, warn) },
            subtitle_bold: ranges(row, "subtitleBold", subtitle, warn),
            enter_none: read("enter", |value| (value.as_str() == Some("none")).then_some(true), warn),
        }
    }
}

fn optional<T>(row: &Value, key: &str, parse: impl FnOnce(&Value) -> Option<T>, warn: &mut impl FnMut(String)) -> Option<T> {
    row.get(key).and_then(|value| parse(value).or_else(|| {
        warn(format!("invalid {key}"));
        None
    }))
}

fn ranges(row: &Value, key: &str, text: &str, warn: &mut impl FnMut(String)) -> Vec<(u32, u32)> {
    optional(row, key, |value| {
        let len = text.chars().count() as f64;
        let index = |value: &Value| {
            value.as_f64().filter(|number| number.fract() == 0.0)
                .map(|number| number.clamp(0.0, len) as u32)
        };
        let mut ranges = value.as_array()?.iter().map(|pair| {
            let [start, end] = pair.as_array()?.as_slice() else { return None };
            Some((index(start)?, index(end)?))
        }).collect::<Option<Vec<_>>>()?;
        ranges.sort_unstable();
        let mut merged: Vec<(u32, u32)> = Vec::new();
        for (start, end) in ranges.into_iter().filter(|(start, end)| start < end) {
            if let Some(last) = merged.last_mut().filter(|last| last.1 >= start) {
                last.1 = last.1.max(end);
            } else {
                merged.push((start, end));
            }
        }
        Some(merged)
    }, warn).unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum ItemWord {
    Text(String),
    WithSubtitle { word: String, subtitle: String },
}

impl ItemWord {
    pub fn text(&self) -> &str {
        match self {
            Self::Text(word) | Self::WithSubtitle { word, .. } => word,
        }
    }

    pub(super) fn from_json(value: &Value) -> Option<Self> {
        if let Some(text) = value.as_str() {
            return Some(Self::Text(text.into()));
        }
        Some(Self::WithSubtitle {
            word: value.get("word")?.as_str()?.into(),
            subtitle: value.get("subtitle")?.as_str()?.into(),
        })
    }
}

impl From<&str> for ItemWord {
    fn from(word: &str) -> Self {
        Self::Text(word.into())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Selection {
    #[default]
    First,
    None,
    Index(usize),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ListOptions {
    pub select: Selection,
    pub top: Option<usize>,
    pub status: Option<String>,
    /// 下の帯を警告の色で出す(`status: { text, warn: true }`)
    pub status_warn: bool,
}

pub(super) const LIST_FIELDS: [&str; 3] = ["select", "top", "status"];

impl ListOptions {
    pub(super) fn read(value: &Value) -> Result<Self, Failure> {
        let index = |value: &Value| {
            value.as_f64().filter(|n| *n >= 0.0 && n.fract() == 0.0).map(|n| n as usize)
        };
        let select = match value.get("select") {
            None => Selection::First,
            Some(Value::Null) => Selection::None,
            Some(value) => Selection::Index(index(value).ok_or("select must be a nonnegative integer or null")?),
        };
        let top = value.get("top").map(|value| index(value).ok_or("top must be a nonnegative integer")).transpose()?;
        let (status, status_warn) = match value.get("status") {
            None => (None, false),
            Some(Value::String(text)) => (Some(text.as_str()), false),
            Some(status) => {
                let text = status.get("text").and_then(Value::as_str);
                let warn = status.get("warn").map_or(Some(false), Value::as_bool);
                match (text, warn) {
                    (Some(text), Some(warn)) => (Some(text), warn),
                    _ => return Err("status must be a string or { text, warn? }".into()),
                }
            }
        };
        let status = status.filter(|text| !text.is_empty()).map(|text| text.replace(['\r', '\n'], " "));
        Ok(Self { select, top, status_warn: status_warn && status.is_some(), status })
    }

    pub fn logs_position(&self) -> bool {
        self.select != Selection::First || self.top.is_some()
    }

    pub fn position(&self, len: usize, visible: usize, select_applies: bool, keep: Option<usize>) -> (usize, Option<usize>) {
        if len == 0 {
            return (0, None);
        }
        let last = len - 1;
        let mut top = self.top.unwrap_or_default().min(last);
        let selected = keep.or_else(|| match if select_applies { self.select } else { Selection::First } {
            Selection::First => Some(0),
            Selection::None => None,
            Selection::Index(index) => Some(index.min(last)),
        });
        if let Some(selected) = selected {
            let visible = visible.max(1);
            top = top.clamp((selected + 1).saturating_sub(visible), selected);
        }
        (top, selected)
    }
}

/// 同じ入力・拡張で選び直した行のIDが残っていれば, 新しい一覧での位置を返す.
pub fn retained_selection(same_search: bool, selected_id: Option<&str>, rows: &[ExtRow]) -> Option<usize> {
    let id = selected_id.filter(|id| same_search && !id.is_empty())?;
    rows.iter().position(|row| row.id == id)
}

impl ExtItem {
    pub fn enter_runs_action(&self) -> bool {
        !self.style.enter_none && !self.kind_explicit && !self.actions.is_empty()
    }
}
