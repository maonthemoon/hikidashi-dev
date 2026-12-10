//! Aliasesのタブ, グループのボタン, 編集時のグループ欄.

use super::*;
use hikidashi_core::aliases::{group_counts, kind_counts, AliasFilter, AliasRow};
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};

pub(super) const SECTION: usize = 7;
pub(super) const ID_TAB: i32 = 604; // 604〜609
pub(super) const ID_GROUP: i32 = 610;
pub(super) const E_GROUP: i32 = 22;

const TABS: [&str; 6] = ["All", "Apps", "Web pages", "Commands", "Files", "Folders"];
const TAB_H: i32 = 30;
const CHIP_H: i32 = 24;
const GAP: i32 = 8;
const COL_W: i32 = 110;

pub(super) struct Pane {
    pub filter: AliasFilter,
    panel: HWND,
    tabs: [HWND; TABS.len()],
    rail: HWND,
    buttons: Vec<(HWND, Option<String>)>,
    header: Section,
    list: Section,
}

impl Pane {
    pub fn new(m: &mut Maker, top: i32) -> Self {
        let mut p = Page::new(m, PAD, top, BODY_W);
        p.title("Aliases");
        p.group("", "Short words that open an app, a web page, a command, a file or a folder.");
        p.deco(Kind::Line, PAD, p.y + TAB_H - 1, BODY_W, 1);
        let tabs = std::array::from_fn(|i| p.m.button(ID_TAB + i as i32, ""));
        let rail = p.m.raw(w!("STATIC"), "", WS_CLIPCHILDREN.0 | WS_HSCROLL.0, WS_EX_CONTROLPARENT, -1, F_BODY);
        unsafe { let _ = SetWindowSubclass(rail, Some(group_rail_proc), 1, 0); }
        dark::scroll_bars(rail);
        let header = p.finish();
        let mut p = Page::new(m, PAD, 0, BODY_W);
        let bar = vec![Bar::Button(ID_ALIAS_ADD, "Add"), Bar::Button(ID_ALIAS_EDIT, "Edit"), Bar::Button(ID_ALIAS_DEL, "Remove")];
        p.list(ID_ALIASES, &[], &[COL_W, COL_W], &["Word", "Kind", "Opens"], 12, bar);
        let list = p.finish();
        let panel = m.parent;
        Self { filter: AliasFilter::default(), panel, tabs, rail, buttons: vec![], header, list }
    }

    pub fn group_at(&self, hwnd: HWND) -> Option<Option<String>> {
        self.buttons.iter().find(|(button, _)| *button == hwnd).map(|(_, name)| name.clone())
    }

    pub fn select_kind(&mut self, kind: Option<AliasKind>) {
        if self.filter.kind != kind {
            self.filter.kind = kind;
            self.filter.group = None;
            unsafe { SetScrollPos(self.rail, SB_HORZ, 0, false); }
        }
    }

    pub fn refresh(&mut self, config: &Config, hinst: windows::Win32::Foundation::HINSTANCE) {
        let counts = kind_counts(config);
        let tab = self.filter.kind.map_or(0, |kind| kind as usize + 1);
        for (i, hwnd) in self.tabs.iter().copied().enumerate() {
            let count = if i == 0 { counts.iter().sum() } else { counts[i - 1] };
            set_raw_text(hwnd, &format!("{} {count}", tr(TABS[i])));
            parts::set_button_style(hwnd, Btn::Tab(i == tab));
        }

        let groups = self.filter.kind.map_or_else(Vec::new, |kind| group_counts(config, kind));
        if self.filter.group.as_deref().is_some_and(|name| !groups.iter().any(|(group, _)| *group == name)) {
            self.filter.group = None;
        }
        let mut buttons = Vec::new();
        if !groups.is_empty() {
            buttons.push((None, format!("{} {}", tr("All"), counts[tab - 1])));
            buttons.extend(groups.into_iter().map(|(name, count)| {
                let label = if name.is_empty() { tr("No group") } else { cell(name) };
                (Some(name.to_owned()), format!("{label} {count}"))
            }));
        }
        if !self.buttons.iter().map(|(_, name)| name).eq(buttons.iter().map(|(name, _)| name)) {
            for (hwnd, _) in self.buttons.drain(..) {
                parts::forget(hwnd);
                unsafe { let _ = DestroyWindow(hwnd); }
            }
            let mut m = Maker { parent: self.rail, hinst, made: vec![] };
            for (name, _) in &buttons {
                let hwnd = m.raw(w!("BUTTON"), "", WS_TABSTOP.0 | WS_VISIBLE.0 | (BS_OWNERDRAW | BS_NOTIFY) as u32, WINDOW_EX_STYLE(0), ID_GROUP, F_BODY);
                self.buttons.push((hwnd, name.clone()));
            }
        }
        for ((hwnd, name), (_, label)) in self.buttons.iter().zip(buttons) {
            set_raw_text(*hwnd, &label);
            parts::set_button_style(*hwnd, Btn::Chip(*name == self.filter.group));
        }
    }

