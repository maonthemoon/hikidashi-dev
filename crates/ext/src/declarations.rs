//! 拡張が使う本体のサービスとプログラムの宣言.

use serde_json::Value;
use std::ops::Range;

const PERMISSION_SERVICES: &[&str] = &["clipboard-history", "calendar", "processes", "kill", "windows"];

pub(crate) const RUN_PROGRAM_ERROR_SUFFIX: &str =
    " can run any command. Use a script in the scripts folder instead.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunSpec {
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
    pub typing: bool,
}

impl RunSpec {
    pub fn command_template(&self) -> String {
        let mut command = self.program.clone();
        for arg in &self.args {
            command.push(' ');
            command.push_str(arg);
        }
        command
    }

    pub fn grant_key(&self) -> String {
        let typing = if self.typing { " [typing]" } else { "" };
        format!("{}={}{typing}", self.name, self.command_template())
    }

    pub(crate) fn has_placeholder(&self) -> bool {
        self.args.iter().any(|arg| placeholders(arg).next().is_some())
    }
}

pub(super) fn placeholders(arg: &str) -> impl Iterator<Item = (Range<usize>, &str)> {
    arg.split_inclusive('}').scan(0, |offset, part| {
        let start = *offset;
        *offset += part.len();
        Some((start, part))
    }).filter_map(|(offset, part)| {
        let end = part.strip_suffix('}')?;
        let (before, name) = end.rsplit_once('{')?;
        (!name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
            .then_some((offset + before.len()..offset + part.len(), name))
    })
}

pub fn is_absolute_program_path(program: &str) -> bool {
    let sep = |b| matches!(b, b'\\' | b'/');
    match program.as_bytes() {
        [first, second, ..] if sep(*first) && sep(*second) => true,
        [drive, b':', third, ..] => drive.is_ascii_alphabetic() && sep(*third),
        _ => false,
    }
}

fn valid_program_location(program: &str) -> bool {
    if !program.contains(['\\', '/', ':']) || is_absolute_program_path(program) {
        return true;
    }
    program.strip_prefix('%').and_then(|rest| rest.split_once('%'))
        .is_some_and(|(var, _)| !var.is_empty() && !var.contains(['\\', '/', ':']))
}

impl crate::ExtMeta {
    pub(super) fn slow_search(&self) -> bool {
        !self.net.is_empty() || self.run.iter().any(|run| run.typing)
    }

    pub fn permission_uses(&self) -> impl Iterator<Item = &String> {
        self.uses.iter().filter(|name| PERMISSION_SERVICES.contains(&name.as_str()))
    }

    pub fn declares_permissions(&self) -> bool {
        self.clipboard || !self.net.is_empty() || self.permission_uses().next().is_some() || !self.run.is_empty()
    }
}

pub(super) fn read_uses(meta: &Value, warnings: &mut Vec<String>) -> Vec<String> {
    let Some(value) = meta.get("uses") else { return vec![] };
    let Some(entries) = value.as_array() else {
        warnings.push("uses must be an array of strings".into());
        return vec![];
    };
    if entries.iter().any(|entry| !entry.is_string()) {
        warnings.push("uses must be an array of strings".into());
    }
    let mut uses = Vec::new();
    for name in entries.iter().filter_map(Value::as_str) {
        if name == "contacts" {
            warnings.push(r#"uses: "contacts" is not available yet"#.into());
        } else if name != "chatgpt" && !PERMISSION_SERVICES.contains(&name) {
            warnings.push(format!("uses: unknown {name:?}"));
        } else if !uses.iter().any(|known| known == name) {
            uses.push(name.to_owned());
        }
    }
    uses
}

pub(super) fn read_run(meta: &Value, warnings: &mut Vec<String>) -> Result<Vec<RunSpec>, String> {
    let Some(value) = meta.get("run") else { return Ok(vec![]) };
    let Some(entries) = value.as_object() else {
        warnings.push("run must be an object".into());
        return Ok(vec![]);
    };
    let mut run = Vec::new();
    for (name, entry) in entries {
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) {
            warnings.push(format!("run: bad name {name:?}"));
            continue;
        }
        let program = entry.get("program").and_then(Value::as_str).unwrap_or_default();
        if program.trim().is_empty() {
            warnings.push(format!("run.{name}: program is missing"));
            continue;
        }
        if !valid_program_location(program) {
            warnings.push(format!("run.{name}: program must be a file name or an absolute path"));
            continue;
        }
        if let Some(file) = blocked_program(program) {
            return Err(format!("{file}{RUN_PROGRAM_ERROR_SUFFIX}"));
        }
        let args = match entry.get("args") {
            None => Some(vec![]),
            Some(args) => args.as_array().and_then(|args| {
                args.iter().map(|arg| arg.as_str().map(str::to_owned)).collect()
            }),
        };
        let Some(args) = args else {
            warnings.push(format!("run.{name}: args must be strings"));
            continue;
        };
        let typing = entry.get("typing").and_then(Value::as_bool).unwrap_or(false);
        run.push(RunSpec { name: name.clone(), program: program.into(), args, typing });
    }
    Ok(run)
}

pub fn blocked_program(program: &str) -> Option<&str> {
    // ホストOSに関係なくWindowsの区切りを使う.
    let file = program.rsplit(['\\', '/']).next().unwrap_or(program);
    let lower = file.trim_end_matches([' ', '.']).to_ascii_lowercase();
    let (stem, extension) = lower.rsplit_once('.').unwrap_or((&lower, ""));
    if matches!(extension, "bat" | "cmd" | "ps1" | "vbs" | "js" | "py") {
        return Some(file);
    }
    let name = if matches!(extension, "exe" | "com") { stem } else { &lower };
    matches!(name, "cmd" | "powershell" | "powershell_ise" | "pwsh" | "wsl" | "bash" |
        "sh" | "zsh" | "python" | "python3" | "pythonw" | "py" | "pyw" | "node" | "deno" |
        "bun" | "ruby" | "perl" | "php" | "java" | "javaw" | "wscript" | "cscript" |
        "mshta" | "rundll32" | "regsvr32" | "msiexec" | "schtasks" | "conhost" | "wt" |
        "explorer").then_some(file)
}
