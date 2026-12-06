//! 拡張の検索待ちと右の欄で使う, OSに依存しない計算.

use std::time::{Duration, Instant};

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
