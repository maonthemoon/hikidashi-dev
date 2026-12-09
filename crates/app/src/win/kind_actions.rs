//! 行の操作の確認と実行, 実行結果の通知.

use super::{actions, argrows, ext_run, i18n, lists, scripts, set_cue, storage, system, App, Menu, HWND, LPARAM, WPARAM};
use hikidashi_core::argflow::{self, Advance, ArgFlow, ChoiceInput, SplitArgument};
use hikidashi_core::argrows::{Selection, Selections};
use hikidashi_core::argmemo::{ArgMemo, ArgumentValue};
use hikidashi_core::config;
use hikidashi_core::kind_actions::{self, KindActionType};
use hikidashi_core::router::{self, Row};
use hikidashi_core::scripts::{self as cscripts, ActionArgument, ArgumentKind, ArgumentPlace, RunOutcome, Script, ScriptMode, ScriptWait};
use hikidashi_core::trust::Confirmation as TrustDecision;
use hikidashi_ext::{RunCommand, RunError};
use std::collections::VecDeque;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, PostMessageW, SetTimer};

pub const WM_APP_ACTION: u32 = 0x8000 + 44;
pub const TIMER_ACTION_HIDE: usize = 6;
pub const TIMER_ACTION_ARGUMENT: usize = 7;
const STARTED_MS: u32 = 800;
const REQUIRED_MS: u32 = 1000;
const ARG_MEMO_FILE: &str = "argmemo.tsv";

pub struct Confirmation {
    pub path: String,
    pub preview: Vec<String>,
    pub row: Row,
    bytes: Vec<u8>,
    origin: ConfirmOrigin,
}

enum ConfirmOrigin {
    Action { menu: Menu, value: String },
    Keyword(KeywordIntent),
}

enum KeywordIntent {
    Run(scripts::RunInput),
    Arguments,
    Inline { prompt: Box<InlinePrompt>, candidates: Option<Box<argrows::View>> },
    List(String),
}

impl Confirmation {
    pub fn is_keyword(&self) -> bool {
        matches!(self.origin, ConfirmOrigin::Keyword(_))
    }
}

pub struct ArgumentPrompt {
    pub chip_title: String,
    pub progress: String,
    pub flow: ArgFlow,
    pub required_until: Option<Instant>,
    script: Script,
    origin: PromptOrigin,
    search_text: String,
    ring_query: bool,
    memo: ArgMemo,
    choices: ChoiceInput,
    selections: Selections,
}

enum PromptOrigin {
    Row { bytes: Vec<u8>, menu: Menu, value: String },
    Keyword,
}

pub struct InlinePrompt {
    script: usize,
    text: String,
    offset: usize,
    fields: Vec<SplitArgument>,
    memo: ArgMemo,
    choices: ChoiceInput,
    selections: Selections,
}

impl InlinePrompt {
    fn current(&self) -> usize {
        self.fields.len() - 1
    }

    fn read_fields(&mut self, text: String, script: &Script) {
        self.fields = argflow::split_arguments(&text[self.offset..], &script.arguments);
        self.text = text;
    }
}

impl ArgumentPrompt {
    pub fn row(&self) -> Option<(&Row, usize)> {
        match &self.origin {
            PromptOrigin::Row { menu, .. } => Some((&menu.row, menu.row_index)),
            PromptOrigin::Keyword => None,
        }
    }

    pub fn previous(&self) -> Option<&str> {
        let (position, _) = self.flow.position();
        let (argument, _) = self.flow.current();
        if argrows::uses_rows(argument) || matches!(&argument.kind, ArgumentKind::Text { choices, .. } if !choices.is_empty()) {
            return None;
        }
        self.memo.get(&self.script.path, position - 1, &argument.name)
            .first().map(String::as_str).filter(|value| !value.is_empty())
    }
}

fn display_name(argument: &ActionArgument) -> &str {
    if argument.name.is_empty() { "Argument" } else { &argument.name }
}

fn heading(argument: &ActionArgument, position: Option<(usize, usize)>) -> String {
    let mut name = display_name(argument).to_owned();
    if let Some((n, total)) = position {
        name.push_str(&format!(" {n}/{total}"));
    }
    if argument.optional {
        name.push_str(" (optional)");
    }
    if let ArgumentKind::Row { place: Some(place), .. } = &argument.kind {
        let path = match place {
            ArgumentPlace::Windows(path) | ArgumentPlace::Wsl(path) => path,
        };
        let trimmed = path.trim_end_matches(['/', '\\']);
        let last = trimmed.rsplit(['/', '\\']).next().filter(|part| !part.is_empty()).unwrap_or(path);
        name.push_str(&format!(" · in {last}"));
    }
    name
}

fn log_argument(script: &Script, argument: &ActionArgument, index: usize, total: usize, choices: &ChoiceInput) {
    let kind = match &argument.kind {
        ArgumentKind::Text { list: Some(_), .. } => "list",
        ArgumentKind::Text { choices, .. } if !choices.is_empty() => "choices",
        ArgumentKind::Text { .. } => "text",
        ArgumentKind::Row { kind, .. } => kind.as_str(),
    };
    let count = if kind == "choices" { format!(" candidates={}", choices.len()) } else { String::new() };
    storage::log(&format!("args: \"{}\" {} {}/{total} type={kind}{count}", script.title, display_name(argument), index + 1));
}

struct Notification {
    title: String,
    text: String,
    target: Option<NoticeTarget>,
}

pub(super) enum NoticeTarget {
    Path(PathBuf),
    AiOffer(u32),
}

enum Completion {
    Output(u64, RunOutcome),
    Notify(Notification),
}

