//! 設定画面のExtensionsの一覧と, 選んだ拡張の項目.

use super::super::i18n::tr;
use super::{
    actions, apply_fonts, button_w, drop_sel, ensure_visible, list_sel, parts, refill_selected,
    s, set_raw_text, storage, text, tint, EditKind, Kind, Maker, Page, Settings, Status, Task, BODY_W, CTL_H,
    EXTENSIONS_SECTION, F_BODY, F_BOLD, F_HEAD, F_HINT, F_MONO, ID_EXTENSIONS, ID_EXT_ALLOW,
    ID_EXT_AI, ID_EXT_COPY_ERROR, ID_EXT_FIELD, ID_EXT_OPEN_FILE, ID_EXT_OPEN_FOLDER, ID_EXT_REVOKE,
    ID_EXT_TEST, ID_EXT_TOGGLE, ID_EXT_FILES, ID_EXT_CHANGE_FILE, ID_EXT_CHOOSE_FILE, ITEM_H, PAD,
    TIMER_EXTENSIONS,
};
use crate::win::dark;
use crate::win::ext::{self, ExtSettings};
use crate::win::ext_permission::{permission_access, permission_preview_lines, requires_permission};
use crate::win::ext_test::test_offline;
use crate::win::lists::Lists;
use crate::win::util::WStr;
use hikidashi_core::config::{Config, ExtensionSetting, ExtensionSettingFile};
use hikidashi_core::ext_permissions::Grants;
use hikidashi_ext::presentation::{permission_limits, service_permission_lines, ExtensionStatus, PermissionLine};
use hikidashi_ext::{Access, ExtMeta, ExtensionFile, FileSpec, Options, SettingKind, SettingSpec, TestReport};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetDC, InvalidateRect, ReleaseDC, HDC, HFONT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemServices::{SS_LEFT, SS_NOPREFIX};
use windows::Win32::UI::Controls::{EM_GETMODIFY, EM_SETCUEBANNER, EM_SETPASSWORDCHAR};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus, SetFocus};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

const LABEL_W: i32 = 190;
const FIELD_GAP: i32 = 10;
const LIST_ROWS: i32 = 5;

enum Trial {
    Running { hash: u64, receive: mpsc::Receiver<TestReport> },
    Done { hash: u64, ok: bool, text: String },
}

struct Field {
    spec: SettingSpec,
    input: HWND,
    toggle: Option<HWND>,
    shown: bool,
}

impl Field {
    fn set_shown(&mut self, shown: bool) {
        let Some(button) = self.toggle else { return };
        self.shown = shown;
        unsafe {
            let mask = if shown { 0 } else { '●' as usize };
            SendMessageW(self.input, EM_SETPASSWORDCHAR, Some(WPARAM(mask)), None);
            let _ = InvalidateRect(Some(self.input), None, true);
        }
        set_raw_text(button, &tr(if shown { "Hide" } else { "Show" }));
    }

    fn edited_value(&self, old_option: &str) -> Option<String> {
        match &self.spec.kind {
            SettingKind::Choice(choices) => {
                let index = drop_sel(self.input);
                // choicesが変わる前に書いた値は, 選び直すまでファイルに残す.
                if index == 0 && !old_option.is_empty() && !choices.iter().any(|choice| choice == old_option) {
                    return None;
                }
                Some(index.checked_sub(1).and_then(|i| choices.get(i)).cloned().unwrap_or_default())
            }
            SettingKind::Text | SettingKind::Secret => unsafe {
                (SendMessageW(self.input, EM_GETMODIFY, None, None).0 != 0).then(|| text(self.input))
            },
        }
    }
}

pub(super) struct Pane {
    pub(super) link: ExtSettings,
    lists: Lists,
    secrets: Options,
    entries: Option<Vec<Arc<ExtensionFile>>>,
    grants: Grants,
    trials: BTreeMap<String, Trial>,
    detail_dirty: bool,
    selected: Option<usize>,
    fields: Vec<Field>,
    list: HWND,
    file_table: HWND,
    file_table_rows: Vec<String>,
    /// 項目を作り直すときに残す部分(見出しと一覧)
    base: (usize, usize, i32),
}

#[derive(Default)]
pub(super) struct Edits {
    pub(super) name: String,
    pub(super) secrets: Options,
    pub(super) option_count: usize,
    pub(super) secret_count: usize,
}

impl Pane {
    pub(super) fn new(link: ExtSettings, lists: Lists) -> Self {
        Self {
            link, lists, secrets: Options::new(), entries: None, grants: Grants::default(),
            trials: BTreeMap::new(), detail_dirty: false, selected: None, fields: vec![],
            list: HWND::default(), file_table: HWND::default(), file_table_rows: vec![], base: (0, 0, 0),
        }
    }

    fn selected_entry(&self) -> Option<&Arc<ExtensionFile>> {
        self.entries.as_ref()?.get(self.selected?)
    }

    fn report(&self, name: &str, hash: u64) -> Option<&str> {
        match self.trials.get(name) {
            Some(Trial::Done { hash: tested, text, .. }) if *tested == hash => Some(text),
            _ => None,
        }
    }

    pub(super) fn has_entry(&self, name: &str) -> bool {
        self.entries.as_ref().is_some_and(|entries| entries.iter().any(|entry| entry.name == name))
    }