    pub fn section(&self, fonts: &[HFONT; 5], dpi: u32) -> Section {
        let tab_y = self.header.h;
        let mut pos = self.header.pos.clone();
        let mut deco = self.header.deco.clone();
        let mut x = PAD;
        let groups_y = tab_y + TAB_H + GAP;
        let list_y = unsafe {
            let hdc = GetDC(Some(self.panel));
            let tab_widths = widths(hdc, self.tabs, fonts[F_BOLD as usize], dpi, 24);
            let available = BODY_W - 2 * (TABS.len() as i32 - 1);
            let total = tab_widths.iter().sum::<i32>().max(available);
            for (hwnd, width) in self.tabs.iter().zip(tab_widths) {
                let width = width * available / total;
                pos.push(Pos { hwnd: *hwnd, x, y: tab_y, w: width, h: TAB_H });
                x += width + 2;
            }
            let y = if self.buttons.is_empty() {
                groups_y
            } else {
                let widths = widths(hdc, self.buttons.iter().map(|(h, _)| *h), fonts[F_BOLD as usize], dpi, 20);
                let content_w = widths.iter().sum::<i32>() + 6 * (widths.len() as i32 - 1);
                let overflow = content_w > BODY_W;
                let bar = if overflow { logical(GetSystemMetricsForDpi(SM_CYHSCROLL, dpi), dpi) } else { 0 };
                let mut si = SCROLLINFO { cbSize: std::mem::size_of::<SCROLLINFO>() as u32, fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                    nMax: s(content_w, dpi) - 1, nPage: s(BODY_W, dpi) as u32, nPos: scroll_info_x(self.rail).nPos, ..Default::default() };
                si.nPos = SetScrollInfo(self.rail, SB_HORZ, &si, true);
                let _ = ShowScrollBar(self.rail, SB_HORZ, overflow);
                let mut x = 0;
                for ((hwnd, _), w) in self.buttons.iter().zip(widths) {
                    SendMessageW(*hwnd, WM_SETFONT, Some(WPARAM(fonts[F_BODY as usize].0 as usize)), None);
                    let _ = SetWindowPos(*hwnd, None, s(x, dpi) - si.nPos, 0, s(w, dpi), s(CHIP_H, dpi), SWP_NOZORDER | SWP_NOACTIVATE);
                    x += w + 6;
                }
                let h = CHIP_H + bar;
                pos.push(Pos { hwnd: self.rail, x: PAD, y: groups_y, w: BODY_W, h });
                groups_y + h + GAP
            };
            ReleaseDC(Some(self.panel), hdc);
            y
        };

        // Page::listは見出し, LISTBOX, 下のボタンの順で部品を作る.
        let all = self.filter.kind.is_none();
        for (i, mut p) in self.list.pos.iter().copied().enumerate() {
            if i == 1 && !all {
                unsafe { let _ = ShowWindow(p.hwnd, SW_HIDE); }
                continue;
            }
            if i == 2 && !all {
                p.x -= COL_W;
                p.w += COL_W;
            }
            p.y += list_y;
            pos.push(p);
        }
        if self.buttons.is_empty() {
            unsafe { let _ = ShowWindow(self.rail, SW_HIDE); }
        }
        deco.extend(self.list.deco.iter().map(|d| Deco { y: d.y + list_y, ..*d }));
        Section { pos, deco, h: list_y + self.list.h }
    }

    pub fn cells(&self, row: &AliasRow<'_>) -> String {
        let (word, opens) = (cell(row.word), cell(row.opens));
        if self.filter.kind.is_none() {
            format!("{word}\t{}\t{opens}", tr(ALIAS_KINDS[row.kind as usize]))
        } else {
            format!("{word}\t{opens}")
        }
    }

    pub fn columns(&self) -> &'static [i32] {
        if self.filter.kind.is_none() { &[COL_W, COL_W] } else { &[COL_W] }
    }
}

fn cell(value: &str) -> String {
    value.replace(['\t', '\n', '\r', '\0'], " ")
}

fn logical(px: i32, dpi: u32) -> i32 {
    (px * 96 + dpi as i32 - 1) / dpi as i32
}