#[derive(Default)]
pub struct State {
    pub confirmation: Option<Confirmation>,
    pub arguments: Option<ArgumentPrompt>,
    pub inline: Option<InlinePrompt>,
    pub(super) candidates: Option<argrows::View>,
    pub(super) scans: argrows::Scans,
    pub hide_at: Option<Instant>,
    finished: Arc<Mutex<VecDeque<Completion>>>,
    notifications: VecDeque<Notification>,
    active: Option<Notification>,
}

impl App {
    pub fn run_kind_action(&mut self, menu: Menu, action: &KindActionType) {
        let Some(kind) = menu.row.kind else { return };
        let Some(value) = router::row_value(&menu.row, self) else {
            self.fail("The selected row has no value.".into());
            return;
        };
        let result = match action {
            KindActionType::Url(template) => config::fill_action_url(kind, template, &value)
                .and_then(|url| actions::open_url(&url, &self.config)),
            KindActionType::Builtin(kind_actions::WSL_HERE) => actions::open_wsl_here(&value),
            KindActionType::Builtin(_) => return,
            KindActionType::Script(index) => {
                let Some(script) = self.scripts.get(*index) else { return };
                self.check_action(menu, value, script.path.clone(), None);
                return;
            }
        };
        match result {
            Ok(()) => self.finish_row(&menu.row),
            Err(err) => self.fail(err),
        }
    }

    pub fn confirm_action(&mut self) {
        let Some(Confirmation { path, bytes, origin, .. }) = self.kind_actions.confirmation.take() else { return };
        match origin {
            ConfirmOrigin::Action { menu, value } => self.check_action(menu, value, path, Some(bytes)),
            ConfirmOrigin::Keyword(intent) => {
                if let Some(rows) = self.check_keyword(&path, intent, Some(&bytes)) {
                    let text = self.edit_text();
                    self.log_search_results(&text, self.mode, super::SearchFiles::NotSearched, &rows);
                    self.set_rows(rows, vec![]);
                }
            }
        }
    }

    pub fn cancel_script_confirmation(&mut self) {
        if let Some(Confirmation { path, origin: ConfirmOrigin::Keyword(KeywordIntent::List(_)), .. }) =
            self.kind_actions.confirmation.take()
        {
            // キーワードの後ろの空白を消し, 確認を閉じた直後に一覧を開き直さない.
            let keyword = self.scripts.iter().find(|s| s.path == path).and_then(|s| s.keyword.clone()).unwrap_or_default();
            self.set_edit_text(&keyword);
        }
        self.refresh();
    }

    fn check_action(&mut self, menu: Menu, value: String, path: String, confirmed: Option<Vec<u8>>) {
        let result = (|| {
            let bytes = std::fs::read(&path).map_err(|e| format!("Could not read {path}: {e}"))?;
            let mut script = scripts::read_action(&path, &bytes)?;
            match scripts::check_trust(&path, &bytes, confirmed.as_deref())? {
                decision @ (TrustDecision::FirstRun | TrustDecision::Changed) => {
                    storage::log(&format!("action: confirm first run \"{}\"", script.title));
                    self.preview_script(script, bytes, ConfirmOrigin::Action { menu, value }, decision == TrustDecision::Changed);
                    return Ok(());
                }
                TrustDecision::Approved | TrustDecision::Trusted => {}
            }
            if let Some(flow) = ArgFlow::new(std::mem::take(&mut script.arguments)) {
                self.begin_arguments(script, PromptOrigin::Row { bytes, menu, value }, flow, load_argmemo(), Selections::default());
                Ok(())
            } else {
                self.start_kind_script(script, menu, value, &[])
            }
        })();
        if let Err(err) = result {
            if confirmed.is_some() {
                self.refresh();
            }
            self.fail(err);
        }
    }

    fn preview_script(&mut self, script: Script, bytes: Vec<u8>, origin: ConfirmOrigin, changed: bool) {
        let sub = if changed {
            "The script changed. Press Enter again to run it."
        } else {
            "Press Enter again to run it. This is the first time it runs."
        };
        let mut row = cscripts::running_row(&script.title);
        row.name = script.title;
        row.sub = sub.into();
        row.tag = "script".into();
        self.kind_actions.confirmation = Some(Confirmation {
            path: script.path, preview: scripts::preview(&bytes), row, bytes, origin,
        });
        self.pause_search_for_action();
        self.layout();
    }

    fn check_keyword(&mut self, path: &str, intent: KeywordIntent, confirmed: Option<&[u8]>) -> Option<Vec<Row>> {
        let mode = if matches!(intent, KeywordIntent::List(_)) { ScriptMode::List } else { ScriptMode::Run };
        let result = (|| {
            let (script, bytes) = scripts::read_keyword(path, mode)?;
            match scripts::check_trust(path, &bytes, confirmed)? {
                decision @ (TrustDecision::FirstRun | TrustDecision::Changed) => {
                    storage::log(&format!("scripts: confirm first run \"{}\"", script.title));
                    self.preview_script(script, bytes, ConfirmOrigin::Keyword(intent), decision == TrustDecision::Changed);
                    return Ok(None);
                }
                TrustDecision::Approved => {
                    storage::log(&format!("scripts: trusted \"{}\"", script.title));
                    if mode == ScriptMode::List {
                        self.lists.invalidate_script(path);
                    }
                }
                TrustDecision::Trusted => {}
            }
            match intent {
                KeywordIntent::Run(input) => self.launch_script(script, input),
                KeywordIntent::Arguments => {
                    if let Some(flow) = ArgFlow::new(script.arguments.clone()) {
                        self.begin_arguments(script, PromptOrigin::Keyword, flow, load_argmemo(), Selections::default());
                    } else {
                        self.launch_script(script, scripts::RunInput::Text(String::new()));
                    }
                }
                KeywordIntent::Inline { prompt, candidates } => {
                    let index = prompt.script;
                    if self.scripts[index].keyword == script.keyword && self.scripts[index].arguments == script.arguments {
                        self.kind_actions.inline = Some(*prompt);
                        self.kind_actions.candidates = candidates.map(|view| *view);
                        self.advance_inline_argument();
                    } else {
                        self.check_scripts();
                        self.refresh();
                    }
                }
                KeywordIntent::List(query) => return Ok(Some(self.open_list(lists::Target::Script(script), query))),
            }
            Ok::<_, String>(None)
        })();
        match result {
            Ok(rows) => rows,
            Err(error) => {
                if mode == ScriptMode::List {
                    return Some(vec![cscripts::error_row(&error)]);
                }
                self.fail(error);
                None
            }
        }
    }

