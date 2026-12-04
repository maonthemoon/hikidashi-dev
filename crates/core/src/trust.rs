//! パスごとに, 確認済みのスクリプトの中身を覚える.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Trust {
    hashes: BTreeMap<String, u64>,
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
    pub fn has_record(&self, path: &str) -> bool {
        self.hashes.contains_key(path)
    }

    pub fn needs_confirm(&self, path: &str, contents: impl AsRef<[u8]>) -> bool {
        self.hashes.get(path).is_none_or(|&saved| saved != hash(contents.as_ref()))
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
        assert!(trust.needs_confirm(path, "hello"));
        trust.trust(path, "hello");
        assert!(!trust.needs_confirm(path, "hello"));
        assert!(trust.needs_confirm(path, "hello\n"));
        assert!(trust.needs_confirm(r"C:\scripts\b.py", "hello"));
        assert_eq!(trust.to_text(), format!("{path}\ta430d84680aabd0b\n"));
        let mut loaded = Trust::parse(&format!("bad line\nother.py\tnot-hex\n{}", trust.to_text()));
        assert_eq!(loaded, trust);
        loaded.trust(path, "hello\n");
        assert!(!loaded.needs_confirm(path, "hello\n"));
        assert!(loaded.needs_confirm(path, "hello"));
        assert!(loaded.forget(path));
        assert!(loaded.needs_confirm(path, "hello\n"));
    }
}
