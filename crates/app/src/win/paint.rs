//! 描画(GDI. GPUで描く仕組みは使わない. I1). 一覧, Tabのメニュー, 入力欄の左の印, 下の線の光り(J2b), 状態の行.

use super::icons::glyph;
use super::system::pick_font;
use super::theme::*;
use super::util::{hiword, loword, mix, rgb, wide};
use super::{App, StatusText};
use hikidashi_core::builtin::SysAction;
use hikidashi_core::catalog::Kind;
use hikidashi_core::help;
use hikidashi_core::router::{split_display_name, Action, Icon, Mode, Row, Source, Sym};
use hikidashi_ext::GuidePart;
use std::borrow::Cow;
use std::sync::OnceLock;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::{EM_GETRECT, EM_POSFROMCHAR};
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::WindowsAndMessaging::{GetCaretPos, GetClientRect, SendMessageW, WM_GETFONT};

fn s(v: i32, dpi: u32) -> i32 {
    (v as i64 * dpi as i64 / 96) as i32
}

/// 使うフォント(本文はNoto Sans JPがなければYu Gothic UI. wakudoriと同じ)
pub struct Fonts {
    pub input: HFONT,
    pub name: HFONT,
    pub name_bold: HFONT,
    pub sub: HFONT,
    pub sub_bold: HFONT,
    detail_title: HFONT,
    detail_body: HFONT,
    pub mono: HFONT,
    pub arg_command: HFONT,
    pub arg_command_bold: HFONT,
    pub arg_head: HFONT,
    pub tag: HFONT,
    pub icon: HFONT,
    pub icon_small: HFONT,
}

pub(super) fn body_face() -> &'static str {
    static F: OnceLock<String> = OnceLock::new();
    F.get_or_init(|| pick_font(&["Noto Sans JP", "Yu Gothic UI", "Meiryo UI", "Segoe UI"]))
}

pub(super) fn icon_face() -> &'static str {
    static F: OnceLock<String> = OnceLock::new();
    F.get_or_init(|| pick_font(&["Segoe Fluent Icons", "Segoe MDL2 Assets"]))
}

pub(super) fn font(face: &str, px: i32, weight: i32) -> HFONT {
    let mut lf = LOGFONTW { lfHeight: -px, lfWeight: weight, lfCharSet: DEFAULT_CHARSET, lfQuality: CLEARTYPE_QUALITY, ..Default::default() };
    let w = wide(face);
    let n = w.len().min(lf.lfFaceName.len());
    lf.lfFaceName[..n].copy_from_slice(&w[..n]);
    unsafe { CreateFontIndirectW(&lf) }
}

impl Fonts {
    pub fn new(dpi: u32) -> Fonts {
        let b = body_face();
        Fonts {
            input: font(b, s(INPUT_FONT, dpi), 400),
            name: font(b, s(NAME_FONT, dpi), 400),
            name_bold: font(b, s(NAME_FONT, dpi), 700),
            sub: font(b, s(SUB_FONT, dpi), 400),
            sub_bold: font(b, s(SUB_FONT, dpi), 700),
            detail_title: font(b, s(14, dpi), 700),
            detail_body: font(b, ((27 * dpi + 96) / 192) as i32, 400),
            mono: font("Consolas", s(SUB_FONT, dpi), 400),
            arg_command: font("Consolas", (25 * dpi).div_ceil(192) as i32, 400),
            arg_command_bold: font("Consolas", (25 * dpi).div_ceil(192) as i32, 700),
            arg_head: font(b, s(12, dpi), 400),
            tag: font(b, s(TAG_FONT, dpi), 400),
            icon: font(icon_face(), s(18, dpi), 400),
            icon_small: font(icon_face(), s(15, dpi), 400),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            for f in [self.input, self.name, self.name_bold, self.sub, self.sub_bold, self.mono,
                self.detail_title, self.detail_body, self.arg_command, self.arg_command_bold, self.arg_head,
                self.tag, self.icon, self.icon_small] {
                let _ = DeleteObject(f.into());
            }
        }
    }
}

/// 入力欄の地の色の筆. ライトとダークで1本ずつ作って使い回す(K39)
pub fn brush_bg() -> HBRUSH {
    static LIGHT_B: OnceLock<isize> = OnceLock::new();
    static DARK_B: OnceLock<isize> = OnceLock::new();
    let b = if is_dark() { &DARK_B } else { &LIGHT_B };
    HBRUSH(*b.get_or_init(|| unsafe { CreateSolidBrush(rgb(pal().bg)).0 as isize }) as *mut _)
}

/// 入力欄の色(WM_CTLCOLOREDIT)
pub fn edit_colors(hdc: HDC) -> HBRUSH {
    unsafe {
        SetTextColor(hdc, rgb(pal().text));
        SetBkColor(hdc, rgb(pal().bg));
    }
    brush_bg()
}

fn fill(hdc: HDC, rc: &RECT, color: u32) {
    unsafe {
        let b = CreateSolidBrush(rgb(color));
        FillRect(hdc, rc, b);
        let _ = DeleteObject(b.into());
    }
}

fn round_fill(hdc: HDC, rc: &RECT, r: i32, color: u32) {
    unsafe {
        let b = CreateSolidBrush(rgb(color));
        let p = CreatePen(PS_SOLID, 1, rgb(color));
        let ob = SelectObject(hdc, b.into());
        let op = SelectObject(hdc, p.into());
        let _ = RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, r, r);
        SelectObject(hdc, ob);
        SelectObject(hdc, op);
        let _ = DeleteObject(b.into());
        let _ = DeleteObject(p.into());
    }
}

pub(super) fn text_width(hdc: HDC, f: HFONT, t: &str) -> i32 {
    if t.is_empty() {
        return 0;
    }
    let w: Vec<u16> = t.encode_utf16().collect();
    let mut sz = SIZE::default();
    unsafe {
        let old = SelectObject(hdc, f.into());
        let _ = GetTextExtentPoint32W(hdc, &w, &mut sz);
        SelectObject(hdc, old);
    }
    sz.cx
}

fn text_height(hdc: HDC, f: HFONT) -> i32 {
    let mut tm = TEXTMETRICW::default();
    unsafe {
        let old = SelectObject(hdc, f.into());
        let _ = GetTextMetricsW(hdc, &mut tm);
        SelectObject(hdc, old);
    }
    tm.tmHeight
}

/// 空の文字は渡さない(空のVecの先頭は無効な場所で, DrawTextWの中で落ちる. K51)
fn draw_text(hdc: HDC, f: HFONT, t: &str, color: u32, rc: &mut RECT, flags: DRAW_TEXT_FORMAT) {
    if t.is_empty() {
        return;
    }
    let mut w: Vec<u16> = t.encode_utf16().collect();
    unsafe {
        let old = SelectObject(hdc, f.into());
        SetTextColor(hdc, rgb(color));
        DrawTextW(hdc, &mut w, rc, flags | DT_NOPREFIX | DT_SINGLELINE);
        SelectObject(hdc, old);
    }
}

/// 一致した文字を太字にして名前を描く(J7). 入りきらなければ中ほどを「…」にする.
fn draw_name(hdc: HDC, app: &App, name: &str, positions: &[u32], x: i32, y: i32, max_w: i32, color: u32, all_bold: bool, accent_match: bool) {
    if max_w <= 0 || name.is_empty() {
        return;
    }
    let len = name.chars().count();
    let mut bold = vec![all_bold; len];
    for &i in positions {
        if let Some(b) = bold.get_mut(i as usize) {
            *b = true;
        }
    }
    let fonts = [app.fonts.name, app.fonts.name_bold];
    let measure = |limit| {
        let (head, tail) = split_display_name(name, limit);
        let ellipsis = tail.map(|_| ('…', false));
        let tail = tail.unwrap_or_default();
        let head = head.chars().zip(bold.iter().copied());
        let tail = tail.chars().zip(bold[len - tail.chars().count()..].iter().copied());
        let mut runs: Vec<(String, bool, i32)> = Vec::new();
        for (c, b) in head.chain(ellipsis).chain(tail) {
            match runs.last_mut() {
                Some((text, same, _)) if *same == b => text.push(c),
                _ => runs.push((c.to_string(), b, 0)),
            }
        }
        let mut total = 0;
        for (text, b, width) in &mut runs {
            *width = text_width(hdc, fonts[usize::from(*b)], text);
            total += *width;
        }
        (runs, total)
    };
    let (mut runs, total) = measure(len);
    if total > max_w {
        let (mut low, mut high) = (0, len - 1);
        runs.clear();
        while low < high {
            let mid = low + (high - low).div_ceil(2);
            let (candidate, width) = measure(mid);
            if width <= max_w {
                low = mid;
                runs = candidate;
            } else {
                high = mid - 1;
            }
        }
    }
    let mut cx = x;
    for (text, b, width) in runs {
        let ink = if b && accent_match { pal().accent_text } else { color };
        draw_run(hdc, &text, fonts[usize::from(b)], cx, y, ink);
        cx += width;
    }
}