    pub fn load_keyword_list(&mut self, path: &str, query: String) -> Vec<Row> {
        self.check_keyword(path, KeywordIntent::List(query), None).unwrap_or_default()
    }

    pub fn start_script(&mut self, index: usize, input: scripts::RunInput) {
        let Some(script) = self.scripts.get(index).cloned() else { return };
        if script.keyword.is_some() {
            self.check_keyword(&script.path, KeywordIntent::Run(input), None);
        } else {
            self.launch_script(script, input);
        }
    }

    // 入力や確認を表示している間も, 戻ったときの検索結果は残しておく.
    fn pause_search_for_action(&mut self) {
        self.cancel_search_preload();
        self.gen += 1;
        self.pending = None;
        self.searcher.cancel();
        self.press_row = None;
        self.confirm = None;
        self.message = None;
    }

    pub fn entering_action(&self) -> bool {
        self.kind_actions.confirmation.is_some() || self.kind_actions.arguments.is_some() || self.kind_actions.inline.is_some()
    }

    fn choices_for(&self, argument: &ActionArgument, memo: &ArgMemo, path: &str, index: usize, text: &str) -> ChoiceInput {
        match &argument.kind {
            ArgumentKind::Text { choices, list: None } if !choices.is_empty() => {
                ChoiceInput::new(text, memo.get(path, index, &argument.name), choices, self.dicts())
            }
            _ => ChoiceInput::default(),
        }
    }

    fn begin_arguments(&mut self, script: Script, origin: PromptOrigin, flow: ArgFlow, memo: ArgMemo, selections: Selections) {
        self.pause_search_for_action();
        self.remove_mode_ring();
        self.set_chip_hover(false);
        self.kind_actions.arguments = Some(ArgumentPrompt {
            chip_title: format!("{} ›", script.title),
            progress: String::new(),
            flow,
            required_until: None,
            script,
            origin,
            search_text: self.edit_text(),
            ring_query: self.ring_query,
            memo,
            choices: ChoiceInput::default(),
            selections,
        });
        self.show_action_argument();
        self.focus_input();
    }

    fn show_action_argument(&mut self) {
        let Some(prompt) = self.kind_actions.arguments.as_mut() else { return };
        let (n, total) = prompt.flow.position();
        prompt.progress = format!("{n}/{total}");
        let (argument, draft) = prompt.flow.current();
        let name = heading(argument, None);
        let cue = prompt.previous().map_or_else(|| name.clone(), |value| format!("{value} · {name}"));
        let draft = draft.to_string();
        storage::log(&format!("action: ask \"{}\" {n}/{total}", prompt.script.title));
        self.clear_required_argument();
        set_cue(self.edit, cue);
        self.set_edit_text(&draft);
        self.update_prompt_choices(&draft, true);
    }

    pub fn update_prompt_choices(&mut self, text: &str, log: bool) {
        let Some(prompt) = self.kind_actions.arguments.as_ref() else { return };
        let (n, total) = prompt.flow.position();
        let argument = prompt.flow.current().0;
        let choices = self.choices_for(argument, &prompt.memo, &prompt.script.path, n - 1, text);
        if log {
            log_argument(&prompt.script, argument, n - 1, total, &choices);
        }
        let prompt = self.kind_actions.arguments.as_mut().unwrap();
        prompt.choices = choices;
        prompt.selections.edit(n - 1, text);
        self.refresh_argument_rows(None);
        self.layout();
        self.redraw_action_hint();
    }

    pub(super) fn refresh_argument_rows(&mut self, preserved: Option<Selection>) {
        let (argument, text, recent, restored) = if let Some(prompt) = &self.kind_actions.arguments {
            let n = prompt.flow.position().0 - 1;
            let argument = prompt.flow.current().0;
            let text = self.edit_text();
            (argument, text.clone(), prompt.memo.get(&prompt.script.path, n, &argument.name),
                prompt.selections.get(n, &text))
        } else if let Some(inline) = &self.kind_actions.inline {
            let n = inline.current();
            let script = &self.scripts[inline.script];
            let argument = &script.arguments[n];
            let text = &inline.fields[n].value;
            (argument, text.clone(), inline.memo.get(&script.path, n, &argument.name), inline.selections.get(n, text))
        } else {
            return;
        };
        let restored = preserved.or_else(|| restored.cloned());
        let argument = argument.clone();
        let recent = recent.to_vec();
        self.build_argument_rows(&argument, &text, &recent, restored);
    }

