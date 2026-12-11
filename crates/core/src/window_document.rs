//! 窓のタイトルから, ファイルの名前やブラウザーのページ名を取り出す.

use crate::files::FileTable;
use rusqlite::{params_from_iter, Connection};
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Browser {
    Chrome,
    Edge,
}

impl Browser {
    pub fn page_title(self, title: &str) -> &str {
        let title = title.trim();
        let suffix = match self {
            Self::Chrome => " - Google Chrome",
            Self::Edge => " - Microsoft Edge",
        };
        if let Some(page) = title.strip_suffix(suffix) {
            return page.trim_end();
        }
        // プロファイル名などの付いた末尾にも対応する.
        if let Some((page, extra)) = title.rsplit_once(suffix) {
            if extra.starts_with(" - ") || (extra.starts_with(" (") && extra.ends_with(')')) {
                return page.trim_end();
            }
        }
        title
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum FileTitle<'a> {
    Path(&'a str),
    Name(&'a str),
}

pub fn file_title(title: &str) -> Option<FileTitle<'_>> {
    let mut name = None;
    let mut start = 0;
    let mut path_start = None;
    let ends = title.match_indices(['-', '—']).filter(|(i, separator)| {
        title[..*i].ends_with(' ') && title[*i + separator.len()..].starts_with(' ')
    }).chain(std::iter::once((title.len(), "")));
    for (end, separator) in ends {
        let part = clean_part(&title[start..end]);
        let absolute = matches!(part.as_bytes(), [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic())
            || part.starts_with(r"\\");
        if absolute {
            path_start = Some(start);
        }
        if let Some(offset) = path_start {
            let path = clean_part(&title[offset..end]);
            let rest = path.get(2..).unwrap_or("");
            if !rest.contains(':') && is_document(path.rsplit(['\\', '/']).next().unwrap_or(path))
                && !path.chars().any(invalid_file_char)
            {
                return Some(FileTitle::Path(path));
            }
        }
        if name.is_none() && !part.contains(['\\', '/', ':']) && !part.chars().any(char::is_whitespace)
            && is_document(part)
        {
            name = Some(FileTitle::Name(part));
        }
        start = end + separator.len();
    }
    name
}

fn clean_part(part: &str) -> &str {
    part.trim().trim_matches('"').trim_start_matches('*')
}

fn is_document(name: &str) -> bool {
    let Some((stem, extension)) = name.rsplit_once('.') else { return false };
    !stem.is_empty() && !extension.is_empty() && extension.len() <= 16
        && extension.bytes().all(|b| b.is_ascii_alphanumeric())
        && !name.chars().any(invalid_file_char) && !crate::window_layout::is_program_document(name)
}

fn invalid_file_char(c: char) -> bool {
    c.is_control() || matches!(c, '<' | '>' | '"' | '|' | '*' | '?')
}

/// 同名のパスが複数あるときは候補にしない. 索引の根が重なるときは同じパスを1件と数える.
pub fn indexed_documents<'a>(
    tables: impl IntoIterator<Item = &'a FileTable>, names: impl IntoIterator<Item = &'a str>,
) -> HashMap<String, String> {
    let mut matches: HashMap<_, _> = names.into_iter().map(|name| (name.to_lowercase(), Some(String::new()))).collect();
    if matches.is_empty() {
        return HashMap::new();
    }
    for table in tables {
        for id in 0..table.len() as u32 {
            if table.is_dir(id) {
                continue;
            }
            let Some(found) = matches.get_mut(table.lower(id)) else { continue };
            if let Some(known) = found {
                let path = table.path(id);
                if known.is_empty() {
                    *known = path;
                } else if known.replace('/', "\\").to_lowercase() != path.replace('/', "\\").to_lowercase() {
                    *found = None;
                }
            }
        }
    }
    matches.into_iter().filter_map(|(name, path)| path.filter(|p| !p.is_empty()).map(|p| (name, p))).collect()
}

/// 一時フォルダーに写した履歴から, ページ名ごとに最新のURLを読む.
pub fn read_history(
    copy: &Path, titles: &[&str], latest: &mut HashMap<String, (i64, String)>,
) -> rusqlite::Result<()> {
    let conn = Connection::open(copy)?;
    for titles in titles.chunks(100) {
        let params = vec!["?"; titles.len()].join(", ");
        // SQLiteでは集約が単独のMAXなら, urlは最大値を持つ行から取れる.
        let mut query = conn.prepare(&format!(
            "SELECT title, MAX(last_visit_time), url FROM urls WHERE title IN ({params}) GROUP BY title"
        ))?;
        let rows = query.query_map(params_from_iter(titles), |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?;
        for row in rows {
            let (title, visit): (String, (i64, String)) = row?;
            let current = latest.entry(title).or_insert_with(|| visit.clone());
            if visit.0 > current.0 || (visit.0 == current.0 && visit.1 < current.1) {
                *current = visit;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_names_and_paths_from_document_window_titles() {
        for (title, expected) in [
            ("見積.xlsx - Excel", Some(FileTitle::Name("見積.xlsx"))),
            ("見積.xlsx  -  互換モード - Excel", Some(FileTitle::Name("見積.xlsx"))),
            ("資料.pdf - Adobe Acrobat Reader (64-bit)", Some(FileTitle::Name("資料.pdf"))),
            ("無題 - メモ帳", None),
            (r"C:\x\a.txt - Notepad++", Some(FileTitle::Path(r"C:\x\a.txt"))),
            (r"notes.txt — C:\Shared Notes\notes.txt — Editor", Some(FileTitle::Path(r"C:\Shared Notes\notes.txt"))),
            (r"C:\Shared - 2026\meeting notes.txt - Editor", Some(FileTitle::Path(r"C:\Shared - 2026\meeting notes.txt"))),
        ] {
            assert_eq!(file_title(title), expected, "{title}");
        }
    }

    #[test]
    fn browser_title_keeps_the_separators_from_the_page() {
        assert_eq!(Browser::Chrome.page_title("週報 - Team wiki - Google Chrome"), "週報 - Team wiki");
        assert_eq!(Browser::Edge.page_title("週報 - Team wiki - Microsoft Edge"), "週報 - Team wiki");
        assert_eq!(Browser::Chrome.page_title("週報 - Team wiki"), "週報 - Team wiki");
    }
}