/// 異なる太さの文字を続けて描く. 全部が入らないときは「…」の幅を取ってから切る.
fn draw_runs(hdc: HDC, runs: &[(&str, HFONT, u32)], normal: HFONT, x: i32, y: i32, max_w: i32, color: u32, clip_left: bool) {
    let widths: Vec<_> = runs.iter().map(|&(t, font, _)| text_width(hdc, font, t)).collect();
    let total: i32 = widths.iter().sum();
    let ell = "…";
    let ell_w = text_width(hdc, normal, ell);
    let clipped = total > max_w;
    let mut limit = if clipped { max_w - ell_w } else { max_w };
    if limit < 0 {
        return;
    }
    let mut cx = x;
    let mut skip = 0;
    if clipped && clip_left {
        draw_run(hdc, ell, normal, cx, y, color);
        cx += ell_w;
        skip = total - limit;
    }
    for (&(t, font, ink), width) in runs.iter().zip(widths) {
        let mut part = t;
        let mut w = width;
        if skip > 0 {
            if width <= skip {
                skip -= width;
                continue;
            }
            let available = width - skip;
            let starts: Vec<_> = t.char_indices().map(|(i, _)| i).collect();
            let first = starts.partition_point(|&i| text_width(hdc, font, &t[i..]) > available);
            part = &t[starts.get(first).copied().unwrap_or(t.len())..];
            w = text_width(hdc, font, part);
            skip = 0;
        }
        while w > limit {
            let Some((i, _)) = part.char_indices().next_back() else { break };
            part = &part[..i];
            w = text_width(hdc, font, part);
        }
        if !part.is_empty() {
            draw_run(hdc, part, font, cx, y, ink);
        }
        cx += w;
        limit -= w;
        if !clip_left && part.len() < t.len() {
            break;
        }
    }
    if clipped && !clip_left {
        draw_run(hdc, ell, normal, cx, y, color);
    }
}

fn draw_run(hdc: HDC, text: &str, font: HFONT, x: i32, y: i32, color: u32) {
    let w: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        SetTextColor(hdc, rgb(color));
        let old = SelectObject(hdc, font.into());
        let _ = TextOutW(hdc, x, y, &w);
        SelectObject(hdc, old);
    }
}

fn kind_glyph(k: Kind) -> char {
    match k {
        Kind::App => glyph::OPEN,
        Kind::File => glyph::FILE,
        Kind::Folder => glyph::FOLDER,
        Kind::Bookmark => glyph::BOOKMARK,
        Kind::Window => glyph::WINDOW,
        Kind::Process => glyph::KILL,
        Kind::Setting => glyph::SETTING,
        Kind::System => glyph::POWER,
        Kind::Command => glyph::COMMAND,
    }
}

/// 機能ごとの線のアイコン(K74. Segoe Fluent Icons / Segoe MDL2 Assets の文字)
fn sym_glyph(s: Sym) -> char {
    match s {
        Sym::Apps => '\u{E71D}',
        Sym::Files => glyph::FOLDER,
        Sym::Bookmark => glyph::BOOKMARK,
        Sym::Kill => glyph::KILL,
        Sym::Wsl => glyph::COMMAND,
        Sym::Box => '\u{E7B8}',
        Sym::Globe => glyph::GLOBE,
        Sym::Chat => glyph::CHAT,
        Sym::Clipboard => '\u{E77F}',
        Sym::Save => '\u{E74E}',
        Sym::Add => '\u{E710}',
        Sym::Calendar => glyph::CALENDAR,
        Sym::Lock => '\u{E72E}',
        Sym::Sleep => '\u{E708}',
        Sym::Trash => '\u{E74D}',
        Sym::Restart => '\u{E777}',
        Sym::Power => glyph::POWER,
        Sym::SignOut => '\u{E748}',
        Sym::Settings => glyph::SETTING,
        Sym::Display => '\u{E7F4}',
        Sym::Reload => '\u{E72C}',
        Sym::Search => '\u{E721}',
        Sym::Help => '\u{E897}',
        Sym::Keyboard => '\u{E765}',
        Sym::Command => glyph::COMMAND,
        Sym::Extension => glyph::CODE,
        Sym::Dict => '\u{E82D}',
        Sym::History => '\u{E823}',
        Sym::Edit => '\u{E70F}',
    }
}

fn draw_glyph(hdc: HDC, app: &App, g: char, x: i32, y: i32, size: i32, color: u32, small: bool) {
    let mut rc = RECT { left: x, top: y, right: x + size, bottom: y + size };
    draw_text(hdc, if small { app.fonts.icon_small } else { app.fonts.icon }, &g.to_string(), color, &mut rc, DT_CENTER | DT_VCENTER);
}

/// 入力欄の左の印(K3)の幅
fn chip_width(app: &App) -> i32 {
    unsafe {
        let hdc = GetDC(Some(app.hwnd));
        let (name, prefix) = chip_label(app);
        let font = app.fonts.tag;
        let mut w = text_width(hdc, font, name) + 2 * s(8, app.dpi);
        if !prefix.is_empty() {
            w += text_width(hdc, font, " ") + text_width(hdc, font, prefix);
        }
        ReleaseDC(Some(app.hwnd), hdc);
        if app.kind_actions.arguments.is_some() { w.min(s(WIDTH / 2, app.dpi)) } else { w }
    }
}

fn chip_label(app: &App) -> (&str, &str) {
    if app.capture {
        return ("hotkey", "");
    }
    if let Some(prompt) = &app.kind_actions.arguments {
        return (&prompt.chip_title, &prompt.progress);
    }
    app.mode.chip_label(&app.config.prefix)
}

pub(super) fn chip_rect(app: &App) -> RECT {
    let left = s(PAD_X, app.dpi);
    let height = s(26, app.dpi);
    let top = (s(INPUT_H, app.dpi) - height) / 2;
    RECT { left, top, right: left + chip_width(app), bottom: top + height }
}

fn draw_mode_chip(hdc: HDC, app: &App) {
    let d = app.dpi;
    let p = pal();
    let mut rc = chip_rect(app);
    let radius = s(6, d);
    let hover = app.chip_hover && !app.capture;
    let open = app.mode_ring.is_some();
    let neutral = app.mode == Mode::All && !app.capture && app.kind_actions.arguments.is_none();
    if hover || open {
        let offset = s(if open { 4 } else { 3 }, d);
        let outer = RECT { left: rc.left - offset, top: rc.top - offset, right: rc.right + offset, bottom: rc.bottom + offset };
        super::parts::round_outline(hdc, &outer, radius + offset, s(2, d), p.accent, false);
    }
    let color = if open {
        super::parts::round(hdc, &rc, radius, Some((p.accent, s(2, d))), p.bg);
        p.accent_text
    } else if neutral {
        if hover {
            round_fill(hdc, &rc, radius, p.bg_subtle);
        }
        let border = if is_dark() { p.border } else { 0xC4C1B6 };
        super::parts::round_outline(hdc, &rc, radius, s(1, d).max(1), border, false);
        if hover { p.text } else { p.text_tertiary }
    } else {
        round_fill(hdc, &rc, radius, p.bg_muted);
        p.text
    };
    let (name, prefix) = chip_label(app);
    let font = app.fonts.tag;
    if prefix.is_empty() {
        draw_text(hdc, font, name, color, &mut rc, DT_CENTER | DT_VCENTER | DT_END_ELLIPSIS);
    } else {
        let padding = s(8, d);
        rc.left += padding;
        rc.right -= padding;
        let gap = text_width(hdc, font, " ");
        let name_right = (rc.left + text_width(hdc, font, name)).min(rc.right - text_width(hdc, font, prefix) - gap);
        let mut name_rect = RECT { right: name_right, ..rc };
        draw_text(hdc, font, name, color, &mut name_rect, DT_VCENTER | DT_END_ELLIPSIS);
        rc.left = name_right + gap;
        let prefix_color = if open { mix(p.accent_text, p.bg, 0.55) } else { p.text_tertiary };
        draw_text(hdc, font, prefix, prefix_color, &mut rc, DT_VCENTER | DT_END_ELLIPSIS);
    }
}

