use crate::{Failure, LogRedactions};
use serde_json::{json, Value as Json};
use std::fmt;

#[derive(Debug)]
pub struct TestReport {
    pub file: String,
    pub ok: bool,
    pub meta: Option<TestMeta>,
    pub warnings: Vec<String>,
    pub errors: Vec<TestError>,
    pub examples: Vec<ExampleReport>,
    pub message: Option<String>,
}

#[derive(Debug)]
pub struct TestMeta {
    pub api: u32,
    pub keyword: String,
    pub title: String,
    pub kind: &'static str,
    pub net: Vec<String>,
    pub calc: bool,
    pub uses: Vec<String>,
    pub run: usize,
}

#[derive(Debug)]
pub struct ExampleReport {
    pub input: String,
    pub ok: bool,
    pub ms: u128,
    pub rows: Vec<TestRow>,
    pub message: Option<String>,
    pub detail: Option<String>,
    pub error: Option<TestError>,
    pub notes: Vec<String>,
}

#[derive(Debug)]
pub struct TestRow {
    pub title: String,
    pub subtitle: String,
}

#[derive(Debug)]
pub struct TestError {
    pub file: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
    pub message: String,
    pub hint: Option<String>,
    pub example: Option<usize>,
    pub source: Vec<SourceLine>,
}

#[derive(Debug)]
pub struct SourceLine {
    pub line: usize,
    pub text: String,
}

impl TestReport {
    pub fn to_json(&self) -> Json {
        let meta = self.meta.as_ref().map(|meta| json!({
            "api": meta.api, "keyword": meta.keyword, "title": meta.title, "kind": meta.kind, "net": meta.net,
        }));
        let mut report = json!({
            "file": self.file, "ok": self.ok, "meta": meta, "warnings": self.warnings,
            "errors": self.errors.iter().map(TestError::to_json).collect::<Vec<_>>(),
            "examples": self.examples.iter().map(ExampleReport::to_json).collect::<Vec<_>>(),
        });
        if let Some(message) = &self.message {
            report["message"] = json!(message);
        }
        report
    }
}

impl ExampleReport {
    fn to_json(&self) -> Json {
        let rows: Vec<_> = self.rows.iter().map(|row| json!({
            "title": row.title, "subtitle": row.subtitle,
        })).collect();
        let mut report = json!({ "input": self.input, "ok": self.ok, "ms": self.ms, "rows": rows });
        if let Some(message) = &self.message {
            report["message"] = json!(message);
        }
        if let Some(detail) = &self.detail {
            report["detail"] = json!(detail);
        }
        if let Some(error) = &self.error {
            report["error"] = error.to_json();
        }
        if !self.notes.is_empty() {
            report["notes"] = json!(self.notes);
        }
        report
    }
}

impl TestError {
    pub(crate) fn load_diagnostic(file: &str, source: &str, error: Failure) -> String {
        use std::fmt::Write;

        let mut error = Self::new(file, source, error, None);
        if let Some(line) = error.line {
            if let Some(text) = source.lines().nth(line) {
                error.source.push(SourceLine { line: line + 1, text: text.to_owned() });
            }
        }
        error.redact(&LogRedactions::default());
        let mut text = error.file;
        if let Some(line) = error.line {
            let _ = write!(text, ":{line}");
            if let Some(column) = error.column {
                let _ = write!(text, ":{column}");
            }
        }
        let _ = write!(text, "  {}", error.message);
        for source in error.source {
            let _ = write!(text, "\n  {} | {}", source.line, source.text);
        }
        text
    }

