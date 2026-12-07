use super::{
    array_len, exception_failure, load_module, read_meta, without_query, ActionEffect, ActionRow, CancelToken,
    ExtItem, ExtMeta, Failure, Guard, Http, HttpRequest, HttpResponse, Invocation, Loaded, LogRedactions,
    Redaction, RunResult, Runner, ServiceSource, Services, SettingKind, SettingValues, Settings,
};
use super::services::ExampleServices;
use rquickjs::{Array, FromJs, Object, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{atomic::AtomicBool, Arc, Mutex};
use std::time::{Duration, Instant};

mod report;
use report::quoted;
pub use report::{ExampleReport, SourceLine, TestError, TestMeta, TestReport, TestRow};

/// 一覧を絞り込み, 表示順で元の行の番号(0から始まる)を返す.
pub type ItemFilter<'a> = dyn Fn(&str, &[ExtItem]) -> Vec<usize> + 'a;

#[derive(Default)]
pub struct TestOptions<'a> {
    pub inputs: Vec<String>,
    pub online: bool,
    pub http: Option<Arc<dyn Http>>,
    pub services: Option<Arc<dyn Services>>,
    /// 現地日付のUNIX日番号. オフライン試しの省略日付に使う.
    pub local_today: Option<i64>,
    pub settings: SettingValues,
    pub secrets: SettingValues,
    pub filter_items: Option<&'a ItemFilter<'a>>,
}

#[derive(Default)]
struct Example {
    settings: SettingValues,
    replies: Vec<Reply>,
    services: ExampleServices,
    expect: Option<Vec<String>>,
    action: Option<String>,
    expect_message: Option<String>,
    detail: bool,
}

struct ParsedExample {
    input: String,
    config: Result<Example, Failure>,
}

struct Reply {
    method: String,
    url: String,
    status: u16,
    body: String,
}

fn read_examples(loaded: &Loaded, guard: &Guard, online: bool) -> Vec<ParsedExample> {
    let examples = loaded.ctx.with(|ctx| {
        let err = |err| exception_failure(&ctx, err, true);
        let exports = loaded.exports.clone().restore(&ctx).map_err(err)?;
        let meta: Object = exports.get("meta").map_err(err)?;
        let Some(examples) = field::<Array>(&meta, "examples", "meta", "an array")? else {
            return Ok(Vec::new());
        };
        let len = array_len(&examples).map_err(err)?;
        let mut parsed = Vec::new();
        for index in 0..len {
            if guard.check() {
                break;
            }
            parsed.push(match examples.get::<Value>(index) {
                Ok(value) => read_example(value, index, online, guard),
                Err(error) => ParsedExample { input: String::new(), config: Err(err(error)) },
            });
        }
        Ok(parsed)
    });
    examples.unwrap_or_else(|err| vec![ParsedExample { input: String::new(), config: Err(err) }])
}

