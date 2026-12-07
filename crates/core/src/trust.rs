//! パスごとに, 確認済みのスクリプトの中身を覚える.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Trust {
    hashes: BTreeMap<String, u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Confirmation {
    FirstRun,
    Changed,
    Approved,
    Trusted,
}

fn hash(bytes: &[u8]) -> u64 {
    // FNV-1a 64ビット. 確認済みの中身から変わったかを調べるために使う.
    let mut hash = 0xcbf29ce484222325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

impl Trust {
    pub fn confirmation(&self, path: &str, contents: &[u8], previewed: Option<&[u8]>) -> Confirmation {
        if let Some(previewed) = previewed {
            return if previewed == contents { Confirmation::Approved } else { Confirmation::Changed };
        }
        match self.hashes.get(path) {
            None => Confirmation::FirstRun,
            Some(&saved) if saved == hash(contents) => Confirmation::Trusted,
            Some(_) => Confirmation::Changed,
        }
    }

    pub fn trust(&mut self, path: &str, contents: impl AsRef<[u8]>) {
        self.hashes.insert(path.to_string(), hash(contents.as_ref()));
    }

    pub fn forget(&mut self, path: &str) -> bool {
        self.hashes.remove(path).is_some()
    }

    pub fn parse(text: &str) -> Self {
        let hashes = text.lines().filter_map(|line| {
            let (path, hash) = line.split_once('\t')?;
            Some((path.to_string(), u64::from_str_radix(hash, 16).ok()?))
        }).collect();
        Self { hashes }
    }

    pub fn to_text(&self) -> String {
        self.hashes.iter().map(|(path, hash)| format!("{path}\t{hash:016x}\n")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmation_follows_path_and_contents_and_survives_reload() {
        let path = r"C:\scripts\a.py";
        let mut trust = Trust::default();
        assert_eq!(trust.confirmation(path, b"hello", None), Confirmation::FirstRun);
        trust.trust(path, "hello");
        assert_eq!(trust.confirmation(path, b"hello", None), Confirmation::Trusted);
        assert_eq!(trust.confirmation(path, b"hello\n", None), Confirmation::Changed);
        assert_eq!(trust.confirmation(r"C:\scripts\b.py", b"hello", None), Confirmation::FirstRun);
        assert_eq!(trust.to_text(), format!("{path}\ta430d84680aabd0b\n"));
        let mut loaded = Trust::parse(&format!("bad line\nother.py\tnot-hex\n{}", trust.to_text()));
        assert_eq!(loaded, trust);
        loaded.trust(path, "hello\n");
        assert_eq!(loaded.confirmation(path, b"hello\n", None), Confirmation::Trusted);
        assert_eq!(loaded.confirmation(path, b"hello", None), Confirmation::Changed);
        assert!(loaded.forget(path));
        assert_eq!(loaded.confirmation(path, b"hello\n", None), Confirmation::FirstRun);
    }

    #[test]
    fn enter_approves_only_the_contents_shown_in_the_preview() {
        let path = r"C:\scripts\a.py";
        let mut trust = Trust::default();
        assert_eq!(trust.confirmation(path, b"new", Some(b"old")), Confirmation::Changed);
        assert_eq!(trust.confirmation(path, b"new", Some(b"new")), Confirmation::Approved);
        trust.trust(path, b"old");
        assert_eq!(trust.confirmation(path, b"old", Some(b"new")), Confirmation::Changed);
    }
}