    pub(super) fn new(file: &str, source: &str, error: Failure, example: Option<usize>) -> Self {
        let missing_run = error.message.starts_with("no reply for run ");
        let hint = match error.message.as_str() {
            "metaがexportされていない" => Some(r#"Export const meta = { api: 1, keyword: "..." }."#.into()),
            "meta.keywordがない" => Some("Add keyword to meta.".into()),
            "searchがexportされていない" | "searchが関数ではない" => Some("Export search(query, ctx) or items(ctx).".into()),
            "row title must be a string" => Some("Each row needs a title string. Convert values with String(value).".into()),
            message if message.starts_with("not in meta.net: ") => Some("Add the URL prefix to meta.net.".into()),
            message if message.ends_with(crate::declarations::RUN_PROGRAM_ERROR_SUFFIX) => {
                Some("Move this command to a script in the scripts folder (it is asked before it runs).".into())
            }
            message if message.starts_with("no reply for ") && !missing_run => {
                example.map(|n| format!("Add it to examples[{}].http.", n - 1))
            }
            message if message.starts_with("時間切れ(") => {
                Some("Make it faster, or use items for lists you can collect in advance.".into())
            }
            _ => None,
        };
        let (line, column) = error.exception.as_ref().and_then(|(_, stack)| source_location(stack, file))
            .map_or((None, None), |(line, column)| (Some(line), column));
        let source = line.map_or_else(Vec::new, |line| {
            let first = line.saturating_sub(2);
            source.lines().enumerate().skip(first).take(line - first)
                .map(|(index, text)| SourceLine { line: index + 1, text: text.to_owned() }).collect()
        });
        let message = match error.exception {
            // ホストが返した通信エラーは, 修正に使う文をそのまま表示する.
            Some((name, _)) if hint.is_none() && !missing_run => format!("{name}: {}", error.message),
            _ => error.message,
        };
        Self { file: file.into(), line, column, message, hint, example, source }
    }

    fn to_json(&self) -> Json {
        let source: Vec<_> = self.source.iter().map(|line| json!({ "line": line.line, "text": line.text })).collect();
        let mut error = json!({ "file": self.file, "message": self.message, "source": source });
        if let Some(line) = self.line {
            error["line"] = json!(line);
        }
        if let Some(column) = self.column {
            error["column"] = json!(column);
        }
        if let Some(hint) = &self.hint {
            error["hint"] = json!(hint);
        }
        if let Some(example) = self.example {
            error["example"] = json!(example);
        }
        error
    }

    fn write_text(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "  {}", self.file)?;
        if let Some(line) = self.line {
            write!(f, ":{line}")?;
            if let Some(column) = self.column {
                write!(f, ":{column}")?;
            }
        }
        writeln!(f, ": {}", one_line(&self.message))?;
        for line in &self.source {
            writeln!(f, "    {} | {}", line.line, line.text)?;
        }
        if let Some(hint) = &self.hint {
            writeln!(f, "  hint: {hint}")?;
        }
        Ok(())
    }

    pub(super) fn redact(&mut self, redactions: &LogRedactions) {
        self.message = redactions.redact(&self.message);
        for line in &mut self.source {
            line.text = redactions.redact_source(&line.text);
        }
    }
}

fn source_location(stack: &str, file: &str) -> Option<(usize, Option<usize>)> {
    let filename = format!("{file}:");
    let in_frame = format!("({filename}");
    stack.lines().find_map(|frame| {
        let frame = frame.trim().strip_prefix("at ")?;
        let location = frame.strip_prefix(&filename)
            .or_else(|| frame.rsplit_once(&in_frame).map(|(_, loc)| loc))?
            .trim_end_matches(')');
        let (line, column) = location.split_once(':')
            .map_or((location, None), |(line, column)| {
                (line, column.parse::<usize>().ok().filter(|col| *col > 0))
            });
        Some((line.parse::<usize>().ok().filter(|line| *line > 0)?, column))
    })
}

impl fmt::Display for TestReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(meta) = &self.meta else {
            writeln!(f, "{}: FAILED", self.file)?;
            for error in &self.errors {
                error.write_text(f)?;
            }
            return write!(f, "{} error", self.errors.len());
        };
        write!(f, "{}: OK (api {}, keyword {}, {}{}", self.file, meta.api, one_line(&meta.keyword),
            meta.kind, if meta.calc { ", calc" } else { "" })?;
        if !meta.uses.is_empty() {
            write!(f, ", uses {}", meta.uses.join("+"))?;
        }
        if meta.run > 0 {
            write!(f, ", run {}", meta.run)?;
        }
        writeln!(f, ")")?;
        for (index, example) in self.examples.iter().enumerate() {
            write!(f, "example {} {}: ", index + 1, quoted(&example.input))?;
            if let Some(error) = &example.error {
                writeln!(f, "FAILED")?;
                error.write_text(f)?;
            } else {
                writeln!(f, "OK, {} rows, {} ms", example.rows.len(), example.ms)?;
            }
            for row in example.rows.iter().take(5) {
                write!(f, "  {}", one_line(&row.title))?;
                if !row.subtitle.is_empty() {
                    write!(f, " · {}", one_line(&row.subtitle))?;
                }
                writeln!(f)?;
            }
            if example.rows.len() > 5 {
                writeln!(f, "  … {} more rows", example.rows.len() - 5)?;
            }
            if let Some(message) = &example.message {
                writeln!(f, "  message: {}", one_line(message))?;
            }
            if let Some(detail) = &example.detail {
                writeln!(f, "  detail:")?;
                for line in detail.lines() {
                    writeln!(f, "    {line}")?;
                }
            }
            for note in &example.notes {
                writeln!(f, "  {note}")?;
            }
        }
        if let Some(message) = &self.message {
            writeln!(f, "{message}")?;
        }
        for warning in &self.warnings {
            writeln!(f, "warning: {}", one_line(warning))?;
        }
        write!(f, "{} examples, {} failed", self.examples.len(), self.examples.iter().filter(|ex| !ex.ok).count())
    }
}

pub(super) fn quoted(text: &str) -> String {
    json!(text).to_string()
}

fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}