fn read_example(value: Value<'_>, index: usize, online: bool, guard: &Guard) -> ParsedExample {
    let path = format!("examples[{index}]");
    let mut input = String::new();
    let config = (|| {
        if let Some(string) = value.as_string() {
            input = string.to_string().map_err(|_| format!("{path} must be a string or object"))?;
            return Ok(Example::default());
        }
        let obj = as_record(&value).ok_or_else(|| format!("{path} must be a string or object"))?;
        input = field(obj, "input", &path, "a string")?
            .ok_or_else(|| format!("{path}.input must be a string"))?;
        let expect = field::<Array>(obj, "expect", &path, "an array of strings")?.map(|titles| {
            let invalid = |err| field_error(titles.as_object(), err, format!("{path}.expect must be an array of strings"));
            let len = array_len(&titles).map_err(invalid)?;
            let mut expected = Vec::new();
            for i in 0..len {
                if guard.check() {
                    break;
                }
                expected.push(titles.get(i).map_err(invalid)?);
            }
            Ok::<_, Failure>(expected)
        }).transpose()?;
        let mut example = Example {
            expect,
            action: field(obj, "action", &path, "a string")?,
            expect_message: field(obj, "expectMessage", &path, "a string")?,
            detail: field(obj, "detail", &path, "a boolean")?.unwrap_or(false),
            ..Example::default()
        };
        if !online {
            if let Some(value) = field::<Value>(obj, "services", &path, "an object")? {
                let path = format!("{path}.services");
                let services = as_record(&value).ok_or_else(|| format!("{path} must be an object"))?;
                example.services = ExampleServices {
                    clipboard_history: service_array(services, "clipboardHistory", &path)?,
                    calendar_events: service_array(services, "calendarEvents", &path)?,
                    calendar_status: field::<Value>(services, "calendarStatus", &path, "an object")?
                        .map(|value| {
                            let key = format!("{path}.calendarStatus");
                            as_record(&value).ok_or_else(|| format!("{key} must be an object"))?;
                            fixture_json(value, &key)
                        }).transpose()?,
                    processes: service_array(services, "processes", &path)?,
                    run: run_replies(services, &path, guard)?,
                    ..ExampleServices::default()
                };
            }
            if let Some(settings) = field::<Value>(obj, "settings", &path, "an object")? {
                let settings = as_record(&settings).ok_or_else(|| format!("{path}.settings must be an object"))?;
                example.settings = settings.props::<String, String>().collect::<rquickjs::Result<_>>()
                    .map_err(|err| field_error(settings, err, format!("{path}.settings values must be strings")))?;
            }
            if let Some(replies) = field::<Array>(obj, "http", &path, "an array")? {
                let len = array_len(&replies).map_err(|err| exception_failure(replies.ctx(), err, true))?;
                for i in 0..len {
                    if guard.check() {
                        break;
                    }
                    let value = replies.get(i).map_err(|err| exception_failure(replies.ctx(), err, true))?;
                    example.replies.push(read_reply(value, &format!("{path}.http[{i}]"))?);
                }
            }
        }
        Ok(example)
    })();
    ParsedExample { input, config }
}

fn service_array(obj: &Object<'_>, key: &str, path: &str) -> Result<Vec<serde_json::Value>, Failure> {
    let Some(array) = field::<Array>(obj, key, path, "an array")? else { return Ok(vec![]) };
    let path = format!("{path}.{key}");
    match fixture_json(array.into_value(), &path)? {
        serde_json::Value::Array(values) => Ok(values),
        _ => Err(format!("{path} must be an array").into()),
    }
}

fn run_replies(obj: &Object<'_>, path: &str, guard: &Guard) -> Result<BTreeMap<String, RunResult>, Failure> {
    let Some(value) = field::<Value>(obj, "run", path, "an object")? else { return Ok(BTreeMap::new()) };
    let path = format!("{path}.run");
    let obj = as_record(&value).ok_or_else(|| format!("{path} must be an object"))?;
    let mut replies = BTreeMap::new();
    for entry in obj.props::<String, Value>() {
        if guard.check() {
            break;
        }
        let (name, value) = entry.map_err(|err| field_error(obj, err, format!("{path} must be an object")))?;
        let path = format!("{path}.{name}");
        let reply = as_record(&value).ok_or_else(|| format!("{path} must be an object"))?;
        let code = field::<f64>(reply, "code", &path, "a 32-bit integer")?.unwrap_or_default();
        if code.fract() != 0.0 || !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&code) {
            return Err(format!("{path}.code must be a 32-bit integer").into());
        }
        replies.insert(name, RunResult {
            code: code as i32,
            stdout: field(reply, "stdout", &path, "a string")?.unwrap_or_default(),
            stderr: field(reply, "stderr", &path, "a string")?.unwrap_or_default(),
        });
    }
    Ok(replies)
}

fn fixture_json(value: Value<'_>, path: &str) -> Result<serde_json::Value, Failure> {
    let invalid = || format!("{path} must be JSON serializable");
    let ctx = value.ctx().clone();
    let text = ctx.json_stringify(value).map_err(|err| exception_failure(&ctx, err, true))?
        .and_then(|text| text.to_string().ok()).ok_or_else(invalid)?;
    serde_json::from_str(&text).map_err(|_| invalid().into())
}

fn as_record<'a, 'js>(value: &'a Value<'js>) -> Option<&'a Object<'js>> {
    value.as_object().filter(|_| !value.is_array() && !value.is_function() && !value.is_promise())
}