/// 入力欄の下の線の場所. 書く窓(K22)では下の案内の上
fn line_rect(app: &App, width: i32, height: i32) -> RECT {
    let y = if app.composing() { height - s(STATUS_H, app.dpi) - s(2, app.dpi) } else { s(INPUT_H, app.dpi) - s(2, app.dpi) };
    RECT { left: 0, top: y, right: width, bottom: y + s(2, app.dpi) }
}

pub fn invalidate_line(app: &App) {
    unsafe {
        let mut rc = RECT::default();
        let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(app.hwnd, &mut rc);
        let lr = line_rect(app, rc.right, rc.bottom);
        let _ = InvalidateRect(Some(app.hwnd), Some(&lr), false);
    }
}

fn icon_of(row: &Row) -> (Option<String>, char) {
    let path = match &row.icon {
        Icon::Path(p) => Some(p.clone()),
        Icon::Kind(Kind::Folder) => Some(super::icons::FOLDER_KEY.to_string()),
        _ => None,
    };
    (path, line_glyph(&row.icon, row.tag() == "folder"))
}

pub(super) fn line_glyph(icon: &Icon, is_folder: bool) -> char {
    match icon {
        Icon::Path(_) if is_folder => glyph::FOLDER,
        Icon::Path(_) => glyph::FILE,
        Icon::Kind(k) => kind_glyph(*k),
        Icon::Calc => glyph::CALC,
        Icon::ChatGpt => glyph::CHAT,
        Icon::Google => glyph::GLOBE,
        Icon::Web => glyph::LINK,
        Icon::Favicon(_) => glyph::BOOKMARK,
        Icon::Clip => glyph::COPY,
        Icon::Calendar => glyph::CALENDAR,
        Icon::Symbol(s) => sym_glyph(*s),
    }
}

/// キーワードのタグ(K74): 角の丸い地に`cal`と, 空白を打つ印(`␣`の形を線で描く. `space`のときだけ. K85). 右端を`right`にそろえ, 左端を返す
fn draw_keyword_chip(hdc: HDC, app: &App, kw: &str, space: bool, right: i32, y: i32, rh: i32, selected: bool) -> i32 {
    let d = app.dpi;
    let tw = text_width(hdc, app.fonts.tag, kw);
    let (gap, mark, padx) = if space { (s(5, d), s(9, d), s(7, d)) } else { (0, 0, s(7, d)) };
    let cw = padx + tw + gap + mark + padx;
    let ch = s(22, d);
    let top = y + (rh - ch) / 2;
    let crc = RECT { left: right - cw, top, right, bottom: top + ch };
    let bg = if selected { pal().bg } else { mix(pal().bg, pal().accent, 0.10) };
    round_fill(hdc, &crc, s(6, d), bg);
    let mut trc = RECT { left: crc.left + padx, top: crc.top, right: crc.left + padx + tw, bottom: crc.bottom };
    draw_text(hdc, app.fonts.tag, kw, pal().accent_text, &mut trc, DT_VCENTER | DT_LEFT);
    if !space {
        return crc.left;
    }
    // 空白の印: 下の横線と, 両端の短い縦線
    let (mx, my, t) = (crc.left + padx + tw + gap, crc.top + ch / 2 + s(3, d), s(1, d).max(1));
    let h = s(3, d);
    let c = mix(pal().accent_text, bg, 0.35);
    fill(hdc, &RECT { left: mx, top: my, right: mx + mark, bottom: my + t }, c);
    fill(hdc, &RECT { left: mx, top: my - h, right: mx + t, bottom: my + t }, c);
    fill(hdc, &RECT { left: mx + mark - t, top: my - h, right: mx + mark, bottom: my + t }, c);
    crc.left
}