    pub(super) fn size_list(&self, dpi: u32) {
        if self.list.is_invalid() {
            return;
        }
        let row_height = s(ITEM_H, dpi);
        unsafe {
            SendMessageW(self.list, LB_SETITEMHEIGHT, Some(WPARAM(0)), Some(LPARAM(row_height as isize)));
            // DPIで丸めた行の高さを5倍し, 最後の行まで表示する.
            let _ = SetWindowPos(
                self.list, None, 0, 0, s(BODY_W - 4, dpi), LIST_ROWS * row_height,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    fn rows(&self, config: &Config) -> Vec<String> {
        let empty = Default::default();
        let mut statuses = Vec::new();
        let rows = self.entries.iter().flatten().map(|entry| {
            let meta = entry.meta.as_deref();
            let needs_permission = meta.is_some_and(|meta| {
                requires_permission(meta, &entry.path, entry.source().unwrap_or_default())
                    && !matches!(permission_access(meta, &self.grants), Access::Allowed)
            });
            let status = ExtensionStatus::for_settings(
                meta, !config.extensions.off.contains(&entry.name), needs_permission,
                config.ext.get(&entry.name).unwrap_or(&empty),
                self.secrets.get(&entry.name).unwrap_or(&empty),
            ).label();
            statuses.push(format!("{}={status}", entry.name));
            let filename = filename(entry);
            let title = meta.map_or(filename.as_ref(), |meta| meta.title.as_str()).replace(['\t', '\r', '\n'], " ");
            let keyword = meta.map_or("", |meta| meta.keyword.as_str()).replace(['\t', '\r', '\n'], " ");
            format!("{title}\t{keyword}\t{status}")
        }).collect();
        storage::log(&format!("settings: extensions {}", statuses.join(", ")));
        rows
    }

    pub(super) fn collect(&self, config: &mut Config) -> Edits {
        let Some(entry) = self.selected_entry().filter(|_| !self.fields.is_empty()) else { return Edits::default() };
        let mut edits = Edits { name: entry.name.clone(), secrets: self.secrets.clone(), ..Edits::default() };
        for field in &self.fields {
            let key = &field.spec.key;
            let old = config.ext.get(&entry.name).and_then(|values| values.get(key));
            let Some(value) = field.edited_value(old.map_or("", String::as_str)) else { continue };
            let value = match field.spec.kind {
                SettingKind::Secret => ExtensionSetting::Secret(&value),
                _ => ExtensionSetting::Option(&value),
            };
            match config.set_extension_setting(&mut edits.secrets, &entry.name, key, value) {
                Some(ExtensionSettingFile::Config) => edits.option_count += 1,
                Some(ExtensionSettingFile::Secrets) => edits.secret_count += 1,
                None => {}
            }
        }
        edits
    }

    pub(super) fn has_edits(&self, config: &Config) -> bool {
        let edits = self.collect(&mut config.clone());
        edits.option_count + edits.secret_count > 0
    }

    pub(super) fn save_secrets(&mut self, secrets: Options) -> Result<(), String> {
        self.link.save_secrets(secrets.clone())?;
        self.secrets = secrets;
        Ok(())
    }

    pub(super) fn toggle_secret(&mut self, source: HWND) {
        if let Some(field) = self.fields.iter_mut().find(|field| field.toggle == Some(source)) {
            field.set_shown(!field.shown);
        }
    }

    pub(super) fn hide_secrets(&mut self) {
        for field in self.fields.iter_mut().filter(|field| field.shown) {
            field.set_shown(false);
        }
    }
}

impl Settings {
    /// 読み込まれた拡張の一覧を使う. 起動直後は読み込みが終わってから一覧を更新する.
    pub(super) fn load_extensions(&mut self, opening: bool) -> bool {
        // 再読み込み中はホストが古い一覧を返すため, 節を表示している間は
        // 短い間隔で一覧を確認する. 変更がなければ既存の部品は作り直さない.
        unsafe { SetTimer(Some(self.hwnd), TIMER_EXTENSIONS, 300, None); }
        let entries = self.extensions.link.host().map_or_else(Vec::new, |host| host.files());
        let same = self.extensions.entries.as_ref().is_some_and(|old| {
            old.len() == entries.len() && old.iter().zip(&entries).all(|(a, b)| Arc::ptr_eq(a, b))
        });
        if same {
            if opening {
                self.reload_extension_grants();
                self.refresh_extension_rows();
            }
            return false;
        }
        if self.extensions.has_edits(&self.orig) {
            return false;
        }
        let selected = self.extensions.selected_entry()
            .and_then(|old| entries.iter().position(|entry| entry.name == old.name))
            .or_else(|| (!entries.is_empty()).then_some(0));
        if !entries.is_empty() {
            self.extensions.secrets = self.extensions.link.secret_values();
        }
        self.extensions.grants = self.extensions.link.permissions.grants();
        self.extensions.entries = Some(entries);
        self.remove_extension_controls(0);
        self.extensions.file_table = HWND::default();
        let mut maker = self.extension_maker();
        let mut page = Page::new(&mut maker, PAD, 16, BODY_W);
        let title = page.m.raw_label(&section_title(), F_HEAD);
        page.at(title, page.x, page.y, page.w, 30);
        page.y += 36;
        let rows = self.extensions.rows(&self.orig);
        if rows.is_empty() {
            let message = tr(&format!("No extensions. Put .js files in {}", ext::user_dir().display()));
            let hint = page.m.raw(w!("STATIC"), &message, (SS_LEFT.0 | SS_NOPREFIX.0) as u32, WINDOW_EX_STYLE(0), -1, F_HINT);
            tint(hint, |p| p.text_tertiary);
            page.at(hint, page.x, page.y, page.w, 44);
            page.y += 44;
        } else {
            add_note(&mut page, &tr(&format!("Extensions in {}. Ones you added run only after you allow them.", ext::user_dir_display())), 34);
            page.list(ID_EXTENSIONS, &rows, &[BODY_W - 240, 104], &[], LIST_ROWS, vec![]);
        }
        let section = page.finish();
        self.extensions.list = section.pos.last().filter(|_| !rows.is_empty()).map_or(HWND::default(), |p| p.hwnd);
        if !self.extensions.list.is_invalid() {
            unsafe { let _ = SetWindowSubclass(self.extensions.list, Some(extension_list_proc), 2, 0); }
        }
        self.extensions.base = (section.pos.len(), section.deco.len(), section.h);
        self.sections[EXTENSIONS_SECTION] = section;
        self.add_extension_controls(maker);
        self.build_extension_form(selected);
        true
    }

    fn extension_maker(&self) -> Maker {
        let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
        Maker { parent: self.panel, hinst: hinst.into(), made: vec![] }
    }

    fn add_extension_controls(&mut self, maker: Maker) {
        apply_fonts(&maker.made, &self.fonts);
        for &(h, _) in &maker.made {
            dark::apply_control(h);
        }
        self.made.extend(maker.made);
    }

    fn remove_extension_controls(&mut self, keep: usize) {
        for position in self.sections[EXTENSIONS_SECTION].pos.drain(keep..) {
            unsafe { let _ = DestroyWindow(position.hwnd); }
            parts::forget(position.hwnd);
            self.made.retain(|(h, _)| *h != position.hwnd);
        }
    }

    fn build_extension_form(&mut self, selected: Option<usize>) {
        let (controls, decorations, top) = self.extensions.base;
        let file_selection = if selected == self.extensions.selected && !self.extensions.file_table.is_invalid() {
            list_sel(self.extensions.file_table)
        } else {
            None
        };
        self.remove_extension_controls(controls);
        self.extensions.selected = selected;
        self.extensions.detail_dirty = false;
        self.extensions.fields.clear();
        self.extensions.file_table = HWND::default();
        self.extensions.file_table_rows.clear();
        if let Some(index) = selected {
            unsafe {
                SendMessageW(self.extensions.list, LB_SETCURSEL, Some(WPARAM(index)), None);
            }
        }
        let mut maker = self.extension_maker();
        let mut page = Page::new(&mut maker, PAD, top, BODY_W);
        if let Some(entry) = self.extensions.selected_entry().cloned() {
            let file = filename(&entry);
            let name = entry.meta.as_ref().map_or(file.as_ref(), |meta| &meta.title);
            let heading = page.m.raw_label(name, F_BOLD);
            let heading_width = button_w(name, LABEL_W).min(BODY_W * 2 / 3);
            page.at(heading, PAD, page.y, heading_width, 24);
            let subtitle = page.m.raw_label(&if entry.meta.is_some() { file.to_string() } else { tr("Couldn't load") }, F_HINT);
            tint(subtitle, |p| p.text_tertiary);
            page.at(subtitle, PAD + heading_width + FIELD_GAP, page.y, BODY_W - heading_width - FIELD_GAP, 24);
            page.y += 32;

            if let Some(error) = &entry.load_error {
                add_report(&mut page, error, false);
                add_buttons(&mut page, &[(ID_EXT_OPEN_FILE, "Open file"), (ID_EXT_COPY_ERROR, "Copy error")]);
            } else {
                if let Some((table, rows)) = add_permission(
                    &mut page, &entry, &self.extensions, &self.fonts, self.dpi, file_selection,
                ) {
                    self.extensions.file_table = table;
                    self.extensions.file_table_rows = rows;
                }
            }
            match self.extensions.trials.get(&entry.name) {
                Some(Trial::Running { .. }) => add_note(&mut page, &tr("Testing…"), 28),
                Some(Trial::Done { ok, text, .. }) => add_report(&mut page, text, *ok),
                None => {}
            }
            let specs = entry.meta.as_ref().map_or(&[][..], |meta| &meta.settings);
            if entry.meta.is_some() && specs.is_empty() {
                add_note(&mut page, &tr("No settings"), 28);
            }
            let options = self.orig.ext.get(&entry.name);
            let secrets = self.extensions.secrets.get(&entry.name);
            let fields: Vec<_> = specs.iter().map(|spec| {
                let option = options.and_then(|values| values.get(&spec.key));
                let secret = secrets.and_then(|values| values.get(&spec.key));
                let value = if spec.kind == SettingKind::Secret { secret.or(option) } else { option };
                add_field(&mut page, spec, value.map_or("", String::as_str))
            }).collect();
            if fields.iter().any(|field| field.toggle.is_some()) {
                let note = page.m.raw_label(&tr("Secrets are encrypted on this PC."), F_HINT);
                tint(note, |p| p.text_tertiary);
                page.at(note, PAD, page.y, BODY_W, 22);
                page.y += 28;
            }
            self.extensions.fields = fields;
        }
        let buttons = add_buttons(&mut page, &[
            (ID_EXT_OPEN_FOLDER, "Open folder"), (ID_EXT_AI, "Create with AI…"), (ID_EXT_TEST, "Test"),
        ]);
        let can_test = self.extensions.selected_entry().is_some_and(|entry| {
            !matches!(self.extensions.trials.get(&entry.name), Some(Trial::Running { .. }))
        });
        unsafe { let _ = EnableWindow(buttons[2], can_test); }
        let form = page.finish();
        let section = &mut self.sections[EXTENSIONS_SECTION];
        section.deco.truncate(decorations);
        section.pos.extend(form.pos);
        section.deco.extend(form.deco);
        section.h = form.h;
        self.add_extension_controls(maker);
    }

    pub(super) fn show_extension_controls(&self) {
        let section = &self.sections[EXTENSIONS_SECTION];
        parts::set_decos(self.panel, section.deco.clone());
        for position in &section.pos {
            unsafe { let _ = ShowWindow(position.hwnd, SW_SHOW); }
        }
        self.layout();
    }

    pub(super) fn select_extension(&mut self) -> Vec<Task> {
        let selected = list_sel(self.extensions.list);
        if selected == self.extensions.selected {
            return vec![];
        }
        let tasks = self.apply();
        if self.extensions.has_edits(&self.orig) {
            if let Some(index) = self.extensions.selected {
                unsafe {
                    SendMessageW(self.extensions.list, LB_SETCURSEL, Some(WPARAM(index)), None);
                }
            }
        } else {
            let has_files = selected.and_then(|index| self.extensions.entries.as_ref()?.get(index)?.meta.as_deref())
                .is_some_and(|meta| !meta.files.is_empty());
            if has_files && self.reload_extension_grants() {
                self.refresh_extension_rows();
            }
            self.build_extension_form(selected);
            self.show_extension_controls();
        }
        tasks
    }

    pub(super) fn focus_extension(&mut self, name: &str, key: &str) {
        let selected = self.extensions.entries.iter().flatten().position(|entry| entry.name == name);
        let Some(selected) = selected else { return };
        if self.extensions.selected != Some(selected) && !self.extensions.has_edits(&self.orig) {
            self.build_extension_form(Some(selected));
            self.show_extension_controls();
        }
        if self.extensions.selected == Some(selected) {
            if let Some(field) = self.extensions.fields.iter().find(|field| field.spec.key == key) {
                unsafe { let _ = SetFocus(Some(field.input)); }
                ensure_visible(self.panel, field.input);
            }
        }
    }

    pub(super) fn extension_saved(&self, name: &str, count: usize) {
        self.extensions.lists.invalidate_extension(name);
        storage::log(&format!("settings: ext {name:?} saved {count} values"));
    }

    pub(super) fn refresh_extension_rows(&self) {
        if self.extensions.entries.is_none() {
            return;
        }
        let rows = self.extensions.rows(&self.work);
        let list = self.extensions.list;
        if list.is_invalid() {
            return;
        }
        let top = unsafe { SendMessageW(list, LB_GETTOPINDEX, None, None).0.max(0) as usize };
        refill_selected(list, &rows, self.extensions.selected);
        unsafe { SendMessageW(list, LB_SETTOPINDEX, Some(WPARAM(top)), None); }
    }

    pub(super) fn reload_extension_grants(&mut self) -> bool {
        let grants = self.extensions.link.permissions.grants();
        if self.extensions.grants == grants {
            return false;
        }
        self.extensions.grants = grants;
        self.extensions.detail_dirty = true;
        true
    }

    pub(super) fn toggle_extension(&mut self, index: usize) -> Vec<Task> {
        let Some(entry) = self.extensions.entries.as_ref().and_then(|entries| entries.get(index)) else { return vec![] };
        let off = &mut self.work.extensions.off;
        if off.contains(&entry.name) {
            off.retain(|name| *name != entry.name);
        } else {
            off.push(entry.name.clone());
        }
        let tasks = self.apply();
        if self.work.extensions.off != self.orig.extensions.off {
            self.refresh_extension_rows();
        }
        tasks
    }

    pub(super) fn extension_command(&mut self, id: i32) -> Vec<Task> {
        let entry = self.extensions.selected_entry().cloned();
        match id {
            ID_EXT_OPEN_FOLDER => vec![Task::OpenExtension(ext::user_dir(), true)],
            ID_EXT_AI => vec![Task::Editor(EditKind::AiExtension(entry))],
            ID_EXT_OPEN_FILE => entry.map_or_else(Vec::new, |entry| vec![Task::OpenExtension(entry.path.clone(), false)]),
            ID_EXT_COPY_ERROR => {
                    if let Some(error) = entry.as_ref().and_then(|entry| entry.load_error.as_deref()) {
                    let status = match actions::copy_text(self.hwnd, error) {
                        Ok(()) => Status::Ok("Copied".into()),
                        Err(error) => Status::Error(error),
                    };
                    self.say(status);
                }
                vec![]
            }
            ID_EXT_ALLOW | ID_EXT_REVOKE => {
                if let Some(meta) = entry.as_ref().and_then(|entry| entry.meta.as_deref()) {
                    let permissions = &self.extensions.link.permissions;
                    let result = if id == ID_EXT_ALLOW { permissions.allow(meta) } else { permissions.revoke(&meta.name) };
                    match result {
                        Ok(()) => {
                            self.reload_extension_grants();
                            self.refresh_extension_rows();
                            self.refresh_extension_form();
                        }
                        Err(error) => self.say(Status::Error(format!("Could not save extension permission: {error}"))),
                    }
                }
                vec![]
            }
            ID_EXT_TEST => {
                if let Some(entry) = entry.filter(|entry| !matches!(self.extensions.trials.get(&entry.name), Some(Trial::Running { .. }))) {
                    let (send, receive) = mpsc::channel();
                    let path = entry.path.clone();
                    let hash = std::fs::read(&path).map(|bytes| hash_bytes(&bytes)).unwrap_or_default();
                    match std::thread::Builder::new().name("ext-test".into()).spawn(move || {
                        let _ = send.send(test_offline(&path));
                    }) {
                        Ok(_) => {
                            self.extensions.trials.insert(entry.name.clone(), Trial::Running { hash, receive });
                            self.extensions.detail_dirty = true;
                            self.refresh_extension_form();
                        }
                        Err(error) => self.say(Status::Error(format!("Could not start the extension test: {error}"))),
                    }
                }
                vec![]
            }
            _ => vec![],
        }
    }

    pub(super) fn extension_file_command(&self, id: i32) -> Vec<Task> {
        let Some(meta) = self.extensions.selected_entry().and_then(|entry| entry.meta.as_deref()) else { return vec![] };
        let index = if id == ID_EXT_CHANGE_FILE {
            list_sel(self.extensions.file_table)
        } else {
            Some((id - ID_EXT_CHOOSE_FILE) as usize)
        };
        let Some(spec) = index.and_then(|index| meta.files.get(index)) else { return vec![] };
        vec![Task::PickExtensionFile { meta: Box::new(meta.clone()), spec: spec.clone() }]
    }

    pub(super) fn extension_file_chosen(&mut self, meta: &ExtMeta, spec: &FileSpec, result: Result<Option<PathBuf>, String>) {
        let result = match result {
            Ok(Some(path)) if self.extensions.link.host().is_some_and(|host| host.list().contains(meta)) => {
                self.extensions.link.permissions.choose_file(meta, spec, path)
            }
            Ok(_) => return,
            Err(error) => Err(error),
        };
        match result {
            Ok(()) => {
                self.extensions.lists.invalidate_extension(&meta.name);
                self.reload_extension_grants();
                self.refresh_extension_rows();
                self.refresh_extension_form();
                self.extensions.lists.read_extension(meta, self.extensions.link.host(), self.launcher);
                self.say(Status::Ok(tr(&format!("Allowed {}: reads {}", meta.title, spec.label))));
            }
            Err(error) => self.say(Status::Error(format!("Could not choose the location: {error}"))),
        }
    }

    pub(super) fn poll_extension_tests(&mut self) {
        let selected = self.extensions.selected_entry().map(|entry| entry.name.clone());
        for (name, trial) in &mut self.extensions.trials {
            let Trial::Running { hash, receive } = trial else { continue };
            let hash = *hash;
            *trial = match receive.try_recv() {
                Ok(report) => Trial::Done { hash, ok: report.ok, text: report.to_string() },
                Err(mpsc::TryRecvError::Disconnected) => Trial::Done { hash, ok: false, text: "Could not finish the extension test.".into() },
                Err(mpsc::TryRecvError::Empty) => continue,
            };
            self.extensions.detail_dirty |= selected.as_ref() == Some(name);
        }
        self.refresh_extension_form();
    }

    pub(super) fn refresh_extension_file_table(&mut self) {
        if !self.extensions.file_table.is_invalid() {
            if let Some(meta) = self.extensions.selected_entry().and_then(|entry| entry.meta.as_deref()) {
                let rows = file_table_rows(meta, &self.extensions);
                if rows != self.extensions.file_table_rows {
                    let table = self.extensions.file_table;
                    refill_selected(table, &rows, list_sel(table));
                    self.extensions.file_table_rows = rows;
                }
            }
        }
    }

    fn refresh_extension_form(&mut self) {
        if self.extensions.detail_dirty && super::editor_hwnd().is_none() && !self.extensions.has_edits(&self.orig) {
            let focus = unsafe { GetFocus() };
            let focused_field = self.extensions.fields.iter().position(|field| field.input == focus);
            let focused_button = unsafe { GetDlgCtrlID(focus) };
            self.build_extension_form(self.extensions.selected);
            self.show_extension_controls();
            if let Some(index) = focused_field {
                unsafe { let _ = SetFocus(Some(self.extensions.fields[index].input)); }
            } else if matches!(focused_button, ID_EXT_ALLOW | ID_EXT_REVOKE | ID_EXT_TEST | ID_EXT_CHANGE_FILE | ID_EXT_FILES)
                || (ID_EXT_CHOOSE_FILE..ID_EXT_CHOOSE_FILE + hikidashi_ext::MAX_FILE_LOCATIONS as i32).contains(&focused_button) {
                unsafe { let _ = SetFocus(Some(self.extensions.list)); }
            }
        }
    }

    pub(super) fn extension_prompt(&mut self, request: &str, entry: Option<&ExtensionFile>) -> Result<String, String> {
        use hikidashi_core::aiprompt::{extension_prompt, ExtensionRevision};
        let extensions_dir = ext::user_dir_display();
        let Some(entry) = entry else { return Ok(extension_prompt(request, None, &extensions_dir)); };
        self.poll_extension_tests();
        let current = self.extensions.entries.iter().flatten().find(|current| current.path == entry.path);
        let bytes = std::fs::read(&entry.path).map_err(|err| format!("Could not read {}: {err}", filename(entry)))?;
        let hash = hash_bytes(&bytes);
        let source = String::from_utf8_lossy(&bytes);
        let snapshot = current.filter(|current| current.source().is_some_and(|text| hash_bytes(text.as_bytes()) == hash));
        Ok(extension_prompt(request, Some(ExtensionRevision {
            filename: &filename(entry), source: &source,
            load_error: snapshot.and_then(|current| current.load_error.as_deref()),
            test_report: self.extensions.report(&entry.name, hash),
        }), &extensions_dir))
    }
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for &byte in bytes { hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3); }
    hash
}

fn filename(entry: &ExtensionFile) -> std::borrow::Cow<'_, str> {
    entry.path.file_name().unwrap_or(entry.path.as_os_str()).to_string_lossy()
}

fn add_note(page: &mut Page<'_>, message: &str, height: i32) {
    let label = page.m.raw(w!("STATIC"), message, (SS_LEFT.0 | SS_NOPREFIX.0) as u32, WINDOW_EX_STYLE(0), -1, F_HINT);
    tint(label, |p| p.text_tertiary);
    page.at(label, PAD, page.y, BODY_W, height);
    page.y += height;
}

fn add_buttons(page: &mut Page<'_>, buttons: &[(i32, &str)]) -> Vec<HWND> {
    let mut x = PAD;
    let handles = buttons.iter().map(|&(id, title)| {
        let width = button_w(title, 64);
        let button = page.m.button(id, title);
        page.at(button, x, page.y, width, CTL_H);
        x += width + 8;
        button
    }).collect();
    page.y += CTL_H + 12;
    handles
}

fn file_table_rows(meta: &ExtMeta, pane: &Pane) -> Vec<String> {
    let grant = pane.grants.get(&meta.name);
    let statuses = pane.lists.file_statuses(meta, &pane.grants);
    let cell = |value: &str| value.replace(['\t', '\r', '\n'], " ");
    meta.files.iter().zip(statuses).map(|(spec, status)| {
        let path = grant.and_then(|grant| grant.file_path(&spec.name, spec.path.as_deref())).unwrap_or("");
        format!("{}\t{}\t{}", cell(&spec.label), cell(path), tr(&status))
    }).collect()
}

fn add_permission(
    page: &mut Page<'_>, entry: &ExtensionFile, pane: &Pane, fonts: &[HFONT; 5], dpi: u32, file_selection: Option<usize>,
) -> Option<(HWND, Vec<String>)> {
    let meta = entry.meta.as_deref()?;
    if !requires_permission(meta, &entry.path, entry.source().unwrap_or_default()) {
        return None;
    }
    let access = permission_access(meta, &pane.grants);
    let needs_allow = match &access {
        Access::NeedsPermission(changes) => meta.next_file_choice(changes).is_none(),
        _ => false,
    };
    let mut file_table = None;
    if let Some(grant) = pane.grants.get(&entry.name).filter(|_| !needs_allow) {
        let destinations = meta.net.iter().map(|url| url.split('?').next().unwrap_or(url)).collect::<Vec<_>>().join(", ");
        let date = if !meta.files.is_empty() {
            short_date(&grant.date)
        } else {
            grant.date.clone()
        };
        let reads_files = meta.files.iter().any(|spec| grant.file_path(&spec.name, spec.path.as_deref()).is_some());
        let summary = tr(&match (destinations.is_empty(), meta.clipboard, reads_files) {
            (true, true, true) => format!("Allowed {date}: reads the clipboard and reads files"),
            (true, false, true) => format!("Allowed {date}: reads files"),
            (false, true, true) => format!("Allowed {date}: sends what you type to {destinations}, reads the clipboard and reads files"),
            (false, false, true) => format!("Allowed {date}: sends what you type to {destinations} and reads files"),
            (true, true, false) => format!("Allowed {date}: reads the clipboard"),
            (true, false, false) => format!("Allowed {date}"),
            (false, true, false) => format!("Allowed {date}: sends what you type to {destinations} and reads the clipboard"),
            (false, false, false) => format!("Allowed {date}: sends what you type to {destinations}"),
        });
        let width = BODY_W - 90;
        let dc = unsafe { GetDC(Some(page.m.parent)) };
        let height = label_height(dc, fonts[F_HINT as usize], dpi, &summary, width).max(CTL_H);
        unsafe { ReleaseDC(Some(page.m.parent), dc); }
        let label = page.m.raw(w!("STATIC"), &summary, (SS_LEFT.0 | SS_NOPREFIX.0) as u32, WINDOW_EX_STYLE(0), -1, F_HINT);
        tint(label, |p| p.text_secondary);
        page.at(label, PAD, page.y + 4, width, height);
        let revoke = page.m.button(ID_EXT_REVOKE, "Revoke");
        page.at(revoke, PAD + width + 8, page.y, 82, CTL_H);
        page.y += height + 8;
        if !meta.files.is_empty() {
            let rows = file_table_rows(meta, pane);
            let heights = rows.len().min(4) as i32;
            let table = page.list(ID_EXT_FILES, &rows, &[112, 250], &["Name", "Location", "Status"], heights, vec![]);
            unsafe { SendMessageW(table, LB_SETCURSEL, Some(WPARAM(file_selection.unwrap_or(0).min(rows.len() - 1))), None); }
            page.y -= 10;
            let button = page.m.button(ID_EXT_CHANGE_FILE, "Change…");
            let width = button_w("Change…", 80);
            page.at(button, PAD, page.y, width, CTL_H);
            let note = page.m.raw_label(&tr("Choose another file for the selected row."), F_HINT);
            tint(note, |p| p.text_tertiary);
            page.at(note, PAD + width + 8, page.y + 4, BODY_W - width - 8, CTL_H);
            page.y += CTL_H + 12;
            file_table = Some((table, rows));
        }
        if matches!(access, Access::Allowed) {
            let mut lines = service_permission_lines(meta, None);
            lines.push(permission_limits(meta));
            add_permission_lines(page, lines, false, !meta.files.is_empty(), fonts, dpi, &[]);
        }
    }
    if let Access::NeedsPermission(changes) = access {
        let choices: Vec<_> = meta.files.iter().enumerate()
            .filter(|(_, spec)| spec.path.is_none() && changes.new_files.contains(&spec.name))
            .map(|(index, spec)| (spec.name.as_str(), ID_EXT_CHOOSE_FILE + index as i32)).collect();
        let top = page.y;
        page.y += 8;
        let lines = permission_preview_lines(meta, &changes, &pane.grants);
        add_permission_lines(page, lines, true, !meta.files.is_empty(), fonts, dpi, &choices);
        page.y += 8;
        page.deco(Kind::Card, PAD, top, BODY_W, page.y - top);
        page.y += 8;
        if needs_allow {
            let note = page.m.raw_label(&tr("Nothing is sent until you allow it."), F_HINT);
            tint(note, |p| p.text_tertiary);
            page.at(note, PAD + 82, page.y + 4, BODY_W - 82, 24);
            add_buttons(page, &[(ID_EXT_ALLOW, "Allow")]);
        }
    }
    file_table
}

fn short_date(date: &str) -> String {
    let mut parts = date.split('-').skip(1);
    match (parts.next().and_then(|p| p.parse::<u8>().ok()), parts.next().and_then(|p| p.parse::<u8>().ok())) {
        (Some(month), Some(day)) => format!("{month}/{day}"),
        _ => date.into(),
    }
}

fn add_permission_lines(page: &mut Page<'_>, lines: Vec<PermissionLine>, card: bool, translate: bool, fonts: &[HFONT; 5], dpi: u32, choices: &[(&str, i32)]) {
    let parent = page.m.parent;
    let dc = unsafe { GetDC(Some(parent)) };
    let measure = |text: &str, font: u8| (super::paint::text_width(dc, fonts[font as usize], text) * 96 + dpi as i32 - 1) / dpi as i32;
    let inset = if card { 10 } else { 0 };
    let left = PAD + inset;
    let width = BODY_W - 2 * inset;
    let translate = |text: String| if translate { tr(&text) } else { text };
    for line in lines {
        let mut add_label = |text: &str, font, x, w, dim| {
            let label = page.m.raw(w!("STATIC"), text, (SS_LEFT.0 | SS_NOPREFIX.0) as u32, WINDOW_EX_STYLE(0), -1, font);
            tint(label, if dim { |p| p.text_tertiary } else if line.new { |p| p.accent_text } else { |p| p.text_secondary });
            if card {
                parts::surface(label, |p| p.card);
            }
            let height = label_height(dc, fonts[font as usize], dpi, text, w);
            page.at(label, x, page.y, w, height);
            height
        };
        let new = if line.new { "  New" } else { "" };
        if line.code.is_empty() {
            let message = format!("{}{new}", translate(format!("{}{}", line.text, line.suffix)));
            let button = line.file.as_deref().and_then(|file| choices.iter().find(|(name, _)| *name == file));
            let height = if let Some(&(_, id)) = button {
                let bw = button_w("Choose…", 80);
                let text_width = measure(&message, F_HINT).clamp(1, width - bw - 8);
                let height = add_label(&message, F_HINT, left, text_width, false).max(CTL_H);
                let button = page.m.button(id, "Choose…");
                parts::surface(button, |p| p.card);
                page.at(button, left + text_width + 8, page.y, bw, CTL_H);
                height
            } else {
                add_label(&message, F_HINT, left, width, line.text.is_empty())
            };
            page.y += height;
            continue;
        }
        let text = translate(line.text);
        let prefix = measure(&text, F_HINT);
        let suffix_width = measure(&line.suffix, F_HINT);
        let new_width = measure(new, F_HINT);
        let command_width = width - prefix - suffix_width - new_width;
        let code = measure(&line.code, F_MONO).clamp(8, command_width.max(8));
        add_label(&text, F_HINT, left, prefix, false);
        let height = add_label(&line.code, F_MONO, left + prefix, code, false);
        if !line.suffix.is_empty() {
            add_label(&line.suffix, F_HINT, left + prefix + code, suffix_width, true);
        }
        if line.new {
            add_label(new, F_HINT, left + prefix + code + suffix_width, new_width, false);
        }
        page.y += height;
    }
    unsafe { ReleaseDC(Some(parent), dc); }
}

/// ラベルを幅`width`(96dpiの単位)に置いたときの高さ. 実際の書体で折り返して測る.
/// 1字を8pxと見積もると, 日本語の文(1字14〜16px)を1行と見て2行目が切れていた(2026-12-28)
fn label_height(dc: HDC, font: HFONT, dpi: u32, text: &str, width: i32) -> i32 {
    let dpi = dpi.max(96) as i32;
    let px = parts::text_height(dc, text, font, width * dpi / 96);
    ((px * 96 + dpi - 1) / dpi).max(20)
}

/// エラーの欄(スクロールできる)の高さの目安
fn estimate_height(text: &str, width: i32) -> i32 {
    // 長い送り先を表示できるよう, 折り返し分の高さを取る.
    let cols = (width / 8).max(1) as usize;
    20 * text.lines().map(|line| line.chars().count().div_ceil(cols).max(1) as i32).sum::<i32>().max(1)
}

fn add_report(page: &mut Page<'_>, report: &str, ok: bool) {
    let value = report.replace("\r\n", "\n").replace('\n', "\r\n");
    let h = page.m.raw(w!("EDIT"), &value,
        WS_TABSTOP.0 | WS_VSCROLL.0 | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32,
        WINDOW_EX_STYLE(0), -1, F_MONO);
    tint(h, if ok { |p| p.ok } else { |p| p.danger });
    parts::surface(h, if ok { |p| p.ok_bg } else { parts::error_bg });
    let height = (estimate_height(report, BODY_W - 40) + 14).clamp(46, 180);
    page.deco(Kind::Notice(ok), PAD, page.y, BODY_W, height);
    page.at(h, PAD + 10, page.y + 7, BODY_W - 20, height - 14);
    page.y += height + 10;
}

extern "system" fn extension_list_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
        let x = super::loword(lparam.0 as usize) as i16 as i32;
        let y = super::hiword(lparam.0 as usize) as i16 as i32;
        let dpi = unsafe { super::GetDpiForWindow(hwnd) }.max(96);
        if x >= 0 && x < s(parts::EXTENSION_CHECK_W, dpi) {
            if msg == WM_LBUTTONDOWN {
                unsafe {
                    let hit = SendMessageW(hwnd, LB_ITEMFROMPOINT, None, Some(lparam)).0 as usize;
                    let index = super::loword(hit) as usize;
                    let mut rect = RECT::default();
                    let found = SendMessageW(hwnd, LB_GETITEMRECT, Some(WPARAM(index)), Some(LPARAM(&mut rect as *mut RECT as isize))).0;
                    if super::hiword(hit) == 0 && found != LB_ERR as isize && (rect.top..rect.bottom).contains(&y) {
                        let _ = SetFocus(Some(hwnd));
                        let tasks = super::with_settings(|settings| settings.toggle_extension(index)).unwrap_or_default();
                        super::run_tasks(tasks);
                    }
                }
            }
            return LRESULT(0);
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

fn add_field(page: &mut Page<'_>, spec: &SettingSpec, value: &str) -> Field {
    let label = if spec.required { format!("{} *", spec.label) } else { spec.label.clone() };
    let label = page.m.raw_label(&label, F_BODY);
    tint(label, |p| p.text_secondary);
    page.at(label, PAD, page.y + 5, LABEL_W, 22);
    let (x, y, width) = (PAD + LABEL_W + FIELD_GAP, page.y, BODY_W - LABEL_W - FIELD_GAP);
    page.y += CTL_H + 8;
    let mut field = match &spec.kind {
        SettingKind::Choice(choices) => {
            let items: Vec<_> = std::iter::once(String::new()).chain(choices.iter().cloned()).collect();
            let selected = items.iter().position(|choice| choice == value).unwrap_or(0);
            let input = page.m.drop(ID_EXT_FIELD, items, selected);
            page.at(input, x, y, width, CTL_H);
            Field { spec: spec.clone(), input, toggle: None, shown: false }
        }
        kind => {
            let secret = *kind == SettingKind::Secret;
            let button_w = button_w("Show", 64);
            let edit_w = if secret { width - button_w - 8 } else { width };
            let input = page.field(ID_EXT_FIELD, value, if secret { ES_PASSWORD } else { 0 }, x, y, edit_w, CTL_H);
            if let Some(placeholder) = &spec.placeholder {
                let placeholder = WStr::new(placeholder);
                unsafe {
                    SendMessageW(input, EM_SETCUEBANNER, Some(WPARAM(1)), Some(LPARAM(placeholder.pcwstr().0 as isize)));
                }
            }
            let toggle = secret.then(|| {
                let button = page.m.button(ID_EXT_TOGGLE, "Show");
                page.at(button, x + edit_w + 8, y, button_w, CTL_H);
                button
            });
            Field { spec: spec.clone(), input, toggle, shown: false }
        }
    };
    field.set_shown(false);
    field
}

/// 区分の名前. 「Extensions」の訳は拡張子の欄(AIで作る窓)で「拡張子」に使っているので, 区分だけ別に訳す
pub(super) fn section_title() -> String {
    if super::super::i18n::is_ja() { "拡張".into() } else { "Extensions".into() }
}
