//! AIに渡す操作スクリプトの仕様と, 返事からの読み取り.

use crate::router::RowKind;
use crate::scripts::{parse_header, Lang};

const SPEC: &str = "Write one action script for Hikidashi, a Windows launcher. Return only one fenced code block containing the complete script.

Put these declarations in # comments within the first 30 lines:
# @hikidashi.title <title shown in the menu>
# @hikidashi.for <kind> [extensions ...]
# @hikidashi.file <filename>
Use exactly one @hikidashi.for line. The kind is file, folder, app, url, or text. Only file can have a space-separated extension list. Extensions ignore case and may start with a dot. Use a plain filename ending in .ps1 (PowerShell) or .py (Python). Do not use .bat, directories, or .. in the filename. Do not declare @hikidashi.keyword.

Use # @hikidashi.argument <name> for each input the user must enter (up to five). Add ? at the end of a name to make that input optional. The first positional argument is the selected row's value (the path, URL, or text). The following positional arguments are the user inputs in declaration order.

Use # @hikidashi.wait <start|none|output>. start launches the script and returns immediately without a notification. none closes the launcher immediately, waits in the background without a timeout, and notifies the user when the script finishes. The last output line can be included in that notification. If it is a path, clicking the notification opens it. output is the default. It waits up to 30 seconds and shows the output in the launcher. For Python, # @hikidashi.python <path> can select an interpreter. The default is py -3, with python as a fallback.

For example, to copy a file path to the clipboard:
```powershell
# @hikidashi.title Copy report path
# @hikidashi.for file pdf
# @hikidashi.file copy-report-path.ps1
# @hikidashi.wait start
param([string]$Path)
Set-Clipboard -Value $Path
```";

fn fence_info(line: &str) -> Option<(usize, &str)> {
    let trimmed = line.trim();
    let count = trimmed.chars().take_while(|c| *c == '`').count();
    (count >= 3).then_some((count, &trimmed[count..]))
}

pub fn prompt(kind: RowKind, ext: &[String], request: &str) -> String {
    let ext = if ext.is_empty() { "(none)".into() } else { ext.join(" ") };
    format!("{SPEC}\n\nKind: {}\nExtensions: {ext}\nUser request:\n{request}", kind.as_str())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiScript {
    pub title: String,
    pub kind: RowKind,
    pub file_name: String,
    pub text: String,
}

pub fn parse_ai_script(text: &str) -> Option<AiScript> {
    let lines = text.split_inclusive('\n').collect::<Vec<_>>();
    let mut offsets = Vec::with_capacity(lines.len() + 1);
    offsets.push(0);
    for line in &lines { offsets.push(offsets.last().copied().unwrap() + line.len()); }
    let first = lines.iter().enumerate().find_map(|(i, line)| fence_info(line).map(|(n, rest)| (i, n, rest)));
    let last = lines.iter().enumerate().rev().find_map(|(i, line)| fence_info(line).map(|(n, rest)| (i, n, rest)));
    let source = match (first, last) {
        // A fence following a declaration is part of an unfenced script body.
        (Some((open, ticks, language)), Some((close, close_ticks, closing)))
            if !text[..offsets[open]].contains("@hikidashi.title")
                && open < close && close_ticks >= ticks && closing.trim().is_empty()
                && (!language.trim().is_empty() || text[..offsets[open]].trim().is_empty()) =>
        {
            &text[offsets[open + 1]..offsets[close]]
        }
        _ => text,
    }.trim_matches(['\n', '\r']);
    let header = parse_header(source);
    let kind = header.action_target().ok()??.kind;
    let file_name = header.file?;
    if file_name.contains("..")
        || file_name.contains(['\\', '/', ':', '<', '>', '"', '|', '?', '*'])
        || file_name.chars().any(char::is_control)
        || !matches!(Lang::of(&file_name), Some(Lang::PowerShell | Lang::Python))
    {
        return None;
    }
    let device_name = file_name.split('.').next()?.to_ascii_uppercase();
    if matches!(device_name.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            device_name.strip_prefix(prefix).is_some_and(|digit| {
                matches!(digit, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
            })
        })
    {
        return None;
    }
    Some(AiScript { title: header.title?, kind, file_name, text: source.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPT: &str = "# @hikidashi.title Show path\n# @hikidashi.for file s2p\n# @hikidashi.file show-path.ps1\nparam([string]$Path)\nWrite-Output $Path";

    #[test]
    fn prompt_includes_short_spec_kind_extensions_and_user_request() {
        let request = "ファイルの名前を表示して";
        let text = prompt(RowKind::File, &["s2p".into(), "csv".into()], request);
        assert!(SPEC.chars().count() <= 3000);
        assert!(text.ends_with(&format!("Kind: file\nExtensions: s2p csv\nUser request:\n{request}")));
        assert!(crate::chatgpt::question_url("https://chatgpt.com/?q={q}", &text).is_some());
    }

    #[test]
    fn reads_ai_script_with_or_without_fences() {
        let fenced = format!("\r\n```powershell\r\n{}\r\n```\r\n", SCRIPT.replace('\n', "\r\n"));
        let parsed = parse_ai_script(&fenced).unwrap();
        assert_eq!(parsed.title, "Show path");
        assert_eq!(parsed.kind, RowKind::File);
        assert_eq!(parsed.file_name, "show-path.ps1");
        assert_eq!(parsed.text, SCRIPT.replace('\n', "\r\n"));
        assert_eq!(parse_ai_script(SCRIPT).unwrap().text, SCRIPT);
        let with_prose = format!("Here is the script.\n\n```powershell\n{SCRIPT}\n```\n\nSave it in the scripts folder.");
        assert_eq!(parse_ai_script(&with_prose).unwrap().text, SCRIPT);
        assert!(parse_ai_script(&SCRIPT.replace("show-path.ps1", "script.py")).is_some());
    }

    #[test]
    fn preserves_fence_lines_inside_script_bodies() {
        let body = "# @hikidashi.title Render markdown\n# @hikidashi.for text\n# @hikidashi.file render.py\nvalue = \"\"\"\n```\nmarkdown\n```\n\"\"\"";
        assert_eq!(parse_ai_script(body).unwrap().text, body);
        let wrapped = format!("````python\n{body}\n````");
        assert_eq!(parse_ai_script(&wrapped).unwrap().text, body);
    }

    #[test]
    fn ai_script_requires_declarations_and_a_plain_script_filename() {
        for missing in ["title", "for", "file"] {
            assert!(parse_ai_script(&SCRIPT.replace(&format!("@hikidashi.{missing} "), "")).is_none());
        }
        for filename in ["foo..bar.ps1", "../run.ps1", r"dir\run.py", "dir/run.py", "C:run.py", "run.bat"] {
            assert!(parse_ai_script(&SCRIPT.replace("show-path.ps1", filename)).is_none(), "{filename}");
        }
        for filename in ["NUL.py", "con.ps1", "AUX.py", "PRN.ps1", "COM1.py", "lpt9.ps1"] {
            assert!(parse_ai_script(&SCRIPT.replace("show-path.ps1", filename)).is_none(), "{filename}");
        }
        for filename in ["COM0.py", "COM10.py", "normal.py"] {
            assert!(parse_ai_script(&SCRIPT.replace("show-path.ps1", filename)).is_some(), "{filename}");
        }
    }
}