    pub fn submit_action_argument(&mut self) {
        self.wait_argument_files();
        let text = self.edit_text();
        let selected = self.kind_actions.candidates.as_ref().map(argrows::View::selection);
        let ghost = self.argument_ghost().filter(|_| !text.is_empty()).map(|(value, _)| value.to_string());
        let value = selected.as_ref().map(|choice| choice.value.clone()).or_else(|| ghost.clone()).unwrap_or_else(|| text.clone());
        let Some(prompt) = self.kind_actions.arguments.as_mut() else { return };
        let index = prompt.flow.position().0 - 1;
        prompt.selections.keep(index, &text, selected);
        match prompt.flow.submit_value(ghost.unwrap_or(text), value) {
            Advance::Required => {
                if unsafe { SetTimer(Some(self.hwnd), TIMER_ACTION_ARGUMENT, REQUIRED_MS, None) } != 0 {
                    prompt.required_until = Some(Instant::now() + Duration::from_millis(REQUIRED_MS.into()));
                    self.redraw_action_hint();
                }
            }
            Advance::Next => self.show_action_argument(),
            Advance::Run(args) => self.run_action_arguments(&args),
        }
    }

    pub fn back_action_argument(&mut self) {
        let text = self.edit_text();
        let selected = self.kind_actions.candidates.as_ref().map(argrows::View::selection);
        if self.kind_actions.arguments.as_mut().is_some_and(|prompt| {
            let index = prompt.flow.position().0 - 1;
            prompt.selections.keep(index, &text, selected);
            prompt.flow.back(text)
        }) {
            self.show_action_argument();
        } else if let Some(prompt) = self.take_action_arguments() {
            match prompt.origin {
                PromptOrigin::Row { menu, .. } => {
                    self.menu = Some(menu);
                    self.layout();
                }
                PromptOrigin::Keyword => self.refresh(),
            }
        }
    }

    pub fn use_previous_argument(&mut self) -> bool {
        if !self.edit_text().is_empty() {
            return false;
        }
        let Some(value) = self.kind_actions.arguments.as_ref().and_then(ArgumentPrompt::previous).map(str::to_owned) else {
            return false;
        };
        self.set_edit_text(&value);
        self.redraw_action_hint();
        true
    }

    pub fn update_inline_arguments(&mut self, text: &str) -> bool {
        if self.mode != router::Mode::All {
            return false;
        }
        let head = text.trim_start();
        let target = self.scripts.iter().enumerate().find_map(|(index, script)| {
            let keyword = script.keyword.as_deref().filter(|_| is_keyword_with_arguments(script))?;
            let prefix = head.get(..keyword.len())?;
            let space = head.get(keyword.len()..)?.chars().next()?;
            (prefix.eq_ignore_ascii_case(keyword) && space.is_whitespace())
                .then_some((index, text.len() - head.len() + keyword.len() + space.len_utf8()))
        });
        let Some((index, offset)) = target else { return false };
        let Some(script) = self.scripts.get(index) else { return false };
        let fields = argflow::split_arguments(&text[offset..], &script.arguments);
        let current = fields.len() - 1;
        let continuing = self.kind_actions.inline.as_ref().is_some_and(|inline| inline.script == index);
        if continuing && self.kind_actions.inline.as_ref().is_some_and(|inline| {
            let last = inline.current();
            last < current && fields[last].value == inline.fields[last].value
        }) {
            self.wait_argument_files();
        }
        let mut inline = self.kind_actions.inline.take().filter(|_| continuing).unwrap_or_else(|| InlinePrompt {
            script: index, text: String::new(), offset, fields: Vec::new(),
            memo: load_argmemo(), choices: ChoiceInput::default(), selections: Selections::default(),
        });
        let before = inline.fields.len();
        let changed = before != fields.len() || inline.fields[current].value != fields[current].value;
        if continuing && before != fields.len() {
            let previous = inline.current();
            let selected = self.kind_actions.candidates.as_ref().map(argrows::View::selection);
            inline.selections.keep(previous, &inline.fields[previous].value, selected);
        }
        inline.selections.truncate(fields.len());
        let mut searched_earlier = false;
        let retained = self.kind_actions.candidates.as_ref().filter(|_| !changed)
            .and_then(|view| view.restored.clone());
        for (i, field) in fields.iter().enumerate() {
            inline.selections.edit(i, &field.value);
            let script = &self.scripts[index];
            let argument = &script.arguments[i];
            if i < current && !field.value.is_empty() && argrows::uses_rows(argument)
                && inline.selections.get(i, &field.value).is_none()
            {
                // 貼り付けや途中の書き換えで, 表示する前に次へ進んだ欄も照合する.
                let argument = argument.clone();
                self.build_argument_rows(&argument, &field.value, &[], None);
                self.wait_argument_files();
                let selected = self.kind_actions.candidates.take().map(|view| view.selection());
                inline.selections.keep(i, &field.value, selected);
                searched_earlier = true;
            }
        }
        inline.offset = offset;
        inline.fields = fields;
        let text_changed = inline.text != text;
        inline.text = text.to_owned();
        if text_changed {
            let script = &self.scripts[index];
            let argument = &script.arguments[current];
            inline.choices = self.choices_for(argument, &inline.memo, &script.path, current, &inline.fields[current].value);
            if before != inline.fields.len() {
                log_argument(script, argument, current, script.arguments.len(), &inline.choices);
            }
        }
        self.kind_actions.inline = Some(inline);
        if changed || searched_earlier {
            self.refresh_argument_rows(retained);
        }
        true
    }

    pub fn ask_keyword_arguments(&mut self, index: usize) -> bool {
        let Some(script) = self.scripts.get(index).filter(|script| is_keyword_with_arguments(script)) else { return false };
        let path = script.path.clone();
        self.check_keyword(&path, KeywordIntent::Arguments, None);
        true
    }

