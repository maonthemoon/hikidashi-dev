//! Outlookの予定(`cal `, K62). 読むのと開くのは画面の側(アプリ)がCOMで行い,
//! ここは予定の持ち方と, 拡張に渡す範囲の取り出しだけ. 行の文字, 絞り込み, 並べ方は同梱の拡張`calendar.js`が作る.
//!
//! 時刻は「現地時間をUTCとみなしたUNIX秒」(以下, 現地の秒)で持つ. OutlookのStartとEndは現地時間で来るので,
//! そのまま秒にすれば夏時間の切り替わりをまたいでもずれない. 今の時刻はUTCのUNIX秒と, 現地時間とUTCの差(秒)で受け取る.

use serde::{Deserialize, Serialize};

/// Outlookから読む前後の日数
const READ_DAYS: i64 = 14;
/// 読む件数の上限
pub const MAX_EVENTS: usize = 500;
const DAY: i64 = 86_400;

/// 予定の1件
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub subject: String,
    pub location: String,
    /// 始まりと終わり(現地の秒)
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    /// Outlookで開くときの鍵. 繰り返しの予定では, どの回も同じ(シリーズの)ID
    pub entry_id: String,
}

/// 前回Outlookから読んだ予定(`calendar.json`)
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cache {
    /// 読み終えた時刻(UTCのUNIX秒)
    pub read_at: u64,
    pub events: Vec<Event>,
}

impl Cache {
    pub fn from_json(bytes: &[u8]) -> serde_json::Result<Self> {
        // PowerShellやメモ帳で書いたUTF-8ファイルではBOMが付くことがある
        serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
    }

    pub fn to_json(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec(self)
    }
}

/// 今の現地の秒
pub fn local_now(now: u64, tz: i64) -> i64 {
    now as i64 + tz
}

/// 現地の秒の日(1970-01-01からの日数)
fn day_of(t: i64) -> i64 {
    t.div_euclid(DAY)
}

/// UNIX日から(年, 月, 日)
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// 現地の秒から(年, 月, 日, 時, 分)
pub fn parts(t: i64) -> (i64, u32, u32, u32, u32) {
    let (y, m, d) = civil(day_of(t));
    let s = t.rem_euclid(DAY);
    (y, m, d, (s / 3600) as u32, ((s % 3600) / 60) as u32)
}

/// OLEの日時(1899-12-30からの日数. 現地時間)を現地の秒にする
pub fn from_ole_date(d: f64) -> i64 {
    ((d - 25_569.0) * DAY as f64).round() as i64
}

/// 読む範囲(現地の秒): 今日の14日前の0時から15日後の0時まで
pub fn read_window(now: u64, tz: i64) -> (i64, i64) {
    let today = day_of(local_now(now, tz));
    ((today - READ_DAYS) * DAY, (today + READ_DAYS + 1) * DAY)
}

/// 範囲は終端を含まない. 長さが0の予定は始まりの時刻で判定する.
pub fn overlaps(e: &Event, from: i64, to: i64) -> bool {
    e.start < to && (e.end > from || e.start >= from)
}

/// 指定の範囲にかかる予定を始まる順(同じなら件名の順)に返す.
pub fn events_in_range(events: &[Event], from: i64, until: i64) -> Vec<&Event> {
    let mut events: Vec<_> = events.iter().filter(|e| overlaps(e, from, until)).collect();
    events.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| a.subject.cmp(&b.subject)));
    events
}

/// 現地の秒を年月日と時分で表す.
pub fn local_iso_minute(t: i64) -> String {
    let (y, m, d, h, min) = parts(t);
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3600;
    /// 2026-11-27(金)の0時(現地の秒)
    const D: i64 = 20_784 * DAY;
    const JST: i64 = 9 * H;
    /// 2026-12-02(水)の0時(現地の秒)と13:20(UTCのUNIX秒)
    const WED: i64 = D + 5 * DAY;
    const WED_NOW: u64 = (WED + 13 * H + 20 * 60 - JST) as u64;

    fn ev(subject: &str, start: i64, mins: i64) -> Event {
        Event { subject: subject.into(), location: String::new(), start, end: start + mins * 60, all_day: false, entry_id: format!("id-{subject}") }
    }

    #[test]
    fn explicit_range_includes_overlapping_events_in_start_order() {
        let events = [
            ev("Midnight after", D + DAY, 0),
            ev("End of day", D + DAY - 60, 30),
            ev("Ends at start", D - H, 60),
            ev("Overnight", D - H, 90),
            Event { subject: "All day".into(), location: String::new(), start: D, end: D + DAY, all_day: true, entry_id: "id-All day".into() },
        ];
        let results = events_in_range(&events, D, D + DAY);
        assert_eq!(results.iter().map(|e| e.subject.as_str()).collect::<Vec<_>>(), ["Overnight", "All day", "End of day"]);
        assert_eq!(local_iso_minute(results[0].start), "2026-11-26T23:00");
        assert_eq!(local_iso_minute(results[0].end), "2026-11-27T00:30");
    }

    #[test]
    fn dates() {
        assert_eq!(civil(20_784), (2026, 11, 27));
        assert_eq!(parts(D + 9 * H + 5 * 60), (2026, 11, 27, 9, 5));
        // 2026-11-27 0:00 = OLEの46353
        assert_eq!(from_ole_date(46_353.0), D);
        assert_eq!(from_ole_date(46_353.0 + 10.5 / 24.0), D + 10 * H + 30 * 60);
        assert_eq!(read_window(WED_NOW, JST), (WED - 14 * DAY, WED + 15 * DAY));
    }

    #[test]
    fn cache_reads_and_writes_calendar_json() {
        let json = br#"{"read_at":1796185200,"events":[{"subject":"Meeting","location":"Room A","start":1796217600,"end":1796221200,"all_day":false,"entry_id":"id-1"}]}"#;
        let cache = Cache::from_json(json).unwrap();
        assert_eq!(cache, Cache {
            read_at: 1_796_185_200,
            events: vec![Event {
                subject: "Meeting".into(), location: "Room A".into(), start: 1_796_217_600, end: 1_796_221_200,
                all_day: false, entry_id: "id-1".into(),
            }],
        });
        let value = |bytes: &[u8]| serde_json::from_slice::<serde_json::Value>(bytes).unwrap();
        assert_eq!(value(&cache.to_json().unwrap()), value(json));
        assert_eq!(Cache::from_json(&[b"\xef\xbb\xbf".as_slice(), json].concat()).unwrap(), cache);
        assert!(Cache::from_json(br#"{"read_at":1796185200,"events":[{}]}"#).is_err());
        assert!(Cache::from_json(br#"{"read_at":1796185200,"events":["#).is_err());
    }
}