pub fn paint(app: &mut App) {
    let _d = super::diag::doing("paint");
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(app.hwnd, &mut ps);
        let mut rc = RECT::default();
        let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(app.hwnd, &mut rc);
        let (w, h) = (rc.right, rc.bottom);
        // ちらつかないよう, 裏で描いてから写す
        let mem = CreateCompatibleDC(Some(hdc));
        let bmp = CreateCompatibleBitmap(hdc, w, h);
        let old_bmp = SelectObject(mem, bmp.into());
        SetBkMode(mem, TRANSPARENT);
        fill(mem, &rc, pal().bg);
        let d = app.dpi;

        if app.composing() {
            paint_compose(mem, app, w, h);
            let _ = BitBlt(hdc, 0, 0, w, h, Some(mem), 0, 0, SRCCOPY);
            SelectObject(mem, old_bmp);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem);
            let _ = EndPaint(app.hwnd, &ps);
            return;
        }

        draw_mode_chip(mem, app);

        // 入力欄の下の線. 打つたびに一瞬クレイ色に光る(J2b)
        let lr = line_rect(app, w, h);
        let base = RECT { left: 0, top: lr.bottom - s(1, d).max(1), right: w, bottom: lr.bottom };
        fill(mem, &lr, pal().bg);
        fill(mem, &base, pal().border_faint);
        if let Some(g) = app.glow {
            let e = g.elapsed().as_secs_f32() * 1000.0;
            let k = if e < 80.0 { e / 80.0 } else { 1.0 - (e - 80.0) / 600.0 };
            if k > 0.0 {
                fill(mem, &lr, mix(pal().border_faint, pal().accent, k));
            }
        }

        let mut y = s(INPUT_H, d);
        let pad = s(LIST_PAD, d);
        if let Some(menu) = &app.menu {
            let mut trc = RECT { left: s(PAD_X, d), top: y + s(6, d), right: w - s(PAD_X, d), bottom: y + s(MENU_TITLE_H, d) };
            draw_text(mem, app.fonts.sub, &menu.title, pal().text_tertiary, &mut trc, DT_VCENTER | DT_END_ELLIPSIS);
            y += s(MENU_TITLE_H, d) + pad;
            for (i, it) in menu.items.iter().enumerate() {
                if menu.actions_start == Some(i) {
                    let top = y + s(4, d);
                    let mut heading = RECT { left: s(PAD_X, d), top, right: w - s(PAD_X, d), bottom: y + s(MENU_TITLE_H, d) };
                    fill(mem, &RECT { bottom: top + 1, ..heading }, pal().border_faint);
                    if !matches!(menu.row.action, Action::Dict(_)) {
                        draw_text(mem, app.fonts.sub, "Your actions", pal().text_tertiary, &mut heading, DT_VCENTER | DT_END_ELLIPSIS);
                    }
                    y += s(MENU_TITLE_H, d);
                }
                if menu.refresh_start == Some(i) {
                    let top = y + s(LIST_SEPARATOR_H / 2, d);
                    fill(mem, &RECT { left: s(PAD_X, d), top, right: w - s(PAD_X, d), bottom: top + 1 }, pal().border_faint);
                    y += s(LIST_SEPARATOR_H, d);
                }
                let rr = RECT { left: pad, top: y, right: w - pad, bottom: y + s(ROW_H, d) };
                if i == menu.sel {
                    draw_selected_row(mem, &rr, d);
                }
                let isz = s(ICON, d);
                draw_glyph(mem, app, it.glyph, pad + s(12, d), y + (s(ROW_H, d) - isz) / 2, isz, pal().text_secondary, true);
                let mut label = RECT { left: row_text_left(pad, d), right: rr.right - s(12, d), ..rr };
                if !it.key.is_empty() {
                    let mut key_rect = label;
                    draw_text(mem, app.fonts.sub, &it.key, pal().text_tertiary, &mut key_rect, DT_VCENTER | DT_RIGHT | DT_END_ELLIPSIS);
                    label.right -= text_width(mem, app.fonts.sub, &it.key) + s(12, d);
                }
                draw_text(mem, app.fonts.name, &it.label, pal().text, &mut label, DT_VCENTER | DT_END_ELLIPSIS);
                y += s(ROW_H, d);
            }
            y += pad;
            let mut frc = RECT { left: s(PAD_X, d), top: y, right: w - s(PAD_X, d), bottom: y + s(STATUS_H, d) };
            let started = app.kind_actions.hide_at.and(app.message.as_ref()).map(|(text, _)| text.as_str());
            if started.is_some() {
                fill(mem, &RECT { left: 0, top: y, right: w, bottom: frc.bottom }, pal().bg_subtle);
            }
            fill(mem, &RECT { left: 0, top: y, right: w, bottom: y + 1 }, pal().border_faint);
            if let Some(error) = app.dict_line_error() {
                draw_text(mem, app.fonts.sub, &error.skipped_message(), pal().danger, &mut frc, DT_VCENTER | DT_END_ELLIPSIS);
            } else {
                draw_text(mem, app.fonts.sub, started.unwrap_or("Enter Run    ← Back"), if started.is_some() { pal().text } else { pal().text_tertiary }, &mut frc, DT_VCENTER | DT_END_ELLIPSIS);
            }
        } else if let Some(heading) = app.inline_argument_heading() {
            let mut heading_rect = RECT { left: s(PAD_X, d), top: y, right: w - s(PAD_X, d), bottom: y + s(ARG_HEAD_H, d) - s(2, d) };
            draw_text(mem, app.fonts.arg_head, &heading, pal().text_tertiary, &mut heading_rect, DT_BOTTOM | DT_END_ELLIPSIS);
            draw_argument_rows(mem, app, y + s(ARG_HEAD_H, d) + pad, pad, w);
        } else if let Some(prompt) = &app.kind_actions.arguments {
            if let Some((row, index)) = prompt.row() {
                let row = row.clone();
                draw_row(mem, app, &row, Some(index), false, pad, y + pad, w);
                y += s(ROW_H, d);
            }
            draw_argument_rows(mem, app, y + pad, pad, w);
        } else if let Some(confirm) = &app.kind_actions.confirmation {
            let row = confirm.row.clone();
            draw_row(mem, app, &row, None, true, pad, y + pad, w);
            let confirm = app.kind_actions.confirmation.as_ref().unwrap();
            draw_script_preview(mem, app, confirm, y + pad + s(ROW_H, d), w);
        } else if app.ext.permission.is_some() {
            if let Some(row) = app.rows.first().cloned() {
                draw_row(mem, app, &row, None, true, pad, y + pad, w);
            }
            draw_permission_preview(mem, app, app.ext.permission.as_ref().unwrap(), y + pad + s(ROW_H, d), w);
        } else if !app.rows.is_empty() {
            let list_width = app.body_list_width(w);
            y += pad;
            let vis = app.visible_rows();
            let top = app.top;
            let rows: Vec<Row> = app.rows[top..top + vis].to_vec();
            let list_top = y;
            for (i, row) in rows.iter().enumerate() {
                draw_row(mem, app, row, Some(top + i), top + i == app.sel && !app.nothing_selected(), pad, y, list_width);
                y += s(ROW_H, d);
            }
            // 画面の外に行があるときは, 右端に細いスクロールの印を描く(C2)
            let max_top = app.max_top();
            if max_top > 0 && vis > 0 {
                let track = (vis as i32) * s(ROW_H, d);
                let thumb = (track * vis as i32 / app.rows.len() as i32).max(s(16, d));
                let ty = list_top + (track - thumb) * top as i32 / max_top as i32;
                let bw = s(3, d).max(2);
                let x = list_width - s(4, d) - bw / 2;
                round_fill(mem, &RECT { left: x, top: ty, right: x + bw, bottom: ty + thumb }, bw, pal().border);
            }
            y += pad;
        }

        // 状態の行(索引を作っている, 設定の書き間違い, エラーなど)
        if app.menu.is_none() {
            let status = app.status_text();
            if let Some((title, result)) = app.ext_detail.panel() {
                let bottom = h - if status.is_some() { s(STATUS_H, d) } else { 0 };
                let panel = RECT { left: app.body_list_width(w), top: s(INPUT_H, d), right: w, bottom };
                draw_detail(mem, app, panel, title, result);
            }
            if let Some(status) = status {
                let top = h - s(STATUS_H, d);
                if let Some((file, args)) = app.argument_command() {
                    draw_argument_command(mem, app, top, w, file, &args);
                }
                fill(mem, &RECT { left: 0, top, right: w, bottom: h }, pal().bg_subtle);
                let mut src = RECT { left: s(PAD_X, d), top, right: w - s(PAD_X, d), bottom: h };
                match status {
                    StatusText::Message(text, error) => {
                        draw_text(mem, app.fonts.sub, &text, if error { pal().danger } else { pal().text_tertiary }, &mut src, DT_VCENTER | DT_END_ELLIPSIS);
                    }
                    StatusText::ExtRunning(text, frame) => {
                        let size = s(14, d);
                        draw_spinner(mem, src.left, top + (h - top - size) / 2, size, frame, d);
                        src.left += size + s(8, d);
                        draw_text(mem, app.fonts.sub, &text, pal().text_tertiary, &mut src, DT_VCENTER | DT_END_ELLIPSIS);
                    }
                    StatusText::ExtResult(text, error) => {
                        draw_text(mem, app.fonts.sub, text, result_color(error), &mut src, DT_VCENTER | DT_END_ELLIPSIS);
                    }
                    StatusText::Shortcuts(hints) => { draw_shortcuts(mem, app.fonts.sub, src, &hints); }
                    StatusText::FileNotice(hints, text, error) => {
                        if !hints.is_empty() {
                            src.left = draw_shortcuts(mem, app.fonts.sub, src, &hints) + s(14, d);
                        }
                        if src.left < src.right {
                            draw_text(mem, app.fonts.sub, text, result_color(error), &mut src, DT_RIGHT | DT_VCENTER | DT_END_ELLIPSIS);
                        }
                    }
                }
            }
        }
        let _ = y;

        let _ = BitBlt(hdc, 0, 0, w, h, Some(mem), 0, 0, SRCCOPY);
        SelectObject(mem, old_bmp);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        let _ = EndPaint(app.hwnd, &ps);
    }
}

fn draw_detail(hdc: HDC, app: &App, panel: RECT, title: &str, result: Option<&Result<String, String>>) {
    let d = app.dpi;
    let p = pal();
    fill(hdc, &panel, p.card);
    fill(hdc, &RECT { right: panel.left + s(1, d).max(1), ..panel }, p.border_faint);
    let mut body = RECT {
        left: panel.left + s(18, d), top: panel.top + s(14, d),
        right: panel.right - s(18, d), bottom: panel.bottom - s(14, d),
    };
    if body.left >= body.right || body.top >= body.bottom {
        return;
    }
    let mut heading = RECT { bottom: body.top + text_height(hdc, app.fonts.detail_title), ..body };
    draw_text(hdc, app.fonts.detail_title, title, p.text, &mut heading, DT_TOP | DT_END_ELLIPSIS);
    body.top = heading.bottom + s(6, d);
    let (text, color) = match result {
        Some(Ok(text)) => (text.as_str(), p.text_secondary),
        Some(Err(reason)) => (reason.as_str(), if is_dark() { p.danger } else { 0xB53333 }),
        None => ("Loading…", p.text_tertiary),
    };
    let line_height = ((2295 * d + 4800) / 9600) as i32; // 13.5px × 1.7
    draw_detail_lines(hdc, app.fonts.detail_body, text, color, body, line_height);
}

fn draw_detail_lines(hdc: HDC, font: HFONT, text: &str, color: u32, body: RECT, line_height: i32) {
    let mut y = body.top + (line_height - text_height(hdc, font)) / 2;
    unsafe {
        let old = SelectObject(hdc, font.into());
        SetTextColor(hdc, rgb(color));
        'paragraphs: for paragraph in text.lines() {
            let line: Vec<u16> = paragraph.split_whitespace().collect::<Vec<_>>().join(" ").encode_utf16().collect();
            let mut rest = line.as_slice();
            loop {
                if y >= body.bottom {
                    break 'paragraphs;
                }
                let n = detail_line_len(hdc, rest, body.right - body.left);
                if n > 0 {
                    let _ = ExtTextOutW(hdc, body.left, y, ETO_CLIPPED, Some(&body), PCWSTR(rest.as_ptr()), n as u32, None);
                }
                y += line_height;
                rest = &rest[n..];
                if rest.first() == Some(&32) {
                    rest = &rest[1..];
                }
                if rest.is_empty() {
                    break;
                }
            }
        }
        SelectObject(hdc, old);
    }
}

fn detail_line_len(hdc: HDC, text: &[u16], width: i32) -> usize {
    if text.is_empty() {
        return 0;
    }
    let mut fit = 0;
    unsafe {
        let _ = GetTextExtentExPointW(hdc, PCWSTR(text.as_ptr()), text.len() as i32, width, Some(&mut fit), None, &mut SIZE::default());
    }
    let mut n = fit.clamp(1, text.len() as i32) as usize;
    if n < text.len() && (0xDC00..=0xDFFF).contains(&text[n]) {
        n = if n == 1 { 2 } else { n - 1 };
    }
    if n < text.len() && text[n] != 32 {
        // スペースのある文は単語の手前で折り返す. 長い単語や日本語は幅に合わせる.
        n = text[..n].iter().rposition(|&c| c == 32).unwrap_or(n);
    }
    n
}

