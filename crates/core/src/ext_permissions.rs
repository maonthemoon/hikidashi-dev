//! 拡張に許可した送り先とクリップボードの記録.

use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io, path::Path};

pub const FILE_NAME: &str = "ext-allowed.json";

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Grant {
    pub net: Vec<String>,
    pub clipboard: bool,
    pub date: String,
    // 今の版で意味の分からない項目も, ファイルを書き直すときは残す.
    #[serde(flatten)]
    extra: BTreeMap<String, serde_json::Value>,
}

impl Grant {
    pub fn covers(&self, net: &[String], clipboard: bool) -> bool {
        (!clipboard || self.clipboard) && net.iter().all(|url| self.net.contains(url))
    }
}

#[derive(Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct Grants(BTreeMap<String, Grant>);

impl Grants {
    pub fn read(path: &Path) -> Result<Self, String> {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|err| {
                // 型のエラーに含まれる値(未知の項目も含む)をログに書かない.
                format!("invalid JSON ({:?}) at line {} column {}", err.classify(), err.line(), err.column())
            }),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(err.to_string()),
        }
    }

    pub fn get(&self, name: &str) -> Option<&Grant> {
        self.0.get(name)
    }

    pub fn allows(&self, name: &str, net: &[String], clipboard: bool) -> bool {
        (net.is_empty() && !clipboard) || self.get(name).is_some_and(|grant| grant.covers(net, clipboard))
    }

    pub fn allow(&mut self, name: &str, net: Vec<String>, clipboard: bool, date: String) {
        let grant = self.0.entry(name.into()).or_insert_with(|| Grant {
            net: vec![], clipboard: false, date: String::new(), extra: BTreeMap::new(),
        });
        grant.net = net;
        grant.clipboard = clipboard;
        grant.date = date;
    }

    pub fn revoke(&mut self, name: &str) -> bool {
        self.0.remove(name).is_some()
    }

    pub fn to_json(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec_pretty(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_new_destinations_and_clipboard_access_require_permission() {
        let first = "https://one.example/".to_string();
        let second = "https://two.example/".to_string();
        let mut grants = Grants::default();
        assert!(grants.allows("example", &[], false));
        assert!(!grants.allows("example", std::slice::from_ref(&first), false));
        assert!(!grants.allows("example", &[], true));
        grants.allow("example", vec![first.clone()], false, "2026-12-08".into());
        assert!(grants.allows("example", std::slice::from_ref(&first), false));
        assert!(!grants.allows("example", &[first.clone(), second.clone()], false));
        assert!(!grants.allows("example", std::slice::from_ref(&first), true));
        grants.allow("example", vec![first, second.clone()], true, "2026-12-08".into());
        assert!(grants.allows("example", &[second.clone()], false));
        assert!(grants.allows("example", std::slice::from_ref(&second), true));
        assert!(!grants.allows("different", &[second], true));
    }

    #[test]
    fn permission_file_accepts_extra_fields_and_rejects_broken_records() {
        let dir = std::env::temp_dir().join(format!("hikidashi-ext-allowed-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE_NAME);
        assert!(!Grants::read(&path).unwrap().allows("e2enet", &[], true));
        fs::write(&path, r#"{
            "e2enet": { "net": ["http://127.0.0.1:18765/"], "clipboard": false, "date": "2026-12-08", "programs": ["example.exe"] }
        }"#).unwrap();
        let url = "http://127.0.0.1:18765/".to_string();
        let mut grants = Grants::read(&path).unwrap();
        assert!(grants.allows("e2enet", std::slice::from_ref(&url), false));
        grants.allow("e2enet", vec![url.clone()], true, "2026-12-09".into());
        fs::write(&path, grants.to_json().unwrap()).unwrap();
        let updated = Grants::read(&path).unwrap();
        assert!(updated.allows("e2enet", &[url], true));
        assert_eq!(updated.get("e2enet").unwrap().date, "2026-12-09");
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["e2enet"]["programs"][0], "example.exe");
        for broken in ["{", r#"{"e2enet":{"net":[],"clipboard": "unexpected data","date":"2026-12-08"}}"#] {
            fs::write(&path, broken).unwrap();
            let error = Grants::read(&path).unwrap_err();
            assert!(!error.contains("unexpected data"));
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
