//! 宣言したプログラムに渡す引数. Windows APIを呼ぶ処理は本体に置く.

use crate::declarations::placeholders;
use crate::{LogRedactions, RunSpec};
use rquickjs::{Coerced, Ctx, Exception, Value};
use std::collections::BTreeMap;
use std::fmt;

#[derive(Clone, PartialEq, Eq)]
pub struct RunCommand {
    pub extension: String,
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
}

impl fmt::Debug for RunCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RunCommand").field("extension", &self.extension)
            .field("name", &self.name).finish_non_exhaustive()
    }
}

#[derive(Clone, Default)]
pub struct RunResult {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

pub enum RunError {
    Cancelled,
    TimedOut,
    /// ログに出せる理由. 引数や出力などの値は含めない.
    Failed(String),
}

pub(super) fn prepare_command(
    ctx: &Ctx<'_>, extension: &str, spec: &RunSpec, values: Option<&Value<'_>>,
    redactions: &mut LogRedactions,
) -> rquickjs::Result<RunCommand> {
    let fail = |message: &str| Exception::throw_message(ctx, message);
    let mut replacements = BTreeMap::new();
    if let Some(values) = values.filter(|value| !value.is_undefined()) {
        let object = values.as_object().filter(|_| !values.is_array() && !values.is_function() && !values.is_promise())
            .ok_or_else(|| fail(&format!("run {:?}: values must be an object", spec.name)))?;
        for entry in object.props::<String, Coerced<String>>() {
            let (name, Coerced(value)) = entry?;
            // 短い引数は固定文や例番号の一部まで伏せるため, 伏せ字対象にしない.
            if value.chars().count() >= 4 {
                redactions.hide(&value);
            }
            replacements.insert(name, value);
        }
    }
    let args = substitute(spec, &replacements).map_err(|message| fail(&message))?;
    Ok(RunCommand { extension: extension.to_owned(), name: spec.name.clone(), program: spec.program.clone(), args })
}

fn substitute(spec: &RunSpec, values: &BTreeMap<String, String>) -> Result<Vec<String>, String> {
    if values.values().chain(&spec.args).any(|value| value.contains('\0')) {
        return Err(format!("run {:?}: values can't contain NUL", spec.name));
    }
    spec.args.iter().map(|template| {
        let mut arg = String::new();
        let mut offset = 0;
        for (range, name) in placeholders(template) {
            let value = values.get(name).ok_or_else(|| format!("run {:?} needs {{{name}}}", spec.name))?;
            arg.push_str(&template[offset..range.start]);
            arg.push_str(value);
            offset = range.end;
        }
        arg.push_str(&template[offset..]);
        Ok(arg)
    }).collect()
}

/// Windowsのargvとして1つずつ引用したコマンドラインを作る.
pub fn windows_command_line(program: &str, args: &[String]) -> String {
    let mut line = String::new();
    for (index, arg) in std::iter::once(program).chain(args.iter().map(String::as_str)).enumerate() {
        if index > 0 {
            line.push(' ');
        }
        line.push('"');
        let mut backslashes = 0;
        for ch in arg.chars() {
            if ch == '\\' {
                backslashes += 1;
                continue;
            }
            // 引用符の前のバックスラッシュは倍にし, 引用符自体もエスケープする.
            let count = if ch == '"' { 2 * backslashes + 1 } else { backslashes };
            line.extend(std::iter::repeat_n('\\', count));
            line.push(ch);
            backslashes = 0;
        }
        line.extend(std::iter::repeat_n('\\', 2 * backslashes));
        line.push('"');
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_keeps_substituted_spaces_quotes_and_backslashes_in_one_argument() {
        let spec = RunSpec {
            name: "find".into(), program: r"C:\Tools and apps\find.exe".into(),
            args: vec!["/fixed".into(), "prefix={value}".into(), "{empty}".into()], typing: true,
        };
        let values = [
            ("value".into(), r#"a b\"quoted" C:\tail\"#.into()),
            ("empty".into(), String::new()),
        ].into();
        let args = substitute(&spec, &values).unwrap();
        assert_eq!(windows_command_line(&spec.program, &args),
            r#""C:\Tools and apps\find.exe" "/fixed" "prefix=a b\\\"quoted\" C:\tail\\" """#);
    }
}
