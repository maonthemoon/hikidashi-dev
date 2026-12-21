//! 拡張から読める本体のサービスと, 試しで使う作り物.

use crate::run::prepare_command;
use crate::{ExtMeta, LogRedactions, RunCommand, RunError, RunResult, RunSpec};
use hikidashi_core::{ext_view::FileIssue, router::Mode};
use rquickjs::{function::Opt, Ctx, Exception, Function, Object, Persistent, Value};
use serde_json::{json, Value as Json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DAY: i64 = 86_400;

pub struct ClipboardEntry {
    pub id: u64,
    pub available: bool,
    pub text: String,
    pub files: Vec<String>,
    pub at: u64,
}

/// 現地時間をUTCとみなしたUNIX秒の範囲. 終端は翌日の0時で, 範囲に含めない.
#[derive(Clone, Copy)]
pub struct CalendarRange {
    pub from: i64,
    pub until: i64,
}

pub struct CalendarEvent {
    pub id: String,
    pub subject: String,
    pub location: String,
    pub start: String,
    pub end: String,
    pub all_day: bool,
}

#[derive(Default)]
pub struct CalendarStatus {
    pub read_at: u64,
    pub reading: bool,
    pub error: String,
}

pub struct Process {
    pub pid: u32,
    pub name: String,
    pub path: String,
    pub titles: Vec<String>,
    pub description: String,
    pub explorer: Option<ExplorerProcess>,
    pub started_at: Option<u64>,
}

pub struct ExplorerProcess {
    pub action: &'static str,
    pub folders: usize,
}

/// JSには公開せず, 行を作ったときのプロセスを操作の直前に照合する.
pub type ProcessSnapshot = Arc<BTreeMap<u32, (String, Option<u64>)>>;

pub trait Services: Send + Sync {
    fn clipboard_history(&self, limit: usize) -> Vec<ClipboardEntry>;
    fn calendar_events(&self, range: CalendarRange) -> Vec<CalendarEvent>;
    fn calendar_status(&self) -> CalendarStatus;
    fn processes(&self) -> Vec<Process>;
    fn windows(&self) -> Vec<crate::Window> {
        Vec::new()
    }
    fn window_summaries(&self) -> Vec<crate::Window> {
        self.windows()
    }
    fn displays(&self) -> Vec<crate::Display> {
        Vec::new()
    }
    fn extension_data_root(&self) -> Option<std::path::PathBuf> {
        None
    }
    fn extension_files(&self) -> Option<Arc<dyn crate::FileServices>> {
        None
    }

    /// 窓の列挙順をPIDをまたいで復元するため, 各タイトルの位置も返す.
    fn processes_in_window_order(&self) -> Vec<(Process, Vec<usize>)> {
        self.processes().into_iter().map(|process| (process, vec![])).collect()
    }
    fn run(&self, command: &RunCommand, deadline: Instant, cancel: &AtomicBool) -> Result<RunResult, RunError>;

    /// 現地時間をUTCとみなした今のUNIX秒.
    fn local_now(&self) -> i64;

    /// 現地時間とUTCの差(秒). `local_now`から引くとUTCのUNIX秒になる.
    fn utc_offset(&self) -> i64 {
        0
    }
}

#[derive(Default)]
pub(super) struct ExampleServices {
    pub clipboard_history: Vec<Json>,
    pub calendar_events: Vec<Json>,
    pub calendar_status: Option<Json>,
    pub processes: Vec<Json>,
    pub windows: Vec<Json>,
    pub displays: Vec<Json>,
    pub data: Json,
    pub local_today: Option<i64>,
    pub utc_offset: Option<i64>,
    pub number: usize,
    pub run: BTreeMap<String, RunResult>,
    pub missing_run: Mutex<Option<String>>,
    pub files: crate::files::ExampleFiles,
}

#[derive(Clone)]
pub(super) enum ServiceSource {
    Host(Option<Arc<dyn Services>>),
    Example(Arc<ExampleServices>),
}

impl ServiceSource {
    pub(super) fn data_root(&self) -> Option<std::path::PathBuf> {
        match self {
            Self::Host(Some(host)) => host.extension_data_root(),
            _ => None,
        }
    }

    fn windows(&self, documents: bool) -> Json {
        match self {
            Self::Host(host) => Json::Array(host.iter().flat_map(|host| {
                if documents { host.windows() } else { host.window_summaries() }
            }).enumerate().map(|(i, w)| json!({
                "id": i + 1, "exe": w.exe, "app": w.app, "title": w.title,
                "x": w.bounds.x, "y": w.bounds.y, "w": w.bounds.w, "h": w.bounds.h,
                "state": w.state.as_str(), "display": w.display, "document": if documents { w.document } else { None },
            })).collect()),
            Self::Example(e) => Json::Array(e.windows.iter().cloned().map(|mut window| {
                if !documents {
                    if let Some(fields) = window.as_object_mut() {
                        fields.insert("document".into(), Json::Null);
                    }
                }
                window
            }).collect()),
        }
    }

    fn displays(&self) -> Json {
        match self {
            Self::Host(host) => Json::Array(host.iter().flat_map(|host| host.displays()).map(|d| json!({
                "id": d.id, "x": d.bounds.x, "y": d.bounds.y, "w": d.bounds.w, "h": d.bounds.h,
                "work": d.work, "scale": d.scale, "primary": d.primary,
            })).collect()),
            Self::Example(e) => Json::Array(e.displays.clone()),
        }
    }

    fn run(&self, command: &RunCommand, deadline: Instant, cancel: &AtomicBool) -> Result<RunResult, RunError> {
        match self {
            Self::Host(Some(host)) => host.run(command, deadline, cancel),
            Self::Host(None) => Err(RunError::Failed("run is not available".into())),
            Self::Example(example) => example.run.get(&command.name).cloned().ok_or_else(|| {
                let number = example.number;
                let missing = format!("no reply for run {:?} in example {number}. Add it to examples[{}].services.run.",
                    command.name, number - 1);
                example.missing_run.lock().unwrap().get_or_insert_with(|| missing.clone());
                RunError::Failed(missing)
            }),
        }
    }

    fn clipboard_history(&self, limit: usize) -> Json {
        match self {
            Self::Host(host) => Json::Array(host.iter().flat_map(|host| host.clipboard_history(limit))
                .take(limit).map(|e| json!({
                    "id": e.id, "available": e.available, "text": e.text, "files": e.files, "at": e.at,
                })).collect()),
            Self::Example(e) => Json::Array(e.clipboard_history.iter().take(limit).cloned().enumerate().map(|(i, mut entry)| {
                if let Some(fields) = entry.as_object_mut() {
                    fields.entry("id").or_insert_with(|| json!(i + 1));
                    fields.entry("available").or_insert(Json::Bool(true));
                }
                entry
            }).collect()),
        }
    }

    fn calendar_events(&self, range: CalendarRange) -> Json {
        match self {
            Self::Host(host) => Json::Array(host.iter().flat_map(|host| host.calendar_events(range)).map(|e| json!({
                "id": e.id, "subject": e.subject, "location": e.location,
                "start": e.start, "end": e.end, "allDay": e.all_day,
            })).collect()),
            Self::Example(e) => Json::Array(e.calendar_events.clone()),
        }
    }

    fn calendar_status(&self) -> Json {
        if let Self::Example(e) = self {
            if let Some(status) = &e.calendar_status {
                return status.clone();
            }
        }
        let status = match self {
            Self::Host(Some(host)) => host.calendar_status(),
            _ => CalendarStatus::default(),
        };
        json!({ "readAt": status.read_at, "reading": status.reading, "error": status.error })
    }

    fn processes(&self, snapshot: &mut BTreeMap<u32, (String, Option<u64>)>, window_order: bool) -> Json {
        match self {
            Self::Host(host) => Json::Array(host.iter().flat_map(|host| {
                if window_order {
                    host.processes_in_window_order()
                } else {
                    host.processes().into_iter().map(|process| (process, vec![])).collect()
                }
            }).map(|(p, order)| {
                snapshot.entry(p.pid).or_insert_with(|| (p.name.clone(), p.started_at));
                let mut entry = json!({
                    "pid": p.pid, "name": p.name, "path": p.path,
                    "title": p.titles.first().map_or("", String::as_str), "titles": p.titles,
                    "description": p.description,
                });
                if p.name.eq_ignore_ascii_case("explorer.exe") {
                    entry["explorer"] = p.explorer.map_or(Json::Null, |explorer| json!({
                        "action": explorer.action, "folders": explorer.folders,
                    }));
                }
                if !order.is_empty() {
                    entry["windowOrder"] = json!(order);
                }
                entry
            }).collect()),
            Self::Example(e) => Json::Array(e.processes.iter().cloned().map(|mut entry| {
                if let Some(fields) = entry.as_object_mut() {
                    if fields.get("name").and_then(Json::as_str).is_some_and(|name| name.eq_ignore_ascii_case("explorer.exe")) {
                        fields.entry("explorer").or_insert(Json::Null);
                    }
                }
                entry
            }).collect()),
        }
    }

    /// (UTCのUNIX秒, 現地時間とUTCの差)
    fn now(&self) -> (i64, i64) {
        let system = || SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
        match self {
            Self::Host(Some(host)) => {
                let offset = host.utc_offset();
                (host.local_now() - offset, offset)
            }
            Self::Example(e) => (system(), e.utc_offset.unwrap_or(0)),
            Self::Host(None) => (system(), 0),
        }
    }

    fn local_today(&self) -> i64 {
        let now = match self {
            Self::Host(Some(host)) => host.local_now(),
            Self::Example(e) => return e.local_today.unwrap_or_else(|| {
                SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64
            }),
            _ => SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64,
        };
        now.div_euclid(DAY)
    }
}

pub(super) struct ServiceCall {
    pub(super) source: ServiceSource,
    deadline: Instant,
    cancel: Arc<AtomicBool>,
    redact_run_values: bool,
    redactions: RefCell<LogRedactions>,
    timed_out: RefCell<Option<(String, Option<(String, FileIssue)>)>>,
    file_errors: RefCell<Vec<(String, Persistent<Value<'static>>, FileIssue)>>,
    file_reads: RefCell<BTreeMap<String, u64>>,
    processes: RefCell<BTreeMap<u32, (String, Option<u64>)>>,
}

impl ServiceCall {
    pub fn new(source: ServiceSource, deadline: Instant, cancel: Arc<AtomicBool>, redact_run_values: bool) -> Rc<Self> {
        Rc::new(Self {
            source, deadline, cancel, redact_run_values, redactions: RefCell::default(),
            timed_out: RefCell::default(), file_errors: RefCell::default(), file_reads: RefCell::default(), processes: RefCell::default(),
        })
    }


    pub fn install<'js>(self: &Rc<Self>, object: &Object<'js>, meta: &ExtMeta, action: bool) -> rquickjs::Result<()> {
        self.bind_run(object, meta, action)?;
        self.bind_now(object)?;
        let uses = &meta.uses;
        let name = meta.name.clone();
        self.bind_reader(object, "data", None, move |call, ctx, _| {
            if let ServiceSource::Example(example) = &call.source {
                return ctx.json_parse(example.data.to_string());
            }
            let Some(root) = call.source.data_root() else { return Ok(Value::new_null(ctx)) };
            let bytes = crate::data::read(&root, &name)
                .map_err(|err| Exception::throw_message(&ctx, &format!("Could not read extension data: {err}")))?;
            ctx.json_parse(bytes)
        })?;
        if uses.iter().any(|name| name == "windows") {
            self.bind(object, uses, "windows", "windows", move |call, opts| {
                let requested = option(opts, "documents")?.filter(|value| value.as_bool() == Some(false)).is_none();
                let documents = action && requested;
                Ok(call.source.windows(documents))
            })?;
            object.set("maxArrangeWindows", crate::windows::MAX_ARRANGE_WINDOWS)?;
            self.bind(object, uses, "displays", "windows", |call, _| Ok(call.source.displays()))?;
            self.bind_reader(object, "workspaceBounds", None, |_, ctx, opts| {
                let result = crate::windows::workspace_bounds(&ctx, opts)?;
                ctx.json_parse(result.to_string())
            })?;
        }
        self.bind(object, uses, "clipboardHistory", "clipboard-history", |call, opts| {
            Ok(call.source.clipboard_history(clip_limit(opts)?))
        })?;
        self.bind(object, uses, "calendarEvents", "calendar", |call, opts| {
            Ok(call.source.calendar_events(calendar_range(&call.source, opts)?))
        })?;
        self.bind(object, uses, "calendarStatus", "calendar", |call, _| Ok(call.source.calendar_status()))?;
        let window_order = Mode::Kill.extension_name() == Some(meta.name.as_str());
        self.bind(object, uses, "processes", "processes", move |call, _| {
            Ok(call.source.processes(&mut call.processes.borrow_mut(), window_order))
        })
    }

    pub fn take_processes(&self) -> Option<ProcessSnapshot> {
        let snapshot = self.processes.take();
        (!snapshot.is_empty()).then(|| Arc::new(snapshot))
    }

    /// 時刻は許可なしで読める. 日付の範囲や経過時間の文を作るのに使う.
    fn bind_now<'js>(self: &Rc<Self>, object: &Object<'js>) -> rquickjs::Result<()> {
        let call = Rc::downgrade(self);
        object.set("now", Function::new(object.ctx().clone(), move |ctx: Ctx<'js>| -> rquickjs::Result<Value<'js>> {
            let call = call.upgrade().ok_or_else(|| Exception::throw_message(&ctx, "now is not available"))?;
            let (time, offset) = call.source.now();
            ctx.json_parse(json!({ "time": time, "utcOffset": offset }).to_string())
        })?)
    }

    fn bind_run<'js>(self: &Rc<Self>, object: &Object<'js>, meta: &ExtMeta, action: bool) -> rquickjs::Result<()> {
        let extension = meta.name.clone();
        let specs = meta.run.clone();
        let call = Rc::downgrade(self);
        object.set("run", Function::new(object.ctx().clone(),
            move |ctx: Ctx<'js>, name: String, Opt(values): Opt<Value<'js>>| -> rquickjs::Result<Object<'js>> {
                let fail = |message: &str| Exception::throw_message(&ctx, message);
                let spec = run_spec(&ctx, &specs, &name)?;
                if !action && !spec.typing {
                    return Err(fail(&format!("run {name:?} can't run while typing. Add typing: true to meta.run.{name}.")));
                }
                let call = call.upgrade().ok_or_else(|| fail("run is not available"))?;
                let command = match call.prepare(&ctx, &extension, spec, values.as_ref()) {
                    Ok(command) => command,
                    Err(error) => return Err(error),
                };
                let result = if call.cancel.load(Ordering::Acquire) {
                    Err(RunError::Cancelled)
                } else if Instant::now() >= call.deadline {
                    Err(RunError::TimedOut)
                } else {
                    call.source.run(&command, call.deadline, &call.cancel)
                };
                let result = result.map_err(|error| match error {
                    RunError::Cancelled => fail("cancelled"),
                    RunError::TimedOut => {
                        let message = format!("run {name:?} timed out");
                        *call.timed_out.borrow_mut() = Some((message.clone(), None));
                        fail(&message)
                    }
                    RunError::Failed(reason) => fail(&reason),
                })?;
                if call.redact_run_values {
                    let mut redactions = call.redactions.borrow_mut();
                    for output in [&result.stdout, &result.stderr] {
                        redactions.hide(output);
                        for line in output.lines() {
                            redactions.hide(line.trim());
                        }
                    }
                }
                let response = Object::new(ctx.clone())?;
                response.set("code", result.code)?;
                response.set("stdout", result.stdout)?;
                response.set("stderr", result.stderr)?;
                Ok(response)
            })?)
    }

    fn prepare(
        &self, ctx: &Ctx<'_>, extension: &str, spec: &RunSpec, values: Option<&Value<'_>>,
    ) -> rquickjs::Result<RunCommand> {
        // getterがctx.runを呼べるので, JSの値を読む間はRefCellを借りない.
        let mut redactions = LogRedactions::default();
        let result = prepare_command(ctx, extension, spec, values, &mut redactions);
        if self.redact_run_values {
            self.redactions.borrow_mut().extend(redactions);
        }
        result
    }

    pub fn prepare_start(&self, meta: &ExtMeta, start: &Value<'_>) -> rquickjs::Result<RunCommand> {
        let ctx = start.ctx();
        let object = start.as_object().filter(|_| !start.is_array() && !start.is_function() && !start.is_promise())
            .ok_or_else(|| Exception::throw_message(ctx, "start must be an object with run and values"))?;
        let name: String = object.get("run")?;
        let spec = run_spec(ctx, &meta.run, &name)?;
        let values: Value = object.get("values")?;
        self.prepare(ctx, &meta.name, spec, Some(&values))
    }

    pub fn take_redactions(&self) -> LogRedactions {
        std::mem::take(&mut *self.redactions.borrow_mut())
    }

    pub fn take_timeout(&self) -> Option<(String, Option<(String, FileIssue)>)> {
        self.timed_out.borrow_mut().take()
    }

    pub fn file_error<'js>(&self, ctx: &Ctx<'js>, name: &str, reason: &str) -> rquickjs::Error {
        let message = format!("readText: {reason}");
        let issue = FileIssue::from_read_error(reason);
        if Instant::now() >= self.deadline {
            *self.timed_out.borrow_mut() = Some((message.clone(), issue.clone().map(|issue| (name.into(), issue))));
        }
        let exception = match Exception::from_message(ctx.clone(), &message) {
            Ok(exception) => exception,
            Err(error) => return error,
        };
        if let Some(issue) = issue {
            let value = Persistent::save(ctx, exception.as_value().clone());
            self.file_errors.borrow_mut().push((name.into(), value, issue));
        }
        exception.throw()
    }

    pub fn file_issue(&self, thrown: &Value<'_>) -> Option<(String, FileIssue)> {
        self.file_errors.borrow().iter().rev().find_map(|(name, value, issue)| {
            let value = value.clone().restore(thrown.ctx()).ok()?;
            (value == *thrown).then(|| (name.clone(), issue.clone()))
        })
    }

    pub fn record_file_read(&self, name: &str) {
        let at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        self.file_reads.borrow_mut().insert(name.into(), at);
    }

    pub fn take_file_reads(&self) -> BTreeMap<String, u64> {
        std::mem::take(&mut *self.file_reads.borrow_mut())
    }

    pub fn file_remaining(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }

    pub fn file_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }

    fn bind<'js>(
        self: &Rc<Self>, object: &Object<'js>, uses: &[String], name: &'static str, permission: &'static str,
        read: impl Fn(&ServiceCall, Option<&Value<'js>>) -> rquickjs::Result<Json> + 'js,
    ) -> rquickjs::Result<()> {
        let denied = (!uses.iter().any(|service| service == permission)).then_some(permission);
        self.bind_reader(object, name, denied, move |call, ctx, opts| {
            ctx.json_parse(read(call, opts)?.to_string())
        })
    }

    fn bind_reader<'js>(
        self: &Rc<Self>, object: &Object<'js>, name: &'static str, denied: Option<&'static str>,
        read: impl Fn(&ServiceCall, Ctx<'js>, Option<&Value<'js>>) -> rquickjs::Result<Value<'js>> + 'js,
    ) -> rquickjs::Result<()> {
        // 拡張がctxを保存しても, 呼び出しが終わったらそのctxからは読めない.
        let call = Rc::downgrade(self);
        object.set(name, Function::new(object.ctx().clone(), move |ctx: Ctx<'js>, Opt(opts): Opt<Value<'js>>| {
            if let Some(permission) = denied {
                return Err(Exception::throw_message(&ctx, &format!("Add \"{permission}\" to meta.uses.")));
            }
            let call = call.upgrade().filter(|call| {
                !call.cancel.load(Ordering::Acquire) && Instant::now() < call.deadline
            }).ok_or_else(|| Exception::throw_message(&ctx, &format!("{name} is not available")))?;
            read(&call, ctx, opts.as_ref())
        })?)
    }
}

