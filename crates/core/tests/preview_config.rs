use hikidashi_core::config::{CommandKind, Config};

#[test]
fn reads_default_v0_2_config() {
    let config = Config::parse(include_str!("fixtures/v0.2.33-default.toml")).unwrap();
    assert!(config.alias.is_empty());
    assert!(config.command.is_empty());
    assert_eq!(config.prefix.file, "f");
    assert_eq!(config.hotkeys.selection, "Ctrl+Alt+Space");
}

#[test]
fn preserves_custom_v0_2_config_values() {
    let config = Config::parse(include_str!("fixtures/v0.2.33-custom.toml")).unwrap();
    assert_eq!(config.alias["memo"], "notepad.exe");
    assert_eq!(config.command.len(), 1);
    assert_eq!(config.command[0].name, "issue");
    assert_eq!(
        config.command[0].target(),
        Some((CommandKind::Url, "https://example.com/issues/{q}"))
    );
    assert_eq!(config.menu.file, ["copy_path", "reveal"]);
    assert_eq!(config.keys.google, "Ctrl+Alt+Shift+Enter");
    assert_eq!(config.prefix.file, "find");
    assert_eq!(config.ext["mipi"]["masked_write"], "01001101");
    assert_eq!(config.ext["issue-tracker"]["project"], "DEMO");
    assert_eq!(config.ui.mode_buttons, ["clipboard", "file", "wsl"]);
    assert_eq!(config.hotkeys.selection, "Ctrl+Shift+K");
    assert!(config.search.recent);
}