    pub fn submit_inline_argument(&mut self) {
        self.wait_argument_files();
        let Some(prompt) = self.kind_actions.inline.take() else { return };
        let path = self.scripts[prompt.script].path.clone();
        let candidates = self.kind_actions.candidates.take().map(Box::new);
        self.check_keyword(&path, KeywordIntent::Inline { prompt: Box::new(prompt), candidates }, None);
    }

    fn advance_inline_argument(&mut self) {
        let Some(inline) = &self.kind_actions.inline else { return };
        let current = inline.current();
        let script = &self.scripts[inline.script];
        let has_next = current + 1 < script.arguments.len();
        let ghost = self.argument_ghost().map(|(value, _)| value);
        let tail = argflow::enter_argument(&inline.text[inline.offset..], &inline.fields[current], ghost, has_next);
        if has_next || ghost.is_some() {
            let text = format!("{}{tail}", &inline.text[..inline.offset]);
            self.set_edit_text(&text);
        }
        if has_next {
            self.refresh();
            return;
        }
        let mut inline = self.kind_actions.inline.take().unwrap();
        let script = &self.scripts[inline.script];
        let selected = self.kind_actions.candidates.take().as_ref().map(argrows::View::selection);
        inline.selections.keep(current, &inline.fields[current].value, selected);
        let mut fields = argflow::split_arguments(&tail, &script.arguments);
        let resolved = |index, field: &SplitArgument| {
            inline.selections.get(index, &field.value).map_or_else(|| field.value.clone(), |choice| choice.value.clone())
        };
        let values: Vec<_> = fields.iter().enumerate().map(|(index, field)| resolved(index, field)).collect();
        if script.arguments.iter().zip(&values).any(|(argument, value)| !argument.optional && value.is_empty()) {
            let script = script.clone();
            let drafts = fields.into_iter().map(|field| field.value).zip(values);
            let flow = ArgFlow::resume(script.arguments.clone(), drafts).unwrap();
            self.begin_arguments(script, PromptOrigin::Keyword, flow, inline.memo, inline.selections);
        } else if script.arguments.iter().any(argrows::uses_rows) {
            // 末尾の区切りだけでできた空欄は, 選んだ値があるときだけ渡す.
            let picked: Vec<_> = fields.iter().enumerate().filter_map(|(index, field)| {
                inline.selections.get(index, &field.value).filter(|choice| choice.picked).map(|_| index)
            }).collect();
            if !picked.contains(&current) {
                argflow::trim_trailing_empty_fields(&mut fields);
            }
            self.learn_argument_selections(fields.iter().enumerate().filter_map(|(index, field)| {
                Some((field.value.as_str(), inline.selections.get(index, &field.value)?.learn_key.as_deref()?))
            }));
            self.start_script(inline.script, scripts::RunInput::Values { values: values[..fields.len()].to_vec(), picked });
        } else {
            self.start_script(inline.script, scripts::RunInput::Text(tail.trim_start().to_owned()));
        }
    }

    pub fn back_inline_argument(&mut self) {
        let Some(inline) = &self.kind_actions.inline else { return };
        let end = inline.offset + inline.fields[inline.current()].range.start;
        let text = inline.text[..end].trim_end().to_owned();
        self.set_edit_text(&text);
        self.refresh();
    }

    fn argument_choices(&self) -> Option<&ChoiceInput> {
        self.kind_actions.arguments.as_ref().map(|prompt| &prompt.choices)
            .or_else(|| self.kind_actions.inline.as_ref().map(|prompt| &prompt.choices))
    }

    pub fn argument_ghost(&self) -> Option<(&str, &str)> {
        let ghost = self.argument_choices()?.ghost()?;
        (!super::EDIT_IME.get() && self.caret_at_end()).then_some(ghost)
    }

    pub fn dismiss_argument_ghost(&mut self) -> bool {
        if self.argument_ghost().is_none() {
            return false;
        }
        if let Some(prompt) = &mut self.kind_actions.arguments {
            prompt.choices.dismiss();
        } else if let Some(prompt) = &mut self.kind_actions.inline {
            prompt.choices.dismiss();
        }
        self.redraw_action_hint();
        true
    }

    pub fn tab_argument(&mut self, backwards: bool) {
        if !self.caret_at_end() {
            return;
        }
        if let Some(prompt) = &mut self.kind_actions.arguments {
            if let Some(value) = prompt.choices.tab(backwards).map(str::to_owned) {
                self.set_edit_text(&value);
                self.redraw_action_hint();
            } else if !backwards {
                self.use_previous_argument();
            }
        } else if let Some(inline) = &mut self.kind_actions.inline {
            let script = &self.scripts[inline.script];
            let current = inline.current();
            if let Some(value) = inline.choices.tab(backwards) {
                let field = &inline.fields[current];
                let range = inline.offset + field.range.start..inline.offset + field.range.end;
                let text = argflow::complete_argument(&inline.text, range, value, current + 1 < script.arguments.len());
                inline.read_fields(text.clone(), script);
                self.set_edit_text(&text);
                self.redraw_action_hint();
            }
        }
    }

    pub fn inline_argument_heading(&self) -> Option<String> {
        let inline = self.kind_actions.inline.as_ref()?;
        let arguments = &self.scripts[inline.script].arguments;
        Some(heading(&arguments[inline.current()], Some((inline.current() + 1, arguments.len()))))
    }

