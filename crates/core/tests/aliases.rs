use hikidashi_core::aliases::{group_counts, kind_counts, AliasFilter, AliasId, AliasKind};
use hikidashi_core::config::{to_toml, Config};

const GROUPED: &str = r#"
[alias]
ppt = "PowerPoint"
note = "Notepad"
[alias_group]
ppt = "Office"
note = ""
missing = "Removed"

[[command]]
name = "shared"
folder = 'W:\shared'
group = "共有"

[[command]]
name = "dot"
run = "code"
group = "案件A"

[[command]]
name = "z-first"
folder = 'W:\data'
group = "案件A"

[[command]]
name = "desktop"
folder = 'W:\desktop'
group = ""

[[command]]
name = "a-second"
folder = 'W:\docs'
group = "案件A"

[[command]]
name = "wiki"
url = "https://example.org"

[[command]]
name = "report"
file = 'W:\report.xlsx'
"#;

#[test]
fn reads_and_writes_alias_groups() {
    let config = Config::parse(GROUPED).unwrap();
    assert_eq!(config.alias["ppt"], "PowerPoint");
    assert_eq!(config.alias_group["ppt"], "Office");
    assert_eq!(config.command[0].group, "共有");
    assert!(config.command[3].group.is_empty());
    assert!(config.command[5].group.is_empty());

    let saved = to_toml(&config);
    let table: toml::Table = saved.parse().unwrap();
    assert_eq!(table["alias"]["ppt"].as_str(), Some("PowerPoint"));
    assert_eq!(table["alias_group"]["ppt"].as_str(), Some("Office"));
    let commands = table["command"].as_array().unwrap();
    assert_eq!(commands[0]["group"].as_str(), Some("共有"));
    assert!(commands[3].get("group").is_none());
    assert_eq!(Config::parse(&saved).unwrap(), config);
}

#[test]
fn v0_aliases_have_no_groups() {
    let config = Config::parse(include_str!("fixtures/v0.2.33-custom.toml")).unwrap();
    assert_eq!(config.alias["memo"], "notepad.exe");
    assert!(config.alias_group.is_empty());
    assert_eq!(config.command[0].name, "issue");
    assert!(config.command[0].group.is_empty());
    assert!(group_counts(&config, AliasKind::App).is_empty());
    assert!(group_counts(&config, AliasKind::WebPage).is_empty());
    let saved = to_toml(&config);
    assert!(!saved.contains("[alias_group]"));
    assert_eq!(Config::parse(&saved).unwrap(), config);
}

#[test]
fn counts_groups_within_each_kind_and_puts_ungrouped_last() {
    let config = Config::parse(GROUPED).unwrap();
    assert_eq!(kind_counts(&config), [2, 1, 1, 1, 4]);
    assert_eq!(group_counts(&config, AliasKind::Folder), [("共有", 1), ("案件A", 2), ("", 1)]);
    assert_eq!(group_counts(&config, AliasKind::App), [("Office", 1), ("", 1)]);
    assert_eq!(group_counts(&config, AliasKind::Command), [("案件A", 1)]);
    assert!(group_counts(&config, AliasKind::WebPage).is_empty());
}

#[test]
fn filters_rows_without_reordering_and_keeps_their_config_locations() {
    let config = Config::parse(GROUPED).unwrap();
    let mut filter = AliasFilter::default();
    let words = |filter: &AliasFilter| filter.rows(&config).map(|row| row.word.to_owned()).collect::<Vec<_>>();
    assert_eq!(words(&filter), ["note", "ppt", "shared", "dot", "z-first", "desktop", "a-second", "wiki", "report"]);
    filter.kind = Some(AliasKind::Folder);
    assert_eq!(words(&filter), ["shared", "z-first", "desktop", "a-second"]);
    filter.group = Some("案件A".into());
    let rows: Vec<_> = filter.rows(&config).map(|row| (row.id, row.word, row.opens)).collect();
    assert_eq!(rows, [
        (AliasId::Command(2), "z-first", r"W:\data"),
        (AliasId::Command(4), "a-second", r"W:\docs"),
    ]);
    filter.group = Some(String::new());
    assert_eq!(words(&filter), ["desktop"]);
    filter.kind = Some(AliasKind::App);
    filter.group = Some("Office".into());
    assert_eq!(words(&filter), ["ppt"]);
}
