//! 長い質問を書く窓(K22). Windows標準のRichEditにMarkdownを書き, 見出しや太字を整えて見せる.
//! カーソルのある行だけ記号(`**`, `#`など)を見せ, ほかの行は隠す(Obsidianのライブプレビュー. Q3のA).
//! 文字の位置はRichEditの位置(UTF-16の単位. 段落の区切りは`\r`の1文字)で扱う.

use super::paint::body_face;
use super::system::pick_font;
use super::theme::*;
use super::util::{rgb, wide};
use hikidashi_core::markdown::{self, Block, Inline, Line};
use std::sync::OnceLock;
use windows::core::{w, IUnknown, Interface};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetDC, GetDeviceCaps, InvalidateRect, ReleaseDC, LOGPIXELSY};
use windows::Win32::System::LibraryLoader::LoadLibraryW;
use windows::Win32::UI::Controls::RichEdit::*;
use windows::Win32::UI::Controls::EM_REPLACESEL;
use windows::Win32::UI::WindowsAndMessaging::*;

/// 書く窓の字の大きさ(96dpiのときのピクセル)
const BODY_PX: i32 = 15;
const MONO_PX: i32 = 14;
const HEADING_PX: [i32; 6] = [22, 19, 17, 15, 15, 15];
/// 箇条書き1段の字下げ(twip. 1440で1インチ)
const INDENT_TW: i32 = 360;

fn mono_face() -> &'static str {
    static F: OnceLock<String> = OnceLock::new();
    F.get_or_init(|| pick_font(&["Cascadia Mono", "Consolas", "MS Gothic"]))
}

pub struct Compose {
    pub hwnd: HWND,
    /// 整えるときに元に戻す(Ctrl+Z)の記録を止めるため
    doc: Option<ITextDocument>,
    /// 書く窓を出している
    pub active: bool,
    /// 日本語入力で変換している間は整えない
    pub ime: bool,
    pub hide_marks: bool,
    /// 記号を見せている行(最後に整えたときのカーソルの行)
    shown_line: Option<usize>,
    /// 最後に整えたときの行の範囲
    lines: Vec<(usize, usize)>,
    /// 画面の拡大率(字の大きさに使う)
    pub dpi: u32,
    /// RichEditがtwipをピクセルにするときの拡大率
    dc_dpi: i32,
}