fn field<'js, T: FromJs<'js>>(obj: &Object<'js>, key: &str, path: &str, expected: &str) -> Result<Option<T>, Failure> {
    let invalid = |err| field_error(obj, err, format!("{path}.{key} must be {expected}"));
    let value = obj.get::<_, Value>(key).map_err(invalid)?;
    if value.is_undefined() {
        return Ok(None);
    }
    T::from_js(obj.ctx(), value).map(Some).map_err(invalid)
}

fn field_error(obj: &Object<'_>, err: rquickjs::Error, message: String) -> Failure {
    match err {
        rquickjs::Error::Exception => exception_failure(obj.ctx(), err, true),
        _ => message.into(),
    }
}

fn read_reply(value: Value<'_>, path: &str) -> Result<Reply, Failure> {
    let obj = as_record(&value).ok_or_else(|| format!("{path} must be an object"))?;
    let url = field(obj, "url", path, "a string")?.ok_or_else(|| format!("{path}.url must be a string"))?;
    let method = field(obj, "method", path, "a string")?.unwrap_or_else(|| "GET".into());
    let status = match field::<f64>(obj, "status", path, "an unsigned 16-bit integer")? {
        None => 200,
        Some(n) if n.fract() == 0.0 && (0.0..=f64::from(u16::MAX)).contains(&n) => n as u16,
        _ => return Err(format!("{path}.status must be an unsigned 16-bit integer").into()),
    };
    let body: Option<String> = field(obj, "body", path, "a string")?;
    let json: Option<Value> = obj.get::<_, Value>("json")
        .map(|value| (!value.is_undefined()).then_some(value))
        .map_err(|err| field_error(obj, err, format!("{path}.json must be JSON serializable")))?;
    let body = match (body, json) {
        (Some(_), Some(_)) => return Err(format!("{path} cannot have both body and json").into()),
        (body, None) => body.unwrap_or_default(),
        (None, Some(value)) => {
            let invalid = || format!("{path}.json must be JSON serializable");
            let result = obj.ctx().json_stringify(value);
            // 例に循環参照などがあっても次の例を読む.
            if matches!(result, Err(rquickjs::Error::Exception)) {
                let _ = obj.ctx().catch();
            }
            result.ok().flatten().and_then(|s| s.to_string().ok()).ok_or_else(invalid)?
        }
    };
    Ok(Reply { method, url, status, body })
}

struct ExampleHttp {
    number: usize,
    replies: Vec<Reply>,
    missing: Mutex<Option<String>>,
}

impl Http for ExampleHttp {
    fn send(&self, request: &HttpRequest, _: Duration, _: &CancelToken) -> Result<HttpResponse, String> {
        if let Some(reply) = self.replies.iter().find(|reply| {
            request.method == reply.method && request.url.starts_with(&reply.url)
        }) {
            return Ok(HttpResponse { status: reply.status, body: reply.body.as_bytes().to_vec() });
        }
        let error = format!("no reply for {} {} in example {}.", request.method, without_query(&request.url), self.number);
        self.missing.lock().unwrap().get_or_insert_with(|| error.clone());
        Err(error)
    }
}

