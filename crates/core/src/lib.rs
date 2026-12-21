//! Hikidashiの, 画面とOSに頼らない部分. Raspberry Piの`cargo test`で確かめる.

pub mod appfilter;
pub mod appx;
pub mod fuzzy;
pub mod calc;
pub mod pathlike;
pub mod netpath;
pub mod file_open;
pub mod prompt;
pub mod manual;
pub mod migemo;
pub mod userdict;
pub mod romaji;
pub mod catalog;
pub mod kill;
pub mod files;
pub mod boxdrive;
pub mod search;
pub mod searchlog;
pub mod ext_view;
pub mod ext_lists;
pub mod ext_permissions;
pub mod ext_test;
pub mod builtin;
pub mod config;
pub mod settings_transfer;
pub mod aliases;
pub mod iconpx;
pub mod learn;
pub mod help;
pub mod modering;
pub mod router;
pub mod hotkey;
pub mod openwith;
pub mod markdown;
pub mod compose;
pub mod cdp;
pub mod chatgpt;
pub mod favicon;
pub mod clip;
pub mod snapshot;
pub mod calendar;
pub mod recent;
pub mod scripts;
pub mod kind_actions;
pub mod aiprompt;
pub mod trust;
pub mod argflow;
pub mod argrows;
pub mod argmemo;
pub mod selection;
pub mod sim;
pub mod preview;

pub const REGULAR_APP_NAME: &str = "Hikidashi";
pub const PREVIEW_APP_NAME: &str = "Hikidashi-v1";

/// 版の表記にハイフンがある試し版は, 通常版と名前を分ける.
pub const fn app_name(version: &str) -> &'static str {
    let mut bytes = version.as_bytes();
    while let Some((&byte, rest)) = bytes.split_first() {
        if byte == b'-' {
            return PREVIEW_APP_NAME;
        }
        bytes = rest;
    }
    REGULAR_APP_NAME
}

#[cfg(test)]
mod tests {
    use super::app_name;

    #[test]
    fn app_name_distinguishes_preview_from_regular_versions() {
        assert_eq!(app_name("0.2.33"), "Hikidashi");
        assert_eq!(app_name("1.0.0-preview.1"), "Hikidashi-v1");
    }
}
pub mod wrap;
pub mod window_layout;
pub mod window_document;
