//! 設定画面のExtensionsの一覧と, 選んだ拡張の項目.

use super::{
    apply_fonts, button_w, drop_sel, ensure_visible, list_sel, parts, refill_selected, set_raw_text,
    s, storage, text, tint, Maker, Page, Settings, Task, BODY_W, CTL_H, EXTENSIONS_SECTION,
    F_BODY, F_BOLD, F_HEAD, F_HINT, ID_EXTENSIONS, ID_EXT_FIELD, ID_EXT_TOGGLE, ITEM_H, PAD,
    TIMER_EXTENSIONS,
};
use crate::win::dark;
use crate::win::ext::{self, ExtSettings};
use crate::win::lists::Lists;
use crate::win::util::WStr;
use hikidashi_core::config::{Config, ExtensionSetting, ExtensionSettingFile};
use hikidashi_ext::{missing_setting, ExtMeta, Options, SettingKind, SettingSpec};
use std::collections::BTreeMap;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemServices::{SS_LEFT, SS_NOPREFIX};
use windows::Win32::UI::Controls::{EM_GETMODIFY, EM_SETCUEBANNER, EM_SETPASSWORDCHAR};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;

const LABEL_W: i32 = 190;
const FIELD_GAP: i32 = 10;
const LIST_ROWS: i32 = 5;

#[derive(PartialEq, Eq)]
struct Entry {
    name: String,
    meta: Option<ExtMeta>,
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
        set_raw_text(button, if shown { "Hide" } else { "Show" });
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
    entries: Option<Vec<Entry>>,
    selected: Option<usize>,
    fields: Vec<Field>,
    list: HWND,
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
            link, lists, secrets: Options::new(), entries: None, selected: None, fields: vec![],
            list: HWND::default(), base: (0, 0, 0),
        }
    }

    fn selected_entry(&self) -> Option<&Entry> {
        self.entries.as_ref()?.get(self.selected?)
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
        self.entries.iter().flatten().map(|entry| {
            let Some(meta) = &entry.meta else {
                return format!("{}\t\tError", entry.name);
            };
            let status = if missing_setting(
                meta, config.ext.get(&entry.name).unwrap_or(&empty),
                self.secrets.get(&entry.name).unwrap_or(&empty),
            ).is_some() {
                "Needs setup"
            } else {
                "OK"
            };
            let title = meta.title.replace(['\t', '\r', '\n'], " ");
            let keyword = meta.keyword.replace(['\t', '\r', '\n'], " ");
            format!("{title}\t{keyword}\t{status}")
        }).collect()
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
    pub(super) fn load_extensions(&mut self) -> bool {
        let host = self.extensions.link.host();
        // 再読み込み中はホストが古い一覧を返すため, 節を表示している間は
        // 短い間隔で一覧を確認する. 変更がなければ既存の部品は作り直さない.
        unsafe { SetTimer(Some(self.hwnd), TIMER_EXTENSIONS, 300, None); }
        let mut entries = BTreeMap::new();
        if let Some(host) = host {
            for meta in host.list() {
                entries.insert(meta.name.clone(), Some(meta));
            }
            for (name, _) in host.errors() {
                entries.entry(name).or_insert(None);
            }
        }
        let entries: Vec<_> = entries.into_iter().map(|(name, meta)| Entry { name, meta }).collect();
        if self.extensions.entries.as_ref() == Some(&entries) || self.extensions.has_edits(&self.orig) {
            return false;
        }
        let selected = self.extensions.selected_entry()
            .and_then(|old| entries.iter().position(|entry| entry.name == old.name))
            .or_else(|| (!entries.is_empty()).then_some(0));
        if !entries.is_empty() {
            self.extensions.secrets = self.extensions.link.secret_values();
        }
        self.extensions.entries = Some(entries);
        self.remove_extension_controls(0);
        let mut maker = self.extension_maker();
        let mut page = Page::new(&mut maker, PAD, 16, BODY_W);
        let title = page.m.raw_label("Extensions", F_HEAD);
        page.at(title, page.x, page.y, page.w, 30);
        page.y += 40;
        let rows = self.extensions.rows(&self.orig);
        if rows.is_empty() {
            let message = format!("No extensions. Put .js files in {}", ext::user_dir().display());
            let hint = page.m.raw(w!("STATIC"), &message, (SS_LEFT.0 | SS_NOPREFIX.0) as u32, WINDOW_EX_STYLE(0), -1, F_HINT);
            tint(hint, |p| p.text_tertiary);
            page.at(hint, page.x, page.y, page.w, 44);
            page.y += 44;
        } else {
            page.list(ID_EXTENSIONS, &rows, &[BODY_W - 240, 104], &[], LIST_ROWS, vec![]);
        }
        let section = page.finish();
        self.extensions.list = section.pos.last().filter(|_| !rows.is_empty()).map_or(HWND::default(), |p| p.hwnd);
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
        self.remove_extension_controls(controls);
        self.extensions.selected = selected;
        self.extensions.fields.clear();
        if let Some(index) = selected {
            unsafe {
                SendMessageW(self.extensions.list, LB_SETCURSEL, Some(WPARAM(index)), None);
            }
        }
        let mut maker = self.extension_maker();
        let mut page = Page::new(&mut maker, PAD, top, BODY_W);
        if let Some(entry) = self.extensions.selected_entry() {
            let name = entry.meta.as_ref().map_or(entry.name.as_str(), |meta| &meta.title);
            let heading = page.m.raw_label(name, F_BOLD);
            page.at(heading, PAD, page.y, LABEL_W, 24);
            let filename = page.m.raw_label(&format!("{}.js", entry.name), F_HINT);
            tint(filename, |p| p.text_tertiary);
            page.at(filename, PAD + LABEL_W + FIELD_GAP, page.y, BODY_W - LABEL_W - FIELD_GAP, 24);
            page.y += 32;

            let specs = entry.meta.as_ref().map_or(&[][..], |meta| &meta.settings);
            if specs.is_empty() {
                let hint = page.m.raw_label("No settings", F_HINT);
                tint(hint, |p| p.text_tertiary);
                page.at(hint, PAD, page.y, BODY_W, 22);
                page.y += 28;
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
                let note = page.m.raw_label("Secrets are encrypted on this PC.", F_HINT);
                tint(note, |p| p.text_tertiary);
                page.at(note, PAD, page.y, BODY_W, 22);
                page.y += 28;
            }
            self.extensions.fields = fields;
        }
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
        let list = self.extensions.list;
        let top = unsafe { SendMessageW(list, LB_GETTOPINDEX, None, None).0.max(0) as usize };
        refill_selected(list, &self.extensions.rows(&self.orig), list_sel(list));
        unsafe { SendMessageW(list, LB_SETTOPINDEX, Some(WPARAM(top)), None); }
    }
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
