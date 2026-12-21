//! 拡張の一覧を最後に読めた時刻と一緒に残す.

use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::collections::BTreeMap;

pub const DIRECTORY: &str = "ext-lists";

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SavedList<Items, Options, Redactions> {
    /// UNIX時刻(秒).
    pub read_at: u64,
    pub items: Items,
    pub options: Options,
    pub log_redactions: Redactions,
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    #[serde(default)]
    pub file_read_at: BTreeMap<String, u64>,
}

pub fn paths_match(saved: &BTreeMap<String, String>, current: &BTreeMap<String, String>) -> bool {
    !current.is_empty() && saved == current
}

pub fn should_persist(has_redactions: bool) -> bool { !has_redactions }

impl<Items, Options, Redactions> SavedList<Items, Options, Redactions>
where
    Self: serde::de::DeserializeOwned,
{
    pub fn read(path: &Path) -> io::Result<Option<Self>> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        Ok(Some(serde_json::from_reader(BufReader::new(file))?))
    }
}

impl<Items, Options, Redactions> SavedList<Items, Options, Redactions>
where
    Self: Serialize,
{
    pub fn write(&self, path: &Path) -> io::Result<()> {
        static NEXT_WRITE: AtomicU64 = AtomicU64::new(0);
        let mut temp = path.as_os_str().to_owned();
        let seq = NEXT_WRITE.fetch_add(1, Ordering::Relaxed);
        temp.push(format!(".{}.{seq}.tmp", std::process::id()));
        let temp = PathBuf::from(temp);
        if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let result = (|| {
            let mut writer = BufWriter::new(File::create(&temp)?);
            serde_json::to_writer(&mut writer, self)?;
            writer.flush()?;
            drop(writer);
            fs::rename(&temp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_latest_list_and_read_time() {
        let dir = std::env::temp_dir().join(format!("hikidashi-ext-lists-{}", std::process::id()));
        let path = dir.join(DIRECTORY).join("parts.json");
        type List = SavedList<Vec<String>, Option<usize>, Vec<String>>;
        assert_eq!(List::read(&path).unwrap(), None);

        let first = List { read_at: 100, items: vec!["抵抗".into()], options: Some(0), log_redactions: vec![], files: [("parts".into(), r"C:\parts.csv".into())].into(), file_read_at: [("parts".into(), 100)].into() };
        first.write(&path).unwrap();
        let files = first.files.clone();
        assert_eq!(List::read(&path).unwrap(), Some(first));

        let second = List { read_at: 200, items: vec![], options: None, log_redactions: vec![], files, file_read_at: BTreeMap::new() };
        second.write(&path).unwrap();
        assert_eq!(List::read(&path).unwrap(), Some(second));

        fs::write(&path, br#"{"read_at":200,"items":"broken"}"#).unwrap();
        assert!(List::read(&path).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn list_is_usable_only_for_the_same_file_paths() {
        let saved = [("parts".into(), r"C:\parts.csv".into()), ("docs".into(), r"\\server\share".into())].into();
        assert!(paths_match(&saved, &saved.clone()));
        assert!(!paths_match(&saved, &[("parts".into(), r"D:\parts.csv".into()), ("docs".into(), r"\\server\share".into())].into()));
        assert!(!paths_match(&saved, &[("parts".into(), r"C:\parts.csv".into())].into()));
    }

    #[test]
    fn secret_redactions_disable_persistence() {
        assert!(should_persist(false));
        assert!(!should_persist(true));
    }

}