fn widths(hdc: HDC, buttons: impl IntoIterator<Item = HWND>, font: HFONT, dpi: u32, padding: i32) -> Vec<i32> {
    buttons.into_iter().map(|h| (logical(parts::text_width(hdc, &text(h), font), dpi) + padding).min(BODY_W)).collect()
}

fn scroll_info_x(hwnd: HWND) -> SCROLLINFO {
    let mut si = SCROLLINFO { cbSize: std::mem::size_of::<SCROLLINFO>() as u32, fMask: SIF_ALL, ..Default::default() };
    unsafe { let _ = GetScrollInfo(hwnd, SB_HORZ, &mut si); }
    si
}

fn scroll_groups(hwnd: HWND, si: SCROLLINFO, pos: i32) {
    let pos = pos.clamp(0, (si.nMax - si.nPage as i32 + 1).max(0));
    if pos != si.nPos {
        let next = SCROLLINFO { fMask: SIF_POS, nPos: pos, ..si };
        unsafe {
            SetScrollInfo(hwnd, SB_HORZ, &next, true);
            let _ = ScrollWindow(hwnd, si.nPos - pos, 0, None, None);
        }
    }
}

extern "system" fn group_rail_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        if let Some(result) = common_proc(hwnd, msg, wp, lp) {
            return result;
        }
        match msg {
            WM_COMMAND if hiword(wp.0) as u32 == BN_SETFOCUS => {
                let mut button = RECT::default();
                let mut rail = RECT::default();
                let _ = GetWindowRect(HWND(lp.0 as *mut _), &mut button);
                let _ = GetWindowRect(hwnd, &mut rail);
                let shift = (button.left - rail.left).min(0) + (button.right - rail.right).max(0);
                let si = scroll_info_x(hwnd);
                scroll_groups(hwnd, si, si.nPos + shift);
                LRESULT(0)
            }
            WM_COMMAND => SendMessageW(GetAncestor(hwnd, GA_PARENT), msg, Some(wp), Some(lp)),
            WM_HSCROLL => {
                let si = scroll_info_x(hwnd);
                let step = s(30, GetDpiForWindow(hwnd).max(96));
                let pos = match SCROLLBAR_COMMAND(loword(wp.0) as i32) {
                    SB_LINELEFT => si.nPos - step,
                    SB_LINERIGHT => si.nPos + step,
                    SB_PAGELEFT => si.nPos - si.nPage as i32,
                    SB_PAGERIGHT => si.nPos + si.nPage as i32,
                    SB_THUMBPOSITION | SB_THUMBTRACK => si.nTrackPos,
                    SB_LEFT => 0,
                    SB_RIGHT => si.nMax,
                    _ => si.nPos,
                };
                scroll_groups(hwnd, si, pos);
                LRESULT(0)
            }
            WM_ERASEBKGND => {
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                parts::fill(HDC(wp.0 as *mut _), &rc, pal().bg);
                LRESULT(1)
            }
            _ => DefSubclassProc(hwnd, msg, wp, lp),
        }
    }
}

pub(super) struct GroupField {
    label: Pos,
    combo: Pos,
    choices: [Vec<String>; 5],
    dpi: u32,
}

impl GroupField {
    pub fn new(p: &mut Page<'_>, group: &str, choices: [Vec<String>; 5], dpi: u32) -> Self {
        let (x, y) = p.form("Group");
        let label = *p.out.pos.last().unwrap();
        let hwnd = p.m.raw(w!("COMBOBOX"), "", WS_TABSTOP.0 | WS_VSCROLL.0 | (CBS_DROPDOWN | CBS_AUTOHSCROLL) as u32, WINDOW_EX_STYLE(0), E_GROUP, F_BODY);
        set_raw_text(hwnd, group);
        let combo = Pos { hwnd, x, y, w: CTL_W, h: CTL_H + 160 };
        p.out.pos.push(combo);
        Self { label, combo, choices, dpi }
    }

    pub fn show_kind(&self, kind: usize, y: i32) {
        place(&[self.label, self.combo], 0, y - self.combo.y, self.dpi);
        let value = text(self.combo.hwnd);
        unsafe {
            SendMessageW(self.combo.hwnd, CB_RESETCONTENT, None, None);
            for name in &self.choices[kind] {
                let name = WStr::new(name);
                SendMessageW(self.combo.hwnd, CB_ADDSTRING, None, Some(LPARAM(name.pcwstr().0 as isize)));
            }
        }
        set_raw_text(self.combo.hwnd, &value);
    }
}
