//! コピーされたAIの回答を受け取り, Enterで操作のスクリプトとして保存する.

use super::{clipboard, diag, i18n, kind_actions::NoticeTarget, scripts, settings, storage, util, App};
use hikidashi_core::aiprompt::{parse_ai_script, AiScript};
use hikidashi_core::clip::ClipKind;
use hikidashi_core::router::{Action, Icon, Row, RowKind, Sym};
use std::time::{Duration, Instant};
use windows::Win32::System::DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener};
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

pub(super) const TIMER_AI_WATCH: usize = 8;
const WATCH_DURATION: Duration = Duration::from_secs(30 * 60);

#[derive(Default)]
pub(super) struct State {
    until: Option<Instant>,
    offer: Option<(u32, AiScript)>,
    last_detected: Option<u32>,
    pub showing: bool,
}

fn subtitle(script: &AiScript) -> String {
    let kind = match script.kind {
        RowKind::File => "files",
        RowKind::Folder => "folders",
        RowKind::App => "apps",
        RowKind::Url => "URLs",
        RowKind::Text => "text",
    };
    format!("{} · Shown on {kind}", script.file_name)
}

impl App {
    pub(super) fn ask_ai(&mut self, prompt: &str, watch_answer: bool) {
        storage::log(&format!("ai: asked chatgpt ({} chars)", prompt.chars().count()));
        match self.chatgpt_preload.ask_chatgpt(self.hwnd, prompt, &self.config) {
            Ok(()) if watch_answer => {
                let until = Instant::now() + WATCH_DURATION;
                let timer = unsafe { SetTimer(Some(self.hwnd), TIMER_AI_WATCH, WATCH_DURATION.as_millis() as u32, None) };
                if timer != 0 {
                    self.ai_offer.until = Some(until);
                    self.sync_clip_listener();
                }
            }
            Ok(()) => {}
            Err(e) => settings::ai_error(e),
        }
    }

    fn watching_ai(&self) -> bool {
        self.config.debug.ai_watch || self.ai_offer.until.is_some_and(|until| Instant::now() < until)
    }

    fn stop_ai_watch(&mut self) {
        unsafe { let _ = KillTimer(Some(self.hwnd), TIMER_AI_WATCH); }
        self.ai_offer.until = None;
        self.sync_clip_listener();
    }

    pub(super) fn expire_ai_watch(&mut self) {
        if self.ai_offer.until.is_some_and(|until| Instant::now() >= until) {
            self.stop_ai_watch();
        }
    }

    /// 履歴とAI操作の待ち時間に合わせて, 1つのリスナーを入れ切りする.
    pub(super) fn sync_clip_listener(&mut self) {
        let ai = self.watching_ai();
        let on = self.config.search.clipboard_history || ai;
        if on && !self.clip_listening {
            self.clip_listening = unsafe { AddClipboardFormatListener(self.hwnd) }.is_ok();
            if !self.clip_listening {
                storage::log(if self.config.search.clipboard_history {
                    "clipboard history: could not listen to the clipboard"
                } else {
                    "ai: could not listen to the clipboard"
                });
            }
        } else if !on && self.clip_listening {
            unsafe { let _ = RemoveClipboardFormatListener(self.hwnd); }
            self.clip_listening = false;
        }
        if !self.config.search.clipboard_history {
            self.clips.lock().unwrap().clear();
        }
        if !ai {
            self.ai_offer.offer = None;
            if std::mem::take(&mut self.ai_offer.showing) && self.visible() {
                self.refresh();
            }
        }
    }

    pub(super) fn on_clipboard_update(&mut self) {
        let ai = self.watching_ai();
        let history = self.config.search.clipboard_history;
        if !ai && !history {
            return;
        }
        let seq = clipboard::sequence();
        // 選んだ文字を取るための一時的なコピーと, 処理済みの回答の通知を飛ばす.
        if self.clip_ignore == Some(seq) || self.ai_offer.last_detected == Some(seq) {
            return;
        }
        let _d = diag::doing(if history { "clipboard history: read" } else { "ai: read clipboard" });
        let Some((seq, kind)) = clipboard::read_update(self.hwnd) else { return };
        if self.clip_ignore == Some(seq) || self.ai_offer.last_detected == Some(seq) {
            return;
        }
        let script = match &kind {
            ClipKind::Text(text) if ai && text.contains("@hikidashi.") => parse_ai_script(text),
            _ => None,
        };
        if history {
            self.clips.lock().unwrap().add(kind.clone(), util::now_secs());
        }
        if let Some(script) = script {
            let title = format!("Save as an action? · {}", script.title);
            let body = i18n::tr(&subtitle(&script));
            storage::log(&format!("ai: script detected {:?} for={}", script.title, script.kind.as_str()));
            self.ai_offer.last_detected = Some(seq);
            self.ai_offer.offer = Some((seq, script));
            if self.ai_offer.showing {
                self.refresh();
            }
            self.action_notice(title, body, Some(NoticeTarget::AiOffer(seq)));
        }
    }

    pub(super) fn has_ai_offer(&self, seq: Option<u32>) -> bool {
        self.watching_ai() && self.ai_offer.offer.as_ref().is_some_and(|(current, _)| seq.is_none_or(|seq| seq == *current))
    }

    pub(super) fn open_ai_offer(&mut self, seq: u32) {
        if !self.capture && self.has_ai_offer(Some(seq)) {
            if self.composing() {
                self.leave_compose();
            }
            self.show();
        }
    }

    pub(super) fn ai_offer_row(&self) -> Option<Row> {
        if !self.ai_offer.showing || !self.has_ai_offer(None) {
            return None;
        }
        let (_, script) = self.ai_offer.offer.as_ref()?;
        Some(Row {
            name: format!("Save as an action: {}", script.title), sub: subtitle(script),
            sub_bold: vec![], sub_full_path: None, tag: "new".into(), positions: vec![],
            action: Action::SaveAiScript, kind: None, learn_key: None, warn: true,
            icon: Icon::Symbol(Sym::Add), score: 0, parts: Default::default(),
        })
    }

    pub(super) fn save_ai_offer(&mut self) {
        if !self.ai_offer.showing || !self.has_ai_offer(None) {
            return;
        }
        let Some((_, script)) = self.ai_offer.offer.as_ref() else { return };
        let name = match scripts::save_ai_script(script) {
            Ok(name) => name,
            Err(err) => {
                self.fail(format!("Could not save {}: {err}", script.file_name));
                return;
            }
        };
        let title = format!("Saved · {}", script.title);
        let kind = match script.kind {
            RowKind::File => "a file",
            RowKind::Folder => "a folder",
            RowKind::App => "an app",
            RowKind::Url => "a URL",
            RowKind::Text => "a text row",
        };
        let body = i18n::tr(&format!("scripts\\{name}. Press → on {kind} to use it."));
        self.ai_offer.offer = None;
        storage::log(&format!("ai: saved {name}"));
        self.hide();
        self.stop_ai_watch();
        self.check_scripts();
        self.action_notice(title, body, None);
    }
}
