//! 設定を持ち出すファイルの選別, ZIPと展開したフォルダーの読み書き.

use crate::{config, ext_permissions::{Grants, FILE_NAME as GRANTS_FILE}, scripts::Lang, trust::Trust};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs::{self, File, Metadata};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use toml::de::{DeTable, DeValue};
use toml::Spanned;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

pub const CONFIG: &str = "config.toml";
pub const MANIFEST: &str = "hikidashi-export.json";
pub const FOREIGN_ZIP: &str = "This .zip was not exported by Hikidashi.";
const SECTIONS: [&str; 3] = ["extensions", "scripts", CONFIG];
const AGENTS: &str = "extensions/AGENTS.md";
const TRUST_FILE: &str = "trusted.tsv";

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    app: String,
    version: String,
    exported: String,
}

impl Manifest {
    pub fn new(version: &str, exported: &str) -> Self {
        Self { app: crate::REGULAR_APP_NAME.into(), version: version.into(), exported: exported.into() }
    }

    fn read(path: &Path) -> io::Result<Self> {
        let manifest: Self = serde_json::from_reader(File::open(path)?)?;
        if manifest.app != crate::REGULAR_APP_NAME {
            return Err(invalid(FOREIGN_ZIP));
        }
        Ok(manifest)
    }

    pub fn month_day(&self) -> Option<String> {
        let mut date = self.exported.split('T').next()?.split('-');
        let _year: u16 = date.next()?.parse().ok()?;
        let month: u8 = date.next()?.parse().ok()?;
        let day: u8 = date.next()?.parse().ok()?;
        (date.next().is_none() && (1..=12).contains(&month) && (1..=31).contains(&day))
            .then(|| format!("{month}/{day}"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportKind {
    Zip,
    Folder,
    Config,
    Extension,
    Dict,
    Script,
}

impl ImportKind {
    pub fn classify(path: &Path) -> io::Result<Self> {
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or_default();
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or_default().to_ascii_lowercase();
        Ok(match ext.as_str() {
            "zip" => Self::Zip,
            "toml" if name.eq_ignore_ascii_case(CONFIG) => {
                if path.with_file_name(MANIFEST).is_file() { Self::Folder } else { Self::Config }
            }
            "js" => Self::Extension,
            "csv" | "tsv" => Self::Dict,
            _ if Lang::of(name).is_some() => Self::Script,
            _ => return Err(invalid("Choose a Hikidashi settings file.")),
        })
    }

    pub fn replaces_all(self) -> bool {
        matches!(self, Self::Zip | Self::Folder)
    }

    pub fn how(self) -> &'static str {
        match self {
            Self::Zip | Self::Folder => "replace",
            Self::Config => "config",
            Self::Extension => "extension",
            Self::Dict => "dict",
            Self::Script => "script",
        }
    }
}

fn invalid(reason: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, reason)
}

fn is_link(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // ジャンクションもたどらない.
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn metadata(path: &Path) -> io::Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

fn regular_file(path: &Path) -> io::Result<File> {
    if !metadata(path)?.is_some_and(|meta| meta.is_file() && !is_link(&meta)) {
        return Err(invalid(&format!("Could not read a regular file at {}", path.display())));
    }
    File::open(path)
}

/// Windowsで別の場所やデバイスを指す名前を受け付けない.
fn safe_component(name: &str) -> bool {
    if name.is_empty() || name.ends_with(['.', ' '])
        || name.chars().any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
    {
        return false;
    }
    let base = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return false;
    }
    !base.strip_prefix("COM").or_else(|| base.strip_prefix("LPT"))
        .is_some_and(|suffix| matches!(suffix, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"))
}

fn excluded(name: &str) -> bool {
    matches!(name.to_ascii_lowercase().as_str(),
        "learn.tsv" | "history.txt" | "snapshots.json" | "argmemo.tsv" | "state.txt" |
        "compose.json" | "calendar.json" | "secrets.dat" | "secrets.dat.unreadable" |
        GRANTS_FILE | TRUST_FILE)
        || name.to_ascii_lowercase().ends_with(".log")
}

fn include_file(name: &str) -> bool {
    name.eq_ignore_ascii_case(CONFIG)
        || (name.split_once('/').is_some_and(|(dir, _)| dir.eq_ignore_ascii_case("extensions") || dir.eq_ignore_ascii_case("scripts"))
            && !name.eq_ignore_ascii_case(AGENTS) && !( !name.contains('/') && excluded(name)))
}

fn root_relative(name: &str) -> String {
    let root = name.split('/').next().unwrap_or("");
    SECTIONS.iter().chain([&MANIFEST]).find(|s| s.eq_ignore_ascii_case(root))
        .map_or_else(|| name.to_string(), |s| format!("{s}{}", &name[root.len()..]))
}

fn walk(root: &Path, name: &str, files: &mut Vec<String>, exporting: bool) -> io::Result<()> {
    if name.eq_ignore_ascii_case(AGENTS) || (exporting && !name.contains('/') && excluded(name)) {
        return Ok(());
    }
    let path = root.join(name);
    let Some(meta) = metadata(&path)? else { return Ok(()) };
    if is_link(&meta) {
        return if exporting { Ok(()) } else { Err(invalid(&format!("Cannot back up linked settings at {}.", path.display()))) };
    }
    if meta.is_file() && (!exporting || include_file(name)) {
        files.push(name.into());
    } else if meta.is_dir() && name != CONFIG {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let part = entry.file_name();
            let part = part.to_str().filter(|s| safe_component(s))
                .ok_or_else(|| invalid(&format!("Unsupported file name: {}", entry.path().display())))?;
            walk(root, &format!("{name}/{part}"), files, exporting)?;
        }
    }
    Ok(())
}

pub fn settings_files(root: &Path) -> io::Result<Vec<String>> {
    list_files(root, true)
}

fn list_files(root: &Path, exporting: bool) -> io::Result<Vec<String>> {
    let mut files = Vec::new();
    for section in SECTIONS {
        walk(root, section, &mut files, exporting)?;
    }
    files.sort_unstable();
    Ok(files)
}

pub fn is_extension_file(name: &str) -> bool {
    name.strip_prefix("extensions/").is_some_and(|s| !s.contains('/') &&
        Path::new(s).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("js")))
}

pub fn is_script_file(name: &str) -> bool {
    name.strip_prefix("scripts/").is_some_and(|s| !s.contains('/') && Lang::of(s).is_some())
}

#[derive(Default)]
pub struct ExportCounts {
    pub extensions: usize,
    pub scripts: usize,
    pub dictionaries: usize,
    pub workspaces: usize,
}

pub fn export_counts(root: &Path) -> io::Result<ExportCounts> {
    let files = settings_files(root)?;
    let mut counts = ExportCounts::default();
    for name in &files {
        counts.extensions += usize::from(is_extension_file(name));
        counts.scripts += usize::from(is_script_file(name));
        if name.split_once('/').and_then(|(_, tail)| tail.split_once('/'))
            .is_some_and(|(dir, _)| dir.eq_ignore_ascii_case("dict"))
            && name.starts_with("extensions/")
        {
            counts.dictionaries += 1;
        }
        if name.eq_ignore_ascii_case("extensions/data/workspace.json") {
            counts.workspaces = serde_json::from_reader::<_, serde_json::Value>(regular_file(&root.join(name))?)
                .ok().and_then(|value| value["workspaces"].as_array().map(Vec::len)).unwrap_or(0);
        }
    }
    Ok(counts)
}

fn portable_path(value: &str, user_profile: &str) -> Option<String> {
    if user_profile.is_empty() { return None; }
    let bytes = value.as_bytes();
    let is_sep = |b: u8| b == b'\\' || b == b'/';
    let parts = user_profile.split(['\\', '/']).filter(|s| !s.is_empty()).collect::<Vec<_>>();
    let rooted = user_profile.starts_with(['\\', '/']);
    let mut output = String::new();
    let mut from = 0;
    let mut found = false;
    while from <= bytes.len() {
        let Some(start) = (from..=bytes.len()).find(|&start| {
            let before_ok = start == 0 || matches!(bytes[start - 1], b' ' | b'\t' | b'"' | b'\'' | b'=');
            if !before_ok { return false; }
            let mut j = start;
            if rooted {
                if j >= bytes.len() || !is_sep(bytes[j]) { return false; }
                j += 1;
                if j < bytes.len() && is_sep(bytes[j]) && bytes[j] == bytes[j - 1] { j += 1; }
            }
            for (index, part) in parts.iter().enumerate() {
                if j + part.len() > bytes.len() || !bytes[j..j + part.len()].eq_ignore_ascii_case(part.as_bytes()) { return false; }
                j += part.len();
                if index + 1 < parts.len() {
                    if j >= bytes.len() || !is_sep(bytes[j]) { return false; }
                    j += 1;
                    if j < bytes.len() && is_sep(bytes[j]) && bytes[j] == bytes[j - 1] { j += 1; }
                }
            }
            j == bytes.len() || is_sep(bytes[j]) || matches!(bytes[j], b' ' | b'\t' | b'"' | b'\'')
        }) else { break };
        let mut j = start;
        if rooted {
            j += 1;
            if j < bytes.len() && is_sep(bytes[j]) && bytes[j] == bytes[j - 1] { j += 1; }
        }
        for (index, part) in parts.iter().enumerate() {
            j += part.len();
            if index + 1 < parts.len() {
                j += 1;
                if j < bytes.len() && is_sep(bytes[j]) && bytes[j] == bytes[j - 1] { j += 1; }
            }
        }
        output.push_str(&value[from..start]);
        output.push_str("%USERPROFILE%");
        if j < bytes.len() && is_sep(bytes[j]) {
            output.push('\\');
            while j < bytes.len() && is_sep(bytes[j]) { j += 1; }
        }
        from = j;
        found = true;
    }
    if found { output.push_str(&value[from..]); Some(output) } else { None }
}

fn collect_edits(value: &Spanned<DeValue<'_>>, user_profile: &str, edits: &mut Vec<(std::ops::Range<usize>, String)>) {
    match value.get_ref() {
        DeValue::String(s) => {
            if let Some(path) = portable_path(s, user_profile) {
                edits.push((value.span(), toml::Value::String(path).to_string()));
            }
        }
        DeValue::Array(items) => {
            for item in items {
                collect_edits(item, user_profile, edits);
            }
        }
        DeValue::Table(table) => collect_table_edits(table, user_profile, edits),
        _ => {}
    }
}

fn collect_table_edits(table: &DeTable<'_>, user_profile: &str, edits: &mut Vec<(std::ops::Range<usize>, String)>) {
    for (_, value) in table {
        collect_edits(value, user_profile, edits);
    }
}

/// TOMLの値だけを書き換え, コメント, 項目の順, 未知の項目を残す.
fn portable_config(
    text: &str, user_profile: &str, mut secret_keys: impl FnMut(&str) -> Option<Vec<String>>,
) -> Result<String, toml::de::Error> {
    let bom = text.strip_prefix('\u{feff}');
    let text = bom.unwrap_or(text);
    let table = DeTable::parse(text)?;
    let mut edits = Vec::new();
    collect_table_edits(table.get_ref(), user_profile, &mut edits);
    // 古い設定に平文で残っている秘密も持ち出さない.
    let mut unknown_extensions = BTreeSet::new();
    if let Some((_, extensions)) = table.get_ref().iter().find(|(key, _)| key.get_ref().as_ref() == "ext") {
        if let Some(extensions) = extensions.get_ref().as_table() {
            for (name, settings_value) in extensions {
                let Some(settings) = settings_value.get_ref().as_table() else { continue };
                let Some(keys) = secret_keys(name.get_ref()) else {
                    unknown_extensions.insert(name.get_ref().to_string());
                    continue;
                };
                for (key, value) in settings {
                    if keys.iter().any(|k| k == key.get_ref().as_ref()) {
                        let span = value.span();
                        edits.retain(|(range, _)| range.start < span.start || range.end > span.end);
                        edits.push((span, "\"\"".into()));
                    }
                }
            }
        }
    }
    if !unknown_extensions.is_empty() {
        let mut offset = 0;
        let mut section_start = None;
        for line in text.split_inclusive('\n') {
            let trimmed = line.trim();
            let is_header = trimmed.starts_with('[') && trimmed.ends_with(']');
            if is_header {
                if let Some(start) = section_start.take() {
                    edits.push((start..offset, String::new()));
                }
                let probe = format!("{trimmed}\n__hikidashi_probe = true");
                let header_name = toml::from_str::<toml::Table>(&probe).ok()
                    .and_then(|table| table.get("ext")?.as_table()?.keys().next().cloned());
                if header_name.as_ref().is_some_and(|name| unknown_extensions.contains(name)) {
                    section_start = Some(offset);
                }
            }
            offset += line.len();
        }
        if let Some(start) = section_start { edits.push((start..text.len(), String::new())); }
        // セクション削除範囲に含まれる値単位の変換を除く.
        let sections = edits.iter().filter(|(_, replacement)| replacement.is_empty()).map(|(range, _)| range.clone()).collect::<Vec<_>>();
        edits.retain(|(range, replacement)| replacement.is_empty() || !sections.iter().any(|section| section.start <= range.start && range.end <= section.end));
    }
    edits.sort_unstable_by_key(|(span, _)| span.start);
    let mut output = text.to_string();
    for (span, value) in edits.into_iter().rev() {
        output.replace_range(span, &value);
    }
    if bom.is_some() {
        output.insert(0, '\u{feff}');
    }
    Ok(output)
}

/// 作業途中のファイルを同じドライブに置き, 書き終わってから名前を変える.
struct Stage(PathBuf, bool);

impl Stage {
    fn new(parent: &Path) -> io::Result<Self> {
        fs::create_dir_all(parent)?;
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        for seq in 0.. {
            let path = parent.join(format!(".hikidashi-settings-{}-{stamp}-{seq}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path, false)),
                Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
                Err(err) => return Err(err),
            }
        }
        unreachable!()
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if !self.1 {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

pub fn export_zip(
    root: &Path, target: &Path, user_profile: &str, manifest: &Manifest,
    secret_keys: impl FnMut(&str) -> Option<Vec<String>>,
) -> io::Result<usize> {
    let files = settings_files(root)?;
    let parent = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    if let (Ok(root), Ok(parent)) = (root.canonicalize(), parent.canonicalize()) {
        if parent.starts_with(root.join("extensions")) || parent.starts_with(root.join("scripts"))
            || (parent == root && !target.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("zip")))
        {
            return Err(invalid("Choose a ZIP destination outside the settings files."));
        }
    }
    let stage = Stage::new(parent)?;
    let temp = stage.0.join("settings.zip");
    let mut zip = ZipWriter::new(File::create_new(&temp)?);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file(MANIFEST, options)?;
    serde_json::to_writer(&mut zip, manifest)?;
    zip.start_file(CONFIG, options)?;
    let config = if files.iter().any(|name| name == CONFIG) {
        fs::read_to_string(root.join(CONFIG))?
    } else {
        config::template()
    };
    let portable = portable_config(&config, user_profile, secret_keys)
        .map_err(|_| invalid("Could not read config.toml as TOML."))?;
    zip.write_all(portable.as_bytes())?;
    let mut count = 2;
    for name in files.iter().filter(|name| *name != CONFIG) {
        let mut source = regular_file(&root.join(name))?;
        zip.start_file(name, options.large_file(source.metadata()?.len() >= u32::MAX.into()))?;
        io::copy(&mut source, &mut zip)?;
        count += 1;
    }
    zip.finish()?.sync_all()?;
    fs::rename(temp, target)?;
    Ok(count)
}

fn write_new(path: &Path, mut source: impl io::Read) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    io::copy(&mut source, &mut File::create_new(path)?)?;
    Ok(())
}

fn copy_files(root: &Path, target: &Path, names: &[String]) -> io::Result<()> {
    for name in names {
        write_new(&target.join(name), regular_file(&root.join(name))?)?;
    }
    Ok(())
}

fn extract_zip(source: &Path, target: &Path) -> io::Result<()> {
    let mut zip = ZipArchive::new(regular_file(source)?).map_err(|err| match err {
        zip::result::ZipError::Io(err) => err,
        _ => invalid(FOREIGN_ZIP),
    })?;
    if !zip.file_names().filter_map(Result::ok).any(|name| {
        name.eq_ignore_ascii_case(CONFIG) || name.eq_ignore_ascii_case(MANIFEST)
    }) {
        return Err(invalid(FOREIGN_ZIP));
    }
    let mut seen = BTreeSet::new();
    for index in 0..zip.len() {
        let entry = zip.by_index_data(index)?;
        if entry.is_dir() {
            continue;
        }
        let name = root_relative(&entry.name()?.replace('\\', "/"));
        if name != MANIFEST && !include_file(&name) {
            continue;
        }
        if !name.split('/').all(safe_component) || entry.is_symlink() {
            return Err(invalid(&format!("Invalid file in ZIP: {name}")));
        }
        if !seen.insert(name.to_lowercase()) {
            return Err(invalid(&format!("Duplicate file in ZIP: {name}")));
        }
        write_new(&target.join(name), zip.by_index(index)?)?;
    }
    if !target.join(CONFIG).is_file() && !target.join(MANIFEST).is_file() {
        return Err(invalid(FOREIGN_ZIP));
    }
    Ok(())
}

pub struct PreparedImport {
    stage: Stage,
    kind: ImportKind,
    files: Vec<String>,
    pub manifest: Option<Manifest>,
}

impl PreparedImport {
    pub fn prepare(root: &Path, source: &Path) -> io::Result<Self> {
        let kind = ImportKind::classify(source)?;
        let stage = Stage::new(root)?;
        let new = stage.0.join("new");
        fs::create_dir(&new)?;
        let mut manifest = None;
        let files = if kind.replaces_all() {
            match kind {
                ImportKind::Zip => {
                    extract_zip(source, &new)?;
                    manifest = read_manifest(&new)?;
                }
                ImportKind::Folder => {
                    let folder = source.parent().unwrap();
                    manifest = read_manifest(folder)?;
                    copy_files(folder, &new, &settings_files(folder)?)?;
                }
                _ => unreachable!(),
            }
            settings_files(&new)?
        } else {
            let name = source.file_name().and_then(|s| s.to_str()).filter(|s| safe_component(s))
                .ok_or_else(|| invalid("Unsupported file name."))?;
            let name = match kind {
                ImportKind::Config => CONFIG.to_string(),
                ImportKind::Extension => format!("extensions/{name}"),
                ImportKind::Dict => format!("extensions/dict/{name}"),
                ImportKind::Script => format!("scripts/{name}"),
                _ => unreachable!(),
            };
            write_new(&new.join(&name), regular_file(source)?)?;
            vec![name]
        };
        if new.join(CONFIG).is_file() {
            let text = fs::read_to_string(new.join(CONFIG))?;
            config::Config::parse(text.trim_start_matches('\u{feff}'))
                .map_err(|_| invalid("Could not read config.toml as Hikidashi settings."))?;
        }
        Ok(Self { stage, kind, files, manifest })
    }

    pub fn kind(&self) -> ImportKind {
        self.kind
    }

    pub fn extensions(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.files.iter().filter(|name| is_extension_file(name)).map(|name| self.stage.0.join("new").join(name))
    }

    pub fn apply(mut self, root: &Path, backup_name: &str) -> io::Result<()> {
        let new = self.stage.0.join("new");
        let mut names = self.files.iter().map(String::as_str).collect::<Vec<_>>();
        if self.kind.replaces_all() {
            names = SECTIONS.to_vec();
            let agents = root.join(AGENTS);
            if metadata(&agents)?.is_some_and(|m| m.is_file() && !is_link(&m)) {
                write_new(&new.join(AGENTS), regular_file(&agents)?)?;
            }
        }
        // 既に同じ名前で許可していたものも, 読み込んだファイルで聞き直す.
        let approvals = self.reset_approvals(root, &new)?;
        if self.kind.replaces_all() || self.kind == ImportKind::Config {
            let files = if self.kind.replaces_all() { list_files(root, false)? }
                else if root.join(CONFIG).is_file() { vec![CONFIG.into()] } else { vec![] };
            let backup = Stage::new(root)?;
            copy_files(root, &backup.0, &files)?;
            let backup_path = root.join(backup_name);
            if metadata(&backup_path)?.is_some() {
                return Err(io::Error::new(ErrorKind::AlreadyExists, "Backup folder already exists."));
            }
            fs::rename(&backup.0, backup_path)?;
        }
        let previous = self.stage.0.join("previous");
        let result = replace_files(root, &new, &previous, approvals.into_iter().chain(names));
        if result.as_ref().is_err_and(|(_, rollback_failed)| *rollback_failed) {
            // 元のファイルを戻せなかったときは, 手で戻せるように作業フォルダーを残す.
            self.stage.1 = true;
        }
        result.map_err(|(err, _)| err)
    }

    fn reset_approvals(&self, root: &Path, new: &Path) -> io::Result<Vec<&'static str>> {
        let mut changed = Vec::new();
        let mut extensions = self.extensions().peekable();
        if extensions.peek().is_some() && root.join(GRANTS_FILE).is_file() {
            let mut grants = Grants::read(&root.join(GRANTS_FILE)).map_err(invalid_owned)?;
            let mut revoked = false;
            for path in extensions {
                revoked |= grants.revoke(&path.file_stem().unwrap().to_string_lossy());
            }
            if revoked {
                fs::write(new.join(GRANTS_FILE), grants.to_json()?)?;
                changed.push(GRANTS_FILE);
            }
        }
        if self.files.iter().any(|name| is_script_file(name)) && root.join(TRUST_FILE).is_file() {
            let mut trust = Trust::parse(&fs::read_to_string(root.join(TRUST_FILE))?);
            let mut revoked = false;
            for name in self.files.iter().filter(|name| is_script_file(name)) {
                let file = name.strip_prefix("scripts/").unwrap();
                revoked |= trust.forget(&root.join("scripts").join(file).to_string_lossy());
            }
            if revoked {
                fs::write(new.join(TRUST_FILE), trust.to_text())?;
                changed.push(TRUST_FILE);
            }
        }
        Ok(changed)
    }
}

fn invalid_owned(reason: String) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, reason)
}

fn read_manifest(root: &Path) -> io::Result<Option<Manifest>> {
    match Manifest::read(&root.join(MANIFEST)) {
        Ok(manifest) => Ok(Some(manifest)),
        Err(_) if root.join(CONFIG).is_file() => Ok(None),
        Err(err) => Err(err),
    }
}

fn ensure_managed_parent(root: &Path, target: &Path) -> io::Result<()> {
    let mut dir = root.to_path_buf();
    for part in target.parent().unwrap().components() {
        dir.push(part);
        match metadata(&dir)? {
            Some(meta) if meta.is_dir() && !is_link(&meta) => {}
            None => fs::create_dir(&dir)?,
            _ => return Err(invalid(&format!("{} is not a regular directory.", dir.display()))),
        }
    }
    Ok(())
}

/// 置き換えが途中で失敗したら, 既に動かしたものを逆順で戻す.
fn replace_files<'a>(root: &Path, new: &Path, previous: &Path, names: impl Iterator<Item = &'a str>)
    -> Result<(), (io::Error, bool)>
{
    let mut moved = Vec::new();
    let result: io::Result<()> = (|| {
        for name in names {
            ensure_managed_parent(root, Path::new(name))?;
            let target = root.join(name);
            let incoming = new.join(name);
            let saved = previous.join(name);
            let existing = metadata(&target)?;
            if existing.as_ref().is_some_and(|m| is_link(m) || (m.is_dir() && !matches!(name, "extensions" | "scripts"))) {
                return Err(invalid(&format!("Cannot replace {}.", target.display())));
            }
            let exists = existing.is_some();
            if exists {
                fs::create_dir_all(saved.parent().unwrap())?;
                fs::rename(&target, &saved)?;
            }
            moved.push((name, exists, false));
            if metadata(&incoming)?.is_some() {
                fs::rename(&incoming, &target)?;
                moved.last_mut().unwrap().2 = true;
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        let mut restore_error = None;
        for (name, saved, installed) in moved.into_iter().rev() {
            let target = root.join(name);
            let undo = (|| {
                if installed {
                    fs::rename(&target, new.join(name))?;
                }
                if saved {
                    fs::rename(previous.join(name), &target)?;
                }
                Ok::<_, io::Error>(())
            })();
            if let Err(undo) = undo {
                restore_error.get_or_insert_with(|| format!("Could not restore {} from {}: {undo}",
                    target.display(), previous.display()));
            }
        }
        if let Some(undo) = restore_error {
            return Err((io::Error::other(format!("{error}. {undo}")), true));
        }
        return Err((error, false));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