fn draw_argument_rows(hdc: HDC, app: &mut App, mut y: i32, pad: i32, width: i32) {
    let Some(view) = &app.kind_actions.candidates else { return };
    let (rows, selected, recent) = (view.rows.rows.clone(), view.sel, view.rows.recent);
    let d = app.dpi;
    if recent > 0 {
        let mut heading = RECT { left: s(PAD_X, d), top: y, right: width - s(PAD_X, d), bottom: y + s(ARG_HEAD_H, d) };
        draw_text(hdc, app.fonts.arg_head, "Recent", pal().text_tertiary, &mut heading, DT_VCENTER | DT_END_ELLIPSIS);
        y = heading.bottom;
    }
    for (index, row) in rows.iter().enumerate() {
        draw_row(hdc, app, row, None, index == selected, pad, y, width);
        y += s(ROW_H, d);
    }
}

fn draw_argument_command(hdc: HDC, app: &App, bottom: i32, width: i32, file: &str, args: &[(String, bool)]) {
    let d = app.dpi;
    let p = pal();
    let top = bottom - s(ARG_COMMAND_H - 2, d);
    fill(hdc, &RECT { left: 0, top, right: width, bottom: top + 1 }, p.border_faint);
    let dim = if is_dark() { p.text_tertiary } else { 0xA19F97 };
    let regular = app.fonts.arg_command;
    let mut segments = vec![(file, regular, p.text_secondary)];
    for (arg, filled) in args {
        segments.push((" ", regular, p.text_secondary));
        let (font, color) = if *filled { (app.fonts.arg_command_bold, p.text) } else { (regular, dim) };
        segments.push((arg.as_str(), font, color));
    }
    let x = s(PAD_X, d);
    let y = top + (bottom - top - text_height(hdc, regular)) / 2;
    draw_runs(hdc, &segments, regular, x, y, width - 2 * x, p.text_secondary, false);
}

pub(super) fn draw_argument_overlay(edit: HWND, text: &str, suffix: &str, hint: Option<&str>, small: HFONT) {
    unsafe {
        let mut rc = RECT::default();
        SendMessageW(edit, EM_GETRECT, None, Some(super::LPARAM(&mut rc as *mut _ as isize)));
        let hdc = GetDC(Some(edit));
        let font = HFONT(SendMessageW(edit, WM_GETFONT, None, None).0 as *mut _);
        if let Some(last) = text.chars().next_back() {
            let i = text.encode_utf16().count() - last.len_utf16();
            // EDITではEM_POSFROMCHARに末尾の次の位置を渡せない.
            let mut caret = POINT::default();
            if GetFocus() == edit && GetCaretPos(&mut caret).is_ok() {
                rc.left = caret.x + 1;
                rc.top = caret.y;
            } else {
                let pos = SendMessageW(edit, EM_POSFROMCHAR, Some(WPARAM(i)), None).0 as usize;
                if pos as isize == -1 {
                    ReleaseDC(Some(edit), hdc);
                    return;
                }
                rc.left = loword(pos) as i16 as i32 + text_width(hdc, font, &last.to_string()) + 1;
                rc.top = hiword(pos) as i16 as i32;
            }
        }
        let dim = if is_dark() { 0x717068 } else if hint.is_some() { 0xB3B0A7 } else { 0xA19F97 };
        let hidden = windows::Win32::UI::WindowsAndMessaging::HideCaret(Some(edit)).is_ok();
        SetBkMode(hdc, TRANSPARENT);
        if let Some(hint) = hint {
            let dpi = windows::Win32::UI::HiDpi::GetDpiForWindow(edit);
            let width = text_width(hdc, small, hint);
            if rc.left + s(8, dpi) + width < rc.right {
                let mut hint_rect = RECT { left: rc.right - width, ..rc };
                draw_text(hdc, small, hint, pal().text_tertiary, &mut hint_rect, DT_VCENTER | DT_RIGHT);
                rc.right = hint_rect.left - s(8, dpi);
            }
        }
        if rc.left < rc.right {
            draw_text(hdc, font, suffix, dim, &mut rc, DT_TOP | DT_END_ELLIPSIS);
        }
        ReleaseDC(Some(edit), hdc);
        if hidden {
            let _ = windows::Win32::UI::WindowsAndMessaging::ShowCaret(Some(edit));
        }
    }
}

/// 許可の箱とスクリプトの確認の箱の字の書き方(X48)
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PreviewStyle {
    Text,
    Code,
    Suffix,
    Mono,
}

/// 折り返したあとの1行. `item`は元の行の番号(`New`の色を元の行ごとに塗るため)
pub(super) struct PreviewLine {
    pieces: Vec<hikidashi_core::wrap::Piece<PreviewStyle>>,
    item: usize,
    new: bool,
}

fn preview_font(app: &App, style: PreviewStyle) -> HFONT {
    match style {
        PreviewStyle::Text | PreviewStyle::Suffix => app.fonts.sub,
        PreviewStyle::Code | PreviewStyle::Mono => app.fonts.mono,
    }
}

/// 箱の中の字を置ける幅(窓の幅`w`から両側の余白を引く)
pub(super) fn preview_text_width(app: &App, w: i32) -> i32 {
    w - 2 * s(PAD_X, app.dpi) - 2 * s(SCRIPT_PREVIEW_PAD, app.dpi)
}

/// 箱の中身を, 区切り(空白と`\`の後ろ)で折り返す(X44, X48). 許可の箱の`Runs …`の続きは`Runs `の後ろに,
/// スクリプトの中身の続きは4文字下げてそろえる
pub(super) fn preview_lines(hdc: HDC, app: &App, w: i32) -> Vec<PreviewLine> {
    let width = preview_text_width(app, w);
    let measure = |t: &str, style: PreviewStyle| text_width(hdc, preview_font(app, style), t);
    let mut out = vec![];
    if let Some(confirm) = &app.kind_actions.confirmation {
        let indent = measure("    ", PreviewStyle::Mono);
        for (item, line) in confirm.preview.iter().enumerate() {
            let text = line.replace('\t', "    ");
            for pieces in hikidashi_core::wrap::wrap(&[(text.as_str(), PreviewStyle::Mono)], width, indent, measure) {
                out.push(PreviewLine { pieces, item, new: false });
            }
        }
    } else if let Some(prompt) = &app.ext.permission {
        let new_width = text_width(hdc, app.fonts.sub_bold, "New") + s(6, app.dpi);
        for (item, line) in prompt.lines.iter().enumerate() {
            let segments: Vec<_> = [(line.text.as_str(), PreviewStyle::Text), (line.code.as_str(), PreviewStyle::Code), (line.suffix.as_str(), PreviewStyle::Suffix)]
                .into_iter().filter(|(t, _)| !t.is_empty()).collect();
            let indent = if line.code.is_empty() { 0 } else { measure(&line.text, PreviewStyle::Text) };
            let room = if line.new { width - new_width } else { width };
            for pieces in hikidashi_core::wrap::wrap(&segments, room, indent, measure) {
                out.push(PreviewLine { pieces, item, new: line.new });
            }
        }
    }
    out
}

fn draw_script_preview(hdc: HDC, app: &App, confirm: &super::kind_actions::Confirmation, y: i32, w: i32) {
    draw_preview(hdc, app, &confirm.path, y, w);
}

fn draw_permission_preview(hdc: HDC, app: &App, prompt: &super::ext_permission::Prompt, y: i32, w: i32) {
    draw_preview(hdc, app, &prompt.path, y, w);
}

