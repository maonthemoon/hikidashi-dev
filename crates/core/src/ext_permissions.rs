//! 拡張に許可した送り先, クリップボード, サービス, プログラム, ファイルの記録.

use crate::netpath::is_absolute_file_path;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io, path::Path};

pub const FILE_NAME: &str = "ext-allowed.json";

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Grant {
    pub net: Vec<String>,
    pub clipboard: bool,
    #[serde(default)]
    pub uses: Vec<String>,
    #[serde(default)]
    pub run: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, String>,
    /// パスを書いた宣言を利用者が変更したとき, 変更を許した元のパスを残す.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    file_overrides: BTreeMap<String, String>,
    pub date: String,
    // 今の版で意味の分からない項目も, ファイルを書き直すときは残す.
    #[serde(flatten)]
    extra: BTreeMap<String, serde_json::Value>,
}

#[derive(Default)]
pub struct Requirements<'a> {
    pub net: &'a [String],
    pub clipboard: bool,
    pub uses: Vec<String>,
    pub run: Vec<String>,
    /// 宣言した場所の名前とパス. パスを利用者が選ぶ場所はNone.
    pub files: BTreeMap<String, Option<String>>,
}

impl Requirements<'_> {
    pub fn is_empty(&self) -> bool {
        self.net.is_empty() && !self.clipboard && self.uses.is_empty() && self.run.is_empty() && self.files.is_empty()
    }
}

impl Grant {
    pub fn file_path(&self, name: &str, declared: Option<&str>) -> Option<&str> {
        let path = self.files.get(name)?;
        let original = self.file_overrides.get(name);
        (is_absolute_file_path(path) && !path.contains('\0')
            && match (declared, original) {
                (Some(declared), Some(original)) => declared == original,
                (Some(declared), None) => path == declared,
                (None, _) => true,
            })
            .then_some(path.as_str())
    }

