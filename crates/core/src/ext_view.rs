//! 拡張の検索待ちと右の欄で使う, OSに依存しない計算.

use std::time::{Duration, Instant};

pub struct ReadTime {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
}

impl ReadTime {
    pub fn display(&self) -> String {
        format!("{}/{} {:02}:{:02}", self.month, self.day, self.hour, self.minute)
    }

    pub fn log(&self) -> String {
        format!("{:04}-{:02}-{:02} {:02}:{:02}", self.year, self.month, self.day, self.hour, self.minute)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileIssue {
    Unreachable(String),
    Missing(String),
}

impl FileIssue {
    pub fn from_read_error(reason: &str) -> Option<Self> {
        if let Some(share) = reason.strip_prefix("can't reach ") {
            Some(Self::Unreachable(share.into()))
        } else {
            reason.strip_prefix("can't find ").map(|name| Self::Missing(name.into()))
        }
    }

    fn heading(&self, label: &str) -> String {
        match self {
            Self::Unreachable(_) => format!("Can't reach {label}"),
            Self::Missing(name) => format!("Can't find {name}"),
        }
    }

    pub fn saved_list_notice(&self, label: &str, read_at: &ReadTime) -> String {
        let suffix = match self {
            Self::Unreachable(_) => "",
            Self::Missing(_) => " · choose it again in Settings",
        };
        format!("{} · showing the list from {}{suffix}", self.heading(label), read_at.display())
    }

    pub fn warning_row(&self, label: &str, folder: bool) -> (String, String) {
        let subtitle = match (self, folder) {
            (Self::Unreachable(share), false) => format!("{share} isn't reachable. Press Enter to choose another file."),
            (Self::Unreachable(share), true) => format!("{share} isn't reachable. Press Enter to choose another folder."),
            (Self::Missing(_), false) => "Press Enter to choose the file again.".into(),
            (Self::Missing(_), true) => "Press Enter to choose the folder again.".into(),
        };
        (self.heading(label), subtitle)
    }
}

pub fn file_status(chosen: bool, issue: Option<&FileIssue>, read: Option<(&ReadTime, usize)>) -> String {
    if !chosen {
        return "Not chosen".into();
    }
    match (issue, read) {
        (Some(FileIssue::Unreachable(_)), _) => "Can't reach".into(),
        (Some(FileIssue::Missing(_)), _) => "Can't find".into(),
        (None, Some((read_at, rows))) => {
            let digits = rows.to_string();
            let mut grouped = String::new();
            for (index, digit) in digits.char_indices() {
                if index > 0 && (digits.len() - index) % 3 == 0 {
                    grouped.push(',');
                }
                grouped.push(digit);
            }
            format!("Read {} · {grouped} rows", read_at.display())
        }
        (None, None) => String::new(),
    }
}

/// 今呼べるならNone. 待つなら, 期限より前に呼ばないようmsを切り上げる.
pub fn wait_remaining(changed_at: Instant, now: Instant, wait_ms: u64) -> Option<u32> {
    let remaining = Duration::from_millis(wait_ms).saturating_sub(now.saturating_duration_since(changed_at));
    let remaining = remaining.as_nanos().div_ceil(1_000_000);
    (remaining != 0).then_some(remaining.min(u128::from(u32::MAX)) as u32)
}

#[derive(Debug, PartialEq, Eq, Hash, Clone)]
pub struct DetailKey {
    extension: String,
    row: RowIdentity,
}

#[derive(Debug, PartialEq, Eq, Hash, Clone)]
enum RowIdentity {
    Id(String),
    Title(String),
}

impl DetailKey {
    pub fn new(extension: &str, id: &str, title: &str) -> Self {
        let row = if id.is_empty() { RowIdentity::Title(title.into()) } else { RowIdentity::Id(id.into()) };
        Self { extension: extension.into(), row }
    }
}

/// 幅を変える前の中心を保ち, 作業領域からはみ出す分を収める.
pub fn centered_width(left: i32, old_width: i32, width: i32, work_left: i32, work_right: i32) -> (i32, i32) {
    let width = width.min(work_right - work_left);
    let left = left + (old_width - width) / 2;
    (left.clamp(work_left, work_right - width), width)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_file_list_notice_uses_local_time_and_the_reason_for_the_failure() {
        let read_at = ReadTime { year: 2026, month: 1, day: 8, hour: 7, minute: 3 };
        let offline = FileIssue::from_read_error(r"can't reach \\server\share").unwrap();
        let missing = FileIssue::from_read_error("can't find 部品.csv").unwrap();
        assert_eq!(offline.saved_list_notice("Parts table", &read_at), "Can't reach Parts table · showing the list from 1/8 07:03");
        assert_eq!(missing.saved_list_notice("Parts table", &read_at), "Can't find 部品.csv · showing the list from 1/8 07:03 · choose it again in Settings");
        assert_eq!(read_at.log(), "2026-01-08 07:03");
    }

    #[test]
    fn file_status_distinguishes_an_unset_path_a_successful_read_and_a_failed_refresh() {
        let read_at = ReadTime { year: 2026, month: 12, day: 18, hour: 10, minute: 30 };
        let offline = FileIssue::Unreachable(r"\\server\share".into());
        let missing = FileIssue::Missing("parts.csv".into());
        let last_read = Some((&read_at, 1240));
        assert_eq!(file_status(false, None, None), "Not chosen");
        assert_eq!(file_status(true, None, last_read), "Read 12/18 10:30 · 1,240 rows");
        assert_eq!(file_status(true, Some(&offline), last_read), "Can't reach");
        assert_eq!(file_status(true, Some(&missing), last_read), "Can't find");
    }

    #[test]
    fn file_warning_names_the_share_or_file_and_offers_the_right_picker() {
        let offline = FileIssue::Unreachable(r"\\server\share".into());
        let missing = FileIssue::Missing("parts.csv".into());
        assert_eq!(offline.warning_row("Parts table", false), (
            "Can't reach Parts table".into(),
            r"\\server\share isn't reachable. Press Enter to choose another file.".into(),
        ));
        assert_eq!(missing.warning_row("Parts table", false), (
            "Can't find parts.csv".into(), "Press Enter to choose the file again.".into(),
        ));
        assert_eq!(offline.warning_row("Parts folder", true).1,
            r"\\server\share isn't reachable. Press Enter to choose another folder.");
    }

    #[test]
    fn search_wait_restarts_from_the_last_input_change() {
        let start = Instant::now();
        let ms = |n| start + Duration::from_millis(n);
        assert_eq!(wait_remaining(ms(40), ms(339), 300), Some(1));
        assert_eq!(wait_remaining(ms(40), ms(340), 300), None);
        assert_eq!(wait_remaining(ms(290), ms(340), 300), Some(250));
        assert_eq!(wait_remaining(ms(340), ms(340), 0), None);
        assert_eq!(wait_remaining(ms(40), ms(340) - Duration::from_micros(250), 300), Some(1));
    }

    #[test]
    fn detail_cache_uses_extension_and_id_with_title_as_fallback() {
        let key = DetailKey::new("tasks", "12", "Before");
        assert_eq!(key, DetailKey::new("tasks", "12", "After"));
        assert_ne!(key, DetailKey::new("other", "12", "Before"));
        assert_ne!(key, DetailKey::new("tasks", "13", "Before"));
        assert_ne!(key, DetailKey::new("tasks", "", "12"));
        assert_ne!(DetailKey::new("tasks", "", "Before"), DetailKey::new("tasks", "", "After"));
    }

    #[test]
    fn width_preserves_center_when_there_is_room() {
        assert_eq!(centered_width(360, 680, 940, 0, 1400), (230, 940));
        assert_eq!(centered_width(230, 940, 680, 0, 1400), (360, 680));
        let (left, width) = centered_width(360, 850, 1175, 0, 1600);
        assert_eq!(centered_width(left, width, 850, 0, 1600), (360, 850));
    }

    #[test]
    fn width_and_position_fit_the_monitor_work_area() {
        assert_eq!(centered_width(-1890, 680, 940, -1920, 0), (-1920, 940));
        assert_eq!(centered_width(705, 680, 940, 0, 1400), (460, 940));
        assert_eq!(centered_width(120, 680, 940, 100, 900), (100, 800));
    }
}