    pub(super) fn inline_argument_kind(&self) -> Option<&ArgumentKind> {
        let inline = self.kind_actions.inline.as_ref()?;
        Some(&self.scripts[inline.script].arguments[inline.current()].kind)
    }

    pub fn inline_argument_next(&self) -> Option<bool> {
        let inline = self.kind_actions.inline.as_ref()?;
        Some(inline.fields.len() < self.scripts[inline.script].arguments.len())
    }

    pub fn argument_overlay(&self) -> Option<(String, Option<&'static str>)> {
        if let Some((_, suffix)) = self.argument_ghost() {
            let empty = self.kind_actions.inline.as_ref().map_or_else(|| self.edit_text().is_empty(), |inline| {
                inline.fields[inline.current()].value.is_empty()
            });
            return Some((suffix.to_owned(), Some(if empty { "recent · Tab" } else { "Tab" })));
        }
        let inline = self.kind_actions.inline.as_ref()?;
        (inline.fields[inline.current()].range.is_empty() && self.caret_at_end())
            .then(|| (display_name(&self.scripts[inline.script].arguments[inline.current()]).to_owned(), None))
    }

    pub fn argument_command(&self) -> Option<(&str, Vec<(String, bool)>)> {
        let ghost = self.argument_ghost().map(|(value, _)| value);
        let (script, values): (&Script, Vec<_>) = if let Some(prompt) = &self.kind_actions.arguments {
            let text = self.edit_text();
            let current = prompt.flow.position().0 - 1;
            let mut values = Vec::new();
            if let PromptOrigin::Row { value, .. } = &prompt.origin {
                values.push(command_value(value));
            }
            values.extend(prompt.flow.fields().enumerate().map(|(index, (argument, draft))| {
                let value = if index == current {
                    self.kind_actions.candidates.as_ref().map(argrows::View::selection).map(|choice| choice.value)
                        .unwrap_or_else(|| ghost.unwrap_or(&text).to_owned())
                } else {
                    prompt.selections.get(index, draft).map_or(draft, |choice| &choice.value).to_owned()
                };
                command_field(argument, &value)
            }));
            (&prompt.script, values)
        } else if let Some(inline) = &self.kind_actions.inline {
            let script = &self.scripts[inline.script];
            let values = script.arguments.iter().enumerate().map(|(index, argument)| {
                let typed = inline.fields.get(index).map_or("", |field| field.value.as_str());
                let value = if index == inline.current() {
                    self.kind_actions.candidates.as_ref().map(argrows::View::selection).map(|choice| choice.value)
                        .unwrap_or_else(|| ghost.unwrap_or(typed).to_owned())
                } else {
                    inline.selections.get(index, typed).map_or(typed, |choice| &choice.value).to_owned()
                };
                command_field(argument, &value)
            }).collect();
            (script, values)
        } else {
            return None;
        };
        Some((Path::new(&script.path).file_name().and_then(|name| name.to_str()).unwrap_or(&script.path), values))
    }