    pub fn covers(&self, required: &Requirements<'_>) -> bool {
        (!required.clipboard || self.clipboard)
            && required.net.iter().all(|url| self.net.contains(url))
            && required.uses.iter().all(|name| self.uses.contains(name))
            && required.run.iter().all(|key| self.run.contains(key))
            && required.files.iter().all(|(name, path)| self.file_path(name, path.as_deref()).is_some())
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

    pub fn allows(&self, name: &str, required: &Requirements<'_>) -> bool {
        required.is_empty() || self.get(name).is_some_and(|grant| grant.covers(required))
    }

    pub fn allow(&mut self, name: &str, required: Requirements<'_>, date: String) {
        let grant = self.entry(name);
        grant.net = required.net.to_vec();
        grant.clipboard = required.clipboard;
        grant.uses = required.uses;
        grant.run = required.run;
        let mut overrides = BTreeMap::new();
        grant.files = required.files.into_iter().filter_map(|(name, declared)| {
            let path = grant.file_path(&name, declared.as_deref()).map(str::to_owned).or(declared.clone())?;
            if let Some(original) = declared.filter(|original| original != &path) {
                overrides.insert(name.clone(), original);
            }
            (is_absolute_file_path(&path) && !path.contains('\0')).then_some((name, path))
        }).collect();
        grant.file_overrides = overrides;
        grant.date = date;
    }

    pub fn choose_file(&mut self, extension: &str, name: &str, declared: Option<&str>, path: String, date: String) -> bool {
        if !is_absolute_file_path(&path) || path.contains('\0') {
            return false;
        }
        let grant = self.entry(extension);
        if let Some(original) = declared.filter(|original| *original != path) {
            grant.file_overrides.insert(name.into(), original.into());
        } else {
            grant.file_overrides.remove(name);
        }
        grant.files.insert(name.into(), path);
        grant.date = date;
        true
    }

    fn entry(&mut self, name: &str) -> &mut Grant {
        self.0.entry(name.into()).or_insert_with(|| Grant {
            net: vec![], clipboard: false, uses: vec![], run: vec![], files: BTreeMap::new(),
            file_overrides: BTreeMap::new(), date: String::new(), extra: BTreeMap::new(),
        })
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

    fn requirements(net: &[String], clipboard: bool) -> Requirements<'_> {
        Requirements { net, clipboard, ..Default::default() }
    }

    #[test]
    fn only_new_destinations_and_clipboard_access_require_permission() {
        let first = "https://one.example/".to_string();
        let second = "https://two.example/".to_string();
        let mut grants = Grants::default();
        let one = std::slice::from_ref(&first);
        let both = [first.clone(), second.clone()];
        let two = std::slice::from_ref(&second);
        assert!(grants.allows("example", &requirements(&[], false)));
        assert!(!grants.allows("example", &requirements(one, false)));
        assert!(!grants.allows("example", &requirements(&[], true)));
        grants.allow("example", requirements(one, false), "2026-12-08".into());
        assert!(grants.allows("example", &requirements(one, false)));
        assert!(!grants.allows("example", &requirements(&both, false)));
        assert!(!grants.allows("example", &requirements(one, true)));
        grants.allow("example", requirements(&both, true), "2026-12-08".into());
        assert!(grants.allows("example", &requirements(two, false)));
        assert!(grants.allows("example", &requirements(two, true)));
        assert!(!grants.allows("different", &requirements(two, true)));
    }

    #[test]
    fn permission_file_accepts_extra_fields_and_rejects_broken_records() {
        let dir = std::env::temp_dir().join(format!("hikidashi-ext-allowed-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE_NAME);
        assert!(!Grants::read(&path).unwrap().allows("e2enet", &requirements(&[], true)));
        fs::write(&path, r#"{
            "e2enet": { "net": ["http://127.0.0.1:18765/"], "clipboard": false, "date": "2026-12-08", "programs": ["example.exe"] }
        }"#).unwrap();
        let net = ["http://127.0.0.1:18765/".to_string()];
        let mut grants = Grants::read(&path).unwrap();
        assert!(grants.allows("e2enet", &requirements(&net, false)));
        assert!(grants.get("e2enet").unwrap().uses.is_empty());
        assert!(grants.get("e2enet").unwrap().run.is_empty());
        assert!(grants.get("e2enet").unwrap().files.is_empty());
        let requested = || Requirements {
            net: &net, clipboard: true,
            uses: vec!["clipboard-history".into()], run: vec!["find=where.exe {name} [typing]".into()],
            files: BTreeMap::new(),
        };
        assert!(!grants.allows("e2enet", &requested()));
        grants.allow("e2enet", requested(), "2026-12-09".into());
        fs::write(&path, grants.to_json().unwrap()).unwrap();
        let updated = Grants::read(&path).unwrap();
        assert!(updated.allows("e2enet", &requirements(&net, true)));
        assert!(updated.allows("e2enet", &requested()));
        assert_eq!(updated.get("e2enet").unwrap().date, "2026-12-09");
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["e2enet"]["programs"][0], "example.exe");
        assert_eq!(json["e2enet"]["uses"], serde_json::json!(["clipboard-history"]));
        assert_eq!(json["e2enet"]["run"], serde_json::json!(["find=where.exe {name} [typing]"]));
        for broken in ["{", r#"{"e2enet":{"net":[],"clipboard": "unexpected data","date":"2026-12-08"}}"#] {
            fs::write(&path, broken).unwrap();
            let error = Grants::read(&path).unwrap_err();
            assert!(!error.contains("unexpected data"));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn adding_services_or_changing_command_templates_requires_permission() {
        let mut grants = Grants::default();
        let requested = |uses: &[&str], run: &[&str]| Requirements {
            uses: uses.iter().map(|name| (*name).into()).collect(),
            run: run.iter().map(|key| (*key).into()).collect(),
            ..Default::default()
        };
        let commands = ["find=where.exe {name}", "version=tool.exe --version"];
        let original = || requested(&["calendar", "processes"], &commands);
        assert!(!grants.allows("example", &original()));
        grants.allow("example", original(), "2026-12-08".into());
        assert!(grants.allows("example", &original()));
        assert!(grants.allows("example", &requested(&["processes"], &commands[1..])));
        assert!(!grants.allows("example", &requested(&["calendar", "processes", "kill"], &commands)));
        for changed in ["find=where.exe {name} [typing]", "find=where.exe /Q {name}", "find=another.exe {name}"] {
            assert!(!grants.allows("example", &requested(&["calendar"], &[changed])));
        }
    }

    #[test]
    fn file_grant_keeps_a_chosen_path_when_other_permissions_are_updated() {
        let declared = r"\\server\share\parts.csv";
        let picked = r"C:\parts\old.csv";
        let mut grants = Grants::default();
        let requested = || Requirements {
            files: [("source".into(), Some(declared.into())), ("archive".into(), None)].into(),
            ..Default::default()
        };

        grants.allow("parts", requested(), "2026-12-20".into());
        assert!(!grants.allows("parts", &requested()));

        let mut chosen = requested();
        chosen.files.insert("archive".into(), Some(picked.into()));
        grants.allow("parts", chosen, "2026-12-20".into());

        let mut with_clipboard = requested();
        with_clipboard.clipboard = true;
        grants.allow("parts", with_clipboard, "2026-12-21".into());

        let bytes = grants.to_json().unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["parts"]["files"], serde_json::json!({ "source": declared, "archive": picked }));
        let restored: Grants = serde_json::from_slice(&bytes).unwrap();
        assert!(restored.allows("parts", &requested()));
        assert_eq!(restored.get("parts").unwrap().file_path("archive", None), Some(picked));

        let mut changed = requested();
        changed.files.insert("source".into(), Some(r"\\server\share\new.csv".into()));
        assert!(!restored.allows("parts", &changed));
    }

    #[test]
    fn replacing_a_declared_file_updates_only_that_location_and_requires_consent_if_the_declaration_changes() {
        let declared = r"\\server\share\parts.csv";
        let picked = r"C:\data\parts.csv";
        let required = |path: &str| Requirements {
            clipboard: true, files: [("parts".into(), Some(path.into()))].into(), ..Default::default()
        };
        let mut grants = Grants::default();
        assert!(grants.choose_file("example", "parts", Some(declared), picked.into(), "2026-12-21".into()));
        assert!(!grants.allows("example", &required(declared)));
        grants.allow("example", required(declared), "2026-12-21".into());
        let restored: Grants = serde_json::from_slice(&grants.to_json().unwrap()).unwrap();
        let grant = restored.get("example").unwrap();
        assert_eq!(grant.file_path("parts", Some(declared)), Some(picked));
        assert!(restored.allows("example", &required(declared)));
        assert!(!restored.allows("example", &required(r"C:\new\parts.csv")));
    }
}