/// 箱の上のパスと, 折り返した行のうち見える分(`app.preview_scroll`)を描く. 全部が入らないときは右に送りの印
fn draw_preview(hdc: HDC, app: &App, path: &str, y: i32, w: i32) {
    let p = pal();
    let d = app.dpi;
    let x = s(PAD_X, d);
    let pad = s(SCRIPT_PREVIEW_PAD, d);
    let line_h = s(SCRIPT_PREVIEW_LINE, d);
    let mut path_rect = RECT { left: x, top: y + pad, right: w - x, bottom: y + pad + line_h };
    draw_text(hdc, app.fonts.mono, path, p.accent_text, &mut path_rect, DT_VCENTER | DT_PATH_ELLIPSIS);
    let lines = preview_lines(hdc, app, w);
    let view = &app.preview_scroll;
    let first = view.top.min(lines.len());
    let shown = view.shown.min(lines.len() - first);
    if shown == 0 {
        return;
    }
    let top = path_rect.bottom + pad;
    let block = RECT { left: x, top, right: w - x, bottom: top + 2 * pad + line_h * shown as i32 };
    round_fill(hdc, &block, s(6, d), p.bg_subtle);
    let left = x + pad;
    let right = w - x - pad;
    let visible = &lines[first..first + shown];
    // 新しい許可の行は, 折り返した行をまとめて塗り, 元の行の1行目の終わりにNewを出す
    let mut i = 0;
    while i < visible.len() {
        let item = visible[i].item;
        let n = visible[i..].iter().take_while(|l| l.item == item).count();
        if visible[i].new {
            let bg = if is_dark() { mix(p.bg_subtle, p.accent, 0.2) } else { 0xF7E3D5 };
            let r = s(3, d);
            let line_top = top + pad + i as i32 * line_h;
            round_fill(hdc, &RECT { left: left - r, top: line_top, right: right + r, bottom: line_top + n as i32 * line_h }, r, bg);
            let starts_here = first + i == 0 || lines[first + i - 1].item != item;
            if starts_here {
                let end = visible[i].pieces.last().map_or(0, |piece| piece.x + text_width(hdc, preview_font(app, piece.style), &piece.text));
                let mut label = RECT { left: left + end + s(6, d), top: line_top, right, bottom: line_top + line_h };
                draw_text(hdc, app.fonts.sub_bold, "New", p.accent_text, &mut label, DT_VCENTER);
            }
        }
        i += n;
    }
    for (i, line) in visible.iter().enumerate() {
        let line_top = top + pad + i as i32 * line_h;
        for piece in &line.pieces {
            let color = if piece.style == PreviewStyle::Suffix { p.text_tertiary } else { p.text };
            let mut rc = RECT { left: left + piece.x, top: line_top, right, bottom: line_top + line_h };
            draw_text(hdc, preview_font(app, piece.style), &piece.text, color, &mut rc, DT_VCENTER | DT_NOPREFIX);
        }
    }
    if shown < lines.len() {
        // 送りの印: 箱の右の内側に, 見えている範囲の割合の細い棒
        let track = block.bottom - block.top - 2 * pad;
        let bar_h = (track * shown as i32 / lines.len() as i32).max(s(12, d));
        let bar_top = block.top + pad + (track - bar_h) * first as i32 / (lines.len() - shown).max(1) as i32;
        let bw = s(4, d);
        let bar = RECT { left: block.right - bw - s(2, d), top: bar_top, right: block.right - s(2, d), bottom: bar_top + bar_h };
        round_fill(hdc, &bar, bw / 2, p.border);
    }
}

fn draw_shield(hdc: HDC, x: i32, y: i32, size: i32, color: u32) {
    let point = |dx: i32, dy: i32| POINT { x: x + dx * size / 200, y: y + dy * size / 200 };
    unsafe {
        let pen = CreatePen(PS_SOLID, (size / 14).max(1), rgb(color));
        let old = SelectObject(hdc, pen.into());
        let _ = Polyline(hdc, &[point(45, 92), point(45, 48), point(100, 28), point(155, 48), point(155, 92)]);
        let _ = PolyBezier(hdc, &[
            point(155, 92), point(155, 128), point(131, 153), point(100, 165),
            point(69, 153), point(45, 128), point(45, 92),
        ]);
        let _ = Polyline(hdc, &[point(76, 100), point(93, 117), point(125, 83)]);
        SelectObject(hdc, old);
        let _ = DeleteObject(pen.into());
    }
}

fn result_color(error: bool) -> u32 {
    match (is_dark(), error) {
        (true, true) => pal().danger,
        (true, false) => pal().ok,
        (false, true) => 0xB53333,
        (false, false) => 0x3F7A3F,
    }
}

fn draw_file_warning(hdc: HDC, x: i32, y: i32, size: i32) {
    let point = |dx: i32, dy: i32| POINT { x: x + dx * size / 20, y: y + dy * size / 20 };
    unsafe {
        let pen = CreatePen(PS_SOLID, (size / 14).max(1), rgb(result_color(true)));
        let old = SelectObject(hdc, pen.into());
        let _ = Polyline(hdc, &[point(10, 3), point(18, 16), point(2, 16), point(10, 3)]);
        let _ = Polyline(hdc, &[point(10, 7), point(10, 11)]);
        let _ = Polyline(hdc, &[point(10, 13), point(10, 14)]);
        SelectObject(hdc, old);
        let _ = DeleteObject(pen.into());
    }
}

fn draw_shortcuts(hdc: HDC, font: HFONT, mut rc: RECT, hints: &[(&str, Cow<'_, str>)]) -> i32 {
    let p = pal();
    for (i, (key, description)) in hints.iter().enumerate() {
        let separator = if i + 1 < hints.len() { " · " } else { "" };
        let text = format!(" {description}{separator}");
        for (part, color) in [(*key, p.text_secondary), (&text, p.text_tertiary)] {
            if rc.left >= rc.right {
                return rc.left;
            }
            let mut segment = rc;
            draw_text(hdc, font, part, color, &mut segment, DT_VCENTER | DT_END_ELLIPSIS);
            rc.left += text_width(hdc, font, part);
        }
    }
    rc.left
}

/// 下の線(J2b)を描く. 打つたびに一瞬クレイ色に光る
fn draw_line(hdc: HDC, app: &App, w: i32, h: i32) {
    let d = app.dpi;
    let lr = line_rect(app, w, h);
    let base = RECT { left: 0, top: lr.bottom - s(1, d).max(1), right: w, bottom: lr.bottom };
    fill(hdc, &lr, pal().bg);
    fill(hdc, &base, pal().border_faint);
    if let Some(g) = app.glow {
        let e = g.elapsed().as_secs_f32() * 1000.0;
        let k = if e < 80.0 { e / 80.0 } else { 1.0 - (e - 80.0) / 600.0 };
        if k > 0.0 {
            fill(hdc, &lr, mix(pal().border_faint, pal().accent, k));
        }
    }
}

/// 長い質問を書く窓(K22). 中身はRichEditが描くので, 下の線と案内だけ
fn paint_compose(hdc: HDC, app: &App, w: i32, h: i32) {
    let d = app.dpi;
    draw_line(hdc, app, w, h);
    let top = h - s(STATUS_H, d);
    fill(hdc, &RECT { left: 0, top, right: w, bottom: h }, pal().bg_subtle);
    let text = app.compose.as_ref().map(|c| c.text()).unwrap_or_default();
    let count = hikidashi_core::compose::status_text(&text);
    let cw = text_width(hdc, app.fonts.sub, &count);
    let pad = s(PAD_X, d);
    let mut crc = RECT { left: (w - pad - cw).max(pad), top, right: w - pad, bottom: h };
    draw_text(hdc, app.fonts.sub, &count, pal().text_tertiary, &mut crc, DT_VCENTER | DT_RIGHT | DT_END_ELLIPSIS);
    let (t, err) = app.status_message().unwrap_or_else(|| ("Ctrl+↑  Earlier questions".into(), false));
    let mut src = RECT { left: pad, top, right: crc.left - s(12, d), bottom: h };
    if src.left < src.right {
        draw_text(hdc, app.fonts.sub, &t, if err { pal().danger } else { pal().text_tertiary }, &mut src, DT_VCENTER | DT_END_ELLIPSIS);
    }
    // 上の帯(K24のQ2): 左にChatGPTの印(接頭辞の印と同じ形), 右にキーの案内
    let bh = s(COMPOSE_BAND, d);
    fill(hdc, &RECT { left: 0, top: 0, right: w, bottom: bh }, pal().bg_subtle);
    fill(hdc, &RECT { left: 0, top: bh - s(1, d).max(1), right: w, bottom: bh }, pal().border_faint);
    let label = "ChatGPT";
    let cw = text_width(hdc, app.fonts.tag, label) + s(16, d);
    let ch = s(24, d);
    let ct = (bh - ch) / 2;
    let crc = RECT { left: s(PAD_X, d), top: ct, right: s(PAD_X, d) + cw, bottom: ct + ch };
    round_fill(hdc, &crc, s(6, d), pal().bg_muted);
    let mut trc = crc;
    draw_text(hdc, app.fonts.tag, label, pal().text, &mut trc, DT_CENTER | DT_VCENTER);
    let keys = "Enter  Open ChatGPT     Shift+Enter  New line     Esc  Close";
    let mut krc = RECT { left: crc.right + s(12, d), top: 0, right: w - s(PAD_X, d), bottom: bh };
    draw_text(hdc, app.fonts.sub, keys, pal().text_tertiary, &mut krc, DT_VCENTER | DT_RIGHT | DT_END_ELLIPSIS);
}

/// 帯(K52): 区切りごとの小さな箱. 上に名前, 下にビット
fn draw_band(hdc: HDC, app: &App, band: &[hikidashi_ext::Seg], pad: i32, y: i32, w: i32, left: i32) {
    let d = app.dpi;
    let p = pal();
    let (top, bottom) = (y + s(5, d), y + s(ROW_H, d) - s(5, d));
    let mut x = left;
    let right = w - pad - s(8, d);
    for (i, g) in band.iter().enumerate() {
        if i > 0 {
            x += s(if g.gap { 8 } else { 2 }, d);
        }
        let bw = text_width(hdc, app.fonts.sub, &g.label).max(text_width(hdc, app.fonts.tag, &g.bits)) + s(12, d);
        if x + bw > right {
            break;
        }
        let rc = RECT { left: x, top, right: x + bw, bottom };
        let edge = matches!(g.kind.as_str(), "ssc" | "b");
        let c = match g.kind.as_str() {
            "sa" => mix(p.bg, p.accent, 0.30),
            "cmd" => mix(p.bg, p.blue, 0.22),
            "bc" => mix(p.bg, p.teal, 0.25),
            "addr" => mix(p.bg, p.gold, 0.32),
            "data" => p.ok_bg,
            "mask" => mix(p.bg, p.purple, 0.24),
            "p" => mix(p.bg, p.text, 0.32),
            "ssc" | "b" => p.border,
            _ => mix(p.bg, p.text, 0.10),
        };
        round_fill(hdc, &rc, s(6, d), if g.bad { p.danger } else { c });
        // SSCとB, 誤りのあるフレームは枠だけ
        if edge || g.bad {
            let t = s(if g.bad { 2 } else { 1 }, d).max(1);
            let inner = RECT { left: rc.left + t, top: rc.top + t, right: rc.right - t, bottom: rc.bottom - t };
            round_fill(hdc, &inner, s(5, d), if edge { p.bg } else { c });
        }
        let mid = if g.bits.is_empty() { bottom } else { (top + bottom) / 2 };
        let mut lrc = RECT { left: rc.left, top: rc.top, right: rc.right, bottom: mid };
        draw_text(hdc, app.fonts.sub, &g.label, p.text_secondary, &mut lrc, DT_CENTER | DT_VCENTER);
        let mut brc = RECT { left: rc.left, top: mid, right: rc.right, bottom: rc.bottom };
        draw_text(hdc, app.fonts.tag, &g.bits, p.text, &mut brc, DT_CENTER | DT_VCENTER);
        x += bw;
    }
}

fn draw_spinner(hdc: HDC, x: i32, y: i32, size: i32, frame: u32, dpi: u32) {
    const DIRECTIONS: [(i32, i32); 8] = [(0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1)];
    let (sx, sy) = DIRECTIONS[(frame as usize + 1) % DIRECTIONS.len()];
    let (ex, ey) = DIRECTIONS[(frame as usize + 7) % DIRECTIONS.len()];
    let (cx, cy) = (x + size / 2, y + size / 2);
    let color = if is_dark() { pal().border } else { 0xD8D4CA };
    let width = s(2, dpi).max(1);
    unsafe {
        let ring = CreatePen(PS_SOLID, width, rgb(color));
        let accent = CreatePen(PS_SOLID, width, rgb(pal().accent));
        let old_pen = SelectObject(hdc, ring.into());
        let old_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH));
        let _ = Ellipse(hdc, x, y, x + size, y + size);
        SelectObject(hdc, accent.into());
        let _ = Arc(hdc, x, y, x + size, y + size, cx + sx * size, cy + sy * size, cx + ex * size, cy + ey * size);
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(accent.into());
        let _ = DeleteObject(ring.into());
    }
}