/// 指定した1ファイルを読み, 宣言された例と追加の入力を順に実行する.
/// onlineの設定と秘密は, このファイルに対応する値を渡す.
pub fn test_extension(path: &Path, opts: &TestOptions<'_>) -> TestReport {
    let file = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
    let name = path.file_stem().unwrap_or(path.as_os_str()).to_string_lossy();
    let mut report = TestReport {
        file, ok: false, meta: None, warnings: vec![], errors: vec![], examples: vec![], message: None,
    };
    let mut redactions = LogRedactions::default();
    if opts.online {
        for value in opts.secrets.values() {
            redactions.hide(value);
        }
    }
    let mut source = String::new();
    let loaded = (|| {
        let metadata = std::fs::metadata(path).map_err(|err| format!("読めない: {err}"))?;
        if !metadata.is_file() {
            return Err("読めない: 通常のファイルではない".into());
        }
        let bytes = std::fs::read(path).map_err(|err| format!("読めない: {err}"))?;
        source = String::from_utf8(bytes).map_err(|_| "UTF-8ではない")?;
        let (runtime, guard) = Guard::runtime(true)?;
        let cancel = Arc::new(AtomicBool::new(false));
        let (loaded, meta, warnings, examples) = guard.load(&cancel, || {
            let loaded = load_module(&runtime, &guard, &report.file, &source)?;
            let (meta, warnings) = read_meta(&loaded, &guard, &name)?;
            let examples = read_examples(&loaded, &guard, opts.online);
            Ok((loaded, meta, warnings, examples))
        })?;
        Ok((runtime, guard, cancel, loaded, meta, warnings, examples))
    })();
    let (_runtime, guard, cancel, loaded, meta, warnings, mut examples) = match loaded {
        Ok(loaded) => loaded,
        Err(err) => {
            let mut error = TestError::new(&report.file, &source, err, None);
            error.redact(&redactions);
            report.errors.push(error);
            return report;
        }
    };
    examples.extend(opts.inputs.iter().cloned().map(|input| ParsedExample { input, config: Ok(Example::default()) }));
    if examples.is_empty() {
        report.message = Some("no examples. Add meta.examples to test search results.".into());
    }
    for (index, example) in examples.into_iter().enumerate() {
        let number = index + 1;
        let mut result = ExampleReport {
            input: example.input, ok: false, ms: 0, rows: vec![], message: None, detail: None, error: None, notes: vec![],
        };
        let start = Instant::now();
        let outcome = example.config.and_then(|mut config| {
            let fixture = (!opts.online).then(|| Arc::new(ExampleHttp {
                number, replies: std::mem::take(&mut config.replies), missing: Mutex::new(None),
            }));
            let http = match &fixture {
                Some(fixture) => Some(fixture.clone() as Arc<dyn Http>),
                None => opts.http.clone(),
            };
            let settings = example_settings(&meta, &config, opts);
            let redaction = if opts.online { Redaction::OnlineReport } else { Redaction::OfflineReport };
            let services = if opts.online {
                ServiceSource::Host(opts.services.clone())
            } else {
                let mut example = std::mem::take(&mut config.services);
                example.local_today = opts.local_today;
                example.number = number;
                ServiceSource::Example(Arc::new(example))
            };
            let runner = Runner { guard: &guard, settings: &settings, meta: &meta, cancel: &cancel, http, redaction, services };
            let outcome = run_example(&runner, &loaded, &config, opts, &mut result, &mut redactions);
            let missing_run = match &runner.services {
                ServiceSource::Example(fixture) => fixture.missing_run.lock().unwrap().take(),
                _ => None,
            };
            if let Some(missing) = missing_run.or_else(|| fixture.and_then(|f| f.missing.lock().unwrap().take())) {
                // JSでcatchしていても, 足りない作り物の応答を報告する.
                return match outcome {
                    Err(ref err) if err.message == missing => outcome,
                    _ => Err(missing.into()),
                };
            }
            outcome
        });
        result.ms = start.elapsed().as_millis();
        result.ok = outcome.is_ok();
        result.error = outcome.err().map(|err| TestError::new(&report.file, &source, err, Some(number)));
        report.examples.push(result);
    }
    report.ok = report.examples.iter().all(|example| example.ok);
    report.meta = Some(TestMeta {
        api: meta.api, keyword: redactions.redact(&meta.keyword), title: redactions.redact(&meta.title),
        kind: if meta.items { "items" } else { "search" },
        net: meta.net.iter().map(|url| redactions.redact(url)).collect(), calc: meta.calc,
        uses: meta.uses, run: meta.run.len(),
    });
    report.warnings = warnings.iter().map(|warning| redactions.redact(warning)).collect();
    for example in &mut report.examples {
        example.input = redactions.redact(&example.input);
        for row in &mut example.rows {
            row.title = redactions.redact(&row.title);
            row.subtitle = redactions.redact(&row.subtitle);
        }
        if let Some(message) = &mut example.message {
            *message = redactions.redact(message);
        }
        if let Some(detail) = &mut example.detail {
            *detail = redactions.redact(detail).lines().take(3).collect::<Vec<_>>().join("\n");
        }
        if let Some(error) = &mut example.error {
            error.redact(&redactions);
        }
        for note in &mut example.notes {
            *note = redactions.redact(note);
        }
    }
    report
}