    pub fn redraw_action_hint(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.edit), None, true);
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    pub fn on_action_argument_timer(&mut self) {
        if self.kind_actions.arguments.as_ref().and_then(|prompt| prompt.required_until).is_some_and(|at| Instant::now() >= at) {
            self.clear_required_argument();
            self.redraw_action_hint();
        }
    }

    fn clear_required_argument(&mut self) {
        if self.kind_actions.arguments.as_mut().and_then(|prompt| prompt.required_until.take()).is_some() {
            unsafe { let _ = KillTimer(Some(self.hwnd), TIMER_ACTION_ARGUMENT); }
        }
    }

    fn take_action_arguments(&mut self) -> Option<ArgumentPrompt> {
        self.clear_required_argument();
        let prompt = self.kind_actions.arguments.take()?;
        self.kind_actions.candidates = None;
        self.gen += 1;
        self.searcher.cancel();
        self.set_edit_text(&prompt.search_text);
        self.ring_query = prompt.ring_query;
        Some(prompt)
    }

    fn run_action_arguments(&mut self, args: &[String]) {
        let Some(ArgumentPrompt { script, origin, flow, selections, .. }) = self.take_action_arguments() else { return };
        let picked: Vec<_> = flow.fields().enumerate()
            .filter_map(|(index, (_, text))| selections.get(index, text).filter(|choice| choice.picked).map(|_| index))
            .collect();
        let learned = || flow.fields().enumerate().filter_map(|(index, (_, text))| {
            Some((text, selections.get(index, text)?.learn_key.as_deref()?))
        });
        let (bytes, menu, value) = match origin {
            PromptOrigin::Row { bytes, menu, value } => (bytes, menu, value),
            PromptOrigin::Keyword => {
                self.learn_argument_selections(learned());
                self.check_keyword(&script.path, KeywordIntent::Run(scripts::RunInput::Values { values: args.to_vec(), picked }), None);
                return;
            }
        };
        let path = script.path.clone();
        // 入力の途中で書き換わったスクリプトは, 新しい中身を確認してから動かす.
        match std::fs::read(&path) {
            Ok(current) if current == bytes => {}
            Ok(_) => {
                self.check_action(menu, value, path, Some(bytes));
                return;
            }
            Err(err) => {
                self.fail(format!("Could not read {path}: {err}"));
                return;
            }
        }
        if let Err(err) = self.start_kind_script(script, menu, value, args) {
            self.fail(err);
        } else {
            self.learn_argument_selections(learned());
            remember_arguments(&path, flow.entered().map(|(index, argument, value)| {
                (index, argument, if picked.contains(&index) { ArgumentValue::Selected(value) } else { ArgumentValue::Typed(value) })
            }));
        }
    }

    fn learn_argument_selections<'a>(&mut self, selections: impl Iterator<Item = (&'a str, &'a str)>) {
        let mut selections = selections.filter(|(query, _)| !query.trim().is_empty()).peekable();
        if selections.peek().is_some() {
            let now = super::util::now_secs();
            let learn = Arc::make_mut(&mut self.learn);
            for (query, key) in selections {
                learn.record(query.trim(), key, now);
            }
            storage::save_learn(&self.learn);
        }
    }

    fn start_kind_script(&mut self, script: Script, menu: Menu, value: String, args: &[String]) -> Result<(), String> {
        let wait = script.wait;
        let wait_name = match wait {
            ScriptWait::Start => "start",
            ScriptWait::None => "none",
            ScriptWait::Output => "output",
        };
        let home = std::env::home_dir().unwrap_or_else(std::env::temp_dir);
        let dir = kind_actions::working_dir(Path::new(&value), &home);
        let cwd = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
        storage::log(&format!("action: run \"{}\" wait={wait_name} args={}", script.title, args.len()));
        let start = Instant::now();
        let child = scripts::spawn_action(&script, &value, args, &cwd)
            .map_err(|err| format!("Could not start {}: {err}", script.title))?;
        let refresh = self.list_request_after_action(&menu.row);
        match wait {
            ScriptWait::Start => self.finish(menu.row.learn_key),
            ScriptWait::None => self.show_action_started(menu, &script.title),
            ScriptWait::Output => {
                self.begin_script_view(cscripts::running_row(&script.title));
            }
        }
        let job = self.script_job;
        let (finished, hwnd) = (self.kind_actions.finished.clone(), self.hwnd.0 as isize);
        std::thread::spawn(move || {
            let (outcome, finished_at) = scripts::wait_action(child, wait);
            let elapsed = finished_at.duration_since(start);
            let exit = outcome.exit_code.unwrap_or(-1);
            storage::log(&format!("action: finished \"{}\" exit={exit} after={}ms", script.title, elapsed.as_millis()));
            if let Some(request) = refresh {
                request.after_action();
            }
            let completion = match wait {
                ScriptWait::Start => return,
                ScriptWait::Output => Completion::Output(job, outcome),
                ScriptWait::None => Completion::Notify(run_notification(&script, &outcome, &cwd, exit, elapsed)),
            };
            finished.lock().unwrap().push_back(completion);
            unsafe { let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_APP_ACTION, WPARAM(0), LPARAM(0)); }
        });
        Ok(())
    }

    pub(super) fn start_ext_program(&mut self, title: String, command: RunCommand) {
        let (finished, hwnd) = (self.kind_actions.finished.clone(), self.hwnd.0 as isize);
        let command = Arc::new(command);
        let worker_command = command.clone();
        let worker_title = title.clone();
        let start = Instant::now();
        let worker = std::thread::Builder::new().name("ext-run".into()).spawn(move || {
            let result = ext_run::run(&worker_command, None, &AtomicBool::new(false));
            let (exit, text, target) = match result {
                Ok(result) => {
                    let outcome = RunOutcome {
                        exit_code: Some(result.code), stdout: result.stdout, stderr: result.stderr, ..Default::default()
                    };
                    let home = storage::env("USERPROFILE");
                    let (text, path) = kind_actions::notification_body(&outcome, Path::new(&home));
                    (result.code, text, path.map(NoticeTarget::Path))
                }
                Err(RunError::Failed(reason)) => (-1, reason, None),
                Err(_) => (-1, String::new(), None),
            };
            let title = kind_actions::notification_title(&worker_title, exit, start.elapsed());
            finished.lock().unwrap().push_back(Completion::Notify(Notification { title, text, target }));
            unsafe { let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_APP_ACTION, WPARAM(0), LPARAM(0)); }
        });
        if let Err(error) = worker {
            let elapsed = start.elapsed();
            let reason = format!("could not start worker: {error}");
            ext_run::log_result(&command, &Err(RunError::Failed(reason.clone())), elapsed);
            self.action_notice(kind_actions::notification_title(&title, -1, elapsed), reason, None);
        }
    }

    fn show_action_started(&mut self, menu: Menu, title: &str) {
        self.message = Some((format!("Started · {title} · You will be notified when it finishes"), false));
        self.kind_actions.hide_at = Some(Instant::now() + Duration::from_millis(STARTED_MS.into()));
        if unsafe { SetTimer(Some(self.hwnd), TIMER_ACTION_HIDE, STARTED_MS, None) } == 0 {
            self.finish(menu.row.learn_key);
            return;
        }
        // 確認の行から戻った場合も, 操作を選んだときのメニューを帯の上に出す.
        self.script_view = true;
        self.menu = Some(menu);
        self.layout();
    }

    pub fn on_action_hide(&mut self) {
        if self.kind_actions.hide_at.is_some_and(|at| Instant::now() >= at) {
            let key = self.menu.as_mut().and_then(|menu| menu.row.learn_key.take());
            self.finish(key);
        }
    }

    pub fn clear_action_view(&mut self) {
        self.take_action_arguments();
        self.kind_actions.confirmation = None;
        if self.kind_actions.hide_at.take().is_some() {
            unsafe { let _ = KillTimer(Some(self.hwnd), TIMER_ACTION_HIDE); }
            self.message = None;
        }
    }

    pub fn on_action_done(&mut self) {
        let finished = std::mem::take(&mut *self.kind_actions.finished.lock().unwrap());
        for completion in finished {
            match completion {
                Completion::Output(job, outcome) => self.show_script_outcome(job, outcome),
                Completion::Notify(notice) => self.kind_actions.notifications.push_back(notice),
            }
        }
        self.show_next_action_notice();
    }

    pub(super) fn action_notice(&mut self, title: String, text: String, target: Option<NoticeTarget>) {
        self.kind_actions.notifications.push_back(Notification { title, text, target });
        self.show_next_action_notice();
    }

    fn show_next_action_notice(&mut self) {
        while self.kind_actions.active.is_none() {
            let Some(notice) = self.kind_actions.notifications.pop_front() else { break };
            if matches!(notice.target, Some(NoticeTarget::AiOffer(seq)) if !self.has_ai_offer(Some(seq))) {
                continue;
            }
            storage::log(&format!("notify: {}", notice.title));
            if system::tray_balloon(self.hwnd, &i18n::tr(&notice.title), &notice.text) {
                self.kind_actions.active = Some(notice);
            }
        }
    }

    pub fn on_action_notice_closed(&mut self, clicked: bool) {
        if let Some(notice) = self.kind_actions.active.take() {
            if clicked {
                match notice.target {
                    Some(NoticeTarget::AiOffer(seq)) => self.open_ai_offer(seq),
                    Some(NoticeTarget::Path(path)) => {
                        self.open_file(path.to_string_lossy().into_owned(), None, false, |path| {
                            let target = Path::new(path);
                            if !target.is_file() && !target.is_dir() {
                                return Err(hikidashi_core::file_open::Failure::NotFound(path.into()));
                            }
                            actions::open_path(path)
                        });
                    }
                    _ => {}
                }
            }
        }
        self.show_next_action_notice();
    }
}

