//! Windowsのパスの形と, SMBの接続結果を使い続ける時間.
//! SMBの対象と記憶する時間はrustyfilesの`crates/rf-win/src/netprobe.rs`(commit 0426584, MIT)に基づく.

use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub enum Prefix<'a> {
    Unc(&'a str),
    Drive(char),
    Other,
}

/// ドライブ文字だけでは, ローカルかネットワークの割り当てかは決まらない.
pub fn prefix(path: &str) -> Prefix<'_> {
    const SEP: [char; 2] = ['\\', '/'];
    let drive = if let Some(unc) = path.strip_prefix(SEP).and_then(|p| p.strip_prefix(SEP)) {
        let mut parts = unc.splitn(2, SEP);
        let first = parts.next().unwrap_or_default();
        if !matches!(first, "?" | ".") {
            return Prefix::Unc(first);
        }
        let rest = parts.next().unwrap_or_default();
        if let Some((kind, tail)) = rest.split_once(SEP) {
            if kind.eq_ignore_ascii_case("UNC") {
                return Prefix::Unc(tail.split(SEP).next().unwrap_or_default());
            }
        }
        rest
    } else {
        path
    };
    match drive.as_bytes() {
        [letter, b':', ..] if letter.is_ascii_alphabetic() => {
            Prefix::Drive(letter.to_ascii_uppercase() as char)
        }
        _ => Prefix::Other,
    }
}

pub fn smb_server(server: &str) -> Option<&str> {
    let lower = server.to_ascii_lowercase();
    if lower.is_empty()
        || lower.contains('@')
        || matches!(lower.as_str(), "wsl$" | "wsl.localhost" | "tsclient" | "localhost" | "127.0.0.1" | "::1" | "." | "?")
    {
        None
    } else {
        Some(server)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ListingCheck<'a> {
    Windows,
    Smb(&'a str),
    Drive(char),
}

/// SMB接続確認の対象外ならWindows標準のパス確認を使う.
pub fn listing_check(path: &str) -> ListingCheck<'_> {
    match prefix(path) {
        Prefix::Other => ListingCheck::Windows,
        Prefix::Unc(server) => smb_server(server).map_or(ListingCheck::Windows, ListingCheck::Smb),
        Prefix::Drive(letter) => ListingCheck::Drive(letter),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reachability {
    Reachable,
    NotResponding,
}

impl Reachability {
    pub fn is_fresh(self, age: Duration) -> bool {
        age < Duration::from_secs(match self {
            Self::Reachable => 60,
            Self::NotResponding => 5,
        })
    }

    pub fn log_line(self, server: &str, elapsed: Duration) -> String {
        let result = match self {
            Self::Reachable => "reachable",
            Self::NotResponding => "not responding",
        };
        format!(r"net: \\{server} {result} {}ms", elapsed.as_millis())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unc_and_extended_unc_use_the_same_server() {
        assert_eq!(prefix(r"\\server\share\a.txt"), Prefix::Unc("server"));
        assert_eq!(prefix(r"\\?\UNC\server\share"), Prefix::Unc("server"));
        assert_eq!(prefix(r"\\?\unc\server\share"), Prefix::Unc("server"));
        assert_eq!(smb_server("server"), Some("server"));
        assert_eq!(listing_check(r"\\server\share\a.txt"), ListingCheck::Smb("server"));
    }

    #[test]
    fn non_smb_unc_paths_use_windows_checks() {
        for path in [
            r"\\wsl$\Ubuntu\home",
            r"\\wsl.localhost\Ubuntu",
            r"\\files.example.com@SSL\DavWWWRoot",
            r"\\localhost\share",
            r"\\?\UNC\WSL.LOCALHOST\Ubuntu",
        ] {
            assert!(matches!(prefix(path), Prefix::Unc(_)));
            assert_eq!(listing_check(path), ListingCheck::Windows);
        }
    }

    #[test]
    fn drive_letters_require_a_windows_lookup() {
        assert_eq!(prefix(r"C:\x"), Prefix::Drive('C'));
        assert_eq!(prefix(r"Z:\x"), Prefix::Drive('Z'));
        assert_eq!(listing_check(r"Z:\x"), ListingCheck::Drive('Z'));
        assert_eq!(prefix(r"\\?\z:\x"), Prefix::Drive('Z'));
        assert_eq!(prefix(r"\\?\Volume{guid}\x"), Prefix::Other);
        assert_eq!(prefix(r"folder\file.txt"), Prefix::Other);
    }

    #[test]
    fn cached_reachability_expires_at_its_ttl() {
        for (answer, until_ms) in [(Reachability::Reachable, 60_000), (Reachability::NotResponding, 5_000)] {
            assert!(answer.is_fresh(Duration::from_millis(until_ms - 1)));
            assert!(!answer.is_fresh(Duration::from_millis(until_ms)));
        }
    }
}