fn draw_selected_row(hdc: HDC, r: &RECT, dpi: u32) {
    round_fill(hdc, r, s(8, dpi), pal().bg_muted);
    super::parts::selection_mark(hdc, r, dpi);
}

fn draw_guide(hdc: HDC, app: &App, guide: &[GuidePart], mut rc: RECT) {
    let p = pal();
    let d = app.dpi;
    let space = text_width(hdc, app.fonts.name, " ");
    for part in guide {
        let now = part.state == "now";
        let font = if now && !app.fonts.name_bold.is_invalid() { app.fonts.name_bold } else { app.fonts.name };
        let pad = if now { s(5, d) } else { 0 };
        if rc.left + 2 * pad >= rc.right {
            break;
        }
        let right = (rc.left + text_width(hdc, font, &part.text) + 2 * pad).min(rc.right);
        let color = match part.state.as_str() {
            "now" => p.accent_text,
            "done" => p.text_tertiary,
            _ => p.text_secondary,
        };
        if now {
            // RoundRectには半径の2倍を渡す.
            round_fill(hdc, &RECT { right, ..rc }, s(8, d), mix(p.bg, p.accent, 0.22));
        }
        let mut text = RECT { left: rc.left + pad, right: right - pad, ..rc };
        draw_text(hdc, font, &part.text, color, &mut text, DT_VCENTER | DT_END_ELLIPSIS);
        rc.left = right + space;
    }
}

fn draw_row(hdc: HDC, app: &mut App, row: &Row, index: Option<usize>, selected: bool, pad: i32, y: i32, w: i32) {
    let d = app.dpi;
    let rh = s(ROW_H, d);
    let rr = RECT { left: pad, top: y, right: w - pad, bottom: y + rh };
    if selected {
        draw_selected_row(hdc, &rr, d);
    }
    let ext_index = index.filter(|_| app.ext.view);
    let frame = index.and_then(|i| app.ext_action_frame(i));
    let ix = pad + s(12, d);
    if let Some(frame) = frame {
        let size = s(22, d);
        draw_spinner(hdc, ix + (s(ICON, d) - size) / 2, y + (rh - size) / 2, size, frame, d);
    }
    let guide = ext_index.and_then(|i| app.ext.guides.get(i)).filter(|g| !g.is_empty());
    if let Some(index) = ext_index.filter(|_| guide.is_none()) {
        if let Some(b) = app.ext.bands.get(index).filter(|b| !b.is_empty()) {
            let left = if frame.is_some() { row_text_left(pad, d) } else { ix };
            draw_band(hdc, app, b, pad, y, w, left);
            return;
        }
    }
    let bad = ext_index.and_then(|i| app.ext.bads.get(i)).copied().unwrap_or(false);
    // アイコン(K2)
    let isz = s(ICON, d);
    let iy = y + (rh - isz) / 2;
    let ask_permission = index.is_none() && app.ext.permission.is_some();
    let choose_file = index == Some(0) && app.ext.file_choice.is_some();
    let file_warning = index == Some(0) && app.list_file_choice().is_some();
    let (path, g) = icon_of(row);
    let drawn = frame.is_some() || match (&path, &row.icon) {
        (Some(p), _) => {
            let _d = super::diag::doing(format!("paint icon {p}"));
            app.icons.draw(hdc, p, ix, iy)
        }
        // ブックマークはサイトのアイコン(favicon. 2026-11-24)
        (None, Icon::Favicon(url)) => {
            let _d = super::diag::doing("paint favicon");
            let png = app.favicons.lock().unwrap().get(url).cloned();
            app.icons.draw_png(hdc, url, png.as_deref(), ix, iy)
        }
        _ => false,
    };
    if ask_permission {
        draw_shield(hdc, ix, iy, isz, pal().accent_text);
    } else if file_warning {
        draw_file_warning(hdc, ix, iy, isz);
    } else if !drawn {
        let _d = super::diag::doing("paint glyph");
        let color = if matches!(row.action, Action::SaveAiScript) { pal().accent_text } else { pal().text_secondary };
        draw_glyph(hdc, app, g, ix, iy, isz, color, false);
    }
    // 右端の種類(K9). killはクレイ色
    let _d = super::diag::doing("paint row confirm");
    let confirmation = row_confirm(app, row, selected);
    let _d = super::diag::doing("paint row tag");
    let confirm = confirmation.is_some();
    // `?`の一覧のキーワードの行は, 種類の代わりにキーワードのタグ(K74)
    let tx = if let Some((kw, space)) = help::keyword_chip(row) {
        draw_keyword_chip(hdc, app, kw, space, w - pad - s(12, d), y, rh, selected)
    } else {
        let tag = row.tag();
        let tx = row_tag_left(hdc, app, tag, pad, w);
        let mut trc = RECT { left: tx, top: y, right: w - pad - s(12, d), bottom: y + rh };
        draw_text(hdc, app.fonts.tag, tag, if row.warn || confirm { pal().accent_text } else { pal().text_tertiary }, &mut trc, DT_VCENTER | DT_RIGHT);
        tx
    };

    let _d = super::diag::doing("paint row name");
    let nx = row_text_left(pad, d);
    let max_w = tx - s(12, d) - nx;
    let name_h = text_height(hdc, app.fonts.name);
    let dim = index.and_then(|i| app.ext.row_style(i).or_else(|| app.list_item_style(i))).is_some_and(|style| style.dim);
    let p = pal();
    let (name, sub, color) = if let Some((name, sub)) = &confirmation {
        (*name, sub.as_ref(), p.accent_text)
    } else {
        let color = if ask_permission || choose_file { p.accent_text } else if file_warning { result_color(true) }
            else if dim { p.text_tertiary } else if bad { p.danger } else { p.text };
        (row.name.as_str(), row.sub.as_str(), color)
    };
    let positions = if confirm { &[][..] } else { &row.positions };
    let accent_match = is_dark() && !confirm && !dim && ext_index.is_none();
    let (top, sub_rect) = if sub.is_empty() {
        (y + (rh - name_h) / 2, None)
    } else {
        let (top, rect) = row_text_rect(hdc, app, y, nx, nx + max_w, name_h);
        (top, Some(rect))
    };
    if let Some(guide) = guide {
        draw_guide(hdc, app, guide, RECT { left: nx, top, right: nx + max_w, bottom: top + name_h });
    } else {
        draw_name(hdc, app, name, positions, nx, top, max_w, color, confirm, accent_match);
    }
    let _d = super::diag::doing("paint row sub");
    if let Some(mut src) = sub_rect {
        let sub_color = if ask_permission || choose_file {
            p.accent_text
        } else if dim {
            mix(p.text_tertiary, if selected { p.bg_muted } else { p.bg }, 0.5)
        } else {
            p.text_tertiary
        };
        if !confirm && (row.sub_full_path.is_some() || !row.sub_bold.is_empty()) {
            let runs = sub_runs(app, row);
            draw_runs(hdc, &runs, app.fonts.sub, src.left, src.top, max_w, sub_color, row.sub_full_path.is_some());
        } else {
            let flags = if !confirm && uses_path_ellipsis(row) { DT_PATH_ELLIPSIS } else { DT_END_ELLIPSIS };
            draw_text(hdc, app.fonts.sub, sub, sub_color, &mut src, flags);
        }
    }
}