fn is_keyword_with_arguments(script: &Script) -> bool {
    script.mode == ScriptMode::Run && script.action_target.is_none() && !script.arguments.is_empty()
}

fn command_value(value: &str) -> (String, bool) {
    (format!("\"{value}\""), true)
}

fn command_field(argument: &ActionArgument, value: &str) -> (String, bool) {
    if value.is_empty() {
        (format!("<{}{}>", display_name(argument), if argument.optional { "?" } else { "" }), false)
    } else {
        command_value(value)
    }
}

fn read_argmemo() -> io::Result<ArgMemo> {
    match std::fs::read_to_string(storage::data_dir().join(ARG_MEMO_FILE)) {
        Ok(text) => Ok(ArgMemo::parse(&text)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(ArgMemo::default()),
        Err(err) => Err(err),
    }
}

fn load_argmemo() -> ArgMemo {
    read_argmemo().unwrap_or_else(|err| {
        storage::log(&format!("error: Could not read {ARG_MEMO_FILE}: {err}"));
        ArgMemo::default()
    })
}

pub(super) fn remember_arguments<'a>(path: &str, entered: impl Iterator<Item = (usize, &'a ActionArgument, ArgumentValue<'a>)>) {
    if let Err(err) = save_argmemo(path, entered) {
        storage::log(&format!("error: Could not save {ARG_MEMO_FILE}: {err}"));
    }
}

fn save_argmemo<'a>(path: &str, entered: impl Iterator<Item = (usize, &'a ActionArgument, ArgumentValue<'a>)>) -> io::Result<()> {
    let mut entered = entered.peekable();
    if entered.peek().is_none() {
        return Ok(());
    }
    static WRITING: Mutex<()> = Mutex::new(());
    let _guard = WRITING.lock().unwrap();
    let mut memo = read_argmemo()?;
    let mut changed = false;
    for (index, argument, value) in entered {
        changed |= memo.record(path, index, argument, value);
    }
    if changed {
        storage::write_atomic(ARG_MEMO_FILE, memo.to_text().as_bytes())?;
    }
    Ok(())
}

fn run_notification(script: &Script, outcome: &RunOutcome, cwd: &Path, exit: i32, elapsed: Duration) -> Notification {
    let title = kind_actions::notification_title(&script.title, exit, elapsed);
    let (text, target) = kind_actions::notification_body(outcome, cwd);
    let target = if exit == 0 {
        target
    } else {
        match write_run_log(&script.stem, outcome) {
            Ok(path) => Some(path),
            Err(err) => {
                storage::log(&format!("error: Could not save run log: {err}"));
                None
            }
        }
    };
    Notification { title, text, target: target.map(NoticeTarget::Path) }
}

fn write_run_log(stem: &str, outcome: &RunOutcome) -> io::Result<PathBuf> {
    static WRITING: Mutex<()> = Mutex::new(());
    let _guard = WRITING.lock().unwrap();
    let dir = storage::install_dir().join("runs");
    std::fs::create_dir_all(&dir)?;
    let t = unsafe { GetLocalTime() };
    let name = format!("{stem}-{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    let mut path = dir.join(format!("{name}.log"));
    let mut suffix = 2;
    let mut file = loop {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => break file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                path = dir.join(format!("{name}-{suffix}.log"));
                suffix += 1;
            }
            Err(e) => return Err(e),
        }
    };
    let result = write!(file, "stdout\n{}\n\nstderr\n{}\n", outcome.stdout, outcome.stderr);
    drop(file);
    if let Err(err) = result {
        let _ = std::fs::remove_file(&path);
        return Err(err);
    }
    let logs = std::fs::read_dir(&dir)?.filter_map(|entry| {
        let entry = entry.ok()?;
        entry.file_type().ok()?.is_file().then_some(())?;
        Some((entry.path(), entry.metadata().ok()?.modified().ok()?))
    }).collect();
    for old in kind_actions::excess_run_logs(logs) {
        let _ = std::fs::remove_file(old);
    }
    Ok(path)
}
