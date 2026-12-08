//! 試し版の初回起動で通常版から写すもの.

pub const CONFIG: &str = "config.toml";
const FILES: [&str; 4] = [CONFIG, "learn.tsv", "history.txt", "snapshots.json"];
pub const DIRECTORIES: [&str; 2] = ["extensions", "scripts"];

/// 通常版と試し版のフォルダー直下の名前から, 写すものを順に返す.
/// 先にフォルダーがあるときも, その中にないファイルを写す.
pub fn items_to_copy(source: &[String], destination: &[String]) -> Vec<&'static str> {
    let has = |names: &[String], name: &str| names.iter().any(|n| n.eq_ignore_ascii_case(name));
    if has(destination, CONFIG) || !has(source, CONFIG) {
        return Vec::new();
    }

    FILES.into_iter()
        .filter(|name| has(source, name) && !has(destination, name))
        .chain(DIRECTORIES.into_iter().filter(|name| has(source, name)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::items_to_copy;

    #[test]
    fn existing_preview_config_prevents_copy() {
        assert!(items_to_copy(
            &["config.toml".into(), "learn.tsv".into()],
            &["CONFIG.TOML".into()],
        ).is_empty());
    }

    #[test]
    fn missing_regular_config_prevents_copy() {
        assert!(items_to_copy(&["learn.tsv".into(), "extensions".into()], &[]).is_empty());
    }

    #[test]
    fn selects_present_items_in_order_and_keeps_existing_files() {
        let source = [
            "scripts", "state.txt", "config.toml.bak", "calendar.json",
            "compose.json", "apps.txt", "hikidashi.log", "snapshots.json",
            "learn.tsv", "extensions", "config.toml",
        ].map(String::from);
        let destination = ["state.txt", "hikidashi.log", "learn.tsv", "extensions"].map(String::from);

        assert_eq!(
            items_to_copy(&source, &destination),
            ["config.toml", "snapshots.json", "extensions", "scripts"],
        );
    }
}
