//! Windowsに依存しない `--ext-test` の引数の読み取り.

use std::ffi::OsString;
use std::path::PathBuf;

pub const USAGE: &str = "usage: Hikidashi.exe --ext-test <file.js> [input ...] [--online] [--json]";
pub const USAGE_EXIT_CODE: i32 = 2;

#[derive(Debug, PartialEq, Eq)]
pub struct Args {
    pub file: PathBuf,
    pub inputs: Vec<String>,
    pub online: bool,
    pub json: bool,
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Option<Args>, i32> {
    let mut args = args.into_iter();
    if args.next().as_deref() != Some("--ext-test".as_ref()) {
        return Ok(None);
    }
    let file = args.next().filter(|arg| !arg.is_empty() && !arg.to_string_lossy().starts_with("--"))
        .ok_or(USAGE_EXIT_CODE)?;
    let mut parsed = Args { file: file.into(), inputs: Vec::new(), online: false, json: false };
    for arg in args {
        match arg.to_string_lossy().as_ref() {
            "--online" => parsed.online = true,
            "--json" => parsed.json = true,
            arg if arg.starts_with("--") => return Err(USAGE_EXIT_CODE),
            arg => parsed.inputs.push(arg.to_owned()),
        }
    }
    Ok(Some(parsed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_args(args: &[&str]) -> Result<Option<Args>, i32> {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn parses_ext_test_file_inputs_and_flags_in_order() {
        let parsed = parse_args(&["--ext-test", "my files/test.js", "", "--json", "日本語", "-10", "a b", "--online"])
            .unwrap().unwrap();
        assert_eq!(parsed.file, PathBuf::from("my files/test.js"));
        assert_eq!(parsed.inputs, ["", "日本語", "-10", "a b"]);
        assert!(parsed.online && parsed.json);

        let parsed = parse_args(&["--ext-test", "test.js"]).unwrap().unwrap();
        assert!(!parsed.online && !parsed.json && parsed.inputs.is_empty());
    }

    #[test]
    fn invalid_ext_test_arguments_exit_with_usage_and_other_commands_keep_their_arguments() {
        assert_eq!(parse_args(&["--ext-test"]), Err(2));
        assert_eq!(parse_args(&["--ext-test", ""]), Err(2));
        assert_eq!(parse_args(&["--ext-test", "--json"]), Err(2));
        assert_eq!(parse_args(&["--ext-test", "test.js", "--unknown"]), Err(2));
        assert_eq!(parse_args(&["--query", "--ext-test"]), Ok(None));
        assert_eq!(parse_args(&[]), Ok(None));
    }
}