impl Compose {
    pub fn create(parent: HWND) -> Option<Compose> {
        unsafe {
            LoadLibraryW(w!("Msftedit.dll")).ok()?;
            let style = WS_CHILD | WS_VSCROLL | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_NOHIDESEL) as u32);
            let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), w!("RICHEDIT50W"), w!(""), style, 0, 0, 100, 100, Some(parent), None, None, None).ok()?;
            SendMessageW(hwnd, EM_SETBKGNDCOLOR, Some(WPARAM(0)), Some(LPARAM(rgb(BG).0 as isize)));
            SendMessageW(hwnd, EM_EXLIMITTEXT, Some(WPARAM(0)), Some(LPARAM(200_000)));
            SendMessageW(hwnd, EM_SETEVENTMASK, Some(WPARAM(0)), Some(LPARAM((ENM_CHANGE | ENM_SELCHANGE | ENM_REQUESTRESIZE) as isize)));
            // 外から文書や画像を落とされないようにする(貼り付けも字だけにする)
            let _ = windows::Win32::System::Ole::RevokeDragDrop(hwnd);
            let mut raw: *mut core::ffi::c_void = std::ptr::null_mut();
            SendMessageW(hwnd, EM_GETOLEINTERFACE, Some(WPARAM(0)), Some(LPARAM(&mut raw as *mut _ as isize)));
            let doc = if raw.is_null() { None } else { IUnknown::from_raw(raw).cast::<ITextDocument>().ok() };
            let dc = GetDC(Some(hwnd));
            let dc_dpi = GetDeviceCaps(Some(dc), LOGPIXELSY).max(1);
            ReleaseDC(Some(hwnd), dc);
            Some(Compose { hwnd, doc, active: false, ime: false, hide_marks: true, shown_line: None, lines: vec![], dpi: 96, dc_dpi })
        }
    }

    // ---- 文字 ----

    /// 中の文字(段落の区切りは`\r`)
    pub fn text(&self) -> String {
        unsafe {
            let n = GetWindowTextLengthW(self.hwnd).max(0) as usize + 1;
            let mut buf = vec![0u16; n];
            let gt = GETTEXTEX { cb: (n * 2) as u32, flags: GT_DEFAULT, codepage: 1200, lpDefaultChar: windows::core::PCSTR::null(), lpUsedDefChar: std::ptr::null_mut() };
            let got = SendMessageW(self.hwnd, EM_GETTEXTEX, Some(WPARAM(&gt as *const _ as usize)), Some(LPARAM(buf.as_mut_ptr() as isize))).0.max(0) as usize;
            String::from_utf16_lossy(&buf[..got.min(n)])
        }
    }

    /// 文字を入れ替える(元に戻す記録は消える). 改行は`\r`にする
    pub fn set_text(&mut self, s: &str) {
        let s = normalize(s);
        let w = wide(&s);
        let st = SETTEXTEX { flags: ST_DEFAULT, codepage: 1200 };
        unsafe {
            SendMessageW(self.hwnd, EM_SETTEXTEX, Some(WPARAM(&st as *const _ as usize)), Some(LPARAM(w.as_ptr() as isize)));
        }
        self.shown_line = None;
    }

    /// 選んでいる範囲(なければカーソルの位置)を置き換える. 元に戻せる
    pub fn replace_sel(&self, s: &str) {
        let w = wide(&normalize(s));
        unsafe {
            SendMessageW(self.hwnd, EM_REPLACESEL, Some(WPARAM(1)), Some(LPARAM(w.as_ptr() as isize)));
        }
    }

    pub fn sel(&self) -> (usize, usize) {
        let mut cr = CHARRANGE::default();
        unsafe {
            SendMessageW(self.hwnd, EM_EXGETSEL, Some(WPARAM(0)), Some(LPARAM(&mut cr as *mut _ as isize)));
        }
        (cr.cpMin.max(0) as usize, cr.cpMax.max(0) as usize)
    }

    pub fn set_sel(&self, a: usize, b: usize) {
        let cr = CHARRANGE { cpMin: a as i32, cpMax: b as i32 };
        unsafe {
            SendMessageW(self.hwnd, EM_EXSETSEL, Some(WPARAM(0)), Some(LPARAM(&cr as *const _ as isize)));
        }
    }

    pub fn chars(&self) -> usize {
        self.text().chars().filter(|c| *c != '\r').count()
    }

    /// カーソルの行(最後に整えたときの行の範囲から)
    fn line_at(&self, pos: usize) -> Option<usize> {
        self.lines.iter().position(|(a, b)| pos >= *a && pos <= *b)
    }

    /// カーソルが別の行に移ったか(記号を見せる行を変えるため)
    pub fn caret_moved_line(&self) -> bool {
        let (a, b) = self.sel();
        a == b && self.line_at(b) != self.shown_line
    }

    // ---- 整える ----

    fn twips(&self, px: i32) -> i32 {
        // RichEditはtwipを自分の画面の拡大率でピクセルにする. 窓の拡大率と違うときは合わせる
        let px_at = px * self.dpi as i32 / 96;
        px_at * 1440 / self.dc_dpi
    }

    fn cf(&self) -> CHARFORMAT2W {
        CHARFORMAT2W { Base: CHARFORMATW { cbSize: std::mem::size_of::<CHARFORMAT2W>() as u32, ..Default::default() }, ..Default::default() }
    }

    fn face(cf: &mut CHARFORMAT2W, name: &str) {
        let w: Vec<u16> = name.encode_utf16().collect();
        let n = w.len().min(31);
        cf.Base.szFaceName = [0; 32];
        cf.Base.szFaceName[..n].copy_from_slice(&w[..n]);
        cf.Base.dwMask |= CFM_FACE;
    }

    fn apply(&self, a: usize, b: usize, cf: &CHARFORMAT2W) {
        if a >= b {
            return;
        }
        self.set_sel(a, b);
        unsafe {
            SendMessageW(self.hwnd, EM_SETCHARFORMAT, Some(WPARAM(SCF_SELECTION as usize)), Some(LPARAM(cf as *const _ as isize)));
        }
    }

    fn para(&self, at: usize, pf: &PARAFORMAT2) {
        self.set_sel(at, at);
        unsafe {
            SendMessageW(self.hwnd, EM_SETPARAFORMAT, Some(WPARAM(0)), Some(LPARAM(pf as *const _ as isize)));
        }
    }

    fn pf(&self) -> PARAFORMAT2 {
        let mut pf = PARAFORMAT2::default();
        pf.Base.cbSize = std::mem::size_of::<PARAFORMAT2>() as u32;
        pf.Base.dwMask = PFM_NUMBERING | PFM_STARTINDENT | PFM_OFFSET | PFM_SPACEBEFORE | PFM_SPACEAFTER | PFM_ALIGNMENT | PFM_LINESPACING;
        pf.Base.wAlignment = PFA_LEFT;
        pf
    }

    /// 全体を整えて見せる. 中の文字は変えない. 戻り値は整えにかかった時間(ミリ秒)
    pub fn restyle(&mut self) -> f64 {
        if self.ime {
            return 0.0;
        }
        let t0 = std::time::Instant::now();
        let text = self.text();
        let lines = markdown::parse(&text);
        let (s0, s1) = self.sel();
        let caret_line = lines.iter().position(|l| s1 >= l.start && s1 <= l.end());
        let h = self.hwnd;
        unsafe {
            let mask = SendMessageW(h, EM_SETEVENTMASK, Some(WPARAM(0)), Some(LPARAM(0)));
            if let Some(d) = &self.doc {
                let _ = d.Undo(tomSuspend.0);
            }
            SendMessageW(h, WM_SETREDRAW, Some(WPARAM(0)), Some(LPARAM(0)));
            let mut scroll = POINT::default();
            SendMessageW(h, EM_GETSCROLLPOS, Some(WPARAM(0)), Some(LPARAM(&mut scroll as *mut _ as isize)));

            // 全体を普通の字に戻す(貼り付けやRichEditのキーで付いた飾りも消す)
            let mut base = self.cf();
            base.Base.dwMask = CFM_BOLD | CFM_ITALIC | CFM_STRIKEOUT | CFM_UNDERLINE | CFM_HIDDEN | CFM_COLOR | CFM_SIZE | CFM_BACKCOLOR | CFM_OFFSET;
            base.Base.dwEffects = CFE_AUTOBACKCOLOR;
            base.Base.crTextColor = rgb(TEXT);
            base.Base.yHeight = self.twips(BODY_PX);
            Self::face(&mut base, body_face());
            SendMessageW(h, EM_SETCHARFORMAT, Some(WPARAM(SCF_ALL as usize)), Some(LPARAM(&base as *const _ as isize)));
            // 空のときに打つ字も同じにする
            SendMessageW(h, EM_SETCHARFORMAT, Some(WPARAM(SCF_DEFAULT as usize)), Some(LPARAM(&base as *const _ as isize)));
            self.set_sel(0, text.encode_utf16().count());
            let pf = self.pf();
            SendMessageW(h, EM_SETPARAFORMAT, Some(WPARAM(0)), Some(LPARAM(&pf as *const _ as isize)));

            for (i, l) in lines.iter().enumerate() {
                self.style_line(l, Some(i) == caret_line, i == 0);
            }

            self.set_sel(s0, s1);
            SendMessageW(h, EM_SETSCROLLPOS, Some(WPARAM(0)), Some(LPARAM(&scroll as *const _ as isize)));
            SendMessageW(h, WM_SETREDRAW, Some(WPARAM(1)), Some(LPARAM(0)));
            let _ = InvalidateRect(Some(h), None, true);
            if let Some(d) = &self.doc {
                let _ = d.Undo(tomResume.0);
            }
            SendMessageW(h, EM_SETEVENTMASK, Some(WPARAM(0)), Some(LPARAM(mask.0)));
        }
        self.lines = lines.iter().map(|l| (l.start, l.end())).collect();
        self.shown_line = caret_line;
        t0.elapsed().as_secs_f64() * 1000.0
    }

    fn style_line(&self, l: &Line, active: bool, first: bool) {
        let (a, b) = (l.start, l.end());
        let hide = self.hide_marks && !active;
        let mut pf = self.pf();
        let mut line_cf = self.cf();
        match l.block {
            Block::Heading(n) => {
                line_cf.Base.dwMask = CFM_BOLD | CFM_SIZE;
                line_cf.Base.dwEffects = CFE_BOLD;
                line_cf.Base.yHeight = self.twips(HEADING_PX[(n as usize - 1).min(5)]);
                if !first {
                    pf.dySpaceBefore = 160;
                }
                pf.dySpaceAfter = 40;
            }
            Block::Bullet if hide => {
                pf.Base.wNumbering = PFN_BULLET;
                pf.Base.dxStartIndent = l.level as i32 * INDENT_TW;
                pf.Base.dxOffset = INDENT_TW;
            }
            Block::Ordered | Block::Task(_) if hide => {
                pf.Base.dxStartIndent = l.level as i32 * INDENT_TW;
            }
            Block::Quote => {
                line_cf.Base.dwMask = CFM_COLOR;
                line_cf.Base.crTextColor = rgb(TEXT_TERTIARY);
                if hide {
                    pf.Base.dxStartIndent = INDENT_TW / 2;
                }
            }
            Block::Code | Block::Fence => {
                line_cf.Base.dwMask = CFM_SIZE | CFM_BACKCOLOR;
                line_cf.Base.yHeight = self.twips(MONO_PX);
                line_cf.crBackColor = rgb(BG_SUBTLE);
                Self::face(&mut line_cf, mono_face());
                if l.block == Block::Fence {
                    line_cf.Base.dwMask |= CFM_COLOR;
                    line_cf.Base.crTextColor = rgb(TEXT_TERTIARY);
                }
            }
            Block::Rule => {
                line_cf.Base.dwMask = CFM_COLOR;
                line_cf.Base.crTextColor = rgb(TEXT_TERTIARY);
            }
            Block::Task(true) => {}
            _ => {}
        }
        if pf.Base.wNumbering != PARAFORMAT_NUMBERING(0) || pf.Base.dxStartIndent != 0 || pf.dySpaceBefore != 0 || pf.dySpaceAfter != 0 {
            self.para(a, &pf);
        }
        if line_cf.Base.dwMask != CFM_MASK(0) {
            self.apply(a, b, &line_cf);
        }
        if let Block::Task(done) = l.block {
            // `[ ]`をクレイ色に, 済みの行は薄く
            let box_start = l.marks.first().map(|m| m.1).unwrap_or(a);
            let mut c = self.cf();
            c.Base.dwMask = CFM_COLOR;
            c.Base.crTextColor = rgb(ACCENT_TEXT);
            self.apply(box_start, (box_start + 3).min(b), &c);
            if done {
                c.Base.crTextColor = rgb(TEXT_TERTIARY);
                self.apply((box_start + 3).min(b), b, &c);
            }
        }
        for s in &l.spans {
            let mut c = self.cf();
            match s.style {
                Inline::Bold => {
                    c.Base.dwMask = CFM_BOLD;
                    c.Base.dwEffects = CFE_BOLD;
                }
                Inline::Italic => {
                    c.Base.dwMask = CFM_ITALIC;
                    c.Base.dwEffects = CFE_ITALIC;
                }
                Inline::Strike => {
                    c.Base.dwMask = CFM_STRIKEOUT | CFM_COLOR;
                    c.Base.dwEffects = CFE_STRIKEOUT;
                    c.Base.crTextColor = rgb(TEXT_TERTIARY);
                }
                Inline::Code => {
                    c.Base.dwMask = CFM_SIZE | CFM_BACKCOLOR;
                    c.Base.yHeight = self.twips(MONO_PX);
                    c.crBackColor = rgb(BG_SUBTLE);
                    Self::face(&mut c, mono_face());
                }
                Inline::Link | Inline::Url => {
                    c.Base.dwMask = CFM_UNDERLINE | CFM_COLOR;
                    c.Base.dwEffects = CFE_UNDERLINE;
                    c.Base.crTextColor = rgb(ACCENT_TEXT);
                }
            }
            self.apply(s.start, s.end, &c);
        }
        for (ma, mb) in &l.marks {
            let mut c = self.cf();
            if hide {
                c.Base.dwMask = CFM_HIDDEN;
                c.Base.dwEffects = CFE_HIDDEN;
            } else {
                c.Base.dwMask = CFM_COLOR | CFM_BOLD | CFM_ITALIC | CFM_STRIKEOUT | CFM_UNDERLINE;
                c.Base.crTextColor = rgb(TEXT_TERTIARY);
            }
            self.apply(*ma, *mb, &c);
        }
    }

    /// 中身の高さを聞く(EN_REQUESTRESIZEで親の窓に届く)
    pub fn request_resize(&self) {
        unsafe {
            SendMessageW(self.hwnd, EM_REQUESTRESIZE, Some(WPARAM(0)), Some(LPARAM(0)));
        }
    }

    pub fn set_font_dpi(&mut self, dpi: u32) {
        self.dpi = dpi;
    }
}

/// 改行を`\r`にそろえる(RichEditの段落の区切り)
pub fn normalize(s: &str) -> String {
    s.replace("\r\n", "\r").replace('\n', "\r")
}