fn run_spec<'a>(ctx: &Ctx<'_>, specs: &'a [RunSpec], name: &str) -> rquickjs::Result<&'a RunSpec> {
    specs.iter().find(|spec| spec.name == name)
        .ok_or_else(|| Exception::throw_message(ctx, &format!("Add {name:?} to meta.run.")))
}

fn option<'js>(opts: Option<&Value<'js>>, name: &str) -> rquickjs::Result<Option<Value<'js>>> {
    let Some(opts) = opts.filter(|value| !value.is_undefined()) else { return Ok(None) };
    let object = opts.as_object().filter(|_| !opts.is_array() && !opts.is_function())
        .ok_or_else(|| Exception::throw_message(opts.ctx(), "Service options must be an object"))?;
    let value: Value = object.get(name)?;
    Ok((!value.is_undefined()).then_some(value))
}

fn clip_limit(opts: Option<&Value<'_>>) -> rquickjs::Result<usize> {
    let Some(value) = option(opts, "limit")? else { return Ok(20) };
    let limit = value.as_number().filter(|n| *n >= 0.0 && n.fract() == 0.0)
        .ok_or_else(|| Exception::throw_message(value.ctx(), "clipboardHistory: limit must be a nonnegative integer"))?;
    Ok(limit.min(200.0) as usize)
}