fn example_settings(meta: &ExtMeta, example: &Example, opts: &TestOptions<'_>) -> Mutex<Settings> {
    let (mut options, mut secrets) = if opts.online {
        (opts.settings.clone(), opts.secrets.clone())
    } else {
        (example.settings.clone(), SettingValues::new())
    };
    if !opts.online {
        for spec in &meta.settings {
            let default = match &spec.kind {
                SettingKind::Choice(choices) => choices.first().map_or("test", String::as_str),
                _ => "test",
            };
            if spec.kind == SettingKind::Secret {
                let value = options.remove(&spec.key).unwrap_or_else(|| default.into());
                secrets.insert(spec.key.clone(), value);
            } else {
                options.entry(spec.key.clone()).or_insert_with(|| default.into());
            }
        }
    }
    Mutex::new(Settings {
        options: [(meta.name.clone(), options)].into(), secrets: [(meta.name.clone(), secrets)].into(),
    })
}

fn run_example(
    runner: &Runner<'_>, loaded: &Loaded, config: &Example, opts: &TestOptions<'_>,
    report: &mut ExampleReport, redactions: &mut LogRedactions,
) -> Result<(), Failure> {
    if opts.online {
        report.notes.push("not checked online".into());
        if let Some(action) = &config.action {
            report.notes.push(format!("skipped action {} (online)", quoted(action)));
        }
    }
    let rows: Vec<ActionRow> = if runner.meta.items {
        let rows = record(runner.items_rows(loaded, None, &mut Vec::new()), redactions)?;
        if report.input.trim().is_empty() {
            rows.iter().map(ActionRow::from).collect()
        } else {
            let filter = opts.filter_items.ok_or("items examples with input need a list filter")?;
            filter(&report.input, &rows).into_iter().map(|index| {
                rows.get(index).map(ActionRow::from).ok_or_else(|| Failure::from("invalid row index from the list filter"))
            }).collect::<Result<_, _>>()?
        }
    } else {
        let rows = record(runner.search_rows(loaded, &report.input, None), redactions)?;
        rows.iter().map(ActionRow::from).collect()
    };
    report.rows = rows.iter().map(|row| TestRow { title: row.title.clone(), subtitle: row.subtitle.clone() }).collect();
    if !opts.online {
        if let Some(missing) = config.expect.iter().flatten().find(|title| !rows.iter().any(|row| &row.title == *title)) {
            return Err(format!("expected title {}", quoted(missing)).into());
        }
        if config.action.is_none() && config.expect_message.is_some() {
            return Err("expectMessage requires action".into());
        }
        if let Some(action) = &config.action {
            let not_found = || format!("no action {} on the first row", quoted(action));
            let row = rows.first().ok_or_else(not_found)?;
            let index = row.actions.iter().position(|a| &a.run == action).ok_or_else(not_found)?;
            let outcome = record(runner.run_action(loaded, index, row.clone()), redactions)?;
            if let Some(effect) = outcome.effect {
                report.notes.push(match effect {
                    ActionEffect::ChatGpt(text) => format!("would ask ChatGPT ({} chars)", text.chars().count()),
                    ActionEffect::Paste(text) => format!("would paste {} chars", text.chars().count()),
                    ActionEffect::Kill(pids) => format!("would end {} processes", pids.len()),
                    ActionEffect::Open(url) => format!("would open {}", without_query(&url)),
                    ActionEffect::System(action) => format!("would run system {}", action.name()),
                    ActionEffect::CalendarOpen(_) => "would open a calendar item".into(),
                    ActionEffect::Start(command) => format!("would start {}", quoted(&command.name)),
                });
                if config.expect_message.is_some() {
                    return Err("action message did not contain expectMessage".into());
                }
            } else {
                let matches = config.expect_message.as_ref().is_none_or(|expect| outcome.message.contains(expect));
                report.message = Some(outcome.message);
                if !matches {
                    return Err("action message did not contain expectMessage".into());
                }
            }
        }
    }
    if config.detail {
        let row = rows.first().ok_or("no first row for detail")?;
        if !runner.meta.detail {
            return Err("detail not found".into());
        }
        report.detail = Some(record(runner.run_detail(loaded, row.clone()), redactions)?);
    }
    Ok(())
}

fn record<T>((result, _, _, redactions): Invocation<T>, all: &mut LogRedactions) -> Result<T, Failure> {
    all.extend(redactions);
    result
}