fn row_confirm<'a>(app: &'a App, row: &'a Row, selected: bool) -> Option<(&'a str, Cow<'a, str>)> {
    if !selected {
        return None;
    }
    if let Some(subtitle) = app.ext_kill_subtitle() {
        return Some((&row.name, subtitle));
    }
    if let Some((title, subtitle)) = app.ext_action_confirmation() {
        return Some((title, Cow::Borrowed(subtitle)));
    }
    let target = app.confirm.as_deref()?;
    let Action::Item { source, index } = row.action else { return None };
    let item = app.item_ref(source, index)?;
    if item.target != target {
        return None;
    }
    match source {
        Source::System => Some((SysAction::from_id(target)?.confirm_text(), "Esc to cancel".into())),
        _ => None,
    }
}

fn row_tag_left(hdc: HDC, app: &App, tag: &str, pad: i32, w: i32) -> i32 {
    w - pad - s(12, app.dpi) - text_width(hdc, app.fonts.tag, tag)
}

fn row_text_left(pad: i32, dpi: u32) -> i32 {
    pad + 2 * s(12, dpi) + s(ICON, dpi)
}

fn row_text_rect(hdc: HDC, app: &App, y: i32, left: i32, right: i32, name_h: i32) -> (i32, RECT) {
    let gap = s(1, app.dpi);
    let sub_h = text_height(hdc, app.fonts.sub);
    let name_top = y + (s(ROW_H, app.dpi) - name_h - sub_h - gap) / 2;
    let top = name_top + name_h + gap;
    (name_top, RECT { left, top, right, bottom: top + sub_h })
}

fn uses_path_ellipsis(row: &Row) -> bool {
    row.sub_bold.is_empty() && row.tag() != Kind::Process.tag() && row.sub.contains('\\')
}

fn is_path_row(row: &Row) -> bool {
    matches!(row.action, Action::File { .. } | Action::Path(_) | Action::BoxUrl { local: Some(_), .. })
}

fn is_plain_path_subtitle(sub: &str) -> bool {
    !sub.contains(" · ")
        && (sub.starts_with(r"\\")
            || sub.as_bytes().get(1) == Some(&b':')
                && sub.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                && sub.as_bytes().get(2) == Some(&b'\\'))
}

fn has_ellipsizable_path_subtitle(row: &Row) -> bool {
    row.sub_full_path.is_some()
        || uses_path_ellipsis(row) && is_plain_path_subtitle(&row.sub)
}

pub(super) fn has_path_subtitle(app: &App, index: usize) -> bool {
    app.rows.get(index).is_some_and(|row| is_path_row(row) && has_ellipsizable_path_subtitle(row))
}

fn sub_runs<'a>(app: &App, row: &'a Row) -> Vec<(&'a str, HFONT, u32)> {
    let sub = &row.sub;
    let bytes: Vec<_> = sub.char_indices().map(|(i, _)| i).chain(std::iter::once(sub.len())).collect();
    let color = pal().text_tertiary;
    let mut runs = Vec::new();
    let mut end = 0;
    for &(from, to) in &row.sub_bold {
        let start = bytes[from as usize];
        runs.push((&sub[end..start], app.fonts.sub, color));
        end = bytes[to as usize];
        runs.push((&sub[start..end], app.fonts.sub_bold, color));
    }
    runs.push((&sub[end..], app.fonts.sub, color));
    runs
}

/// 描画と同じ幅で収まるかを調べ, 省略された2行目の上にいるときだけパスを返す.
pub(super) fn path_tip_at(app: &App, index: usize, x: i32, y: i32) -> Option<(&str, RECT)> {
    let row = app.rows.get(index)?;
    if row.sub.is_empty() || row_confirm(app, row, index == app.sel && !app.nothing_selected()).is_some()
        || help::keyword_chip(row).is_some()
        || (app.ext.view && app.ext.bands.get(index).is_some_and(|b| !b.is_empty()))
        || !is_path_row(row)
        || !has_ellipsizable_path_subtitle(row)
    {
        return None;
    }
    let d = app.dpi;
    let pad = s(LIST_PAD, d);
    let top = app.top.min(app.rows.len().saturating_sub(app.visible_rows()));
    let row_y = s(INPUT_H, d) + pad + index.checked_sub(top)? as i32 * s(ROW_H, d);
    unsafe {
        let mut rc = RECT::default();
        GetClientRect(app.hwnd, &mut rc).ok()?;
        let hdc = GetDC(Some(app.hwnd));
        if hdc.is_invalid() {
            return None;
        }
        let left = row_text_left(pad, d);
        let right = row_tag_left(hdc, app, row.tag(), pad, app.body_list_width(rc.right)) - s(12, d);
        let (_, sub) = row_text_rect(hdc, app, row_y, left, right, text_height(hdc, app.fonts.name));
        let on_sub = x >= sub.left && x < sub.right && y >= sub.top && y < sub.bottom;
        let show = on_sub && match &row.sub_full_path {
            Some(path) => path != &row.sub || sub_runs(app, row).iter().map(|&(t, f, _)| text_width(hdc, f, t)).sum::<i32>() > right - left,
            None => {
                let mut text: Vec<_> = row.sub.encode_utf16().collect();
                let old = SelectObject(hdc, app.fonts.sub.into());
                let mut measured = sub;
                DrawTextW(hdc, &mut text, &mut measured, DT_CALCRECT | DT_NOPREFIX | DT_SINGLELINE);
                SelectObject(hdc, old);
                measured.right > right
            }
        };
        ReleaseDC(Some(app.hwnd), hdc);
        show.then(|| (row.sub_full_path.as_deref().unwrap_or(&row.sub), sub))
    }
}

#[cfg(test)]
mod path_subtitle_tests {
    use super::is_plain_path_subtitle;

    #[test]
    fn plain_path_subtitle_requires_a_path_at_the_start() {
        assert!(is_plain_path_subtitle(r"C:\work\file.txt"));
        assert!(is_plain_path_subtitle(r"\\nas01\share\file.txt"));
        assert!(!is_plain_path_subtitle("Not found · C:\\work"));
        assert!(!is_plain_path_subtitle("File · 2026-12-02 · C:\\work"));
        assert!(!is_plain_path_subtitle("Open in browser · C:\\work"));
        assert!(!is_plain_path_subtitle("relative\\path"));
    }
}