fn calendar_range(source: &ServiceSource, opts: Option<&Value<'_>>) -> rquickjs::Result<CalendarRange> {
    let from = date_option(opts, "from")?.unwrap_or_else(|| source.local_today());
    let to = date_option(opts, "to")?.unwrap_or(from + 6);
    if let Some(opts) = opts {
        if to < from {
            return Err(Exception::throw_message(opts.ctx(), "calendarEvents: to must be on or after from"));
        }
        if to - from >= 31 {
            return Err(Exception::throw_message(opts.ctx(), "calendarEvents: the range must be 31 days or less"));
        }
    }
    Ok(CalendarRange { from: from * DAY, until: (to + 1) * DAY })
}

fn date_option(opts: Option<&Value<'_>>, name: &str) -> rquickjs::Result<Option<i64>> {
    let Some(value) = option(opts, name)? else { return Ok(None) };
    let day = value.as_string().and_then(|s| s.to_string().ok()).and_then(|s| date_days(&s));
    day.map(Some).ok_or_else(|| Exception::throw_message(value.ctx(), &format!("calendarEvents: {name} must be a date in YYYY-MM-DD format")))
}

fn date_days(date: &str) -> Option<i64> {
    let (year, rest) = date.split_once('-')?;
    let (month, day) = rest.split_once('-')?;
    for (part, len) in [(year, 4), (month, 2), (day, 2)] {
        if part.len() != len || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    let year: i64 = year.parse().ok().filter(|&y| y > 0)?;
    let month: usize = month.parse().ok()?;
    let day: i64 = day.parse().ok()?;
    let leap = i64::from(year % 4 == 0 && (year % 100 != 0 || year % 400 == 0));
    let months = [31, 28 + leap, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let index = month.checked_sub(1)?;
    if !(1..=*months.get(index)?).contains(&day) {
        return None;
    }
    let previous = year - 1;
    // 0001-01-01から1970-01-01までの日数を引く.
    Some(previous * 365 + previous / 4 - previous / 100 + previous / 400
        + months[..index].iter().sum::<i64>() + day - 1 - 719_162)
}
