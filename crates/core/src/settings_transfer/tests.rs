use super::*;

fn put(root: &Path, name: &str, bytes: impl AsRef<[u8]>) {
    write_new(&root.join(name), bytes.as_ref()).unwrap();
}

#[test]
fn selects_only_portable_settings_files() {
    let stage = Stage::new(&std::env::temp_dir()).unwrap();
    let root = &stage.0;
    let included = [
        "config.toml", "extensions/data/workspace.json", "extensions/dict/learn.tsv", "extensions/dict/用語.tsv",
        "extensions/試し.js", "scripts/report.ps1", "scripts/support/common.py",
    ];
    let excluded = [
        "learn.tsv", "history.txt", "snapshots.json", "argmemo.tsv", "state.txt",
        "compose.json", "calendar.json", "secrets.dat", "ext-allowed.json",
        "trusted.tsv", "hikidashi.log", "extensions/AGENTS.md", "backup-20261210-093000/config.toml",
    ];
    for name in included.into_iter().chain(excluded) {
        put(root, name, b"example");
    }
    assert_eq!(settings_files(root).unwrap(), included);
}

#[test]
fn rewrites_user_profile_paths_inside_config_values() {
    let source = r#"# C:\Users\me\comment
[files]
roots = ['C:\Users\me\Box', "c:\\users\\ME\\x", 'C:\\Users\\me\\y', 'C:\Users\other\Box', 'C:\Users\me2\Box']

[[command]]
name = "a"
file = 'C:\Users\me\日本語.txt'
[[command]]
name = "b"
run = '"C:\Users\me\tool.exe" https://example.test/a'
"#;
    let result = portable_config(source, r"C:\Users\me", |_| Some(vec![])).unwrap();
    let config = config::Config::parse(&result).unwrap();
    assert_eq!(config.files.roots, [
        r"%USERPROFILE%\Box", r"%USERPROFILE%\x", r"%USERPROFILE%\y",
        r"C:\Users\other\Box", r"C:\Users\me2\Box",
    ]);
    assert_eq!(config.command[0].file.as_deref(), Some(r"%USERPROFILE%\日本語.txt"));
    assert_eq!(config.command[1].run.as_deref(), Some(r#""%USERPROFILE%\tool.exe" https://example.test/a"#));
    assert!(result.starts_with(r"# C:\Users\me\comment"));
}

#[test]
fn rewrites_profile_paths_in_open_with_arguments_and_keeps_other_users() {
    let source = r#"[[open_with]]
name = "Test"
exe = "test.exe"
args = '--profile "C:\Users\me\Box" {path} C:\Users\meX\Box C:\Users\other\Box'
"#;
    let result = portable_config(source, r"C:\Users\me", |_| Some(vec![])).unwrap();
    let config = config::Config::parse(&result).unwrap();
    assert_eq!(config.open_with[0].args, r#"--profile "%USERPROFILE%\Box" {path} C:\Users\meX\Box C:\Users\other\Box"#);
}

#[test]
fn drops_settings_for_extensions_with_unreadable_declarations() {
    let source = "[ext.good]\ntoken = 'plain-secret'\n[ext.missing]\ntoken = 'unknown-secret'\n";
    let result = portable_config(source, "", |name| (name == "good").then(|| vec!["token".into()])).unwrap();
    assert!(result.contains("token = \"\""));
    assert!(!result.contains("unknown-secret"));
    let config = config::Config::parse(&result).unwrap();
    assert!(!config.ext.contains_key("missing"));
}

#[test]
fn distinguishes_archives_export_folders_and_single_files() {
    let stage = Stage::new(&std::env::temp_dir()).unwrap();
    let root = &stage.0;
    put(root, "unpacked/hikidashi-export.json", b"{}");
    for (name, expected) in [
        ("Hikidashi-settings.ZIP", ImportKind::Zip),
        ("unpacked/config.toml", ImportKind::Folder),
        ("config.toml", ImportKind::Config),
        ("test.JS", ImportKind::Extension),
        ("words.csv", ImportKind::Dict),
        ("words.tsv", ImportKind::Dict),
        ("list.ps1", ImportKind::Script),
        ("open.py", ImportKind::Script),
        ("open.bat", ImportKind::Script),
        ("open.cmd", ImportKind::Script),
    ] {
        assert_eq!(ImportKind::classify(&root.join(name)).unwrap(), expected, "{name}");
    }
}

#[test]
fn zip_round_trip_replaces_settings_and_keeps_a_backup() {
    let stage = Stage::new(&std::env::temp_dir()).unwrap();
    let src = stage.0.join("source");
    let dest = stage.0.join("destination");
    let data = [
        (CONFIG, "[alias]\ntest = 'Notepad'\n[ext.\"試し\"]\nproject = 'lab'\ntoken = \"\"\n"),
        ("extensions/試し.js", "export const meta = { title: '試し' };"),
        ("extensions/dict/用語.csv", "a,日\n"),
        ("extensions/data/myextension.json", "{\"ok\":true}"),
        ("scripts/check.py", "print('OK')"),
    ];
    for (name, text) in data {
        if name == CONFIG {
            put(&src, name, text.replace("token = \"\"", "token = 'old-plaintext-token'"));
        } else {
            put(&src, name, text);
        }
    }
    put(&src, "extensions/AGENTS.md", "source guide");
    put(&src, "secrets.dat", "source secret");

    let zip = stage.0.join("settings.zip");
    let manifest = Manifest::new("1.0.0-preview.1", "2026-12-10T09:30:00");
    assert_eq!(export_zip(&src, &zip, r"C:\Users\me", &manifest, |name| {
        if name == "試し" { Some(vec!["token".into()]) } else { Some(vec![]) }
    }).unwrap(), data.len() + 1);
    let mut archive = ZipArchive::new(File::open(&zip).unwrap()).unwrap();
    let mut header = String::new();
    use std::io::Read;
    archive.by_name(MANIFEST).unwrap().read_to_string(&mut header).unwrap();
    let header: serde_json::Value = serde_json::from_str(&header).unwrap();
    assert_eq!(header, serde_json::json!({"app":"Hikidashi","version":"1.0.0-preview.1","exported":"2026-12-10T09:30:00"}));

    put(&dest, CONFIG, "[alias]\nold = 'Paint'\n");
    put(&dest, "scripts/old.ps1", "old script");
    put(&dest, "extensions/old.js", "old extension");
    put(&dest, "extensions/AGENTS.md", "local guide");
    put(&dest, "history.txt", "local history");
    let prepared = PreparedImport::prepare(&dest, &zip).unwrap();
    assert_eq!(prepared.manifest, Some(manifest));
    const BACKUP: &str = "backup-20261210-093000";
    prepared.apply(&dest, BACKUP).unwrap();
    assert_eq!(settings_files(&dest).unwrap(), settings_files(&src).unwrap());
    for (name, expected) in data {
        assert_eq!(fs::read_to_string(dest.join(name)).unwrap(), expected, "{name}");
    }
    assert_eq!(fs::read_to_string(dest.join("extensions/AGENTS.md")).unwrap(), "local guide");
    assert_eq!(fs::read_to_string(dest.join("history.txt")).unwrap(), "local history");
    assert_eq!(fs::read_to_string(dest.join(BACKUP).join(CONFIG)).unwrap(), "[alias]\nold = 'Paint'\n");
    assert_eq!(fs::read_to_string(dest.join(BACKUP).join("scripts/old.ps1")).unwrap(), "old script");
    assert!(!dest.join(BACKUP).join("extensions/AGENTS.md").exists());
}
