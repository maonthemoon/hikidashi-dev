//! Windowsの画面とOSの部分. 起動, 窓, キー操作, Tabのメニュー, トレイ.

mod actions;
mod ai_actions;
mod apps;
mod clipboard;
mod compose;
mod dark;
mod diag;
mod dict;
mod ext;
mod ext_actions;
mod ext_documents;
mod ext_windows;
mod ext_detail;
mod ext_permission;
mod ext_run;
mod ext_services;
mod ext_test;
mod file_open;
mod icons;
mod ime_inline;
mod i18n;
mod indexer;
mod kind_actions;
mod argrows;
mod lists;
mod mode_ring;
mod mode_slots;
mod net;
mod netprobe;
mod outlook;
mod paint;
mod parts;
mod path_tip;
mod scripts;
mod searcher;
mod secrets;
mod selection;
mod settings;
mod settings_transfer;
mod shellmenu;
mod storage;
mod system;
mod theme;
mod util;
mod winlist;

use hikidashi_core::builtin::{self, SysAction};

use hikidashi_core::clip::{ClipHistory, ClipKind};
use hikidashi_core::snapshot::{self, SnapRow, Snapshots};
use hikidashi_core::scripts::{self as cscripts, RunOutcome, Script};
use hikidashi_core::selection::{self as csel, Picked};
use hikidashi_core::catalog::{Catalog, Item, Kind};
use hikidashi_core::compose::{normalize, question_text, Browse, Drafts, Editor};
use hikidashi_core::markdown::{self, NewLine};
use hikidashi_core::config::{self, Config, KeyAction, KEY_ALT, KEY_CTRL, KEY_SHIFT};
use hikidashi_core::files::FileTable;
use hikidashi_core::ext_view::centered_width;
use hikidashi_core::help;
use hikidashi_core::hotkey::{tray_tip, Hotkey, State, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};
use hikidashi_core::kind_actions::{actions_for, KindActionType};
use hikidashi_core::learn::{History, Learn};
use hikidashi_core::migemo::{Dict, Dicts};
use hikidashi_core::modering::{self, RingKeyAction, RingKind};
use hikidashi_core::pathlike;
use hikidashi_core::router::{self, Action, Ctx, Env, FileScope, Mode, PathKind, Row, RowKind, RowLookup, Source, Sources};
use hikidashi_core::userdict::{self, LookupAction, LookupMenu};
use hikidashi_core::search::Prepared;
use hikidashi_core::searchlog::{self, Event as SearchEvent, Files as SearchFiles};
use indexer::Shared;
use searcher::{Job, Searcher};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Instant, SystemTime};
use util::{from_wide, hiword, loword, WStr};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows::Win32::Graphics::Gdi::{InvalidateRect, GetDC, ReleaseDC, MonitorFromPoint, MonitorFromWindow, GetMonitorInfoW, MONITORINFO, MONITOR_DEFAULTTONEAREST, HBRUSH};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::RichEdit::{EN_REQUESTRESIZE, EN_SELCHANGE, REQRESIZE};
use windows::Win32::UI::Controls::{EM_GETRECT, EM_GETSEL, EM_SETLIMITTEXT, EM_SETSEL, HOVER_DEFAULT, NMHDR, WM_MOUSEHOVER, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_CANCEL, TME_HOVER, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_INSERT, VK_LEFT, VK_RIGHT, VK_LWIN, VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RWIN, VK_SHIFT, VK_TAB, VK_UP};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass, NIN_BALLOONHIDE, NIN_BALLOONTIMEOUT, NIN_BALLOONUSERCLICK};
use windows::Win32::UI::WindowsAndMessaging::*;

pub use paint::Fonts;

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// 試し版(版にハイフンがあるもの)も通常版と同じ名前とデータの置き場を使う. v0.2系と並べて動かさず, 入れ替える前提(X69)
const APP_NAME: &str = hikidashi_core::REGULAR_APP_NAME;
const PRODUCT_NAME: PCWSTR = w!("Hikidashi");

/// 左ボタンでウィンドウをつかんで動かす(K119). 押したまま5px動いたら動かし始める
#[derive(Clone, Copy)]
struct WinDrag {
    /// 押したときのマウスの位置(画面の座標)
    from: POINT,
    /// 押したときのウィンドウの左上
    win: POINT,
    /// ウィンドウを動かし始めたか
    moving: bool,
    /// 入力欄で押したとき: 押した位置(入力欄の座標)と, 押した直後の選択の始まりと終わり
    edit: Option<(LPARAM, usize, usize)>,
}

/// 今処理しているマウスの知らせが出たときのマウスの位置(画面の座標). GetCursorPosは処理するまでに動いた先を返すので, 押した位置がずれる
fn message_pos() -> POINT {
    let v = unsafe { GetMessagePos() };
    POINT { x: (v & 0xFFFF) as u16 as i16 as i32, y: ((v >> 16) & 0xFFFF) as u16 as i16 as i32 }
}

/// 押したまま動いたときに, 呼んだ側がすること
enum DragStep {
    /// 押していない(ふつうのマウスの動き)
    None,
    /// 押しているが, まだ5px動いていない
    Pending,
    /// 今動かし始めた. 入力欄で押したなら, その情報
    Started(Option<(LPARAM, usize, usize)>),
    Moving,
}
const WM_APP_SHOW: u32 = 0x8000 + 2;
const WM_APP_QUIT: u32 = 0x8000 + 3;
const TIMER_GLOW: usize = 2;
const TIMER_QUICK: usize = 3;
const TIMER_MODE_RING: usize = 4;
const TIMER_SELECTION: usize = 77;
/// 書く窓を整える頼み(K22. RichEditの通知の中では整えず, あとで行う)
const WM_APP_COMPOSE: u32 = 0x8000 + 5;
/// ブックマークのアイコンを読み終えた
const WM_APP_FAVICONS: u32 = 0x8000 + 7;
/// `--query`で動いているものに文字を渡す`WM_COPYDATA`の目印
const QUERY_MAGIC: usize = 0x4B51_0001;
/// ファイルの結果を待つ時間. これより遅ければ先にほかの結果を出す
const QUICK_MS: u32 = 60;

fn client_area_animation() -> bool {
    let mut on = windows::core::BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    on.as_bool()
}

/// Tabのメニューの1行
#[derive(Clone)]
pub struct MenuItem {
    pub label: String,
    pub key: String,
    pub glyph: char,
    pub act: MenuAct,
}

#[derive(Clone, PartialEq)]
pub enum MenuAct {
    Open,
    Reveal,
    CopyPath,
    CopyWslPath,
    /// フォルダーをExplorerで開く(Q6)
    Explorer,
    /// 「〜で開く」(Q5)
    OpenWith(hikidashi_core::config::OpenWith),
    Admin,
    NewInstance,
    /// ファイルそのものをクリップボードへ(Explorerでコピーしたのと同じ形)
    CopyFile,
    /// 「プログラムから開く」の一覧にメニューの中身を替える
    OpenWithList,
    /// 一覧の1件(`App::assoc`の番号)で開く
    AssocInvoke(usize),
    /// Windowsの「別のアプリを選ぶ」画面
    ChooseApp,
    /// Outlookの新しいメールに添付
    Mail,
    CopyText(String),
    /// クリップボードの履歴の1件をクリップボードに入れるだけ
    ClipCopy(u64),
    ClipDelete(u64),
    /// 保存した結果を開く(入力)
    SnapOpen(String),
    /// 保存した結果を消す(入力)
    SnapDelete(String),
    ChatGpt,
    Google,
    DictLookup(Row),
    /// 設定画面のAliasesを開く(`? alias`の行. K91)
    EditAliases,
    KindAction(KindActionType),
    ExtAction(usize),
    RefreshList,
}

pub struct Menu {
    pub title: String,
    pub items: Vec<MenuItem>,
    pub sel: usize,
    pub row: Row,
    pub actions_start: Option<usize>,
    refresh_start: Option<usize>,
    row_index: usize,
    search_top: Vec<Row>,
}

#[derive(Default)]
struct FileMenu {
    is_dir: bool,
    terminal: Option<String>,
    open_with: Vec<config::OpenWith>,
    mail: bool,
}

#[derive(Default)]
pub struct Stats {
    pub last_search_ms: f64,
    pub last_show_ms: f64,
    hotkey_at: Option<Instant>,
    /// 最後に窓を出した時刻(出してすぐ隠れたときにログを書く. 確認18のA6)
    shown_at: Option<Instant>,
}

/// 許可の箱とスクリプトの確認の箱の, 折り返した行の見えている範囲(X48). `key`は箱のパス(別の箱になったら先頭から)
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PreviewScroll {
    pub key: String,
    pub top: usize,
    pub shown: usize,
    pub total: usize,
}

pub struct App {
    pub hwnd: HWND,
    pub edit: HWND,
    shared: Arc<Shared>,
    searcher: Searcher,
    dict: Arc<OnceLock<Dict>>,
    user_dict: dict::UserDictionary,
    dict_refresh_pending: bool,
    pub config: Config,
    pub config_error: Option<String>,
    /// 塗ってある色がダークか
    themed_dark: bool,
    apps: Catalog,
    bookmarks: Catalog,
    /// ChromeとEdgeのBookmarksの更新日時(変わったときだけ読み直す)
    bookmarks_mtime: Vec<Option<SystemTime>>,
    windows: Catalog,
    settings: Catalog,
    system: Catalog,
    commands: Catalog,
    /// `%APPDATA%`などのフォルダー(2026-11-24)
    folders: Catalog,
    /// ブックマークのアイコン(URL → PNG). 別のスレッドで読む
    pub favicons: Arc<std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>>,
    favicons_at: Option<Instant>,
    learn: Arc<Learn>,
    history: History,
    state: State,
    pub mode: Mode,
    pub rows: Vec<Row>,
    pub sel: usize,
    /// メニューの操作を選んだEnterのキーリピートを, キーを離すまで無視する.
    menu_enter_held: bool,
    ext_file_dialog_open: bool,
    /// 見えている最初の行(9行目からのスクロール. C2)
    pub top: usize,
    /// 許可の箱とスクリプトの確認の箱で, 折り返した行のうち見えている範囲(X48)
    pub preview_scroll: PreviewScroll,
    /// マウスの最後の位置(画面の座標). 動いたときだけ選びを動かす
    last_mouse: (i32, i32),
    path_tip_tracking: bool,
    path_tip: Option<path_tip::Tip>,
    /// 左ボタンを押した行(離したときに同じ行なら開く)
    press_row: Option<usize>,
    chip_pressed: bool,
    chip_hover: bool,
    /// ウィンドウをつかんで動かしている(K119)
    drag: Option<WinDrag>,
    mode_ring: Option<mode_ring::Ring>,
    dismiss_esc_held: bool,
    /// ボタンで選んだモードと, 入力欄に残した文字を別々に扱う.
    ring_query: bool,
    tables: Vec<Arc<FileTable>>,
    gen: u64,
    pending: Option<(u64, Vec<Row>)>,
    pub menu: Option<Menu>,
    kind_actions: kind_actions::State,
    file_open: file_open::State,
    /// 「プログラムから開く」の一覧(メニューの`AssocInvoke`の番号で引く)
    assoc: Vec<shellmenu::AppChoice>,
    pub confirm: Option<String>,
    pub capture: bool,
    pub message: Option<(String, bool)>,
    hotkey: Option<Hotkey>,
    tray_tip: Option<String>,
    pub glow: Option<Instant>,
    animations: bool,
    pub dpi: u32,
    pub fonts: Fonts,
    pub icons: icons::Icons,
    pub stats: Stats,
    from_history: bool,
    /// ↑↓で選びを動かした(ファイルの結果が後から来ても選んだものを保つ)
    user_moved: bool,
    /// トレイの`Rebuild index`を押したときの, ユーザーフォルダーの索引を作り終えた回数. 増えたら知らせる
    rebuild_wait: Option<u64>,
    taskbar_msg: u32,
    exe_path: String,
    /// 長い質問を書く窓(K22). RichEditを作れなければNone(Shift+Enterは前の版と同じくすぐ送る)
    pub compose: Option<compose::Compose>,
    /// 書きかけと送った文
    drafts: Drafts,
    editor: Editor,
    browse: Browse,
    /// 呼び出して書く窓に入れた文(これと同じ間は, 呼び出しを続ける)
    recalled: String,
    /// 書く窓の中身の高さ(EN_REQUESTRESIZE)
    compose_h: i32,
    /// 書く窓に添付した画像(メモリだけ. 書く窓を閉じても書きかけと一緒に残し, 送ったら消す)
    /// 選んだ文字で開くホットキー(設定の`[hotkeys] selection`)と, 登録できているか
    sel_hotkey: Option<Hotkey>,
    sel_registered: bool,
    /// ホットキーの登録で, 選んだ文字で開くホットキーを変えているところ
    capture_sel: bool,
    /// クリップボードの履歴(メモリだけ)
    clips: Arc<std::sync::Mutex<ClipHistory>>,
    /// 保存した結果(`snap `)
    snaps: hikidashi_core::snapshot::Snapshots,
    /// `snap `の一覧で開いて見返している保存の入力(Noneなら一覧)
    snap_view: Option<String>,
    clip_listening: bool,
    ai_offer: ai_actions::State,
    /// この通し番号のクリップボードの更新は履歴に残さない(選んだ文字の取り込みで一時的に変えたもの)
    clip_ignore: Option<u32>,
    /// Outlookの予定(`cal `. K62)
    cal: Arc<std::sync::Mutex<outlook::Cal>>,
    outlook_installed: bool,
    /// 拡張が`top`で決めた, 最初に見せる行. 行が少なくてもここまでスクロールできる.
    ext_top: Option<usize>,
    /// 窓を出す前に前面にあった窓. 窓が出ているときに選んだ文字を読むとき, ここへ戻す
    prev_fg: isize,
    /// 窓が出ているときに選んだ文字のホットキーが押された時刻. 修飾キーが離れるのを待っている
    selection_wait: Option<Instant>,
    /// スクリプトのフォルダー
    scripts: Vec<Script>,
    scripts_sig: Vec<(String, Option<SystemTime>)>,
    lists: lists::Lists,
    list_view: Option<lists::View>,
    /// `run`のスクリプトの仕事の番号と結果. 結果の行を出している間はtrue
    script_job: u64,
    script_view: bool,
    /// ↓かクリックで選ぶまで, 何も選ばれていない形にする. 空の入力の「最近のもの」と, `k `だけのkillの一覧(K87. `Enter`でうっかり終わらせない)
    unpicked_view: bool,
    script_all: String,
    script_result: Arc<std::sync::Mutex<Option<(u64, RunOutcome)>>>,
    /// JavaScriptの拡張
    ext: ext::Ext,
    ext_actions: ext_actions::State,
    ext_detail: ext_detail::State,
    /// 整える頼みが来ている(文字が変わった, カーソルが動いた)
    restyle_text: bool,
    restyle_sel: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// 書く窓の中身の高さ. EN_REQUESTRESIZEは`App`を使っている間にも届くので, ここに置いて読む
    static REQ_H: Cell<Option<i32>> = const { Cell::new(None) };
    /// 書く窓で処理したキーの文字(WM_CHAR)を捨てる
    static EAT_CHAR: Cell<bool> = const { Cell::new(false) };
}

impl RowLookup for App {
    fn file_path(&self, table: usize, id: u32) -> Option<String> {
        let table = self.tables.get(table)?;
        ((id as usize) < table.len()).then(|| table.path(id))
    }

    fn item(&self, source: Source, index: usize) -> Option<Item> {
        App::item(self, source, index)
    }

    fn clip_text(&self, id: u64) -> Option<String> {
        match &self.clips.lock().unwrap().get(id)?.kind {
            ClipKind::Text(text) => Some(text.clone()),
            ClipKind::Files(_) => None,
        }
    }
}

impl App {
    fn clip_entry(&self, id: u64) -> Option<hikidashi_core::clip::ClipEntry> {
        self.clips.lock().unwrap().get(id).cloned()
    }
}

/// 窓のプロシージャなどから`App`を使う. すでに使用中(呼び出しの途中で同じ窓にメッセージが来た)ならNone
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| match a.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(f),
        Err(_) => None,
    })
}

struct WinEnv<'a> {
    listing: netprobe::Listing,
    distro: &'a str,
    /// BoxのIDから手元のパスを引く表(K18)
    box_lookup: Option<Arc<indexer::BoxLookup>>,
    /// WSLのホーム(`/home/me`). `~/`を展開する
    home: Option<String>,
}

fn inferred_path_is_dir(path: &str) -> bool {
    path.ends_with(['\\', '/']) || !pathlike::split_name(path).0.contains('.')
}

impl Env for WinEnv<'_> {
    fn expand(&self, p: &str) -> String {
        storage::expand(p)
    }
    fn path_kind(&self, p: &str) -> PathKind {
        let _d = diag::doing(format!("check path {p}"));
        match self.listing.check_for_listing(p, |path| path.metadata()) {
            Some(Ok(m)) if m.is_dir() => PathKind::Dir,
            Some(Ok(_)) => PathKind::File,
            Some(Err(_)) => PathKind::Missing,
            None if inferred_path_is_dir(p) => PathKind::Dir,
            None => PathKind::File,
        }
    }
    fn box_path(&self, box_id: &str, folder: bool) -> Option<(String, bool)> {
        self.box_lookup.as_ref()?.path_of(box_id, folder)
    }
    fn wsl_unc(&self, p: &str) -> Option<String> {
        if self.distro.is_empty() {
            return None;
        }
        Some(pathlike::wsl_to_unc(p, self.distro, self.home.as_deref()))
    }
    fn resolve_path(&self, lower: &str) -> Option<(String, bool)> {
        self.listing.check_for_listing(lower, |path| {
            let m = path.metadata().ok()?;
            // 学習の鍵は小文字なので, GetLongPathNameWで実際の綴りに直す.
            let w = WStr::new(lower);
            let mut buf = vec![0u16; 1024];
            let n = unsafe { windows::Win32::Storage::FileSystem::GetLongPathNameW(w.pcwstr(), Some(&mut buf)) } as usize;
            let full = if n > 0 && n < buf.len() { from_wide(&buf[..n]) } else { lower.to_string() };
            Some((full, m.is_dir()))
        }).unwrap_or_else(|| Some((lower.to_string(), inferred_path_is_dir(lower))))
    }
    fn list_dir(&self, dir: &str) -> Vec<(String, bool)> {
        let _d = diag::doing(format!("list folder {dir}"));
        self.listing.check_for_listing(dir, |path| {
            let Ok(rd) = path.read_dir() else { return vec![] };
            rd.take(5000)
                .filter_map(|e| e.ok())
                .map(|e| {
                    let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false) || e.path().is_dir();
                    (e.file_name().to_string_lossy().into_owned(), is_dir)
                })
                .collect()
        }).unwrap_or_default()
    }
}

fn scale(v: i32, dpi: u32) -> i32 {
    (v as i64 * dpi as i64 / 96) as i32
}

fn mode_log_label(mode: Mode) -> &'static str {
    if mode == Mode::All { "mode" } else { mode.label() }
}

enum StatusText<'a> {
    Message(String, bool),
    ExtRunning(String, u32),
    ExtResult(&'a str, bool),
    Shortcuts(Vec<(&'static str, std::borrow::Cow<'a, str>)>),
    FileNotice(Vec<(&'static str, std::borrow::Cow<'a, str>)>, &'a str, bool),
}

const WM_APP_EXT_FILE_CHOOSE: u32 = 0x8000 + 55;

impl App {
    fn edit_text(&self) -> String {
        unsafe {
            let len = GetWindowTextLengthW(self.edit);
            let mut buf = vec![0u16; len as usize + 1];
            GetWindowTextW(self.edit, &mut buf);
            from_wide(&buf)
        }
    }

    /// 接頭辞の印と入力欄の文字を合わせた, 中心部に渡す入力
    fn input(&self) -> String {
        let t = self.edit_text();
        if self.mode == Mode::All {
            t
        } else {
            format!("{} {}", self.mode.prefix(&self.config.prefix), t)
        }
    }

    fn net_listing(&self) -> netprobe::Listing {
        netprobe::Listing::new(self.hwnd.0 as isize, self.input())
    }

    fn on_netprobe(&mut self) {
        if !self.net_listing().take_ready()
            || !self.visible() || self.composing() || self.menu.is_some() || self.script_view
        {
            return;
        }
        if let Some(view) = &self.kind_actions.candidates {
            self.refresh_argument_rows(view.restored.clone());
            self.layout();
        } else if !self.entering_action() {
            if self.list_view.is_some() {
                self.on_list();
            } else {
                self.refresh();
            }
        }
    }

    fn search_query<'a>(&self, input: &'a str, text: &'a str) -> (Mode, &'a str) {
        if self.ring_query {
            (self.mode, text)
        } else {
            router::parse(input, &self.config.prefixes())
        }
    }

    fn wsl_distro(&self) -> String {
        if !self.config.wsl.distro.is_empty() {
            return self.config.wsl.distro.clone();
        }
        // WSLの索引の根(\\wsl.localhost\<distro>\...)から取る
        self.wsl_root()
            .and_then(|root| root.trim_start_matches('\\').split('\\').nth(1).map(str::to_string))
            .unwrap_or_default()
    }

    /// WSLの索引の根(`\\wsl.localhost\<distro>\home\me`)
    fn wsl_root(&self) -> Option<String> {
        let t = self.shared.tables.lock().unwrap();
        t[indexer::SLOT_WSL].as_ref().filter(|t| !t.is_empty()).map(|t| t.name(0).to_string())
    }

    /// 一覧を作る材料(`Ctx`)を作って`f`に渡す
    fn with_ctx<R>(&self, tables: &[Arc<FileTable>], f: impl FnOnce(&Ctx) -> R) -> R {
        let distro = self.wsl_distro();
        let home = self.wsl_root().and_then(|r| pathlike::to_wsl(&r));
        let box_lookup = self.shared.box_lookup.lock().unwrap().clone();
        let env = WinEnv { listing: self.net_listing(), distro: &distro, home, box_lookup };
        let refs: Vec<&FileTable> = tables.iter().map(|t| t.as_ref()).collect();
        let ctx = Ctx {
            config: &self.config,
            user_dict: Some(&self.user_dict.current),
            sources: Sources {
                apps: &self.apps,
                bookmarks: &self.bookmarks,
                settings: &self.settings,
                system: &self.system,
                commands: &self.commands,
                folders: &self.folders,
            },
            tables: &refs,
            learn: &self.learn,
            now: util::now_secs(),
            env: &env,
        };
        f(&ctx)
    }

    fn build_rows(&mut self, (mode, text): (Mode, &str), hits: &[(usize, hikidashi_core::files::FileHit)], tables: &[Arc<FileTable>], help_words: Option<&str>) -> Vec<Row> {
        if let Some(words) = help_words {
            let mut plugins = self.ext.help_rows(&self.ext_taken());
            for s in &self.scripts {
                if let Some(k) = s.keyword.as_deref().filter(|k| !k.is_empty()) {
                    plugins.push(help::help_row(k, &s.title, &s.stem, "script"));
                }
            }
            return help::rows(&self.config, &help::HelpSources { system: &self.system, apps: &self.apps, commands: &self.commands }, plugins, words);
        }
        let prep = Prepared::new(text.trim(), self.dicts());
        let mut rows = self.with_ctx(tables, |ctx| router::build_for_mode(mode, text, ctx, &prep, hits));
        // 引数を取るスクリプト(`ff 語`)の行は一番上に出す
        if mode == Mode::All {
            if let Some(r) = cscripts::arg_row(&self.scripts, text) {
                router::drop_fallback_rows(&mut rows, text, &self.config);
                rows.insert(0, r);
            }
        }
        rows
    }

    fn dicts(&self) -> Dicts<'_> {
        Dicts { user: Some(&self.user_dict.current), main: self.dict.get() }
    }

    /// 入力が変わったら一覧を作り直す. ファイルの検索は別スレッドに頼み, 速いものを先に出す(J1)
    fn refresh(&mut self) {
        self.hide_path_tip();
        self.clear_action_view();
        let _d = diag::doing(format!("search ({:?}, {} chars)", self.mode, self.edit_text().chars().count()));
        self.gen += 1;
        let user_moved = self.user_moved;
        self.user_moved = false;
        self.menu = None;
        self.confirm = None;
        self.ext_actions.cancel_confirmation();
        self.script_view = false;
        self.unpicked_view = false;
        let input_changed = self.ext.observe_input(self.input());
        if input_changed {
            self.ext_actions.clear_result();
        }
        self.ext.begin_refresh();
        let previous_list = self.list_view.take();
        let ext_top = self.ext_top.take();
        if !self.config.mode_enabled(self.mode) {
            let input = self.input();
            self.mode = Mode::All;
            self.set_edit_text(&input);
        }
        if let Some(row) = self.ai_offer_row() {
            self.kind_actions.inline = None;
            self.kind_actions.candidates = None;
            self.searcher.cancel();
            self.pending = None;
            self.log_search_results(&self.edit_text(), self.mode, SearchFiles::NotSearched, std::slice::from_ref(&row));
            self.set_rows(vec![row], vec![]);
            return;
        }
        self.ai_offer.showing = false;
        let input = self.input();
        let text = self.edit_text();
        if !self.capture && !self.composing() && self.update_inline_arguments(&text) {
            self.pending = None;
            self.rows.clear();
            self.sel = 0;
            self.top = 0;
            self.press_row = None;
            // 引数の見出しを表示している間も, 従来と同じ形で検索ログを出す.
            if self.config.debug.search_log {
                let row = cscripts::arg_row(&self.scripts, &text);
                self.log_search_results(&text, Mode::All, SearchFiles::NotSearched, row.as_slice());
            }
            self.layout();
            self.redraw_action_hint();
            return;
        }
        self.kind_actions.inline = None;
        self.kind_actions.candidates = None;
        let query = self.search_query(&input, &text);
        if text.trim() == ":stats" {
            self.rows = self.stats_rows();
            self.log_search_results(&text, query.0, SearchFiles::NotSearched, &self.rows);
            self.sel = 0;
            self.top = 0;
            self.pending = None;
            self.layout();
            return;
        }
        // ヘルプ, 履歴, 最近のもの, スクリプトの一覧は, ファイルの検索を使わず, すぐ出す
        let help_rows = help::filter_words(self.mode, &text).map(|words| self.build_rows(query, &[], &[], Some(words)));
        if let Some(rows) = help_rows.or_else(|| self.special_rows(&text, previous_list.as_ref())) {
            self.searcher.cancel();
            self.pending = None;
            self.log_search_results(&text, query.0, SearchFiles::NotSearched, &rows);
            if self.ext.retains_rows() {
                self.user_moved = user_moved && !input_changed;
                self.ext_top = ext_top;
                self.unpicked_view = self.ext.display_options().is_some_and(|(_, opts)| {
                    opts.select == hikidashi_ext::Selection::None && !self.user_moved
                });
                self.layout();
            } else {
                self.set_list_rows(rows);
            }
            return;
        }
        // WSLは`w `のときと, WSLのパスを貼ったのにWSLのホームがまだ分からないときに読んでもらう(K24)
        if self.mode == Mode::Wsl || (matches!(pathlike::detect(&input), Some(pathlike::Pasted::WslPath(_))) && self.wsl_root().is_none()) {
            self.shared.request_wsl();
        }
        // ファイルの検索を先に頼み, 別のスレッドで探す間にファイル以外の結果を作る(K101).
        // 届いた結果(WM_APP_FILES)はこの関数を抜けてから受け取るので, 下で`pending`を置くのが先になる
        let mut files = false;
        if let Some(scope) = router::file_scope(self.mode, &input, &text) {
            let slot = match scope {
                FileScope::User => indexer::SLOT_USER,
                FileScope::Box => indexer::SLOT_BOX,
                FileScope::Wsl => indexer::SLOT_WSL,
            };
            let tables = self.shared.snapshot_slot(slot);
            if !tables.is_empty() {
                self.searcher.submit(Job {
                    gen: self.gen,
                    text: query.1.trim().to_string(),
                    argument: None,
                    tables,
                    learn: self.learn.clone(),
                    user_dict: self.user_dict.current.clone(),
                });
                files = true;
            }
        }
        let mut quick = self.build_rows(query, &[], &[], None);
        if files {
            // 計算の行は, ファイルにも一致がないと分かってから出す.
            if query.0 == Mode::All {
                quick.retain(|row| row.icon != router::Icon::Calc);
            }
            self.log_search_results(&text, query.0, SearchFiles::Waiting, &quick);
            self.pending = Some((self.gen, quick));
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_QUICK, QUICK_MS, None);
            }
            return;
        }
        self.searcher.cancel();
        self.pending = None;
        self.log_search_results(&text, query.0, SearchFiles::NotSearched, &quick);
        self.set_rows(quick, vec![]);
    }

    fn log_search_results(&self, text: &str, mode: Mode, files: SearchFiles, rows: &[Row]) {
        if self.config.debug.search_log {
            if let Some(redactions) = self.ext_log_redactions() {
                let top = rows.first().map_or("", |row| row.name.as_str());
                storage::log(&searchlog::results_with_top(&redactions.redact(text), mode, files, rows.len(), &redactions.redact(top)));
            } else {
                storage::log(&searchlog::results(text, mode, files, rows));
            }
        }
    }

    fn ext_log_redactions(&self) -> Option<&hikidashi_ext::LogRedactions> {
        self.ext.log_redactions().or_else(|| self.list_log_redactions())
    }

    fn ext_log_text(&self, text: &str) -> String {
        self.ext_log_redactions().map_or_else(|| text.into(), |r| r.redact(text))
    }

    fn ext_log_row(&self, row: &Row) -> Row {
        let mut row = row.clone();
        row.name = self.ext_log_text(&row.name);
        row.sub = self.ext_log_text(&row.sub);
        row
    }

    fn log_search_event(&self, event: SearchEvent<'_>, rows: &[Row]) {
        if !self.config.debug.search_log || self.composing() {
            return;
        }
        let text = self.edit_text();
        let rows = match event {
            SearchEvent::Left if text.is_empty() => return,
            // 速報を出す前に閉じたときは, 前の入力の一覧でなく今の入力の速報を記録する.
            SearchEvent::Left => self.pending.as_ref()
                .filter(|(gen, _)| *gen == self.gen)
                .map_or(self.rows.as_slice(), |(_, rows)| rows.as_slice()),
            SearchEvent::Enter { .. } => rows,
        };
        let count = |slot| self.shared.snapshot_slot(slot).iter().map(|table| table.len()).sum();
        let state = searchlog::State {
            dict_loaded: self.dict.get().is_some(),
            user: count(indexer::SLOT_USER),
            boxdrive: count(indexer::SLOT_BOX),
            wsl: count(indexer::SLOT_WSL),
            commands: self.commands.len(),
            file_aliases: self.commands.items.iter().filter(|item| item.args == router::ALIAS_ARG).count(),
            app_aliases: self.config.alias.len(),
            learn_queries: self.learn.query_count(),
        };
        if self.ext_log_redactions().is_none() {
            if let Some(log) = searchlog::event(&text, event, state, rows) {
                storage::log(&log);
            }
            return;
        }
        let picked;
        let event = match event {
            SearchEvent::Enter { index, row } => {
                picked = self.ext_log_row(row);
                SearchEvent::Enter { index, row: &picked }
            }
            SearchEvent::Left => SearchEvent::Left,
        };
        let top = searchlog::snapshot_top(rows);
        let top: Vec<_> = top.iter().map(|row| self.ext_log_row(row)).collect();
        if let Some(log) = searchlog::event(&self.ext_log_text(&text), event, state, &top) {
            storage::log(&log);
        }
    }

    /// ふつうの検索ではない一覧. なければNone
    fn special_rows(&mut self, text: &str, previous_list: Option<&lists::View>) -> Option<Vec<Row>> {
        let available = match self.mode {
            Mode::Wsl => system::wsl_installed(),
            Mode::Box => self.shared.box_available.lock().unwrap().unwrap_or(true),
            _ => true,
        };
        if !available {
            // Boxのフォルダーがなかったときは, `bx `を打ったときに確かめ直してもらう(K115)
            if self.mode == Mode::Box {
                self.shared.request_box();
            }
            return router::search_notice(self.mode, text, false).map(|row| vec![row]);
        }
        if self.mode.extension_name().is_some() {
            return self.ext_rows(text, previous_list);
        }
        // 保存した結果: 開いているときは保存した行, そうでなければ一覧
        if self.mode == Mode::Snapshot {
            if let Some(e) = self.snap_view.as_deref().and_then(|i| self.snaps.get_key(i)) {
                let listing = self.net_listing();
                return Some(snapshot::view_rows(e, |path| lists::path_exists(&listing, path)));
            }
            self.snap_view = None;
            return Some(snapshot::rows(&self.snaps, text, &self.config.prefix.calc, util::now_secs(), util::tz_offset_secs()));
        }
        // 計算のモードの中でも, 計算の拡張(`mipi `)は使える(K43)
        if self.mode == Mode::Calc {
            if let Some(r) = self.ext_rows(text, previous_list) {
                return Some(r);
            }
            let hints = self.ext.hints(text, &self.ext_taken());
            return if hints.is_empty() { None } else { Some(hints) };
        }
        if self.mode != Mode::All {
            return None;
        }
        if text.trim().is_empty() {
            if !self.config.search.recent {
                return None;
            }
            self.unpicked_view = true;
            return Some(self.with_ctx(&[], |ctx| hikidashi_core::recent::rows(ctx)));
        }
        let Some((i, rest)) = cscripts::list_target(&self.scripts, text) else { return self.ext_rows(text, previous_list) };
        let rest = rest.to_string();
        let path = self.scripts.get(i)?.path.clone();
        Some(self.load_keyword_list(&path, rest))
    }

    /// 新しい行にする. 選んでいた項目がまだあれば選んだままにする
    fn set_rows(&mut self, rows: Vec<Row>, tables: Vec<Arc<FileTable>>) {
        // 同じ入力のまま(先に出した一覧にファイルの結果が足された)で, 自分で選びを動かしていたときだけ保つ
        let keep = selected_row_index(self.user_moved.then(|| self.rows.get(self.sel)).flatten(), &rows);
        self.ext_top = None;
        self.install_rows(rows, tables, 0, keep.unwrap_or(0));
    }

    fn set_list_rows(&mut self, rows: Vec<Row>) {
        if let Some((meta, options, select_applies)) = self.list_display_options() {
            let keep = selected_row_index(self.user_moved.then(|| self.rows.get(self.sel)).flatten(), &rows);
            self.set_ext_rows_at(rows, meta.name.clone(), options.clone(), select_applies, keep);
        } else {
            if self.is_process_list() {
                self.unpicked_view = true;
                self.user_moved = false;
            }
            self.set_rows(rows, vec![]);
        }
    }

    fn set_ext_search_rows(&mut self, rows: Vec<Row>, keep: Option<usize>) {
        if let Some((meta, options)) = self.ext.display_options() {
            self.user_moved = keep.is_some();
            self.set_ext_rows_at(rows, meta.name.clone(), options.clone(), true, keep);
        }
    }

    fn set_ext_rows_at(&mut self, rows: Vec<Row>, name: String, options: hikidashi_ext::ListOptions,
        select_applies: bool, keep: Option<usize>) {
        let (top, selected) = options.position(rows.len(), router::VISIBLE_ROWS, select_applies, keep);
        self.ext_top = options.top.map(|_| top);
        self.unpicked_view = selected.is_none();
        if self.unpicked_view {
            self.user_moved = false;
        }
        if options.logs_position() {
            let selected = selected.map_or_else(|| "-".into(), |index| index.to_string());
            storage::log(&format!("ext: {name} showing {} rows (top {top}, selected {selected})", rows.len()));
        }
        self.install_rows(rows, vec![], top, selected.unwrap_or(top));
    }

    fn install_rows(&mut self, rows: Vec<Row>, tables: Vec<Arc<FileTable>>, top: usize, selected: usize) {
        self.rows = rows;
        self.tables = tables;
        self.sel = selected;
        self.top = top;
        self.check_ext_confirmation_selection();
        self.ensure_visible();
        self.layout();
    }

    fn on_files(&mut self, gen: u64) {
        let argument = self.waiting_argument_files(gen);
        if gen != self.gen && !argument {
            return;
        }
        let done = {
            let mut slot = self.searcher.result.lock().unwrap();
            if slot.as_ref().is_some_and(|done| done.gen == gen) { slot.take() } else { None }
        };
        let Some(done) = done else { return };
        if argument {
            self.on_argument_files(done);
            return;
        }
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_QUICK);
        }
        self.stats.last_search_ms = done.elapsed_ms;
        self.pending = None;
        let input = self.input();
        let text = self.edit_text();
        let query = self.search_query(&input, &text);
        let rows = self.build_rows(query, &done.hits, &done.tables, None);
        self.log_search_results(&text, query.0, SearchFiles::Arrived(done.elapsed_ms), &rows);
        // 先に出した一覧で選びを動かしていなければ1行目を選ぶ
        self.set_rows(rows, done.tables);
    }

    /// 打ってすぐEnterを押したとき, 今の入力の結果がまだなら少し(最大0.3秒)待つ. 前の入力の結果を開かないように
    fn wait_pending(&mut self) {
        let Some((g, _)) = &self.pending else { return };
        let g = *g;
        if g != self.gen {
            return;
        }
        let until = Instant::now() + std::time::Duration::from_millis(300);
        while Instant::now() < until {
            let ready = self.searcher.result.lock().unwrap().as_ref().is_some_and(|d| d.gen == g);
            if ready {
                self.on_files(g);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // 間に合わなければ, ファイル以外の結果で決める
        if let Some((_, rows)) = self.pending.take() {
            self.set_rows(rows, vec![]);
        }
    }

    fn on_quick_timer(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_QUICK);
        }
        if let Some((g, rows)) = self.pending.take() {
            if g == self.gen {
                self.set_rows(rows, vec![]);
                // ファイルの結果はまだ来る. 待っている印として世代は残す
            }
        }
    }

    fn status_message(&self) -> Option<(String, bool)> {
        if let Some(e) = &self.config_error {
            return Some((e.clone(), true));
        }
        if let Some(m) = &self.message {
            return Some(m.clone());
        }
        if let Some(name) = self.file_open.opening_name() {
            return Some((format!("Opening {name}…"), false));
        }
        if self.composing() || self.ai_offer.showing {
            return None;
        }
        if let Some(updating) = self.list_status() {
            return Some((updating, false));
        }
        if self.menu.is_none() && !self.script_view {
            let options = self.ext.display_options()
                .or_else(|| self.list_display_options().map(|(meta, opts, _)| (meta, opts)));
            if let Some((meta, opts)) = options {
                if let Some(status) = &opts.status {
                    // 本体のモードの拡張の文は, 本体が出していたときと同じく訳す.
                    let status = if Mode::from_extension_name(&meta.name).is_some() { i18n::tr(status) } else { status.clone() };
                    return Some((status, opts.status_warn));
                }
            }
        }
        if let Some(error) = self.dict_line_error() {
            return Some((error.skipped_message(), true));
        }
        if !self.capture && self.compose.is_some() && self.drafts.has_draft() && self.mode == Mode::All && self.edit_text().is_empty() {
            let k = self.config.keys.label(KeyAction::Write);
            if !k.is_empty() {
                return Some((format!("Draft kept. {k} to continue writing"), false));
            }
        }
        let st = self.shared.status.lock().unwrap();
        let parts: Vec<&str> = st.iter().filter(|s| !s.is_empty()).map(String::as_str).collect();
        if !parts.is_empty() {
            return Some((parts.join("  "), false));
        }
        if self.capture {
            return Some(("Esc to cancel".into(), false));
        }
        None
    }

    fn dict_line_error(&self) -> Option<&userdict::LineError> {
        if self.mode == Mode::Dict { self.user_dict.current.errors().first() } else { None }
    }

    fn status_text(&self) -> Option<StatusText<'_>> {
        let base = self.base_status_text();
        let notice = self.saved_list_notice().map(|text| (text, true))
            .or_else(|| self.ext.file_choice_status.as_ref().map(|(text, error)| (text.as_str(), *error)));
        if let Some((text, error)) = notice {
            if let Some(StatusText::Shortcuts(hints)) = base {
                return Some(StatusText::FileNotice(hints, text, error));
            }
            if base.is_none() || self.list_view.is_some() {
                return Some(StatusText::FileNotice(vec![], text, error));
            }
        }
        base
    }

    fn base_status_text(&self) -> Option<StatusText<'_>> {
        use std::borrow::Cow;
        if self.ext.file_choice.is_some() || self.list_file_choice().is_some() {
            return Some(StatusText::Shortcuts(vec![("Enter", Cow::Borrowed("Choose…")), ("Esc", Cow::Borrowed("Cancel"))]));
        }
        if let Some((text, error)) = &self.ext.permission_status {
            return Some(StatusText::ExtResult(text, *error));
        }
        if self.ext.permission.is_some() {
            return Some(StatusText::Shortcuts(vec![("Enter", Cow::Borrowed("Allow")), ("Esc", Cow::Borrowed("Cancel"))]));
        }
        if self.kind_actions.confirmation.as_ref().is_some_and(kind_actions::Confirmation::is_keyword) {
            return Some(StatusText::Shortcuts(vec![("Enter", Cow::Borrowed("Run")), ("Esc", Cow::Borrowed("Cancel"))]));
        }
        if let Some(prompt) = &self.kind_actions.arguments {
            if prompt.required_until.is_some() {
                return Some(StatusText::Message(format!("Type {}", prompt.flow.current().0.name), false));
            }
            let (n, total) = prompt.flow.position();
            let mut hints = vec![("Enter", Cow::Borrowed(if n == total { "Run" } else { "Next" })), ("Esc", Cow::Borrowed("Back"))];
            if let Some(view) = &self.kind_actions.candidates {
                if let Some(status) = &view.status {
                    return Some(StatusText::Message(status.clone(), false));
                }
                hints.insert(0, ("↓↑", Cow::Borrowed("Choose")));
            } else if self.argument_ghost().is_some() {
                hints.insert(0, ("Tab", Cow::Borrowed("Complete")));
            } else if self.edit_text().is_empty() {
                if let Some(value) = prompt.previous() {
                    hints.push(("Tab", Cow::Owned(format!("Use {value}"))));
                }
            }
            return Some(StatusText::Shortcuts(hints));
        }
        if let Some(next) = self.inline_argument_next() {
            let mut hints = vec![("Enter", Cow::Borrowed(if next { "Next" } else { "Start" })), ("Esc", Cow::Borrowed("Back"))];
            if let Some(view) = &self.kind_actions.candidates {
                if let Some(status) = &view.status {
                    return Some(StatusText::Message(status.clone(), false));
                }
                hints[0].1 = Cow::Borrowed(if next { "Next" } else { "Run" });
                if matches!(self.inline_argument_kind(), Some(hikidashi_core::scripts::ArgumentKind::Row { .. })) {
                    hints.insert(1, ("( )", Cow::Borrowed("Search")));
                }
                if next {
                    hints.insert(0, ("Space", Cow::Borrowed("Next")));
                }
                hints.insert(0, ("↓↑", Cow::Borrowed("Choose")));
            } else if self.argument_ghost().is_some() {
                hints.insert(0, ("Tab", Cow::Borrowed("Complete")));
            }
            return Some(StatusText::Shortcuts(hints));
        }
        if self.file_open.opening_name().is_some() || self.message.as_ref().is_some_and(|(_, error)| *error) {
            return self.status_message().map(|(text, error)| StatusText::Message(text, error));
        }
        if !self.composing() && !self.ai_offer.showing && self.menu.is_none() && !self.capture && !self.script_view {
            if let Some((progress, frame)) = self.ext_actions.arrange_progress() {
                return Some(StatusText::ExtRunning(progress.to_string(), frame));
            }
            if let Some((title, frame)) = self.ext.searching() {
                return Some(StatusText::ExtRunning(format!("Searching {title}…"), frame));
            }
            if let Some((title, frame)) = self.ext_actions.running() {
                return Some(StatusText::ExtRunning(format!("{title}…"), frame));
            }
            if let Some((text, bad)) = self.ext_actions.status(|| self.list_status().is_some()) {
                return Some(StatusText::ExtResult(text, bad));
            }
        }
        let show_file_notice = self.saved_list_notice().is_some()
            || self.ext.file_choice_status.is_some() && self.list_display_options().is_some();
        if !show_file_notice {
            if let Some((text, error)) = self.status_message() {
                return Some(StatusText::Message(text, error));
            }
        }
        if self.ai_offer.showing {
            return Some(StatusText::Shortcuts(vec![("Enter", Cow::Borrowed("Save")), ("Esc", Cow::Borrowed("Cancel"))]));
        }
        if self.composing() || self.menu.is_some() {
            return None;
        }
        // [keys]は修飾キーを足したEnter用. ここで案内する操作は固定キーを使う.
        const KEYS: help::SearchKeys<'static> = help::SearchKeys {
            help: "?", history: "↑", enter: "Enter", actions: "→", complete: "Tab", save: "Ctrl+S",
        };
        if self.ext.view {
            let row = self.rows.get(self.sel).filter(|_| !self.nothing_selected())?;
            let mut hints = Vec::new();
            let ext_row = self.ext.row(self.sel);
            let enter = if self.ext.setup.is_some() {
                Some("Open settings")
            } else if self.ext.row_style(self.sel).is_some_and(|style| style.enter_none) {
                None
            } else if let Some((_, row, true)) = ext_row {
                row.actions.first().map(|action| action.title.as_str())
            } else {
                self.ext.hints.get(self.sel).and_then(Option::as_deref).or(match &row.action {
                    Action::Fill(_) => Some("Fill"),
                    Action::Copy(text) if !text.is_empty() => Some("Copy"),
                    _ => None,
                })
            };
            if let Some(enter) = enter {
                hints.push((KEYS.enter, Cow::Borrowed(enter)));
            }
            if self.ext.copies.get(self.sel).is_some_and(|copies| !copies.is_empty())
                || ext_row.is_some_and(|(_, row, _)| !row.actions.is_empty())
            {
                hints.push((KEYS.actions, Cow::Borrowed("Actions")));
            }
            if self.ext.completes.get(self.sel).is_some_and(Option::is_some) {
                hints.push((KEYS.complete, Cow::Borrowed("Complete")));
            }
            return (!hints.is_empty()).then_some(StatusText::Shortcuts(hints));
        }
        if self.script_view || !matches!(self.mode, Mode::All | Mode::App | Mode::File | Mode::Bookmark | Mode::Wsl | Mode::Box | Mode::Calc | Mode::Kill | Mode::Dict) {
            return None;
        }
        let has_results = self.rows.iter().any(|row| !matches!(&row.action, Action::Copy(s) if s.is_empty()));
        let selected = self.rows.get(self.sel);
        let open_in = selected.and_then(|row| {
            let is_dir = match row.kind? {
                RowKind::File if !self.config.open.ext.is_empty() => false,
                RowKind::Folder if !self.config.open.folder.is_empty() => true,
                _ => return None,
            };
            let path = router::row_value(row, self)?;
            hikidashi_core::openwith::enter_app(&self.config, &path, is_dir).map(|app| app.name.as_str())
        });
        let mut hints = help::shortcut_hints(self.mode, &self.edit_text(), has_results, selected, open_in, &KEYS);
        if let Some(style) = self.list_item_style(self.sel) {
            if style.enter_none || self.nothing_selected() {
                hints.retain(|(key, _)| *key != KEYS.enter);
            } else if self.list_enter_runs_action(self.sel) {
                if let Some((_, action_row)) = self.list_ext_row(self.sel) {
                    hints.retain(|(key, _)| *key != KEYS.enter);
                    hints.insert(0, (KEYS.enter, Cow::Owned(action_row.actions[0].title.clone())));
                }
            }
        }
        (!hints.is_empty()).then_some(StatusText::Shortcuts(hints))
    }

    fn repaint_selection(&mut self) {
        // 拡張の行は, 選びを移すと下の案内の有無が変わる.
        if self.menu.is_none() && (self.ext.view || self.list_ext_row(self.sel).is_some()) {
            self.layout();
        } else {
            unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); }
        }
    }

    fn on_ext_selection_changed(&mut self) {
        self.ext_actions.cancel_confirmation();
        if self.ext_actions.clear_result() {
            self.layout();
        }
    }

    /// 窓と入力欄の大きさを決めて描き直す
    pub fn layout(&mut self) {
        self.hide_path_tip();
        self.sync_ext_detail();
        if !self.ext.view || self.composing() || self.script_view || self.entering_action() || self.capture {
            self.ext.cancel_delayed_search(self.hwnd);
        }
        if self.composing() {
            self.layout_compose();
            return;
        }
        let d = self.dpi;
        let candidates = self.kind_actions.candidates.as_ref();
        let n = if let Some(m) = &self.menu {
            m.items.len()
        } else if let Some(prompt) = &self.kind_actions.arguments {
            usize::from(prompt.row().is_some()) + candidates.map_or(0, |view| view.rows.rows.len())
        } else if let Some(view) = candidates {
            view.rows.rows.len()
        } else if self.kind_actions.confirmation.is_some() {
            1
        } else {
            self.visible_rows()
        };
        let mut h = theme::INPUT_H;
        if n > 0 || self.menu.is_some() {
            h += theme::LIST_PAD * 2 + n as i32 * theme::ROW_H;
            if self.menu.is_some() {
                h += theme::MENU_TITLE_H + theme::STATUS_H;
            }
        }
        let width = if self.ext_detail.panel().is_some() {
            h = h.max(theme::INPUT_H + theme::DETAIL_MIN_HEIGHT);
            theme::DETAIL_LIST_WIDTH + theme::DETAIL_WIDTH
        } else {
            theme::WIDTH
        };
        if self.menu.as_ref().is_some_and(|m| m.actions_start.is_some()) {
            h += theme::MENU_TITLE_H;
        }
        if self.menu.as_ref().is_some_and(|m| m.refresh_start.is_some()) {
            h += theme::LIST_SEPARATOR_H;
        }
        // 箱の上のパスと余白. 折り返した行の分は, ほかの高さを足し終えてから足す(画面の下に届くかを見るため)
        let preview_key = self.kind_actions.confirmation.as_ref().map(|c| c.path.clone())
            .or_else(|| self.ext.permission.as_ref().map(|p| p.path.clone()));
        if preview_key.is_some() {
            h += theme::SCRIPT_PREVIEW_PAD * 4 + theme::SCRIPT_PREVIEW_LINE;
        }
        if self.kind_actions.inline.is_some() {
            h += theme::ARG_HEAD_H;
        }
        if candidates.is_some_and(|view| view.rows.recent != 0) {
            h += theme::ARG_HEAD_H;
        }
        if self.kind_actions.inline.is_some() || self.kind_actions.arguments.is_some() {
            h += theme::ARG_COMMAND_H;
        }
        if self.status_text().is_some() && self.menu.is_none() {
            h += theme::STATUS_H;
        }
        match preview_key {
            Some(key) => h += self.fit_preview(key, scale(width, d), h),
            None => self.preview_scroll = PreviewScroll::default(),
        }
        self.resize_launcher(scale(width, d), scale(h, d));
        self.position_edit();
        unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); }
        self.restart_path_tip_tracking();
    }

    /// 許可の箱とスクリプトの確認の箱の行を折り返して数え, 見せる行数を決める(X48).
    /// 全部を出すと窓が画面の作業領域の下に届くときだけ, 入る行数(少なくとも3行)にしてホイールで送る.
    /// `h`はほかの部分の高さ(DPIを掛ける前). 足す高さを返す
    fn fit_preview(&mut self, key: String, width_px: i32, h: i32) -> i32 {
        let total = unsafe {
            let hdc = GetDC(Some(self.hwnd));
            let n = paint::preview_lines(hdc, self, width_px).len();
            ReleaseDC(Some(self.hwnd), hdc);
            n
        };
        let room = unsafe {
            let mut rc = RECT::default();
            let _ = GetWindowRect(self.hwnd, &mut rc);
            let mon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(mon, &mut mi).as_bool() {
                let free = (mi.rcWork.bottom - rc.top) * 96 / self.dpi.max(1) as i32 - h;
                (free / theme::SCRIPT_PREVIEW_LINE).max(3) as usize
            } else {
                usize::MAX
            }
        };
        let shown = total.min(room);
        let top = if self.preview_scroll.key == key { self.preview_scroll.top } else { 0 };
        let next = PreviewScroll { key, top: top.min(total - shown), shown, total };
        if (&next.key, next.total, next.shown) != (&self.preview_scroll.key, self.preview_scroll.total, self.preview_scroll.shown) {
            storage::log(&format!("preview: {} lines, showing {}", next.total, next.shown));
        }
        self.preview_scroll = next;
        theme::SCRIPT_PREVIEW_LINE * shown as i32
    }

    fn resize_launcher(&self, width: i32, height: i32) {
        unsafe {
            let mut rc = RECT::default();
            let _ = GetWindowRect(self.hwnd, &mut rc);
            let old_width = rc.right - rc.left;
            let (x, width) = if width != old_width {
                let mon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                if GetMonitorInfoW(mon, &mut mi).as_bool() {
                    centered_width(rc.left, old_width, width, mi.rcWork.left, mi.rcWork.right)
                } else {
                    (rc.left + (old_width - width) / 2, width)
                }
            } else {
                (rc.left, width)
            };
            if (rc.left, old_width, rc.bottom - rc.top) != (x, width, height) {
                let _ = SetWindowPos(self.hwnd, None, x, rc.top, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
    }

    pub(super) fn body_list_width(&self, width: i32) -> i32 {
        if self.ext_detail.panel().is_some() {
            (width - scale(theme::DETAIL_WIDTH, self.dpi)).max(width / 2)
        } else {
            width
        }
    }

    fn restart_path_tip_tracking(&mut self) {
        if !self.visible() || self.menu.is_some() || self.mode_ring.is_some() {
            return;
        }
        let mut screen = POINT::default();
        if unsafe { GetCursorPos(&mut screen).is_err() || WindowFromPoint(screen) != self.hwnd } {
            return;
        }
        let mut client = screen;
        if !unsafe { windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut client).as_bool() } {
            return;
        }
        let Some(i) = self.row_at(client.x, client.y) else { return };
        if !paint::has_path_subtitle(self, i) {
            return;
        }
        let mut event = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_HOVER | TME_LEAVE,
            hwndTrack: self.hwnd,
            dwHoverTime: HOVER_DEFAULT,
        };
        self.path_tip_tracking = unsafe { TrackMouseEvent(&mut event).is_ok() };
    }

    fn position_edit(&self) {
        if !self.capture && self.kind_actions.arguments.is_none() {
            let t = cue_for(self.mode);
            if CUE.with_borrow(|cue| cue != t) {
                set_cue(self.edit, t);
            }
        }
        let d = self.dpi;
        let x = paint::chip_rect(self).right + scale(10, d);
        let eh = scale(theme::INPUT_FONT + 10, d);
        let y = (scale(theme::INPUT_H, d) - eh) / 2;
        unsafe {
            let mut client = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut client);
            let w = (client.right - scale(theme::PAD_X, d) - x).max(1);
            let mut rc = RECT::default();
            let _ = GetWindowRect(self.edit, &mut rc);
            let mut pt = [POINT { x: rc.left, y: rc.top }];
            windows::Win32::Graphics::Gdi::MapWindowPoints(None, Some(self.hwnd), &mut pt);
            if (pt[0].x, pt[0].y, rc.right - rc.left, rc.bottom - rc.top) != (x, y, w, eh) {
                // 左の印の幅が変わったときは, 案内の文字が欠けないように全部描き直す(K43)
                let _ = SetWindowPos(self.edit, None, x, y, w, eh, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS);
                let _ = InvalidateRect(Some(self.edit), None, true);
            }
        }
    }

    fn set_dpi(&mut self, dpi: u32) {
        if dpi == self.dpi {
            return;
        }
        self.remove_mode_ring();
        self.dpi = dpi;
        self.fonts = Fonts::new(dpi);
        self.icons.set_size(scale(theme::ICON, dpi));
        if let Some(c) = &mut self.compose {
            c.set_font_dpi(dpi);
        }
        unsafe {
            SendMessageW(self.edit, WM_SETFONT, Some(WPARAM(self.fonts.input.0 as usize)), Some(LPARAM(1)));
        }
    }

    /// 窓を出す(A2: マウスカーソルがあるモニターの中央やや上)
    fn show(&mut self) {
        if !self.capture && !self.composing() && self.has_ai_offer(None) {
            self.clear_action_view();
            self.ai_offer.showing = true;
        }
        self.show_inner(true);
    }

    /// `select_all`なら前回の入力を全選択で残す(A3). 選んだ文字や`--query`の文字を入れて出すときは, カーソルを末尾に置く
    fn show_inner(&mut self, select_all: bool) {
        if !self.visible() {
            self.ext_actions.display_id = self.ext_actions.display_id.wrapping_add(1);
        }
        let _d = diag::doing("show the window");
        self.shared.note_shown();
        self.remove_mode_ring();
        self.sync_theme();
        let t0 = self.stats.hotkey_at.take().unwrap_or_else(Instant::now);
        unsafe {
            let fg = GetForegroundWindow();
            if fg != self.hwnd && !self.visible() {
                self.prev_fg = fg.0 as isize;
            }
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            // 窓が出たときにマウスの下の行が選ばれないよう, いまの位置を覚える
            self.last_mouse = (pt.x, pt.y);
            let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(mon, &mut mi);
            let (mut dx, mut dy) = (96u32, 96u32);
            let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            self.set_dpi(dx);
            let wa = mi.rcWork;
            let w = scale(theme::WIDTH, dx);
            let x = wa.left + (wa.right - wa.left - w) / 2;
            let y = wa.top + (wa.bottom - wa.top) * 22 / 100;
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, w, scale(theme::INPUT_H, dx), SWP_NOACTIVATE);
        }
        // 窓の一覧は出すたびに取り直す(H4). プロセスはkillの拡張が読むたびに取る
        let wins = winlist::windows(self.hwnd.0 as isize);
        self.windows = Catalog::new(winlist::window_items(&wins));
        self.reload_bookmarks();
        self.check_scripts();
        self.reload_ext();
        // サイトのアイコンは, ブラウザーで開くと増えるので30分ごとに読み直す
        if self.favicons_at.is_none_or(|t| t.elapsed().as_secs() > 30 * 60) {
            self.load_favicons();
        }
        self.history.reset();
        if !self.visible() && !self.composing() && !self.capture && self.drafts.has_draft() {
            storage::log("compose: draft kept, showing search");
        }
        // 印(モード)は付けたまま出す(K74. K51では外していた). 文字は全選択で残るので, 打てばその印のまま続き,
        // `Backspace`1回で文字と印が両方消える
        self.refresh();
        if self.composing() {
            // 書く窓では日本語で書くことが多いのでIMEは変えない
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOW);
            }
            self.focus_compose();
            self.compose_sync();
            self.stats.last_show_ms = t0.elapsed().as_secs_f64() * 1000.0;
            return;
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            actions::set_foreground(self.hwnd);
            let _ = SetFocus(Some(self.edit));
            if select_all {
                // 前回の入力を全選択で残す(A3)
                SendMessageW(self.edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            }
        }
        system::ime_off(self.edit);
        self.stats.last_show_ms = t0.elapsed().as_secs_f64() * 1000.0;
        self.stats.shown_at = Some(Instant::now());
    }

    fn dismiss(&mut self) {
        self.clear_action_view();
        self.log_search_event(SearchEvent::Left, &self.rows);
        self.hide();
    }

    fn hide(&mut self) {
        self.file_open.display_id = self.file_open.display_id.wrapping_add(1);
        self.kind_actions.inline = None;
        self.kind_actions.candidates = None;
        self.kind_actions.scans = argrows::Scans::default();
        self.ai_offer.showing = false;
        self.clear_action_view();
        self.hide_path_tip();
        self.close_mode_ring("hide");
        self.chip_pressed = false;
        self.chip_hover = false;
        self.drag = None;
        unsafe {
            if GetCapture() == self.hwnd {
                let _ = ReleaseCapture();
            }
        }
        self.script_view = false;
        self.snap_view = None;
        self.ext.cancel_delayed_search(self.hwnd);
        self.ext.reset();
        self.ext_detail.reset(self.hwnd);
        self.ext_actions.clear_result();
        self.ext_actions.cancel_confirmation();
        self.list_view = None;
        self.ext_top = None;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            let _ = KillTimer(Some(self.hwnd), TIMER_QUICK);
        }
        self.searcher.cancel();
        self.menu = None;
        self.confirm = None;
        self.message = None;
        if self.composing() {
            self.save_draft();
            self.close_compose();
        }
        if self.capture {
            self.end_capture(false);
        }
    }

    fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() }
    }

    fn toggle(&mut self) {
        if !self.visible() {
            self.show();
        } else if self.composing() && unsafe { GetForegroundWindow() } != self.hwnd {
            self.focus_compose();
        } else {
            self.dismiss();
        }
    }

    fn focus_compose(&self) {
        unsafe {
            actions::set_foreground(self.hwnd);
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
        self.focus_input();
    }

    fn focus_input(&self) {
        let target = self.compose.as_ref().filter(|_| self.composing()).map_or(self.edit, |c| c.hwnd);
        unsafe {
            let _ = SetFocus(Some(target));
        }
    }

    /// ChromeとEdgeのブックマークを読む(E1). ある方だけ. 2行目の頭にどちらのものかを出す
    fn reload_bookmarks(&mut self) {
        let _d = diag::doing("read bookmarks");
        let browsers = [actions::Browser::Chrome, actions::Browser::Edge];
        let paths: Vec<PathBuf> = browsers.iter().map(|b| b.user_data(&self.config).join(b.profile(&self.config)).join("Bookmarks")).collect();
        let mtimes: Vec<Option<SystemTime>> = paths.iter().map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok()).collect();
        if mtimes.iter().any(Option::is_some) && mtimes == self.bookmarks_mtime {
            return;
        }
        self.bookmarks_mtime = mtimes;
        let mut items = Vec::new();
        for (b, path) in browsers.iter().zip(&paths) {
            let Ok(text) = std::fs::read_to_string(path) else { continue };
            for mut it in builtin::parse_bookmarks(&text) {
                it.sub = format!("{} · {}", b.label(), it.sub);
                it.args = b.key().to_string();
                items.push(it);
            }
        }
        self.bookmarks = Catalog::new(items);
        self.load_favicons();
    }

    /// ブックマークのアイコン(favicon)を, ChromeとEdgeの`Favicons`から読む(2026-11-24). ブックマークを読み直したときと, 30分ごと.
    /// ブラウザーが使っている間は鍵がかかるので, 一時フォルダーに写して別のスレッドで読み, 終わったら知らせる
    fn load_favicons(&mut self) {
        self.favicons_at = Some(Instant::now());
        let mut jobs = vec![];
        for b in [actions::Browser::Chrome, actions::Browser::Edge] {
            let path = b.user_data(&self.config).join(b.profile(&self.config)).join("Favicons");
            let urls: Vec<String> = self.bookmarks.items.iter().filter(|it| it.args == b.key()).map(|it| it.target.clone()).collect();
            if !urls.is_empty() && path.is_file() {
                jobs.push((b.key().to_string(), path, urls));
            }
        }
        if jobs.is_empty() {
            return;
        }
        let want = scale(theme::ICON, self.dpi.max(96)) as i64;
        let out = self.favicons.clone();
        let hwnd = self.hwnd.0 as isize;
        let _ = std::thread::Builder::new().name("favicons".into()).spawn(move || {
            let mut all = std::collections::HashMap::new();
            let tmp = storage::temp_dir();
            let _ = std::fs::create_dir_all(&tmp);
            let mut total = 0;
            for (key, path, urls) in jobs {
                total += urls.len();
                let copy = tmp.join(format!("favicons-{key}.db"));
                if let Err(e) = std::fs::copy(&path, &copy) {
                    storage::log(&format!("favicons: could not copy {}: {e}", path.display()));
                    continue;
                }
                match hikidashi_core::boxdrive::Connection::open(&copy) {
                    Ok(conn) => {
                        for (k, v) in hikidashi_core::favicon::read(&conn, &urls, want) {
                            all.entry(k).or_insert(v);
                        }
                    }
                    Err(e) => storage::log(&format!("favicons: could not open {}: {e}", path.display())),
                }
                let _ = std::fs::remove_file(&copy);
            }
            storage::log(&format!("favicons: {} of {} bookmarks", all.len(), total));
            *out.lock().unwrap() = all;
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_APP_FAVICONS, WPARAM(0), LPARAM(0));
            }
        });
    }

    /// 塗ってある色と今のテーマが違えば塗り直す
    fn sync_theme(&mut self) {
        if self.themed_dark != theme::is_dark() {
            self.apply_theme();
        }
    }

    /// ライトとダークが変わったとき(K39): 枠, 書く窓, 入力欄を塗り直す
    fn apply_theme(&mut self) {
        self.themed_dark = theme::is_dark();
        set_border_color(self.hwnd);
        settings::apply_theme();
        if let Some(c) = &mut self.compose {
            c.apply_theme();
        }
        if let Some(ring) = &mut self.mode_ring {
            let _ = ring.redraw();
        }
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, true);
            let _ = InvalidateRect(Some(self.edit), None, true);
        }
    }

    fn reload_config(&mut self) {
        let (cfg, err) = storage::load_config();
        self.sync_tray_tip(false);
        if cfg.ui.mode_buttons != self.config.ui.mode_buttons || cfg.prefix != self.config.prefix
            || cfg.extensions != self.config.extensions {
            self.remove_mode_ring();
        }
        log_config(&cfg, err.as_ref());
        self.sync_theme();
        let files_changed = cfg.files != self.config.files || cfg.wsl != self.config.wsl || cfg.apps != self.config.apps;
        self.config_error = err.map(|e| e.0);
        self.config = cfg.clone();
        *self.shared.config.lock().unwrap() = cfg;
        self.rebuild_commands();
        self.ext.settings.set_options(&self.config.ext);
        self.ext.settings.set_off(&self.config.extensions.off);
        self.apply_apps();
        self.sync_clip_listener();
        self.apply_selection_hotkey();
        self.bookmarks_mtime.clear();
        self.reload_bookmarks();
        if files_changed {
            self.shared.rebuild.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(c) = &mut self.compose {
            c.hide_marks = self.config.chatgpt.hide_marks;
        }
        if self.visible() {
            if self.composing() {
                self.compose_sync();
            } else if !self.script_view && !self.entering_action() {
                self.refresh();
            }
        }
        settings::config_changed();
    }

    fn on_settings_import(&mut self) {
        self.check_scripts();
        self.reload_config();
        self.reload_ext();
    }

    fn apply_apps(&mut self) {
        let mut items = self.shared.apps.lock().unwrap().clone().unwrap_or_default();
        router::apply_aliases(&mut items, &self.config.alias);
        self.apps = Catalog::new(items);
    }

    fn stats_rows(&self) -> Vec<Row> {
        let t = self.shared.snapshot();
        let files: usize = t.iter().map(|x| x.len()).sum();
        let mem: usize = t.iter().map(|x| x.memory()).sum();
        let (ws, private) = system::memory();
        let lines = vec![
            (format!("Files: {}", group(files)), format!("{} indexes", t.len())),
            (format!("Index memory: {:.1} MB", mem as f64 / 1e6), "Names and parents".to_string()),
            (format!("Process memory: {:.1} MB", private as f64 / 1e6), format!("Working set {:.1} MB", ws as f64 / 1e6)),
            (format!("Last file search: {:.1} ms", self.stats.last_search_ms), "Target: 30 ms".to_string()),
            (format!("Last show: {:.1} ms", self.stats.last_show_ms), "Target: 50 ms".to_string()),
            (format!("Apps: {}  Bookmarks: {}", self.apps.len(), self.bookmarks.len()), format!("Dictionary: {}", self.dict.get().map(|d| d.len()).unwrap_or(0))),
            match self.shared.box_lookup.lock().unwrap().as_ref() {
                Some(b) => (
                    format!("Box: {}", group(b.table.len().saturating_sub(1))),
                    format!("Read from Box Drive in {:.1} s · {} IDs", b.took.as_secs_f64(), group(b.files.len() + b.folders.len())),
                ),
                None => ("Box: not read".to_string(), "Box Drive data (sync.db) was not found or could not be read. See hikidashi.log".to_string()),
            },
        ];
        let all: Vec<String> = lines.iter().map(|(a, b)| format!("{a} ({b})")).collect();
        let all = all.join("\n");
        lines
            .into_iter()
            .map(|(name, sub)| Row {
                name,
                sub,
                sub_bold: vec![],
                sub_full_path: None,
                tag: "copy".into(),
                positions: vec![],
                action: Action::Copy(all.clone()),
                kind: Some(RowKind::Text),
                learn_key: None,
                warn: false,
                icon: router::Icon::Calc,
                score: 0,
                parts: Default::default(),
            })
            .collect()
    }

    // ---- 入力 ----

    fn on_text_changed(&mut self) {
        if self.kind_actions.arguments.is_some() {
            self.update_prompt_choices(&self.edit_text(), false);
            return;
        }
        if self.kind_actions.confirmation.is_some() {
            return;
        }
        self.ai_offer.showing = false;
        self.hide_path_tip();
        self.ring_query = false;
        let text = self.edit_text();
        // 履歴から入れた文字はEN_CHANGEを通らないので, ここに来るのは自分で打ったとき
        self.history.reset();
        self.message = None;
        // 保存した結果を見返していても, 打ったら一覧に戻る
        self.snap_view = None;
        // 先頭に接頭辞とスペースを打ったら, 入力欄の左の印にする(K3)
        if self.mode == Mode::All {
            let (mode, rest) = router::parse(&text, &self.config.prefixes());
            if mode == Mode::ChatGpt && self.compose.is_some() {
                // `c `はすぐ長い質問の窓にする(K24のQ1)
                let rest = rest.to_string();
                self.start_chatgpt(&rest);
                return;
            }
            if mode != Mode::All {
                self.mode = mode;
                let rest = rest.to_string();
                self.set_edit_text(&rest);
            }
        }
        if self.animations {
            self.glow = Some(Instant::now());
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_GLOW, 16, None);
            }
        }
        self.refresh();
    }

    /// 入力欄に入れる(使い方の例, `?`の一覧. K49, K62). キーワードなら左の印にする(打ったときと同じ)
    fn fill(&mut self, t: &str) {
        if self.mode == Mode::All {
            let (mode, rest) = router::parse(t, &self.config.prefixes());
            if mode == Mode::ChatGpt && self.compose.is_some() {
                let rest = rest.to_string();
                self.start_chatgpt(&rest);
                return;
            }
            if mode != Mode::All {
                self.mode = mode;
                let rest = rest.to_string();
                self.set_edit_text(&rest);
                self.refresh();
                return;
            }
        }
        self.set_edit_text(t);
        self.refresh();
    }

    /// 入力欄の文字を変える(EN_CHANGEはwith_appが使用中なので無視される)
    fn set_edit_text(&mut self, s: &str) {
        self.ai_offer.showing = false;
        self.ring_query = false;
        let w = WStr::new(s);
        unsafe {
            let _ = SetWindowTextW(self.edit, w.pcwstr());
            let n = s.encode_utf16().count();
            SendMessageW(self.edit, EM_SETSEL, Some(WPARAM(n)), Some(LPARAM(n as isize)));
        }
        self.position_edit();
    }

    fn set_input(&mut self, input: &str) {
        let (mode, rest) = router::parse(input, &self.config.prefixes());
        if mode == Mode::ChatGpt && self.compose.is_some() {
            let rest = rest.to_string();
            self.start_chatgpt(&rest);
            return;
        }
        self.mode = mode;
        let rest = rest.to_string();
        self.set_edit_text(&rest);
        self.refresh();
    }

    /// 窓に見えている行の数(最大8行. C2)
    pub fn visible_rows(&self) -> usize {
        self.rows.len().saturating_sub(self.top).min(router::VISIBLE_ROWS)
    }

    fn max_top(&self) -> usize {
        self.rows.len().saturating_sub(router::VISIBLE_ROWS).max(self.ext_top.unwrap_or(0))
    }

    /// 選んでいる行が見えるようにスクロールする
    fn ensure_visible(&mut self) {
        let old_top = self.top;
        let old_visible = self.visible_rows();
        let vis = router::VISIBLE_ROWS;
        if self.sel < self.top {
            self.top = self.sel;
        } else if self.sel >= self.top + vis {
            self.top = self.sel + 1 - vis;
        }
        self.top = self.top.min(self.max_top());
        if self.top != old_top {
            self.hide_path_tip();
            if self.ext_top.is_some() && self.visible_rows() != old_visible {
                self.layout();
            }
        }
    }

    /// 選びをその行に移す(PageUp/PageDown, マウス)
    fn select(&mut self, i: usize) {
        if let Some(m) = &mut self.menu {
            if i < m.items.len() && m.sel != i {
                m.sel = i;
                unsafe {
                    let _ = InvalidateRect(Some(self.hwnd), None, false);
                }
            }
            return;
        }
        if i >= self.rows.len() || (i == self.sel && !self.nothing_selected()) {
            return;
        }
        self.sel = i;
        self.user_moved = true;
        self.confirm = None;
        self.ensure_visible();
        self.on_ext_selection_changed();
        self.repaint_selection();
    }

    /// ホイールで見える範囲を動かす. 選びは見えている行の中に収める(C2)
    fn scroll(&mut self, lines: i32) {
        // 許可の箱やスクリプトの確認の箱が窓に入りきらないときは, 箱の中を送る(X48)
        let view = &mut self.preview_scroll;
        if view.total > view.shown && (self.kind_actions.confirmation.is_some() || self.ext.permission.is_some()) {
            let top = (view.top as i32 + lines).clamp(0, (view.total - view.shown) as i32) as usize;
            if top != view.top {
                view.top = top;
                unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); }
            }
            return;
        }
        if self.composing() || self.menu.is_some() || self.entering_action() || self.rows.is_empty() {
            return;
        }
        let top = (self.top as i32 + lines).clamp(0, self.max_top() as i32) as usize;
        if top == self.top {
            return;
        }
        self.hide_path_tip();
        let old_visible = self.visible_rows();
        self.top = top;
        let last = top + self.visible_rows() - 1;
        if self.sel < top || self.sel > last {
            self.sel = self.sel.clamp(top, last);
            self.user_moved = true;
            self.confirm = None;
            self.on_ext_selection_changed();
        }
        if self.visible_rows() != old_visible {
            self.layout();
        } else {
            self.repaint_selection();
        }
    }

    /// クライアントの座標にある行(一覧かTabのメニュー)
    fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        if self.entering_action() {
            return None;
        }
        if self.entering_action() {
            return None;
        }
        let d = self.dpi;
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let pad = scale(theme::LIST_PAD, d);
        if x < pad || x >= self.body_list_width(rc.right) - pad {
            return None;
        }
        let rh = scale(theme::ROW_H, d);
        let (y, n, off) = if let Some(m) = &self.menu {
            let mut y = y - scale(theme::INPUT_H, d) - scale(theme::MENU_TITLE_H, d) - pad;
            for (start, height) in [(m.actions_start, theme::MENU_TITLE_H), (m.refresh_start, theme::LIST_SEPARATOR_H)] {
                if let Some(start) = start {
                    let heading = start as i32 * rh;
                    if y >= heading {
                        y -= scale(height, d);
                        if y < heading {
                            return None;
                        }
                    }
                }
            }
            (y, m.items.len(), 0)
        } else {
            (y - scale(theme::INPUT_H, d) - pad, self.visible_rows(), self.top)
        };
        if y < 0 {
            return None;
        }
        let i = (y / rh) as usize;
        (i < n).then_some(i + off)
    }

    /// 左ボタンを押した. 書く窓ではつかまない(K119)
    fn drag_press(&mut self, edit: Option<(LPARAM, usize, usize)>) {
        self.drag = None;
        if self.composing() {
            return;
        }
        let from = message_pos();
        let mut rc = RECT::default();
        if unsafe { GetWindowRect(self.hwnd, &mut rc) }.is_err() {
            return;
        }
        self.drag = Some(WinDrag { from, win: POINT { x: rc.left, y: rc.top }, moving: false, edit });
    }

    /// 左ボタンを押したまま動いた. 5px動いたらウィンドウを動かし始め, そのあとはマウスについていく
    fn drag_move(&mut self, button: bool) -> DragStep {
        let Some(mut d) = self.drag else { return DragStep::None };
        if !button {
            self.drag = None;
            return DragStep::None;
        }
        let p = message_pos();
        let (dx, dy) = (p.x - d.from.x, p.y - d.from.y);
        let mut step = DragStep::Moving;
        if !d.moving {
            let t = scale(5, self.dpi);
            if dx.abs() < t && dy.abs() < t {
                return DragStep::Pending;
            }
            d.moving = true;
            self.drag = Some(d);
            // 離しても行を開かない. 円弧とパスの吹き出しは閉じる
            self.press_row = None;
            self.chip_pressed = false;
            self.hide_path_tip();
            self.close_mode_ring("move");
            unsafe {
                if let Ok(cursor) = LoadCursorW(None, IDC_SIZEALL) {
                    SetCursor(Some(cursor));
                }
            }
            step = DragStep::Started(d.edit);
        }
        unsafe {
            let _ = SetWindowPos(self.hwnd, None, d.win.x + dx, d.win.y + dy, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        step
    }

    /// 左ボタンを離した. ウィンドウを動かしていたらtrue
    fn drag_release(&mut self) -> bool {
        let Some(d) = self.drag.take() else { return false };
        if d.moving {
            let mut rc = RECT::default();
            let p = message_pos();
            unsafe {
                // 離す直前の動きの知らせ(WM_MOUSEMOVE)は届かないことがあるので, 離した位置まで動かす
                let _ = SetWindowPos(self.hwnd, None, d.win.x + p.x - d.from.x, d.win.y + p.y - d.from.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                let _ = GetWindowRect(self.hwnd, &mut rc);
            }
            // 離した直後のマウスの位置で行を選ばない(動かしたあとに続けて打つため)
            self.last_mouse = (p.x, p.y);
            storage::log(&format!("move: the window moved to ({}, {})", rc.left, rc.top));
        }
        d.moving
    }

    fn on_mouse_move(&mut self, x: i32, y: i32) {
        self.set_chip_hover(self.chip_at(x, y));
        if self.path_tip.as_ref().is_some_and(|tip| !tip.contains(x, y)) {
            self.hide_path_tip();
        }
        let mut pt = POINT { x, y };
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &mut pt);
        }
        // 窓が出たり大きさが変わったりしたときにも届くので, マウスが本当に動いたときだけ
        if (pt.x, pt.y) == self.last_mouse || self.composing() || self.kind_actions.hide_at.is_some() {
            return;
        }
        self.last_mouse = (pt.x, pt.y);
        let row = self.row_at(x, y);
        if let Some(i) = row {
            self.select(i);
        }
        let track = self.path_tip.is_none() && self.menu.is_none() && self.mode_ring.is_none()
            && row.is_some_and(|i| paint::has_path_subtitle(self, i));
        if track {
            let mut event = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_HOVER | TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: HOVER_DEFAULT,
            };
            self.path_tip_tracking = unsafe { TrackMouseEvent(&mut event).is_ok() };
        } else if self.path_tip_tracking {
            self.hide_path_tip();
        }
    }

    fn on_mouse_hover(&mut self) {
        if !std::mem::take(&mut self.path_tip_tracking) || !self.visible() || self.composing()
            || self.menu.is_some() || self.mode_ring.is_some()
        {
            return;
        }
        let mut screen = POINT::default();
        if unsafe { GetCursorPos(&mut screen).is_err() || WindowFromPoint(screen) != self.hwnd } {
            return;
        }
        let mut client = screen;
        if !unsafe { windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut client).as_bool() } {
            return;
        }
        let Some(i) = self.row_at(client.x, client.y) else { return };
        if let Some((path, rect)) = paint::path_tip_at(self, i, client.x, client.y) {
            self.path_tip = path_tip::Tip::show(self.hwnd, rect, screen, self.dpi, path);
        }
    }

    fn hide_path_tip(&mut self) {
        if std::mem::take(&mut self.path_tip_tracking) {
            let mut event = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_CANCEL | TME_HOVER,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe { let _ = TrackMouseEvent(&mut event); }
        }
        self.path_tip = None;
    }

    /// 1回のクリックで開く(押した行と離した行が同じとき)
    fn on_click(&mut self, x: i32, y: i32, down: bool) {
        if self.entering_action() || self.kind_actions.hide_at.is_some() {
            return;
        }
        if self.composing() {
            if down {
                // 帯をクリックしたときも, 続けて書けるようRichEditに戻す
                self.focus_input();
            }
            return;
        }
        let chip = self.chip_at(x, y);
        if down && chip {
            self.press_row = None;
            self.chip_pressed = true;
            unsafe { SetCapture(self.hwnd); }
            return;
        }
        if !down && std::mem::take(&mut self.chip_pressed) {
            unsafe { let _ = ReleaseCapture(); }
            if chip && !self.close_mode_ring("chip") {
                self.open_mode_ring();
            }
            return;
        }
        if down && self.close_mode_ring("click") {
            self.press_row = None;
            return;
        }
        let hit = self.row_at(x, y);
        if down {
            self.press_row = hit;
            if let Some(i) = hit {
                self.select(i);
            }
            return;
        }
        let pressed = self.press_row.take();
        if hit.is_some() && hit == pressed {
            self.user_moved = true;
            if let Some(i) = hit {
                self.select(i);
            }
            self.on_enter(0, false, false);
        }
    }

    fn chip_at(&self, x: i32, y: i32) -> bool {
        if self.composing() || self.capture || self.entering_action() || y < 0 || y >= scale(theme::INPUT_H, self.dpi) {
            return false;
        }
        let rc = paint::chip_rect(self);
        x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
    }

    fn set_chip_hover(&mut self, hover: bool) {
        if self.chip_hover == hover {
            return;
        }
        self.chip_hover = hover;
        unsafe {
            if hover {
                let mut event = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut event);
            }
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn open_mode_ring(&mut self) {
        self.hide_path_tip();
        self.animations = client_area_animation();
        let Some(mut ring) = mode_ring::Ring::open(self) else {
            storage::log("mode ring: could not open");
            return;
        };
        // モード選択を開いたら, 実行確認を解除する.
        self.confirm = None;
        self.ext_actions.cancel_confirmation();
        if ring.animating() && unsafe { SetTimer(Some(self.hwnd), TIMER_MODE_RING, 16, None) } == 0 {
            ring.finish_animation();
        }
        self.mode_ring = Some(ring);
        unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); }
    }

    fn remove_mode_ring(&mut self) -> bool {
        if self.mode_ring.take().is_none() {
            return false;
        }
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_MODE_RING);
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
        true
    }

    fn close_mode_ring(&mut self, reason: &str) -> bool {
        if !self.remove_mode_ring() {
            return false;
        }
        storage::log(&format!("mode ring: close {reason}"));
        true
    }

    fn pick_mode_ring(&mut self, kind: RingKind, name: &str) {
        self.remove_mode_ring();
        let mode = kind.mode();
        storage::log(&format!("mode ring: pick {name} (mode {})", mode_log_label(mode)));
        self.history.reset();
        self.snap_view = None;
        self.message = None;
        if mode == Mode::ChatGpt && self.compose.is_some() {
            self.start_chatgpt(self.edit_text().trim_start());
            return;
        }
        self.mode = mode;
        if kind == RingKind::More {
            self.set_edit_text("? ");
        }
        self.ring_query = true;
        self.refresh();
    }

    fn tick_mode_ring(&mut self) {
        if let Some(ring) = &mut self.mode_ring {
            let _ = ring.redraw();
            ring.update_hover();
            if ring.animating() {
                return;
            }
        }
        unsafe { let _ = KillTimer(Some(self.hwnd), TIMER_MODE_RING); }
    }

    /// 一覧でまだ何も選んでいない
    pub fn nothing_selected(&self) -> bool {
        self.unpicked_view && !self.user_moved && self.menu.is_none()
    }

    fn move_sel(&mut self, delta: i32) {
        // 何も選ばれていない形からの最初の↓は1行目を選ぶ
        if self.nothing_selected() && !self.rows.is_empty() {
            self.sel = if delta > 0 { 0 } else { self.rows.len() - 1 };
            self.user_moved = true;
            self.ensure_visible();
            self.on_ext_selection_changed();
            self.repaint_selection();
            return;
        }
        if let Some(m) = &mut self.menu {
            let n = m.items.len() as i32;
            if n > 0 {
                m.sel = ((m.sel as i32 + delta).rem_euclid(n)) as usize;
            }
        } else {
            let n = self.rows.len() as i32;
            if n > 0 {
                let selected = ((self.sel as i32 + delta).rem_euclid(n)) as usize;
                // 開いたときの位置を拡張が決めた一覧(予定など)では, 選びが変わったときだけ動かしたとみなす.
                self.user_moved |= selected != self.sel || self.ext_top.is_none();
                let changed = self.sel != selected;
                self.sel = selected;
                self.ensure_visible();
                if changed {
                    self.on_ext_selection_changed();
                }
            }
            self.confirm = None;
        }
        self.repaint_selection();
    }

    /// キーの処理. 処理したらtrue(入力欄には渡さない)
    fn on_key(&mut self, vk: u16, sys: bool, repeat: bool) -> bool {
        let escape = vk == VK_ESCAPE.0;
        match modering::key_action(self.mode_ring.is_some(), escape, repeat && self.dismiss_esc_held) {
            RingKeyAction::CloseEscape => {
                self.close_mode_ring("esc");
                self.dismiss_esc_held = true;
                return true;
            }
            RingKeyAction::ConsumeEscapeRepeat => return true,
            RingKeyAction::Close => { self.close_mode_ring("key"); }
            RingKeyAction::Continue if escape => self.dismiss_esc_held = false,
            RingKeyAction::Continue => {}
        }
        let down = |k: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) < 0 };
        let ctrl = down(VK_CONTROL);
        let shift = down(VK_SHIFT);
        let alt = sys || down(VK_MENU);
        if self.capture {
            return self.capture_key(vk, ctrl, shift, alt, down(VK_LWIN) || down(VK_RWIN));
        }
        if self.alt_shortcut(vk, ctrl, shift, alt) {
            return true;
        }
        if self.kind_actions.arguments.is_some() || self.kind_actions.inline.is_some() {
            return self.on_script_argument_key(vk, ctrl, shift, alt, repeat);
        }
        if self.kind_actions.confirmation.is_some() {
            if escape && !repeat {
                self.dismiss_esc_held = true;
                self.cancel_script_confirmation();
            } else if vk == VK_RETURN.0 && !repeat && !ctrl && !shift && !alt {
                self.confirm_action();
            }
            return true;
        }
        if self.kind_actions.hide_at.is_some() {
            if escape {
                self.hide();
            }
            return true;
        }
        match vk {
            v if v == VK_RETURN.0 => {
                let mut mods = 0;
                if ctrl {
                    mods |= KEY_CTRL;
                }
                if shift {
                    mods |= KEY_SHIFT;
                }
                if alt {
                    mods |= KEY_ALT;
                }
                self.on_enter(mods, repeat, true);
                true
            }
            // 入力欄の終わりで→: 操作のメニュー. ←で戻る(K52. Flow Launcherと同じ)
            v if v == VK_RIGHT.0 && !ctrl && !shift && !alt => {
                if self.menu.is_none() {
                    let action = self.rows.get(self.sel).map(|r| &r.action);
                    match router::right_arrow(self.caret_at_end(), action) {
                        router::RightArrow::MoveCaret => return false,
                        router::RightArrow::OpenMenu => self.open_menu(),
                        router::RightArrow::Ignore => {}
                    }
                }
                true
            }
            v if v == VK_LEFT.0 && self.menu.is_some() => {
                self.close_menu_to_list();
                true
            }
            // Tab: 選んだ行を入力欄に入れて, 続きを打てるようにする(補完)
            v if v == VK_TAB.0 => {
                if self.menu.is_none() {
                    self.complete();
                }
                true
            }
            v if v == VK_ESCAPE.0 => {
                self.confirm = None;
                self.ext_actions.cancel_confirmation();
                if std::mem::take(&mut self.ai_offer.showing) {
                    self.message = None;
                    self.dismiss_esc_held = true;
                    self.refresh();
                } else if self.menu.is_some() {
                    self.close_menu_to_list();
                } else {
                    self.dismiss();
                }
                true
            }
            v if v == VK_UP.0 || (ctrl && v == b'P' as u16) => {
                let empty = self.edit_text().is_empty() && self.mode == Mode::All;
                if self.menu.is_none() && (empty || self.history.is_browsing()) {
                    // 入力欄が空なら前に打った文字を呼び出す(J5)
                    if let Some(s) = self.history.older().map(str::to_string) {
                        self.from_history = true;
                        self.set_input(&s);
                    }
                } else {
                    self.move_sel(-1);
                }
                true
            }
            v if v == VK_DOWN.0 || (ctrl && v == b'N' as u16) => {
                if self.menu.is_none() && self.history.is_browsing() {
                    let s = self.history.newer().map(str::to_string).unwrap_or_default();
                    self.from_history = true;
                    self.set_input(&s);
                } else {
                    self.move_sel(1);
                }
                true
            }
            v if v == VK_PRIOR.0 => {
                if self.menu.is_none() {
                    self.select(self.sel.saturating_sub(router::VISIBLE_ROWS));
                }
                true
            }
            v if v == VK_NEXT.0 => {
                if self.menu.is_none() && !self.rows.is_empty() {
                    self.select((self.sel + router::VISIBLE_ROWS).min(self.rows.len() - 1));
                }
                true
            }
            v if v == VK_BACK.0 => {
                if ctrl {
                    self.delete_word();
                    return true;
                }
                // 保存した結果を見返しているときは, 空のBackspaceで一覧に戻る
                if self.snap_view.is_some() && self.edit_text().is_empty() {
                    self.snap_view = None;
                    self.refresh();
                    return true;
                }
                // 印があって文字が全部選ばれているとき(出し直した直後など)は, 文字と印を両方消して, ふつうの入力欄に戻す(K74)
                if self.mode != Mode::All && !self.edit_text().is_empty() && self.all_selected() {
                    self.mode = Mode::All;
                    self.set_edit_text("");
                    self.position_edit();
                    self.refresh();
                    return true;
                }
                // 入力欄が空なら左の印を消す
                if self.mode != Mode::All && self.edit_text().is_empty() {
                    self.mode = Mode::All;
                    self.refresh();
                    return true;
                }
                // パスの`\`の後ろなら, 1つ上のフォルダーまで一度に戻る(K62)
                if self.mode == Mode::All && self.menu.is_none() && self.caret_at_end() {
                    let text = self.edit_text();
                    if matches!(pathlike::detect(&text), Some(pathlike::Pasted::WinPath(_))) {
                        if let Some(p) = pathlike::parent_dir_input(&text) {
                            self.set_edit_text(&p);
                            self.refresh();
                            // 続いて届くBackspaceの文字で, 入れた`\`が消えないようにする
                            EAT_EDIT_CHAR.set(Some(0x08));
                            return true;
                        }
                    }
                }
                false
            }
            // Ctrl+S: 出ている結果を保存する
            v if ctrl && !shift && !alt && v == b'S' as u16 => {
                self.save_snapshot();
                true
            }
            v if ctrl && v == b'A' as u16 => {
                self.select_edit_text();
                true
            }
            // 2行以上の文を貼ったら書く窓にする
            v if (ctrl && !shift && v == b'V' as u16) || (shift && !ctrl && v == VK_INSERT.0) => {
                let handled = self.paste_multiline();
                if handled && ctrl {
                    EAT_EDIT_CHAR.set(Some(0x16));
                }
                handled
            }
            _ => false,
        }
    }

    fn on_script_argument_key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool, repeat: bool) -> bool {
        if EDIT_IME.get() {
            return false;
        }
        match vk {
            v if v == VK_RETURN.0 => {
                if !repeat && !(ctrl || shift || alt) {
                    if self.kind_actions.inline.is_some() {
                        self.submit_inline_argument();
                    } else {
                        self.submit_action_argument();
                    }
                }
                true
            }
            v if v == VK_ESCAPE.0 => {
                if !repeat {
                    self.dismiss_esc_held = true;
                    if self.kind_actions.inline.is_some() {
                        self.back_inline_argument();
                    } else {
                        self.back_action_argument();
                    }
                }
                true
            }
            v if v == VK_TAB.0 => {
                if !(ctrl || alt) {
                    self.tab_argument(shift);
                }
                true
            }
            v if (v == VK_UP.0 || v == VK_DOWN.0) && !(ctrl || shift || alt) => {
                self.move_argument_row(if v == VK_UP.0 { -1 } else { 1 })
            }
            v if v == VK_RIGHT.0 && !(ctrl || shift || alt) => {
                self.caret_at_end() && self.use_previous_argument()
            }
            v if v == VK_DELETE.0 && !(ctrl || shift || alt) => self.dismiss_argument_ghost(),
            v if ctrl && v == VK_BACK.0 => {
                self.delete_word();
                true
            }
            v if ctrl && v == b'A' as u16 => {
                self.select_edit_text();
                self.redraw_action_hint();
                true
            }
            _ => false,
        }
    }

    fn select_edit_text(&self) {
        unsafe {
            SendMessageW(self.edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        }
    }

    /// Ctrl+Backspace: カーソルの前の1語を消す
    fn delete_word(&mut self) {
        let text = self.edit_text();
        let mut start = 0u32;
        let mut end = 0u32;
        unsafe {
            SendMessageW(self.edit, EM_GETSEL, Some(WPARAM(&mut start as *mut _ as usize)), Some(LPARAM(&mut end as *mut _ as isize)));
        }
        let units: Vec<u16> = text.encode_utf16().collect();
        let caret = (end as usize).min(units.len());
        let before = String::from_utf16_lossy(&units[..caret]);
        let after = String::from_utf16_lossy(&units[caret..]);
        let trimmed = before.trim_end_matches(|c: char| c == ' ' || c == '\\' || c == '/');
        let cut = trimmed.rfind([' ', '\\', '/', '.', '_', '-']).map(|i| i + 1).unwrap_or(0);
        let new = format!("{}{}", &trimmed[..cut], after);
        self.set_edit_text(&new);
        let n = trimmed[..cut].encode_utf16().count();
        unsafe {
            SendMessageW(self.edit, EM_SETSEL, Some(WPARAM(n)), Some(LPARAM(n as isize)));
        }
        if self.kind_actions.arguments.is_some() {
            self.update_prompt_choices(&new, false);
            EAT_EDIT_CHAR.set(Some(0x7F));
        } else {
            self.refresh();
        }
    }

    // ---- 長い質問を書く窓(K22) ----

    pub fn composing(&self) -> bool {
        self.editor == Editor::Writing
    }

    /// 書く窓にする. `caret`がNoneなら最後にカーソルを置く
    fn enter_compose(&mut self, text: String, caret: Option<usize>) {
        self.hide_path_tip();
        self.remove_mode_ring();
        self.set_chip_hover(false);
        let dpi = self.dpi;
        let hide_marks = self.config.chatgpt.hide_marks;
        let Some(c) = &mut self.compose else { return };
        c.hide_marks = hide_marks;
        c.set_font_dpi(dpi);
        c.set_text(&text);
        let (start, end) = self.editor.open(&text, caret);
        c.set_sel(start, end);
        let (ch, n) = (c.hwnd, c.chars());
        self.browse.reset();
        self.menu = None;
        self.confirm = None;
        self.ext_actions.cancel_confirmation();
        self.message = None;
        self.mode = Mode::All;
        self.searcher.cancel();
        self.pending = None;
        self.ext.cancel_delayed_search(self.hwnd);
        self.sync_ext_detail();
        self.set_edit_text("");
        unsafe {
            let _ = ShowWindow(self.edit, SW_HIDE);
            let _ = ShowWindow(ch, SW_SHOW);
            let _ = SetFocus(Some(ch));
        }
        storage::log(&format!("compose: shown ({n} chars)"));
        self.compose_sync();
    }

    /// `c `(K24): 書く窓にする. 続きの文字がなければ書きかけを開き, あれば前の書きかけを履歴に移してその文字から書く
    fn start_chatgpt(&mut self, rest: &str) {
        if rest.trim().is_empty() {
            self.open_draft();
        } else {
            self.keep_old_draft();
            self.enter_compose(rest.trim_end().to_string(), None);
        }
    }

    fn open_draft(&mut self) {
        let kept = self.drafts.has_draft();
        self.enter_compose(self.drafts.draft.clone(), None);
        if kept {
            if let Some(c) = &self.compose {
                storage::log(&format!("compose: opened the draft ({} chars)", c.chars()));
            }
        }
    }

    /// 書く窓から検索に戻る. 書きかけは残す
    fn leave_compose(&mut self) {
        self.save_draft();
        self.close_compose();
        self.focus_input();
        self.refresh();
    }

    fn close_compose(&mut self) {
        let Some(c) = &self.compose else { return };
        self.editor.close();
        unsafe {
            let _ = ShowWindow(c.hwnd, SW_HIDE);
            let _ = ShowWindow(self.edit, SW_SHOW);
        }
    }

    /// 書く窓の書きかけを覚えてファイルに書く(閉じたときなど)
    fn save_draft(&mut self) {
        if !self.composing() {
            return;
        }
        let Some(c) = &self.compose else { return };
        self.drafts.keep(&c.text());
        storage::save_drafts(&self.drafts);
    }

    /// 新しく書き始めるとき, 前の書きかけは`Ctrl+↑`で呼び出せるように履歴に移す
    fn keep_old_draft(&mut self) {
        let current = self.compose.as_ref().filter(|_| self.composing()).map(|c| c.text().replace('\r', "\n"));
        if self.drafts.archive_draft(current.as_deref()) {
            storage::save_drafts(&self.drafts);
        }
    }

    /// 検索の入力欄に2行以上の文を貼ったら, 書く窓にして続きを書けるようにする. 処理したらtrue
    fn paste_multiline(&mut self) -> bool {
        if self.compose.is_none() || self.capture || self.entering_action() {
            return false;
        }
        let Some(t) = actions::clipboard_text(self.hwnd) else { return false };
        let body = t.trim_end_matches(['\r', '\n']);
        if !body.contains(['\r', '\n']) {
            return false;
        }
        let text = self.edit_text();
        let (mut s, mut e) = (0u32, 0u32);
        unsafe {
            SendMessageW(self.edit, EM_GETSEL, Some(WPARAM(&mut s as *mut _ as usize)), Some(LPARAM(&mut e as *mut _ as isize)));
        }
        let units: Vec<u16> = text.encode_utf16().collect();
        let (s, e) = ((s as usize).min(units.len()), (e as usize).min(units.len()));
        let before = String::from_utf16_lossy(&units[..s.min(e)]);
        let after = String::from_utf16_lossy(&units[e.max(s)..]);
        let pasted = normalize(body);
        let caret = before.encode_utf16().count() + pasted.encode_utf16().count();
        self.keep_old_draft();
        self.enter_compose(format!("{before}{pasted}{after}"), Some(caret));
        true
    }

    /// 貼る1行(改行の前まで. 入力欄に入る長さまで). 文字がなければNone
    fn paste_line(&mut self) -> Option<String> {
        if self.capture {
            return None;
        }
        let t = actions::clipboard_text(self.hwnd)?;
        let line = t.split(['\r', '\n', '\0']).next().unwrap_or("");
        let room = EDIT_LIMIT.saturating_sub(self.edit_text().encode_utf16().count());
        let mut used = 0;
        Some(line.chars().take_while(|c| { used += c.len_utf16(); used <= room }).collect())
    }

    /// 整えて, 中身の高さを測り, 窓の大きさを合わせる
    fn compose_sync(&mut self) {
        let Some(c) = &mut self.compose else { return };
        let ms = c.restyle();
        if ms > 50.0 {
            storage::log(&format!("compose: restyle took {ms:.0} ms ({} chars)", c.chars()));
        }
        REQ_H.set(None);
        c.request_resize();
        if let Some(h) = REQ_H.take() {
            self.compose_h = h;
        }
        self.layout();
    }

    /// 整える頼み. RichEditの通知の中では整えず, あとで(WM_APP_COMPOSE)まとめて行う
    fn schedule_restyle(&mut self, text_changed: bool) {
        let first = !self.restyle_text && !self.restyle_sel;
        if text_changed {
            self.restyle_text = true;
        } else {
            self.restyle_sel = true;
        }
        if first {
            unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_APP_COMPOSE, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn on_compose_posted(&mut self) {
        let text = std::mem::take(&mut self.restyle_text);
        self.restyle_sel = false;
        let Some(c) = &self.compose else { return };
        if !self.composing() || c.ime {
            return;
        }
        // カーソルが同じ行の中で動いただけなら整え直さない
        if text || c.caret_moved_line() {
            self.compose_sync();
        }
    }

    /// 書く窓の文字が変わったので整え直す
    fn compose_changed(&mut self) {
        let _d = diag::doing("long question: restyle");
        // 呼び出した文を入れたときの通知は, RichEditから遅れて届くことがある. 中身が呼び出した文のままなら続ける
        if !self.recalled_unchanged() {
            self.browse.reset();
        }
        if self.animations {
            self.glow = Some(Instant::now());
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_GLOW, 16, None);
            }
        }
        self.schedule_restyle(true);
    }

    /// 書く窓の窓の高さ. ランチャーと同じ幅で, 中身に合わせて下に伸び, 画面の高さの6割で止まる(Q6のA)
    fn layout_compose(&mut self) {
        let d = self.dpi;
        let work_h = unsafe {
            let mon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(mon, &mut mi);
            mi.rcWork.bottom - mi.rcWork.top
        };
        let band = scale(theme::COMPOSE_BAND, d);
        let (top, bottom, foot) = (band + scale(theme::COMPOSE_TOP, d), scale(theme::COMPOSE_BOTTOM, d), scale(theme::STATUS_H, d));
        let fixed = top + bottom + foot;
        let max_body = (work_h * 60 / 100 - fixed).max(scale(80, d));
        let body = self.compose_h.max(scale(theme::COMPOSE_MIN_BODY, d)).min(max_body);
        let height = fixed + body;
        let Some(c) = &self.compose else { return };
        self.resize_launcher(scale(theme::WIDTH, d), height);
        unsafe {
            let x = scale(theme::PAD_X, d);
            let mut client = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut client);
            let w = (client.right - x - scale(8, d)).max(1);
            let _ = SetWindowPos(c.hwnd, None, x, top, w, body, SWP_NOZORDER | SWP_NOACTIVATE);
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    /// 書く窓のキー. 処理したらtrue(RichEditには渡さない)
    /// `repeat`: キーを押したままの繰り返し(lParamの30ビット目)
    fn compose_key(&mut self, vk: u16, sys: bool, repeat: bool) -> bool {
        let down = |k: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) < 0 };
        let ctrl = down(VK_CONTROL);
        let shift = down(VK_SHIFT);
        let alt = sys || down(VK_MENU);
        if self.alt_shortcut(vk, ctrl, shift, alt) {
            return true;
        }
        if alt {
            return vk == VK_RETURN.0;
        }
        let empty = self.compose.as_ref().is_some_and(|c| c.text().is_empty());
        match vk {
            // EnterとCtrl+EnterはChatGPTを開く. Shift+Enterは改行(Q2のB)
            v if v == VK_RETURN.0 => {
                if shift && !ctrl {
                    self.compose_newline();
                } else if !shift {
                    self.compose_ask();
                }
                true
            }
            v if v == VK_ESCAPE.0 => {
                self.hide();
                true
            }
            v if ctrl && (v == VK_UP.0 || v == VK_DOWN.0) => {
                self.compose_history(v == VK_UP.0);
                true
            }
            // 空なら↑だけでも前の質問を呼び出す. 呼び出した文のままなら, 続けて↑でさらに前, ↓で戻る(検索の入力欄のJ5と同じ)
            v if (v == VK_UP.0 || v == VK_DOWN.0) && !shift
                && ((v == VK_UP.0 && empty) || self.recalled_unchanged()) =>
            {
                self.compose_history(v == VK_UP.0);
                true
            }
            v if v == VK_TAB.0 && !ctrl => self.compose_indent(shift),
            // 空でBackspaceなら検索に戻る
            v if v == VK_BACK.0 && !ctrl && empty => {
                self.leave_compose();
                true
            }
            v if ctrl && v == b'B' as u16 => {
                self.compose_wrap("**");
                true
            }
            v if ctrl && v == b'I' as u16 => {
                self.compose_wrap("*");
                true
            }
            // 押したままの繰り返しでは貼らない
            v if (ctrl && !shift && v == b'V' as u16) || (shift && !ctrl && v == VK_INSERT.0) => {
                if !repeat {
                    self.compose_paste();
                }
                true
            }
            // RichEditの飾りのキー(Ctrl+U, Ctrl+E, Ctrl+Shift+Lなど)は使わない. 全選択, コピー, 切り取り, 元に戻すだけ通す
            v if ctrl && ((0x30..=0x5A).contains(&v) || (0xBA..=0xC0).contains(&v) || (0xDB..=0xDE).contains(&v)) => {
                match v as u8 {
                    b'A' if shift => true,
                    b'A' | b'C' | b'X' | b'Z' | b'Y' => false,
                    _ => true,
                }
            }
            _ => false,
        }
    }

    /// カーソルの行の頭と終わり(UTF-16)と, 文全体
    fn compose_line(&self, at: usize) -> Option<(Vec<u16>, usize, usize)> {
        let c = self.compose.as_ref()?;
        let units: Vec<u16> = c.text().encode_utf16().collect();
        let at = at.min(units.len());
        let ls = units[..at].iter().rposition(|u| *u == 13 || *u == 10).map(|i| i + 1).unwrap_or(0);
        let le = units[at..].iter().position(|u| *u == 13 || *u == 10).map(|i| at + i).unwrap_or(units.len());
        Some((units, ls, le))
    }

    /// Shift+Enter: 改行. 箇条書きなら次の印を付け, 印だけの行なら印を消して箇条書きを終える
    fn compose_newline(&mut self) {
        let Some(c) = &self.compose else { return };
        let (a, b) = c.sel();
        let Some((units, ls, le)) = self.compose_line(a) else { return };
        let what = if a == b {
            let whole = String::from_utf16_lossy(&units[ls..le]);
            let before = String::from_utf16_lossy(&units[ls..a]);
            markdown::new_line(&before, &whole)
        } else {
            NewLine::Plain
        };
        let Some(c) = &self.compose else { return };
        match what {
            NewLine::Continue(p) => c.replace_sel(&format!("\r{p}")),
            NewLine::EndList(n) => {
                c.set_sel(ls, ls + n);
                c.replace_sel("");
            }
            NewLine::Plain => c.replace_sel("\r"),
        }
        self.compose_changed();
    }

    /// Tab, Shift+Tab: 箇条書きの行を字下げする. 箇条書きでなければTabはそのまま入れる
    fn compose_indent(&mut self, outdent: bool) -> bool {
        let Some(c) = &self.compose else { return false };
        let (a, b) = c.sel();
        let Some((units, ls, le)) = self.compose_line(a) else { return false };
        let whole = String::from_utf16_lossy(&units[ls..le]);
        if !markdown::is_list_line(&whole) {
            return outdent;
        }
        if outdent {
            let k = whole.chars().take(2).take_while(|ch| *ch == ' ').count();
            if k == 0 {
                return true;
            }
            c.set_sel(ls, ls + k);
            c.replace_sel("");
            c.set_sel(a.saturating_sub(k).max(ls), b.saturating_sub(k).max(ls));
        } else {
            c.set_sel(ls, ls);
            c.replace_sel("  ");
            c.set_sel(a + 2, b + 2);
        }
        self.compose_changed();
        true
    }

    /// Ctrl+B, Ctrl+I: 選んだ文字を`**`や`*`で囲む
    fn compose_wrap(&mut self, m: &str) {
        let Some(c) = &self.compose else { return };
        let (a, b) = c.sel();
        let units: Vec<u16> = c.text().encode_utf16().collect();
        let inner = String::from_utf16_lossy(&units[a.min(units.len())..b.min(units.len())]);
        c.replace_sel(&format!("{m}{inner}{m}"));
        let ml = m.len();
        c.set_sel(a + ml, b + ml);
        self.compose_changed();
    }

    /// 貼り付けは字だけにする(書式は入れない)
    fn compose_paste(&mut self) {
        let Some(t) = actions::clipboard_text(self.hwnd) else { return };
        let Some(c) = &self.compose else { return };
        c.replace_sel(&t);
        self.compose_changed();
    }

    /// 呼び出した文のまま(手を加えていない)か
    fn recalled_unchanged(&self) -> bool {
        self.browse.is_browsing() && self.compose.as_ref().is_some_and(|c| c.text() == self.recalled)
    }

    /// Ctrl+↑/Ctrl+↓: 前の質問を呼び出す
    fn compose_history(&mut self, older: bool) {
        let Some(c) = &mut self.compose else { return };
        let cur = c.text();
        let r = if older { self.browse.older(&self.drafts.sent, &cur) } else { self.browse.newer(&self.drafts.sent) };
        storage::log(&format!("compose: Ctrl+{} ({} sent kept, found: {})", if older { "Up" } else { "Down" }, self.drafts.sent.len(), r.is_some()));
        let Some(t) = r else { return };
        c.set_text(&t);
        self.recalled = normalize(&t);
        let n = self.recalled.encode_utf16().count();
        c.set_sel(n, n);
        self.schedule_restyle(true);
    }

    /// Enter: ChatGPTを開いて質問を渡す
    fn compose_ask(&mut self) {
        let Some(c) = &self.compose else { return };
        let q = question_text(&c.text());
        if q.is_empty() {
            return;
        }
        match actions::ask_chatgpt(self.hwnd, &q, &self.config) {
            Ok(()) => {
                self.drafts.push_sent(&q);
                self.drafts.draft.clear();
                storage::save_drafts(&self.drafts);
                self.browse.reset();
                if let Some(c) = &mut self.compose {
                    c.set_text("");
                }
                self.close_compose();
                self.hide();
            }
            Err(e) => self.fail(e),
        }
    }

    // ---- ホットキーの登録(A1) ----

    fn register_main_hotkey(&mut self, hotkey: Option<Hotkey>) {
        if hotkey.is_some() && hotkey == self.sel_hotkey && self.sel_registered {
            system::unregister_hotkey_id(self.hwnd, system::HOTKEY_SELECTION_ID);
            self.sel_registered = false;
        }
        self.hotkey = hotkey.filter(|&h| system::register_hotkey(self.hwnd, h));
    }

    fn reload_hotkey(&mut self) {
        let saved = storage::load_state().hotkey;
        if saved == self.state.hotkey {
            return;
        }
        let hotkey = saved.as_deref().and_then(Hotkey::parse);
        self.state.hotkey = saved;
        if self.capture {
            self.hotkey = hotkey;
            return;
        }
        if self.hotkey.is_some() {
            system::unregister_hotkey(self.hwnd);
        }
        self.register_main_hotkey(hotkey);
        settings::set_hotkey(&self.hotkey.map(|h| h.format()).unwrap_or_default());
        self.reload_config();
    }

    /// ホットキーを登録しなおす. `selection`なら選んだ文字で開くホットキー, でなければメインのホットキー
    fn start_capture(&mut self, selection: bool) {
        self.remove_mode_ring();
        self.set_chip_hover(false);
        system::unregister_hotkey(self.hwnd);
        if self.sel_registered {
            system::unregister_hotkey_id(self.hwnd, system::HOTKEY_SELECTION_ID);
            self.sel_registered = false;
        }
        self.capture_sel = selection;
        self.capture = true;
        self.mode = Mode::All;
        self.set_edit_text("");
        self.rows.clear();
        self.top = 0;
        self.message = Some((
            if selection { "Press the hotkey that opens Hikidashi with the selected text, for example Ctrl+Alt+Space" } else { "Press the hotkey you want to use, for example Alt+Space" }.into(),
            false,
        ));
        if !self.visible() {
            self.show();
        }
        set_cue(self.edit, "Press a hotkey…");
        self.layout();
    }

    fn end_capture(&mut self, keep_message: bool) {
        self.capture = false;
        if !keep_message {
            self.message = None;
        }
        let hotkey = self.hotkey.or_else(|| self.state.hotkey.as_deref().and_then(Hotkey::parse));
        self.register_main_hotkey(hotkey);
        self.capture_sel = false;
        self.apply_selection_hotkey();
        settings::set_hotkey(&self.hotkey.map(|h| h.format()).unwrap_or_default());
        self.sync_tray_tip(false);
        set_cue(self.edit, CUE_SEARCH);
        self.layout();
    }

    fn capture_key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool, win: bool) -> bool {
        if [VK_SHIFT.0, VK_CONTROL.0, VK_MENU.0, VK_LWIN.0, VK_RWIN.0, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5].contains(&vk) {
            return true;
        }
        if vk == VK_ESCAPE.0 && !(ctrl || shift || alt || win) {
            let was_sel = self.capture_sel;
            self.end_capture(false);
            if self.hotkey.is_none() && !was_sel {
                self.message = Some(("No hotkey yet. Use the tray icon to set one.".into(), false));
            }
            self.layout();
            return true;
        }
        let mut mods = 0;
        if ctrl {
            mods |= MOD_CONTROL;
        }
        if alt {
            mods |= MOD_ALT;
        }
        if shift {
            mods |= MOD_SHIFT;
        }
        if win {
            mods |= MOD_WIN;
        }
        let h = Hotkey { mods, vk: vk as u32 };
        if !h.is_usable() {
            self.message = Some((format!("{} would block normal typing. Add Ctrl, Alt, Shift or Win.", h.format()), true));
            self.layout();
            return true;
        }
        if self.capture_sel {
            return self.capture_selection_key(h);
        }
        if system::register_hotkey(self.hwnd, h) {
            self.hotkey = Some(h);
            self.capture = false;
            self.apply_selection_hotkey();
            self.state.hotkey = Some(h.format());
            storage::save_state(&self.state);
            self.capture = false;
            self.message = Some((format!("Hotkey set: {}", h.format()), false));
            settings::set_hotkey(&h.format());
            self.sync_tray_tip(false);
            set_cue(self.edit, CUE_SEARCH);
            self.layout();
            if !self.state.autostart_asked {
                self.state.autostart_asked = true;
                storage::save_state(&self.state);
                let hwnd = self.hwnd;
                let exe = self.exe_path.clone();
                // メッセージボックスの間に窓が隠れないよう, 後で聞く
                unsafe {
                    let _ = PostMessageW(Some(hwnd), WM_APP_ASK_AUTOSTART, WPARAM(0), LPARAM(0));
                }
                let _ = exe;
            }
        } else {
            self.message = Some((format!("{} is used by another app. Try another key.", h.format()), true));
            self.layout();
        }
        true
    }

    // ---- 実行 ----

    fn finish(&mut self, learn_key: Option<String>) {
        let input = self.input();
        let edit_text = self.edit_text();
        let (_, text) = self.search_query(&input, &edit_text);
        self.finish_input(&input, text, learn_key);
    }

    fn finish_input(&mut self, input: &str, query: &str, learn_key: Option<String>) {
        self.save_finished_input(input, query, learn_key);
        self.hide();
    }

    pub(super) fn save_finished_input(&mut self, input: &str, query: &str, learn_key: Option<String>) {
        if let Some(key) = learn_key {
            Arc::make_mut(&mut self.learn).record(query, &key, util::now_secs());
            storage::save_learn(&self.learn);
        }
        self.history.push(input);
        storage::save_history(&self.history);
    }

    fn finish_row(&mut self, row: &Row) {
        if let Some(request) = self.list_request_after_action(row) {
            request.after_action();
        }
        self.finish(row.learn_key.clone());
    }

    fn fail(&mut self, msg: String) {
        storage::log(&format!("error: {msg}"));
        self.message = Some((msg, true));
        self.layout();
    }

    fn item(&self, src: Source, index: usize) -> Option<Item> {
        self.item_ref(src, index).cloned()
    }

    fn item_ref(&self, src: Source, index: usize) -> Option<&Item> {
        let c = match src {
            Source::Apps => &self.apps,
            Source::Bookmarks => &self.bookmarks,
            Source::Settings => &self.settings,
            Source::System => &self.system,
            Source::Commands => &self.commands,
            Source::Folders => &self.folders,
        };
        c.items.get(index)
    }

    /// 行が指すパス(ファイル, フォルダー, アプリのショートカット)
    fn row_path(&self, row: &Row) -> Option<String> {
        if self.is_process_list() && self.is_list_row(row) {
            return match &row.icon {
                router::Icon::Path(path) if !path.is_empty() => Some(path.clone()),
                _ => None,
            };
        }
        match row.kind {
            // 探すフォルダーなどの項目は, Enterで項目のパスを開く.
            Some(RowKind::File | RowKind::Folder) if !matches!(&row.action, Action::Item { .. }) => router::row_value(row, self),
            Some(RowKind::App) => router::row_value(row, self).filter(|p| !p.starts_with("shell:")),
            None => match &row.action {
                Action::Item { source, index } => {
                    let it = self.item_ref(*source, *index)?;
                    (matches!(it.kind, Kind::Window | Kind::Process) && !it.args.is_empty()).then(|| it.args.clone())
                }
                _ => None,
            },
            _ => None,
        }
    }

    fn menu_row_path(&self, row: &Row) -> Option<String> {
        if let Action::Item { source, index } = row.action {
            if let Some(item) = self.item_ref(source, index).filter(|it| it.kind == Kind::Folder) {
                return Some(item.target.clone());
            }
        }
        self.row_path(row)
    }

    /// 一覧を出してから消えたパスを, 操作するときに調べ直す.
    fn recheck_row_path(&self, row: &Row) -> bool {
        (self.snap_view.is_some() || self.is_list_row(row))
            && cscripts::list_path_missing(row, |_| false)
    }

    /// 入力したパスは種類を推定しているため, 開くときはワーカーで実体を調べる.
    fn row_dir_hint(&self, row: &Row) -> Option<bool> {
        if matches!(row.action, Action::Path(_)) && self.snap_view.is_none() {
            None
        } else {
            Some(row.kind == Some(RowKind::Folder) || row.tag() == "folder")
        }
    }

    /// 入力欄の文字が全部選ばれているか(出し直した直後の形. K74)
    fn all_selected(&self) -> bool {
        let (mut s, mut e) = (0u32, 0u32);
        unsafe {
            SendMessageW(self.edit, EM_GETSEL, Some(WPARAM(&mut s as *mut _ as usize)), Some(LPARAM(&mut e as *mut _ as isize)));
        }
        let n = self.edit_text().encode_utf16().count() as u32;
        n > 0 && s == 0 && e == n
    }

    /// 入力欄のカーソルが終わりにあり, 何も選んでいないか
    fn caret_at_end(&self) -> bool {
        let (mut s, mut e) = (0u32, 0u32);
        unsafe {
            SendMessageW(self.edit, EM_GETSEL, Some(WPARAM(&mut s as *mut _ as usize)), Some(LPARAM(&mut e as *mut _ as isize)));
        }
        s == e && e == self.edit_text().encode_utf16().count() as u32
    }

    /// `Tab`: 選んだ行を入力欄に入れる(補完. K52). 拡張の候補, パス, フォルダー, アプリなどの名前
    fn complete(&mut self) {
        self.wait_pending();
        if !self.wait_ext() {
            return;
        }
        let text = self.edit_text();
        let Some(row) = self.rows.get(self.sel).cloned() else { return };
        let mut mode = self.mode;
        let t = if let Action::Fill(t) = &row.action {
            Some(t.clone())
        } else if let Action::Alias { keyword, space, .. } = &row.action {
            Some(if *space { format!("{keyword} ") } else { keyword.clone() })
        } else if matches!(row.action, Action::Manual(_)) {
            return;
        } else if self.ext.view {
            self.ext.completes.get(self.sel).cloned().flatten()
        } else if matches!(self.mode, Mode::Calc | Mode::Clipboard | Mode::Google | Mode::Snapshot) || self.script_view {
            None
        } else {
            let is_dir = self.row_dir_hint(&row).unwrap_or_else(|| {
                self.row_path(&row).is_some_and(|path| {
                    self.net_listing().check_for_listing(&path, Path::is_dir).unwrap_or(row.kind == Some(RowKind::Folder))
                })
            });
            let path = match &row.action {
                Action::File { .. } | Action::Path(_) => self.row_path(&row),
                _ => None,
            };
            let done = if self.mode == Mode::All { router::completion(&text, &row, is_dir) } else { None };
            done.or_else(|| {
                // ファイルとフォルダーはパス(フォルダーなら中身が続けて出る), ほかは名前
                path.map(|p| {
                    mode = Mode::All;
                    if is_dir && !p.ends_with('\\') { format!("{p}\\") } else { p }
                })
            })
            .or_else(|| matches!(row.action, Action::Item { .. }).then(|| row.name.clone()))
        };
        let Some(t) = t.filter(|t| *t != text) else { return };
        self.mode = mode;
        // `?`の一覧などのキーワードは左の印にする(K62)
        if matches!(row.action, Action::Fill(_) | Action::Alias { .. }) {
            self.fill(&t);
            return;
        }
        self.set_edit_text(&t);
        self.refresh();
    }

    /// `Alt+Enter`: ファイルやフォルダーの行を, ターミナルでそのフォルダーに入って開く(Q6)
    fn on_alt_enter(&mut self) {
        if self.menu.is_some() {
            return;
        }
        self.wait_pending();
        let Some(row) = self.rows.get(self.sel).cloned() else { return };
        let file_like = match &row.action {
            Action::File { .. } | Action::Path(_) | Action::BoxUrl { local: Some(_), .. } => true,
            Action::Item { source, index } => self.item(*source, *index).is_some_and(|it| matches!(it.kind, Kind::File | Kind::Folder)),
            _ => false,
        };
        let Some(p) = self.row_path(&row).filter(|_| file_like) else { return };
        self.log_search_event(SearchEvent::Enter { index: self.sel, row: &row }, &self.rows);
        let cfg = self.config.clone();
        let hint = self.row_dir_hint(&row);
        let recheck = self.recheck_row_path(&row);
        self.open_file(p, Some(&row), recheck, move |path| {
            let terminal = actions::terminal(&cfg)
                .ok_or_else(|| "No terminal found. Install WezTerm or Windows Terminal, or add one in Settings > Apps".to_string())?;
            let is_dir = hint.unwrap_or_else(|| Path::new(path).is_dir());
            actions::open_with(&terminal, path, is_dir, true)
        });
    }

    /// Enter(修飾キーなし)と, 修飾キーを足したEnter. キーの割り当ては設定の`[keys]`と`[[fallback]]`で決める
    fn on_enter(&mut self, mods: u8, repeat: bool, by_keyboard: bool) {
        if repeat && self.menu_enter_held {
            return;
        }
        if self.ext.file_choice.is_some() || self.list_file_choice().is_some() {
            if mods == 0 && !repeat && by_keyboard && !self.ext_file_dialog_open {
                self.menu_enter_held = true;
                unsafe { let _ = PostMessageW(Some(self.hwnd), WM_APP_EXT_FILE_CHOOSE, WPARAM(0), LPARAM(0)); }
            }
            return;
        }
        if let Some(prompt) = &self.ext.permission {
            if mods == 0 && !repeat && by_keyboard {
                self.menu_enter_held = true;
                let list = prompt.meta.items.then(|| prompt.meta.name.clone());
                self.ext.allow_permission();
                if self.ext.permission_status.as_ref().is_some_and(|(_, error)| !error) {
                    if let Some(name) = list {
                        self.lists.invalidate_extension(&name);
                    }
                }
                self.refresh();
            }
            return;
        }
        let _d = diag::doing("Enter (open)");
        if self.ai_offer.showing && (repeat || mods != 0) {
            return;
        }
        if repeat && self.menu.as_ref().is_some_and(|menu| {
            matches!(menu.row.action, Action::Dict(_))
                || menu.items.get(menu.sel).is_some_and(|item| matches!(item.act, MenuAct::KindAction(_) | MenuAct::ExtAction(_) | MenuAct::RefreshList))
        }) {
            return;
        }
        if let Some(m) = self.menu.take() {
            if let Some(mi) = m.items.get(m.sel).cloned() {
                self.run_menu(m, &mi.act);
            }
            return;
        }
        if mods == 0 && self.on_ext_confirmation_enter(repeat, by_keyboard) {
            return;
        }
        let text = self.edit_text();
        let selected_keyword_script = self.rows.get(self.sel).and_then(|row| {
            let item = match row.action {
                Action::Item { source, index } => self.item(source, index),
                _ => None,
            };
            keyword_script_index(&row.action, item.as_ref(), &self.scripts, text.trim())
        });
        if mods == 0 && !repeat && self.mode == Mode::All && !self.script_view
            && selected_keyword_script.is_some_and(|index| self.ask_keyword_arguments(index)) {
            return;
        }
        let q = text.trim().to_string();
        let key_action = self.config.keys.action_of(mods);
        if self.mode == Mode::Dict && mods != 0 && matches!(key_action, None | Some(KeyAction::ChatGpt | KeyAction::Google)) {
            if let Some(Action::Dict(entry)) = self.rows.get(self.sel).map(|row| &row.action) {
                if let Some(target) = entry.lookup_for_key(&self.config, mods) {
                    self.run_dict_lookup(&target);
                }
            }
            return;
        }
        let action = if mods == 0 { None } else {
            match key_action {
                Some(a) => Some(a),
                None => {
                    if q.is_empty() {
                        return;
                    }
                    if let Some((name, url)) = self.config.fallback_for_key(mods).and_then(|f| f.search_url(&q)) {
                        match Self::open_url(&url, Some(name), &self.config) {
                            Ok(()) => self.finish(None),
                            Err(e) => self.fail(e),
                        }
                    }
                    return;
                }
            }
        };
        match action {
            // 改行して書く窓にする(K22). RichEditを作れなかったときは, すぐChatGPTを開く
            Some(KeyAction::Write) if self.compose.is_some() => {
                if q.is_empty() {
                    self.open_draft();
                } else {
                    self.keep_old_draft();
                    self.enter_compose(format!("{}\r", text.trim_end()), None);
                }
                return;
            }
            Some(KeyAction::Write) | Some(KeyAction::ChatGpt) => {
                if q.is_empty() {
                    return;
                }
                let hwnd = self.hwnd;
                match actions::ask_chatgpt(hwnd, &q, &self.config) {
                    Ok(()) => self.finish(None),
                    Err(e) => self.fail(e),
                }
                return;
            }
            Some(KeyAction::Google) => {
                if q.is_empty() {
                    return;
                }
                match actions::google(&q, &self.config) {
                    Ok(()) => self.finish(None),
                    Err(e) => self.fail(e),
                }
                return;
            }
            Some(KeyAction::Terminal) => {
                self.on_alt_enter();
                return;
            }
            Some(KeyAction::Admin) | None => {}
        }
        let admin = action == Some(KeyAction::Admin);
        // Enterを押し続けても, 確かめを通らないようにする.
        if repeat && self.confirm.is_some() {
            return;
        }
        self.wait_pending();
        if !self.wait_ext() {
            return;
        }
        // 選んでいない一覧では, ↓かクリックで選ぶまで開かない
        if self.nothing_selected() {
            return;
        }
        let Some(row) = self.rows.get(self.sel).cloned() else { return };
        let style = self.ext.row_style(self.sel).or_else(|| self.list_item_style(self.sel));
        if style.is_some_and(|style| style.enter_none) {
            return;
        }
        if mods == 0 {
            if let Some((name, key)) = self.ext.setup.clone() {
                if !repeat {
                    self.finish(None);
                    settings::open_extension(self.settings_args(), &name, &key);
                }
                return;
            }
            // クリックでもEnterと同じに動かす. 前はキーで押したときだけで, calなどの行をクリックしても開かなかった(2026-12-30. X75)
            if self.ext.row(self.sel).is_some_and(|(_, _, enter)| enter) {
                if !repeat {
                    self.log_search_event(SearchEvent::Enter { index: self.sel, row: &row }, &self.rows);
                    self.run_ext_action(self.sel, 0);
                }
                return;
            }
            if self.list_enter_runs_action(self.sel) {
                if !repeat {
                    self.log_search_event(SearchEvent::Enter { index: self.sel, row: &row }, &self.rows);
                    self.run_ext_action(self.sel, 0);
                }
                return;
            }
        }
        if self.is_process_list() && (self.list_ext_row(self.sel).is_none() || self.list_enter_runs_action(self.sel)) {
            return;
        }
        self.run_row(&row, admin);
    }

    fn run_row(&mut self, row: &Row, admin: bool) {
        let in_list = self.is_list_row(row);
        if let Action::Dict(entry) = &row.action {
            self.open_dict_menu(row.clone(), entry.lookup_menu(&self.config));
            return;
        }
        let mut action = &row.action;
        while let Action::Alias { query: false, then, .. } = action {
            action = then;
        }
        let item = match action {
            Action::Item { source, index } => self.item(*source, *index),
            Action::Path(path) if row.kind == Some(RowKind::App) => self.apps.items.iter().find(|it| it.kind == Kind::App && it.target == *path).cloned(),
            _ => None,
        };
        let log_pick = |app: &Self| {
            app.log_search_event(SearchEvent::Enter { index: app.sel, row }, &app.rows);
        };
        let hwnd = self.hwnd;
        if let Some(it) = item.as_ref().filter(|it| it.kind == Kind::System) {
            let Some(a) = SysAction::from_id(&it.target) else { return };
            if let Some(id) = a.pending_confirmation(self.confirm.as_deref()) {
                // 1回目のEnter: 確かめる文を出す(K7)
                self.confirm = Some(id.to_string());
                unsafe {
                    let _ = InvalidateRect(Some(self.hwnd), None, false);
                }
                return;
            }
            log_pick(self);
            self.confirm = None;
            // 先に窓を隠してから(ロックやスリープの前に)
            let key = row.learn_key.clone();
            self.finish(key);
            if a == SysAction::HikidashiSettings {
                self.open_settings();
                return;
            }
            if a == SysAction::RestartHikidashi {
                self.restart();
                return;
            }
            if a == SysAction::HikidashiManual {
                self.open_manual(None);
                return;
            }
            if let Err(e) = actions::system(a, hwnd) {
                storage::log(&e);
            }
            return;
        }
        self.confirm = None;
        log_pick(self);
        let cfg = self.config.clone();
        match action {
            Action::SaveAiScript => {
                self.save_ai_offer();
                return;
            }
            // 履歴の1件: 貼る
            Action::Clip(id) => {
                self.paste_clip(*id);
                return;
            }
            // 保存した結果: 入力欄はそのままで, 一覧だけ保存した行にする
            Action::SnapOpen(input) => {
                self.open_snapshot(input);
                return;
            }
            // 使い方の例: 入力欄に入れる(モードはそのまま)
            Action::Fill(t) => {
                let t = t.clone();
                self.fill(&t);
                return;
            }
            // `? alias`の1行(K91): 文字を取るものは続きを待ち, 取らないものはキーワードを打って`Enter`したのと同じものを開く
            Action::Alias { keyword, .. } => {
                self.fill(&format!("{keyword} "));
                return;
            }
            // スクリプト: 窓は閉じずに動かして, 出力を行にする
            Action::ScriptRun { script, arg } => {
                self.start_script(*script, scripts::RunInput::Text(arg.clone()));
                return;
            }
            Action::Manual(id) => {
                self.open_manual(Some(id));
                return;
            }
            // `Running…`などの, 何もしない行
            Action::Copy(s) if s.is_empty() && !in_list => return,
            _ => {}
        }
        let r: Result<(), String> = match action {
            Action::Item { .. } => {
                let Some(it) = item else { return };
                match it.kind {
                    Kind::App => {
                        if admin {
                            actions::run_as_admin(&it.target, "")
                        } else if let Some(h) = self.running_window(&it) {
                            // 起動中なら窓を前に出す(C3)
                            actions::switch_to(h);
                            Ok(())
                        } else {
                            actions::launch_app(&it.target)
                        }
                    }
                    Kind::Bookmark => actions::open_url_with(&it.target, &cfg, actions::Browser::from_key(&it.args)),
                    Kind::Setting => {
                        if admin && !it.target.contains(':') {
                            actions::run_as_admin(&it.target, &it.args)
                        } else {
                            actions::open_setting(&it.target, &it.args)
                        }
                    }
                    Kind::System => return,
                    Kind::Command => {
                        if it.args == "script" {
                            self.start_script(it.data as usize, scripts::RunInput::Text(String::new()));
                            return;
                        }
                        // `{q}`のあるものは続きを打つまで開かない(K92. 最近使ったものの行などから来たとき)
                        if (it.args == "url" || it.args == "run") && config::requires_query(&it.target) {
                            let t = format!("{} ", it.keys.first().unwrap_or(&it.name));
                            self.fill(&t);
                            return;
                        }
                        if it.args == "url" {
                            actions::open_url(&config::fill_query(&it.target, ""), &cfg)
                        } else {
                            return self.run_row_command(row, config::fill_query(&it.target, ""));
                        }
                    }
                    Kind::File | Kind::Folder => {
                        let folder = it.kind == Kind::Folder;
                        self.open_file(it.target, Some(row), false, move |path| {
                            if admin { actions::open_path(path) } else { actions::open_from_enter(path, &cfg, Some(folder)) }
                        });
                        return;
                    }
                    // 窓の一覧は起動中のアプリを前に出すのにだけ使う(K24. 窓の行は出さない).
                    // プロセスの行は同梱の拡張(`kill.js`)が作るので, 本体の一覧にはない.
                    Kind::Window | Kind::Process => Ok(()),
                }
            }
            Action::Path(p) if row.kind == Some(RowKind::App) => {
                if admin {
                    actions::run_as_admin(p, "")
                } else if let Some(it) = item.as_ref() {
                    if let Some(h) = self.running_window(it) {
                        actions::switch_to(h);
                        Ok(())
                    } else {
                        actions::launch_app(p)
                    }
                } else {
                    actions::launch_app(p)
                }
            }
            Action::File { .. } | Action::Path(_) => {
                let (p, is_dir) = match action {
                    Action::File { table, id } => {
                        let Some(p) = self.file_path(*table, *id) else { return };
                        (p, Some(self.tables[*table].is_dir(*id)))
                    }
                    Action::Path(p) => (p.clone(), self.snap_view.as_ref().map(|_| row.kind == Some(RowKind::Folder))),
                    _ => unreachable!(),
                };
                let recheck = self.recheck_row_path(row) || !actions::is_wsl_path(&p);
                self.open_file(p, Some(row), recheck, move |path| {
                    if admin {
                        file_open::execute(path, "runas", "", file_open::parent(path), false)
                    } else {
                        actions::open_from_enter(path, &cfg, is_dir)
                    }
                });
                return;
            }
            // Box Driveで引けたURLは既定のアプリで開く(K18).
            Action::BoxUrl { local: Some(p), folder, .. } => {
                let folder = *folder;
                self.open_file(p.clone(), Some(row), false, move |path| {
                    if admin {
                        file_open::execute(path, "runas", "", file_open::parent(path), false)
                    } else {
                        actions::open_from_enter(path, &cfg, Some(folder))
                    }
                });
                return;
            }
            Action::BoxUrl { url, .. } => actions::open_url(url, &cfg),
            Action::Copy(s) | Action::ScriptLine(s) => actions::copy_text(hwnd, s),
            Action::Clip(_) | Action::SnapOpen(_) | Action::ScriptRun { .. } | Action::Fill(_) | Action::Manual(_) | Action::Alias { .. } | Action::SaveAiScript | Action::Dict(_) => Ok(()),
            Action::Appointment { entry_id, .. } => {
                outlook::open(entry_id);
                Ok(())
            }
            Action::ChatGpt(_) | Action::Google { .. } | Action::OpenUrl(_) => self.open_search(action, row.fallback_name(), &cfg),
            Action::Run(c) => return self.run_row_command(row, c.clone()),
        };
        match r {
            Ok(()) => self.finish_row(row),
            Err(e) => self.fail(e),
        }
    }

    fn run_row_command(&mut self, row: &Row, command: String) {
        if let Some(path) = pathlike::command_target(&command) {
            self.open_file(storage::expand(&path), Some(row), false, move |path| {
                if actions::is_wsl_path(path) || path.starts_with("\\\\") || Path::new(path).exists() {
                    actions::open_path(path)
                } else {
                    actions::run_command(&command).map_err(Into::into)
                }
            });
        } else {
            match actions::run_command(&command) {
                Ok(()) => self.finish_row(row),
                Err(error) => self.fail(error),
            }
        }
    }

    fn open_search(&mut self, action: &Action, fallback_name: Option<&str>, cfg: &Config) -> Result<(), String> {
        match action {
            Action::ChatGpt(query) => actions::ask_chatgpt(self.hwnd, query, cfg),
            Action::Google { query, .. } => actions::google(query, cfg),
            Action::OpenUrl(url) => Self::open_url(url, fallback_name, cfg),
            _ => unreachable!("expected a web search or URL"),
        }
    }

    fn run_dict_lookup(&mut self, target: &Row) {
        storage::log(&format!("dict: look up {:?} with {:?}", target.name, target.tag()));
        let cfg = self.config.clone();
        match self.open_search(&target.action, target.fallback_name(), &cfg) {
            Ok(()) => self.finish(None),
            Err(e) => self.fail(e),
        }
    }

    fn open_url(url: &str, fallback_name: Option<&str>, cfg: &Config) -> Result<(), String> {
        if let Some(name) = fallback_name {
            storage::log(&format!("fallback: open {name:?}"));
        }
        actions::open_url(url, cfg)
    }

    /// アプリがすでに動いていれば, その窓(C3). exeのパスで比べる
    fn running_window(&self, it: &Item) -> Option<isize> {
        let exe = it.args.to_lowercase();
        if exe.is_empty() || exe == "store" || !exe.ends_with(".exe") {
            return None;
        }
        // エクスプローラーなどは常に動いているので, 新しく開く
        if exe.ends_with("\\explorer.exe") || exe.ends_with("\\cmd.exe") || exe.ends_with("\\wezterm-gui.exe") {
            return None;
        }
        self.windows.items.iter().find(|w| w.args.to_lowercase() == exe).map(|w| w.data as isize)
    }

    // ---- Tabのメニュー(D7, C2, C3, K8) ----

    fn open_menu(&mut self) {
        if self.ext.permission.is_some() || self.ext.file_choice.is_some() || self.list_file_choice().is_some() {
            return;
        }
        self.wait_pending();
        if !self.wait_ext() {
            return;
        }
        if self.nothing_selected() {
            return;
        }
        let Some(mut row) = self.rows.get(self.sel).cloned() else { return };
        if let Action::Dict(entry) = &row.action {
            let menu = entry.lookup_menu(&self.config);
            self.open_dict_menu(row, menu);
            return;
        }
        // 履歴のモードの行は, 種類ごとの操作に履歴の全文を渡す(ファイルの項目は値なし).
        if let Some((meta, ext_row)) = self.ext_row(self.sel) {
            hikidashi_ext::presentation::history_menu_row(&meta.name, &ext_row.id, &mut row, self);
        }
        let process_list = self.is_process_list() && self.is_list_row(&row);
        let in_list = !process_list && self.is_list_row(&row);
        let list_menu = if in_list { cscripts::ListMenu::WithRefresh } else { cscripts::ListMenu::Standard };
        let file_menu = matches!((row.kind, &row.action), (Some(RowKind::File | RowKind::Folder), _))
            && !matches!((row.kind, &row.action), (Some(RowKind::File), Action::Item { .. }))
            && !process_list && !self.ext.view;
        if !file_menu {
            self.build_row_menu(row, list_menu, FileMenu::default());
            return;
        }

        let path = self.menu_row_path(&row);
        let hint = self.row_dir_hint(&row);
        let recheck = self.recheck_row_path(&row);
        let cfg = self.config.clone();
        let menu_kind = row.kind.unwrap();
        let guard = self.menu_context();
        if let Err(error) = self.run_file_worker(move || {
            let mut info = FileMenu { is_dir: hint.unwrap_or(menu_kind == RowKind::Folder), ..Default::default() };
            if let Some(path) = &path {
                if netprobe::check_for_open(path).is_ok() {
                    if recheck && !Path::new(path).exists() {
                        if !in_list {
                            return None;
                        }
                        return Some((cscripts::ListMenu::RefreshOnly, info));
                    }
                    if hint.is_none() {
                        info.is_dir = Path::new(path).is_dir();
                    }
                }
            }
            let kind = if info.is_dir { RowKind::Folder } else { RowKind::File };
            if cfg.menu.has(kind, "open_with") && config::menu_item_fits(kind, "open_with") {
                info.terminal = actions::terminal(&cfg).map(|t| t.name);
                info.open_with = actions::installed_open_with(&cfg);
            }
            info.mail = path.is_some() && cfg.menu.has(kind, "mail") && config::menu_item_fits(kind, "mail")
                && shellmenu::outlook_exe().is_some();
            Some((list_menu, info))
        }, move |app, result| {
            if app.is_menu_context(&guard) {
                if let Some((list_menu, info)) = result {
                    app.build_row_menu(row, list_menu, info);
                }
            }
        }) {
            self.fail(format!("Could not start file worker: {error}"));
        }
    }

    fn menu_context(&self) -> (u64, u64, usize, String) {
        (self.file_open.display_id, self.gen, self.sel, self.input())
    }

    fn is_menu_context(&self, guard: &(u64, u64, usize, String)) -> bool {
        self.visible() && self.menu.is_none() && self.menu_context() == *guard
    }

    fn build_row_menu(&mut self, row: Row, list_menu: cscripts::ListMenu, file: FileMenu) {
        use icons::glyph as g;
        use cscripts::ListMenu;
        let mi = |label: &str, glyph: char, act: MenuAct| MenuItem { label: label.into(), key: String::new(), glyph, act };
        let mut items = Vec::new();
        let process_list = self.is_process_list() && self.is_list_row(&row);
        // 予定と履歴のモードの拡張は, 本体が行を作っていたときと同じメニューにする.
        let mode_menu = self.ext_row(self.sel).map_or((true, true), |(meta, _)| hikidashi_ext::presentation::menu_extras(&meta.name));
        match (row.kind, &row.action) {
            (_, _) if process_list => {
                if self.row_path(&row).is_some() {
                    items.push(mi("Open file location", g::FOLDER, MenuAct::Reveal));
                    items.push(mi("Copy path", g::COPY, MenuAct::CopyPath));
                }
            }
            (_, _) if list_menu == ListMenu::RefreshOnly => {}
            // 拡張の行: コピー項目. URLがあれば Open in browser と Copy URL も出す.
            (_, _) if self.ext.view => {
                if let Some(copies) = self.ext.copies.get(self.sel).filter(|copies| !copies.is_empty()) {
                    items.extend(copies.iter().map(|c| mi(&c.label, g::COPY, MenuAct::CopyText(c.text.clone()))));
                } else if let Some(c) = self.ext.enter_copies.get(self.sel).filter(|c| mode_menu.0 && !c.is_empty()) {
                    items.push(mi("Copy", g::COPY, MenuAct::CopyText(c.clone())));
                }
                if let Action::OpenUrl(u) = &row.action {
                    items.push(mi("Open in browser", g::GLOBE, MenuAct::Open));
                    items.push(mi("Copy URL", g::COPY, MenuAct::CopyText(u.clone())));
                }
            }
            (Some(RowKind::File), Action::Item { .. }) => {}
            (Some(kind @ (RowKind::File | RowKind::Folder)), _) => {
                let path = self.menu_row_path(&row);
                let is_dir = file.is_dir;
                // 出すものは設定の`[menu]`で種類ごとに選ぶ(K24). Copy WSL pathはWSLが入っているときだけ
                let kind = if matches!(&row.action, Action::Path(_)) {
                    if is_dir { RowKind::Folder } else { RowKind::File }
                } else if is_dir {
                    RowKind::Folder
                } else {
                    kind
                };
                let on = |item: &str| self.config.menu.has(kind, item) && config::menu_item_fits(kind, item);
                // ファイルそのものをコピー(Explorerでコピーしたのと同じ形). 先頭に出す
                if on("copy_file") && path.is_some() {
                    items.push(mi("Copy file", g::COPY, MenuAct::CopyFile));
                }
                // 「プログラムから開く」(Explorerの右クリックと同じ一覧). ファイルだけ
                if on("choose_app") && path.is_some() {
                    items.push(mi("Open with…", g::OPEN, MenuAct::OpenWithList));
                }
                if let Action::BoxUrl { url, .. } = &row.action {
                    items.push(mi("Open in browser", g::GLOBE, MenuAct::Open));
                    items.push(mi("Copy URL", g::COPY, MenuAct::CopyText(url.clone())));
                }
                if on("explorer") {
                    items.push(mi("Open in Explorer", g::FOLDER, MenuAct::Explorer));
                }
                // 入っているものだけ(Q5). ターミナルは`Alt+Enter`と同じ(Q6)
                for ow in file.open_with {
                    let kind = hikidashi_core::openwith::ToolKind::of(&ow);
                    let glyph = if kind == hikidashi_core::openwith::ToolKind::VsCode { g::CODE } else if kind.is_terminal() { g::COMMAND } else { g::OPEN };
                    let key = self.config.keys.label(KeyAction::Terminal);
                    let label = if file.terminal.as_deref() == Some(ow.name.as_str()) && !key.is_empty() { format!("Open in {}  ({key})", ow.name) } else { format!("Open in {}", ow.name) };
                    items.push(MenuItem { label, key: String::new(), glyph, act: MenuAct::OpenWith(ow) });
                }
                if on("reveal") {
                    items.push(mi(if is_dir { "Open parent folder" } else { "Open folder" }, g::FOLDER, MenuAct::Reveal));
                }
                if on("copy_path") {
                    items.push(mi("Copy path", g::COPY, MenuAct::CopyPath));
                }
                if on("copy_wsl_path") && system::wsl_installed() {
                    items.push(mi("Copy WSL path", g::COPY, MenuAct::CopyWslPath));
                }
                if on("admin") {
                    items.push(mi("Run as administrator", g::ADMIN, MenuAct::Admin));
                }
                // Outlookが見つからないときは出さない
                if file.mail {
                    items.push(mi("Attach to new mail", g::FILE, MenuAct::Mail));
                }
            }
            (Some(RowKind::App), _) => {
                let path = self.row_path(&row);
                let on = |item: &str| self.config.menu.has(RowKind::App, item);
                if on("new_window") {
                    items.push(mi("Open new window", g::OPEN, MenuAct::NewInstance));
                }
                if path.is_some() && on("reveal") {
                    items.push(mi("Open file location", g::FOLDER, MenuAct::Reveal));
                }
                if path.is_some() && on("copy_path") {
                    items.push(mi("Copy path", g::COPY, MenuAct::CopyPath));
                }
                if on("admin") {
                    items.push(mi("Run as administrator", g::ADMIN, MenuAct::Admin));
                }
            }
            (_, Action::Item { source, index }) => {
                let Some(it) = self.item(*source, *index) else { return };
                match it.kind {
                    Kind::Bookmark => {
                        items.push(mi("Open", g::GLOBE, MenuAct::Open));
                        items.push(mi("Copy URL", g::COPY, MenuAct::CopyText(it.target.clone())));
                    }
                    Kind::Setting => {
                        items.push(mi("Open", g::SETTING, MenuAct::Open));
                        if !it.target.contains(':') {
                            items.push(mi("Run as administrator", g::ADMIN, MenuAct::Admin));
                        }
                    }
                    _ => {}
                }
            }
            (_, Action::ChatGpt(q) | Action::Google { query: q, .. }) => {
                items.push(mi("Ask ChatGPT", g::CHAT, MenuAct::ChatGpt));
                items.push(mi("Search Google", g::GLOBE, MenuAct::Google));
                items.push(mi("Copy text", g::COPY, MenuAct::CopyText(q.clone())));
            }
            // 保存した結果を見返している行
            (_, Action::Copy(s)) if self.snap_view.is_some() => {
                if !s.is_empty() {
                    items.push(mi("Copy", g::COPY, MenuAct::CopyText(s.clone())));
                }
                if let Some(e) = self.snap_view.as_deref().and_then(|i| self.snaps.get_key(i)) {
                    items.push(mi("Copy all", g::COPY, MenuAct::CopyText(Snapshots::copy_all(&e.rows))));
                }
            }
            (_, Action::Copy(s)) => {
                if !s.is_empty() || list_menu == ListMenu::WithRefresh {
                    items.push(mi("Copy", g::COPY, MenuAct::CopyText(s.clone())));
                }
            }
            // 保存した結果の一覧の行
            (_, Action::SnapOpen(input)) => {
                items.push(mi("Open", g::OPEN, MenuAct::SnapOpen(input.clone())));
                if let Some(e) = self.snaps.get_key(input) {
                    items.push(mi("Copy all", g::COPY, MenuAct::CopyText(Snapshots::copy_all(&e.rows))));
                }
                items.push(mi("Delete", g::KILL, MenuAct::SnapDelete(input.clone())));
            }
            (_, Action::ScriptLine(l)) => {
                items.push(mi("Copy line", g::COPY, MenuAct::CopyText(l.clone())));
                items.push(mi("Copy all", g::COPY, MenuAct::CopyText(self.script_all.clone())));
            }
            (_, Action::Clip(id)) => {
                items.push(mi("Copy", g::COPY, MenuAct::ClipCopy(*id)));
                items.push(mi("Delete from history", g::KILL, MenuAct::ClipDelete(*id)));
            }
            (_, Action::Appointment { copy, .. }) => {
                items.push(mi("Open in Outlook", g::CALENDAR, MenuAct::Open));
                items.push(mi("Copy", g::COPY, MenuAct::CopyText(copy.clone())));
            }
            (_, Action::Alias { .. }) => {
                items.push(mi("Edit in settings", g::SETTING, MenuAct::EditAliases));
            }
            (_, Action::BoxUrl { url: u, .. } | Action::OpenUrl(u)) => {
                items.push(mi("Open in browser", g::GLOBE, MenuAct::Open));
                items.push(mi("Copy URL", g::COPY, MenuAct::CopyText(u.clone())));
            }
            (_, Action::ScriptRun { .. } | Action::Fill(_) | Action::Manual(_) | Action::Run(_) | Action::File { .. } | Action::Path(_) | Action::SaveAiScript | Action::Dict(_)) => {}
        }
        if let Some((meta, ext_row)) = self.ext_row(self.sel).filter(|(_, row)| !row.actions.is_empty()) {
            let open = if meta.items { items.iter().position(|item| item.act == MenuAct::Open) } else { None };
            hikidashi_ext::presentation::insert_row_actions(
                &mut items, open,
                ext_row.actions.iter().enumerate().filter_map(|(i, action)| {
                    use hikidashi_ext::presentation::{menu_action, MenuGlyph};
                    let (title, glyph) = menu_action(&meta.name, i, &action.title)?;
                    let glyph = match glyph {
                        MenuGlyph::Code => g::CODE,
                        MenuGlyph::Kill => g::KILL,
                        MenuGlyph::Calendar => g::CALENDAR,
                        MenuGlyph::Copy => g::COPY,
                    };
                    Some(mi(title, glyph, MenuAct::ExtAction(i)))
                }),
            );
        }
        let first_action = items.len();
        if let Some(kind) = row.kind.filter(|_| !process_list && list_menu != ListMenu::RefreshOnly && mode_menu.1) {
            let value = (kind == RowKind::File).then(|| router::row_value(&row, self)).flatten();
            let ext = value.as_deref().and_then(|p| Path::new(p).extension()?.to_str());
            for action in actions_for(kind, ext, &self.scripts, &self.config) {
                let glyph = match action.action {
                    KindActionType::Url(_) => g::GLOBE,
                    _ => g::COMMAND,
                };
                items.push(MenuItem { label: action.title, key: String::new(), glyph, act: MenuAct::KindAction(action.action) });
            }
        }
        let actions_start = (first_action < items.len()).then_some(first_action);
        if list_menu != ListMenu::Standard {
            items.push(mi("Refresh list", paint::line_glyph(&router::Icon::Symbol(router::Sym::Reload), false), MenuAct::RefreshList));
        }
        if items.is_empty() {
            return;
        }
        self.show_row_menu(format!("Actions: {}", row.name), row, items, actions_start);
    }

    fn open_dict_menu(&mut self, row: Row, menu: LookupMenu) {
        use icons::glyph as g;
        let items = menu.items.into_iter().map(|item| {
            let (glyph, act) = match item.action {
                LookupAction::Search(target) => (paint::line_glyph(&target.icon, false), MenuAct::DictLookup(target)),
                LookupAction::Copy(text) => (g::COPY, MenuAct::CopyText(text)),
            };
            MenuItem { label: item.label, key: item.key, glyph, act }
        }).collect();
        self.show_row_menu(menu.title, row, items, menu.copy_start);
    }

    fn show_row_menu(&mut self, title: String, row: Row, items: Vec<MenuItem>, actions_start: Option<usize>) {
        let search_top = if self.config.debug.search_log {
            let labels: Vec<_> = items.iter().map(|item| self.ext_log_text(&item.label)).collect();
            storage::log(&searchlog::menu(&self.ext_log_row(&row), labels.iter().map(String::as_str)));
            searchlog::snapshot_top(&self.rows)
        } else {
            Vec::new()
        };
        let refresh_start = items.last().filter(|item| item.act == MenuAct::RefreshList)
            .and_then(|_| (items.len() > 1).then_some(items.len() - 1));
        self.menu = Some(Menu { title, items, sel: 0, row, actions_start, refresh_start, row_index: self.sel, search_top });
        self.layout();
    }

    fn run_menu(&mut self, menu: Menu, act: &MenuAct) {
        let _d = diag::doing("Tab menu: run");
        let row = &menu.row;
        if *act == MenuAct::RefreshList {
            self.menu_enter_held = true;
            self.refresh_list_from_menu();
            return;
        }
        if let MenuAct::ExtAction(index) = act {
            self.menu_enter_held = true;
            self.log_search_event(SearchEvent::Enter { index: menu.row_index, row }, &menu.search_top);
            self.run_ext_action(menu.row_index, *index);
            self.close_menu_to_list();
            return;
        }
        let recheck = self.recheck_row_path(row);
        // 一覧に替えるだけは, 窓を閉じない
        if let MenuAct::OpenWithList = act {
            let path = self.row_path(row);
            self.check_open_with_menu(menu, path, recheck);
            return;
        }
        if recheck && !matches!(act, MenuAct::AssocInvoke(_) | MenuAct::ChooseApp | MenuAct::Mail
            | MenuAct::Reveal | MenuAct::Explorer | MenuAct::OpenWith(_) | MenuAct::Admin)
        {
            let Action::Path(path) = &row.action else { return };
            let path = path.clone();
            let guard = self.menu_context();
            let act = act.clone();
            if let Err(error) = self.run_file_worker(move || {
                netprobe::check_for_open(&path).and_then(|()| file_open::require_path(&path))
            }, move |app, result| {
                if app.is_menu_context(&guard) {
                    match result {
                        Ok(()) => app.run_checked_menu(menu, &act, false),
                        Err(error) => {
                            app.close_menu_to_list();
                            app.fail(error.message());
                        }
                    }
                }
            }) {
                self.fail(format!("Could not start file worker: {error}"));
            }
            return;
        }
        self.run_checked_menu(menu, act, recheck);
    }

    fn run_checked_menu(&mut self, menu: Menu, act: &MenuAct, recheck: bool) {
        let row = &menu.row;
        self.log_search_event(SearchEvent::Enter { index: menu.row_index, row }, &menu.search_top);
        if let MenuAct::KindAction(action) = act {
            self.run_kind_action(menu, action);
            return;
        }
        if let MenuAct::DictLookup(target) = act {
            self.run_dict_lookup(target);
            return;
        }
        let cfg = self.config.clone();
        let hwnd = self.hwnd;
        // 履歴から消すだけは, 窓を閉じずに一覧を作り直す
        if let MenuAct::ClipDelete(id) = act {
            self.clips.lock().unwrap().remove(*id);
            self.refresh();
            return;
        }
        if let MenuAct::SnapDelete(input) = act {
            self.snaps.remove_key(input);
            let _ = storage::save_snapshots(&self.snaps);
            self.refresh();
            return;
        }
        if let MenuAct::SnapOpen(input) = act {
            self.open_snapshot(input);
            return;
        }
        if let MenuAct::EditAliases = act {
            self.finish(None);
            settings::open_section(self.settings_args(), "Aliases");
            return;
        }
        let path = self.menu_row_path(row);
        let item = match &row.action {
            Action::Item { source, index } => self.item(*source, *index),
            _ => None,
        };
        let r: Result<(), String> = match act {
            MenuAct::OpenWithList | MenuAct::KindAction(_) | MenuAct::ExtAction(_) | MenuAct::DictLookup(_) | MenuAct::RefreshList => Ok(()),
            MenuAct::AssocInvoke(i) => {
                if let (Some(choice), Some(path)) = (self.assoc.get(*i).cloned(), path) {
                    self.open_file(path, Some(row), recheck, move |path| {
                        storage::log(&format!("open with {}: {path}", choice.name));
                        shellmenu::invoke_handler(&choice, path).map_err(Into::into)
                    });
                }
                return;
            }
            MenuAct::ChooseApp | MenuAct::Mail => {
                if let Some(path) = path {
                    let choose = *act == MenuAct::ChooseApp;
                    self.open_file(path, Some(row), recheck, move |path| {
                        if choose {
                            shellmenu::choose_another_app(path).map_err(Into::into)
                        } else {
                            shellmenu::attach_to_new_mail(path)
                        }
                    });
                }
                return;
            }
            MenuAct::Open => match (&row.action, &item) {
                (Action::OpenUrl(url), _) => Self::open_url(url, row.fallback_name(), &cfg),
                (Action::BoxUrl { url, .. }, _) => actions::open_url(url, &cfg),
                (Action::Appointment { entry_id, .. }, _) => {
                    outlook::open(entry_id);
                    Ok(())
                }
                (_, Some(it)) if it.kind == Kind::Bookmark => actions::open_url_with(&it.target, &cfg, actions::Browser::from_key(&it.args)),
                (_, Some(it)) if it.kind == Kind::Setting => actions::open_setting(&it.target, &it.args),
                _ => Ok(()),
            },
            MenuAct::NewInstance => match &item {
                Some(it) => actions::launch_app(&it.target),
                None => match router::row_value(row, self) {
                    Some(target) => actions::launch_app(&target),
                    None => Ok(()),
                },
            },
            MenuAct::Reveal => {
                let target = item.as_ref().filter(|it| it.kind == Kind::App && !it.args.is_empty() && it.args != "store")
                    .map(|it| it.args.clone()).or(path);
                if let Some(path) = target {
                    self.open_file(path, Some(row), recheck, move |path| {
                        actions::reveal(path)
                    });
                }
                return;
            }
            MenuAct::CopyPath => match &path {
                Some(p) => actions::copy_text(hwnd, p),
                None => Ok(()),
            },
            MenuAct::CopyWslPath => match &path {
                Some(p) => actions::copy_text(hwnd, &pathlike::to_wsl(p).unwrap_or_else(|| p.clone())),
                None => Ok(()),
            },
            MenuAct::Admin if item.as_ref().is_some_and(|it| matches!(it.kind, Kind::Setting | Kind::App)) => {
                let it = item.as_ref().unwrap();
                actions::run_as_admin(&it.target, if it.kind == Kind::Setting { &it.args } else { "" })
            }
            MenuAct::Admin if row.kind == Some(RowKind::App) => match &path {
                Some(path) => actions::run_as_admin(path, ""),
                None => Ok(()),
            },
            MenuAct::Explorer | MenuAct::OpenWith(_) | MenuAct::Admin => {
                if let Some(path) = path {
                    let act = act.clone();
                    let hint = self.row_dir_hint(row);
                    self.open_file(path, Some(row), recheck, move |path| {
                        match act {
                            MenuAct::Explorer => actions::open_path(path),
                            MenuAct::OpenWith(ow) => actions::open_with(&ow, path, hint.unwrap_or_else(|| Path::new(path).is_dir()), false),
                            MenuAct::Admin => file_open::execute(path, "runas", "", file_open::parent(path), false),
                            _ => unreachable!(),
                        }
                    });
                }
                return;
            }
            MenuAct::CopyText(s) => actions::copy_text(hwnd, s),
            MenuAct::CopyFile => match &path {
                Some(p) => clipboard::set_files(hwnd, std::slice::from_ref(p)),
                None => Ok(()),
            },
            MenuAct::ClipCopy(id) => match self.clip_entry(*id) {
                Some(e) => clipboard::set_kind(hwnd, &e.kind),
                None => Ok(()),
            },
            MenuAct::ClipDelete(_) | MenuAct::SnapOpen(_) | MenuAct::SnapDelete(_) | MenuAct::EditAliases => Ok(()),
            MenuAct::ChatGpt => {
                let q = self.edit_text();
                actions::ask_chatgpt(hwnd, q.trim(), &cfg)
            }
            MenuAct::Google => actions::google(self.edit_text().trim(), &cfg),
        };
        match r {
            Ok(()) => self.finish_row(row),
            Err(e) => self.fail(e),
        }
    }

    /// Hikidashiを起動し直す(K62): 自分のexeを`--restart`で起動し, 自分は終わる. 新しい方は前のものが終わるのを待つ
    fn restart(&mut self) {
        match std::process::Command::new(&self.exe_path).arg("--restart").spawn() {
            Ok(child) => unsafe {
                // 新しい方がウィンドウを前に出せるようにする(確認16のQ6: 出直さなかった. 前に出せる権利は今前にいる自分にしかない)
                let _ = AllowSetForegroundWindow(child.id());
                storage::log(&format!("restart: started pid {}", child.id()));
                let _ = PostMessageW(Some(self.hwnd), WM_APP_QUIT, WPARAM(0), LPARAM(0));
            },
            Err(e) => self.fail(format!("Could not restart: {e}")),
        }
    }

    /// メニューの中身を, そのファイルの拡張子に関連付いたアプリの一覧にする.
    fn check_open_with_menu(&mut self, menu: Menu, path: Option<String>, recheck: bool) {
        let Some(path) = path else { return };
        let guard = self.menu_context();
        if let Err(error) = self.run_file_worker(move || {
            netprobe::check_for_open(&path)?;
            if recheck {
                file_open::require_path(&path)?;
            }
            file_open::in_sta(|| shellmenu::open_with_choices(&path).map_err(Into::into))
        }, move |app, result| {
            if app.is_menu_context(&guard) {
                match result {
                    Ok(list) => app.show_open_with_list(menu, list),
                    Err(error) => app.fail(error.message()),
                }
            }
        }) {
            self.fail(format!("Could not start file worker: {error}"));
        }
    }

    /// 既定のアプリが先頭, おすすめが続き, 最後に Choose another app…を出す.
    fn show_open_with_list(&mut self, mut menu: Menu, list: Vec<shellmenu::AppChoice>) {
        use icons::glyph as g;
        let mut items: Vec<MenuItem> = list.iter().enumerate().map(|(i, h)| MenuItem { label: h.name.clone(), key: String::new(), glyph: g::OPEN, act: MenuAct::AssocInvoke(i) }).collect();
        items.push(MenuItem { label: "Choose another app…".into(), key: String::new(), glyph: g::SETTING, act: MenuAct::ChooseApp });
        self.assoc = list;
        menu.title = format!("Open with: {}", menu.row.name);
        menu.items = items;
        menu.actions_start = None;
        menu.refresh_start = None;
        menu.sel = 0;
        self.menu = Some(menu);
        self.layout();
    }

    /// 設定画面(K16)
    fn settings_args(&self) -> settings::OpenArgs {
        let mut apps: Vec<String> = self.apps.items.iter().map(|i| i.name.clone()).collect();
        apps.sort_by_key(|a| a.to_lowercase());
        apps.dedup();
        settings::OpenArgs {
            launcher: self.hwnd,
            config: self.config.clone(),
            error: self.config_error.clone(),
            hotkey: self.hotkey.map(|h| h.format()).unwrap_or_default(),
            exe: self.exe_path.clone(),
            apps,
            extensions: self.ext.settings.clone(),
            lists: self.lists.clone(),
        }
    }

    /// `Alt+S`で設定画面, `Alt+M`でマニュアルを開く(K122. Hikidashiを出しているときだけ. 書く窓でも). 窓は隠す(書きかけは残る)
    fn alt_shortcut(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> bool {
        if !alt || ctrl || shift || !(vk == b'S' as u16 || vk == b'M' as u16) {
            return false;
        }
        self.hide();
        if vk == b'S' as u16 {
            storage::log("key: Alt+S opens the settings");
            self.open_settings();
        } else {
            storage::log("key: Alt+M opens the manual");
            self.open_manual(None);
        }
        true
    }

    fn open_settings(&mut self) {
        settings::open(self.settings_args());
    }

    /// `docs\manual.html`を既定のブラウザーで開く. Webのマニュアルは見にいかない(K46)
    fn open_manual(&mut self, id: Option<&str>) {
        let Some(path) = storage::manual_path() else {
            system::notice("The manual was not found. The docs folder (docs\\manual.html) that comes with Hikidashi.exe is needed. If you moved only the exe, move the docs folder next to it.");
            return;
        };
        if let Err(e) = actions::open_manual(&path, id) {
            system::notice(&format!("Cannot open the manual: {e}"));
        } else if id.is_some() {
            self.finish(None);
        }
    }

    fn sync_tray_tip(&mut self, add: bool) {
        let tip = tray_tip(VERSION, self.hotkey, &i18n::tr("no hotkey"));
        let changed = self.tray_tip.as_ref() != Some(&tip);
        let written = if add {
            system::tray_add(self.hwnd, &tip)
        } else {
            changed && system::tray_modify_tip(self.hwnd, &tip)
        };
        if written && changed {
            storage::log(&format!("tray: tip \"{tip}\""));
            self.tray_tip = Some(tip);
        }
    }

    fn tray_menu(&mut self) {
        unsafe {
            let Ok(m) = CreatePopupMenu() else { return };
            // 文字は設定の言語に合わせる(K24)
            let add = |id: usize, text: &str, flags: MENU_ITEM_FLAGS| {
                let t = WStr::new(&i18n::tr(text));
                let _ = AppendMenuW(m, flags, id, if text.is_empty() { PCWSTR::null() } else { t.pcwstr() });
            };
            add(1, "Show Hikidashi", MF_STRING);
            add(2, "Change hotkey…", MF_STRING);
            add(3, "Start with Windows", MF_STRING | if system::autostart_enabled() { MF_CHECKED } else { MF_UNCHECKED });
            add(4, "Rebuild index", MF_STRING);
            add(5, "Settings", MF_STRING);
            add(7, "Manual", MF_STRING);
            add(0, "", MF_SEPARATOR);
            add(6, "Quit", MF_STRING);
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            actions::set_foreground(self.hwnd);
            let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, Some(0), self.hwnd, None);
            let _ = PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(m);
            match cmd.0 {
                1 => self.show(),
                2 => self.start_capture(false),
                3 => system::set_autostart(!system::autostart_enabled(), &self.exe_path),
                4 => {
                    self.rebuild_wait = Some(self.shared.user_scans.load(std::sync::atomic::Ordering::Relaxed));
                    self.shared.rebuild_full.store(true, std::sync::atomic::Ordering::Relaxed);
                    self.shared.rebuild.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                5 => self.open_settings(),
                7 => self.open_manual(None),
                6 => {
                    self.shared.quit.store(true, std::sync::atomic::Ordering::Relaxed);
                    system::tray_remove(self.hwnd);
                    PostQuitMessage(0);
                }
                _ => {}
            }
        }
    }
}

fn keyword_script_index(action: &Action, item: Option<&Item>, scripts: &[Script], text: &str) -> Option<usize> {
    let index = match action {
        Action::ScriptRun { script, .. } => *script,
        Action::Item { .. } => {
            let item = item?;
            if item.kind != Kind::Command || item.args != "script" { return None; }
            item.data as usize
        }
        _ => return None,
    };
    scripts.get(index)?.keyword.as_deref()
        .filter(|keyword| keyword.eq_ignore_ascii_case(text))?;
    Some(index)
}

fn selected_row_index(previous: Option<&Row>, rows: &[Row]) -> Option<usize> {
    let previous = previous?;
    if let Some(key) = &previous.learn_key {
        return rows.iter().position(|row| row.learn_key.as_ref() == Some(key));
    }
    rows.iter().position(|row| row.learn_key.is_none() && row.tag == previous.tag && row.action == previous.action)
}

#[cfg(test)]
mod row_selection_tests {
    use super::*;

    #[test]
    fn keyword_item_with_arguments_enters_the_prompt() {
        let script = Script::from_source("find.py", "# @hikidashi.keyword e2ed\n# @hikidashi.argument folder\n").unwrap();
        let scripts = [script];
        let mut item = Item::new(Kind::Command, "E2E dir", "find.py", "find.py");
        item.args = "script".into();
        item.data = 0;
        let action = Action::Item { source: Source::Commands, index: 0 };

        assert_eq!(keyword_script_index(&action, Some(&item), &scripts, "E2ED"), Some(0));
        assert_eq!(keyword_script_index(&action, Some(&item), &scripts, "other"), None);
        item.args = "run".into();
        assert_eq!(keyword_script_index(&action, Some(&item), &scripts, "e2ed"), None);
    }

    fn fallback(name: &str, url: &str) -> Row {
        Row {
            name: "query".into(), sub: format!("Search {name}"), sub_bold: vec![], sub_full_path: None,
            tag: hikidashi_core::router::RowTag::Fallback(name.into()), positions: vec![],
            action: Action::OpenUrl(url.into()), kind: Some(hikidashi_core::router::RowKind::Url),
            learn_key: None, warn: false, icon: hikidashi_core::router::Icon::Symbol(hikidashi_core::router::Sym::Globe),
            score: 0, parts: Default::default(),
        }
    }

    #[test]
    fn selection_keeps_fallback_by_tag_and_action() {
        let old = fallback("Wiki", "https://example.com/?q=query");
        let rows = [fallback("Other", "https://other.example/?q=query"), old.clone()];
        assert_eq!(selected_row_index(Some(&old), &rows), Some(1));
        assert_eq!(selected_row_index(Some(&old), &[fallback("Wiki", "https://different.example/?q=query")]), None);
        assert_eq!(selected_row_index(None, &rows), None);
    }
}

impl App {
    // ---- 選んだ文字で開く, --query ----

    /// 選んだ文字で開くホットキーを登録しなおす(設定を読み直したとき, 登録の画面を終えたとき). 設定の書き間違いは`config_error`に出す
    fn apply_selection_hotkey(&mut self) {
        if self.sel_registered {
            system::unregister_hotkey_id(self.hwnd, system::HOTKEY_SELECTION_ID);
            self.sel_registered = false;
        }
        self.sel_hotkey = None;
        let text = self.config.hotkeys.selection.trim().to_string();
        if text.is_empty() || self.capture {
            return;
        }
        let Some(h) = Hotkey::parse(&text).filter(|h| h.is_usable()) else {
            self.config_error.get_or_insert(format!("config.toml: selection hotkey \"{text}\" is not a hotkey. Write it like Ctrl+Alt+Space"));
            return;
        };
        if self.hotkey == Some(h) {
            self.config_error.get_or_insert(format!("config.toml: selection hotkey {} is the same as the hotkey. Change one of them", h.format()));
            return;
        }
        if system::register_hotkey_id(self.hwnd, system::HOTKEY_SELECTION_ID, h) {
            self.sel_registered = true;
            self.sel_hotkey = Some(h);
        } else {
            self.config_error.get_or_insert(format!("Selection hotkey {} is used by another app. Change it in Settings", h.format()));
        }
    }

    /// ホットキーの登録の画面で, 選んだ文字で開くホットキーが押された
    fn capture_selection_key(&mut self, h: Hotkey) -> bool {
        if self.hotkey == Some(h) {
            self.message = Some((format!("{} is already the hotkey that opens Hikidashi. Try another key.", h.format()), true));
            self.layout();
            return true;
        }
        // 先に使えるか試す(登録の画面の間は, 自分のホットキーはどちらも外してある)
        if !system::register_hotkey_id(self.hwnd, system::HOTKEY_SELECTION_ID, h) {
            self.message = Some((format!("{} is used by another app. Try another key.", h.format()), true));
            self.layout();
            return true;
        }
        system::unregister_hotkey_id(self.hwnd, system::HOTKEY_SELECTION_ID);
        self.set_selection_hotkey(Some(h));
        self.message = Some((format!("Selection hotkey set: {}", h.format()), false));
        self.layout();
        true
    }

    /// 選んだ文字で開くホットキーを設定ファイルに書いて, 登録しなおす. `None`なら使わない
    fn set_selection_hotkey(&mut self, h: Option<Hotkey>) {
        let text = h.map(|h| h.format()).unwrap_or_default();
        // 今のファイルを読み直して, ホットキーだけ変えて書く. 書き間違いのあるファイルは, 初期値で置き換えないよう書かない
        let (mut cfg, err) = storage::load_config();
        self.sync_tray_tip(false);
        if let Some(e) = err {
            self.fail(format!("Fix config.toml first: {}", e.0));
            return;
        }
        cfg.hotkeys.selection = text.clone();
        if let Err(e) = storage::write_config(&config::to_toml(&cfg)) {
            self.fail(format!("Cannot save config.toml: {e}"));
            return;
        }
        self.config.hotkeys.selection = text.clone();
        settings::set_selection_hotkey(&text);
        if self.capture {
            self.end_capture(true);
        } else {
            self.apply_selection_hotkey();
        }
    }

    /// 選んだ文字で開くホットキー(2つ目)が押された. 前面のアプリの選択を読んで, その文字で窓を出す
    fn on_selection_hotkey(&mut self) {
        if self.capture {
            return;
        }
        // 窓が出ているときは, いったん隠して前のアプリに戻ってから読む(K50).
        // 修飾キーを離すまでは隠さない. 隠したあとに離すと, Altが前のアプリに届いてメニューに入り, Ctrl+Cが効かない(確認15 N1)
        if self.visible() {
            self.selection_wait = Some(Instant::now());
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_SELECTION, 20, None);
            }
            return;
        }
        self.stats.hotkey_at = Some(Instant::now());
        let _d = diag::doing("selection: copy the selected text");
        let (text, ignore) = selection::capture(self.hwnd);
        if ignore.is_some() {
            self.clip_ignore = ignore;
        }
        let picked = text.map(|t| csel::classify(&t)).unwrap_or(Picked::Empty);
        let what = match &picked {
            Picked::Empty => "no text",
            Picked::Line(_) => "one line",
            Picked::Multi(_) => "several lines",
        };
        storage::log(&format!("selection hotkey: {what}"));
        self.show_with(picked);
    }

    /// 窓が出ているときに押された選んだ文字のホットキーの続き.
    /// 修飾キーが離れたら(最大1.5秒), 前のアプリを前面に戻して窓を隠し, 0.15秒後に読む
    fn on_selection_timer(&mut self) {
        if let Some(t) = self.selection_wait {
            if selection::modifiers_held() && t.elapsed().as_millis() < 1500 {
                return;
            }
            self.selection_wait = None;
            if !self.visible() {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIMER_SELECTION);
                }
                return;
            }
            unsafe {
                let prev = HWND(self.prev_fg as *mut _);
                if self.prev_fg != 0 && IsWindow(Some(prev)).as_bool() && IsWindowVisible(prev).as_bool() {
                    actions::set_foreground(prev);
                }
            }
            self.dismiss();
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_SELECTION, 150, None);
            }
            return;
        }
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_SELECTION);
        }
        if !self.visible() {
            self.on_selection_hotkey();
        }
    }

    /// `--query`で別のHikidashiから渡された文字
    fn on_query(&mut self, text: &str) {
        if self.capture {
            return;
        }
        self.show_with(csel::classify(text));
    }

    /// 文字を入れて窓を出す. 1行なら入力欄(カーソルは末尾), 2行以上なら長い質問を書く窓, 空なら空の窓
    fn show_with(&mut self, picked: Picked) {
        self.clear_action_view();
        self.kind_actions.inline = None;
        self.mode = Mode::All;
        match picked {
            Picked::Multi(t) if self.compose.is_some() => {
                self.keep_old_draft();
                self.enter_compose(t, None);
                self.show_inner(false);
            }
            // 書く窓を作れなかったときは, 1行にして入力欄に入れる
            Picked::Multi(t) => {
                let one = t.split(['\r', '\n']).map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
                self.show_text(&one);
            }
            Picked::Line(t) => self.show_text(&t),
            Picked::Empty => self.show_text(""),
        }
    }

    fn show_text(&mut self, t: &str) {
        if self.composing() && !t.is_empty() {
            self.leave_compose();
        }
        if !self.composing() {
            self.set_edit_text(t);
        }
        self.show_inner(false);
    }

    /// `Ctrl+S`: 出ている結果を, そのときの入力と行ごと保存する. 行がなければ何もしない
    fn save_snapshot(&mut self) {
        let input = self.input();
        let text = self.edit_text();
        let (mode, query) = self.search_query(&input, &text);
        let list = self.list_view.as_ref().map(|view| &view.target);
        let extension = self.ext.view || matches!(list, Some(lists::Target::Extension(_)));
        let script = self.script_view || matches!(list, Some(lists::Target::Script(_)));
        let Some(kind) = snapshot::save_kind(mode, query, extension, script) else { return };
        self.wait_pending();
        if !self.wait_ext() {
            return;
        }
        let empty_clips = ClipHistory::default();
        let rows: Vec<SnapRow> = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                let copy = if self.ext.view {
                    if self.ext.guides.get(i).is_some_and(|guide| !guide.is_empty()) {
                        return None;
                    }
                    let copy = self.ext.enter_copies.get(i)?;
                    if matches!(&row.action, Action::Copy(text) if text.is_empty())
                        && !self.ext.bands.get(i).is_some_and(|band| !band.is_empty())
                        && !self.ext.copies.get(i).is_some_and(|copies| !copies.is_empty())
                    {
                        return None;
                    }
                    Some(copy.as_str())
                } else {
                    None
                };
                if matches!(row.action, Action::Clip(_)) {
                    SnapRow::capture(row, kind, self, &self.clips.lock().unwrap(), copy)
                } else {
                    SnapRow::capture(row, kind, self, &empty_clips, copy)
                }
            })
            .collect();
        let message = if mode == Mode::Calc {
            snapshot::saved_message(&input, &self.config.prefix.calc, &rows)
        } else {
            snapshot::message(query, &rows)
        };
        let Some(message) = message else { return };
        let row_count = rows.len();
        let mut snaps = self.snaps.clone();
        let key = if mode == Mode::Calc { &input } else { query };
        if !snaps.add(key, kind, rows, util::now_secs()) {
            return;
        }
        if let Err(err) = storage::save_snapshots(&snaps) {
            self.fail(format!("Could not save results: {err}"));
            return;
        }
        self.snaps = snaps;
        storage::log(&format!("snapshot: saved \"{query}\" ({row_count} rows)"));
        self.message = Some((message, false));
        self.layout();
    }

    /// 保存した結果を開く. 入力欄はそのままで, 一覧だけ保存した行にする
    fn open_snapshot(&mut self, input: &str) {
        if self.snaps.get_key(input).is_none() {
            return;
        }
        self.snap_view = Some(input.to_string());
        self.refresh();
    }

    /// 履歴の1件を貼る: 窓を閉じ, クリップボードに入れ, 前のアプリが前面に戻ってからShift+Insertを送る
    fn paste_clip(&mut self, id: u64) {
        let Some(e) = self.clip_entry(id) else { return };
        match e.kind {
            ClipKind::Files(files) => {
                let display_id = self.file_open.display_id;
                let previous = self.prev_fg;
                if let Err(error) = self.run_file_worker(move || {
                    let available = clipboard::check_files_for_paste(&files);
                    (ClipKind::Files(files), available)
                }, move |app, (kind, result)| {
                    if app.visible() && app.file_open.display_id == display_id {
                        match result {
                            Ok(true) => app.paste_clip_kind(&kind, Some(previous)),
                            Ok(false) => {}
                            Err(error) => app.fail(error.message()),
                        }
                    } else if let Err(error) = result {
                        storage::log(&format!("error: {}", error.message()));
                    }
                }) {
                    self.fail(format!("Could not start file worker: {error}"));
                }
            }
            kind => self.paste_clip_kind(&kind, None),
        }
    }

    fn paste_clip_kind(&mut self, kind: &ClipKind, previous: Option<isize>) {
        if let Some(previous) = previous {
            if !unsafe { IsWindow(Some(HWND(previous as *mut _))) }.as_bool() {
                self.fail("No previous window to paste into.".into());
                return;
            }
        }
        match clipboard::set_kind(self.hwnd, kind) {
            Ok(()) => {
                let sequence = clipboard::sequence();
                self.finish(None);
                if let Some(previous) = previous {
                    actions::set_foreground(HWND(previous as *mut _));
                    selection::paste_when_back_to(self.hwnd.0 as isize, previous, sequence);
                } else {
                    selection::paste_when_back(self.hwnd.0 as isize);
                }
            }
            Err(msg) => self.fail(msg),
        }
    }

    // ---- スクリプトのフォルダー ----

    /// 自作コマンドの一覧(設定の`[[command]]`と, `run`のスクリプト)を作り直す
    fn rebuild_commands(&mut self) {
        let mut items = command_items(&self.config);
        items.extend(cscripts::run_items(&self.scripts));
        self.commands = Catalog::new(items);
    }

    /// フォルダーの中身が変わっていたら読み直す(窓を出すたびに見る)
    fn check_scripts(&mut self) {
        let sig = scripts::signature();
        if sig == self.scripts_sig {
            return;
        }
        self.scripts_sig = sig;
        self.kind_actions.inline = None;
        if self.kind_actions.arguments.is_none() {
            self.kind_actions.candidates = None;
        }
        self.scripts = scripts::load();
        storage::log(&format!("scripts: {} loaded", self.scripts.len()));
        self.lists.retain_scripts(&self.scripts);
        self.rebuild_commands();
    }

    /// `run`のスクリプトを裏で動かす. 窓は閉じず, 実行中は`Running…`の行を出す
    fn launch_script(&mut self, s: Script, input: scripts::RunInput) {
        self.script_job += 1;
        let job = self.script_job;
        self.script_view = true;
        self.script_all.clear();
        self.menu = None;
        self.rows = vec![cscripts::running_row(&s.title)];
        self.sel = 0;
        self.top = 0;
        self.layout();
        let (slot, h) = (self.script_result.clone(), self.hwnd.0 as isize);
        let _ = std::thread::Builder::new().name("script-run".into()).spawn(move || {
            let o = input.run(&s);
            *slot.lock().unwrap() = Some((job, o));
            unsafe {
                let _ = PostMessageW(Some(HWND(h as *mut _)), scripts::WM_APP_SCRIPT, WPARAM(0), LPARAM(0));
            }
        });
    }

    /// スクリプトが終わった. まだその結果を待っていれば, 出力を行にして出す
    fn on_script_done(&mut self) {
        let Some((job, o)) = self.script_result.lock().unwrap().take() else { return };
        self.show_script_outcome(job, o);
    }

    fn begin_script_view(&mut self, row: Row) {
        self.script_job += 1;
        self.gen += 1;
        self.pending = None;
        self.searcher.cancel();
        self.ext.reset();
        self.ext_top = None;
        self.press_row = None;
        self.menu = None;
        self.confirm = None;
        self.message = None;
        self.script_view = true;
        self.script_all.clear();
        self.unpicked_view = false;
        self.rows = vec![row];
        self.sel = 0;
        self.top = 0;
        self.layout();
    }

    fn show_script_outcome(&mut self, job: u64, o: RunOutcome) {
        if job != self.script_job || !self.script_view || !self.visible() {
            return;
        }
        let title = self.rows.first().map(|r| r.sub.clone()).unwrap_or_default();
        let (rows, all) = cscripts::outcome_rows(&title, &o);
        self.script_all = all;
        self.set_rows(rows, vec![]);
    }

    /// 拡張のkeywordにできない名前(接頭辞とスクリプトのkeyword. 小文字)
    fn ext_taken(&self) -> Vec<String> {
        let mut v: Vec<String> = self.config.prefixes().into_iter().map(|(p, _)| p.trim().to_lowercase()).collect();
        v.extend(self.scripts.iter().filter_map(|s| s.keyword.as_ref().map(|k| k.to_lowercase())));
        v
    }

    /// 窓を出すたびに拡張を読み直す
    fn reload_ext(&mut self) {
        let taken = self.ext_taken();
        self.ext.reload(&taken, self.hwnd);
        self.user_dict.reload();
    }

    fn on_user_dict(&mut self) {
        if self.user_dict.finish() {
            self.on_dict_changed();
        }
    }

    fn on_dict_changed(&mut self) {
        if self.menu.is_some() {
            self.dict_refresh_pending = true;
        } else if self.visible() && !self.composing() && !self.capture
            && !self.script_view && !self.entering_action()
        {
            self.refresh();
        }
    }

    fn close_menu_to_list(&mut self) {
        self.menu = None;
        if std::mem::take(&mut self.dict_refresh_pending) {
            self.refresh();
        } else if let Some(rows) = self.list_rows() {
            self.set_list_rows(rows);
        } else {
            self.layout();
        }
    }

    /// `keyword `で始まる入力なら拡張の行を出す
    fn ext_rows(&mut self, text: &str, previous_list: Option<&lists::View>) -> Option<Vec<Row>> {
        let (hwnd, gen) = (self.hwnd, self.gen);
        let (meta, rest) = if self.mode.extension_name().is_some() {
            let Some(meta) = self.ext.for_mode(self.mode) else {
                self.unpicked_view = true;
                let row = if self.ext.host().is_none() { cscripts::loading_row() }
                    else { cscripts::error_row("Extension is unavailable") };
                return Some(vec![row]);
            };
            (meta, text.to_string())
        } else {
            self.ext.find(text, &self.ext_taken(), self.mode == Mode::Calc)?
        };
        match self.ext.access(&meta)? {
            hikidashi_ext::Access::Allowed => {}
            hikidashi_ext::Access::Off => return Some(vec![]),
            hikidashi_ext::Access::NeedsPermission(changes) => {
                return Some(vec![self.ext.ask_permission(meta, &changes, hwnd)]);
            }
        }
        if let Some(row) = self.ext.setup_row(&meta) {
            self.ext.cancel_delayed_search(hwnd);
            return Some(vec![row]);
        }
        if self.ext.enter_calendar(&meta, gen) {
            self.cal.lock().unwrap().open_extension();
        }
        if meta.items {
            Some(self.open_ext_list(meta, rest, previous_list))
        } else {
            self.ext.rows(meta, &rest, hwnd, gen, &self.rows)
        }
    }

    /// 拡張の結果が届いた. 今の入力の結果なら出す
    fn on_ext(&mut self) {
        if !self.visible() || self.composing() || self.entering_action()
            || !(matches!(self.mode, Mode::All | Mode::Calc) || self.mode.extension_name().is_some()) {
            return;
        }
        let was_pending = self.ext.pending().is_some();
        if let Some((rows, keep)) = self.ext.take(self.gen, self.user_moved.then_some(self.sel)) {
            unsafe { let _ = KillTimer(Some(self.hwnd), ext::TIMER_SEARCH); }
            self.set_ext_search_rows(rows, keep);
        } else if was_pending && self.ext.pending().is_none() {
            unsafe { let _ = KillTimer(Some(self.hwnd), ext::TIMER_SEARCH); }
            self.layout();
        }
    }

    /// 打ってすぐEnterを押したとき, 拡張の結果がまだなら少し待つ. 届かなければfalse(何もしない)
    fn wait_ext(&mut self) -> bool {
        let Some(g) = self.ext.pending() else { return true };
        if self.ext.searching().is_some() {
            self.on_ext();
            return self.ext.pending().is_none();
        }
        if g != self.gen {
            return false;
        }
        match self.ext.wait(g, self.user_moved.then_some(self.sel)) {
            Some((rows, keep)) => {
                self.set_ext_search_rows(rows, keep);
                true
            }
            None => false,
        }
    }

    /// Outlookの結果を受け取り, 一覧を開いていれば表示に反映する.
    fn on_calendar(&mut self) {
        self.cal.lock().unwrap().finish();
        if !self.visible() || self.entering_action() {
            return;
        }
        // 読み直し中か失敗かの帯も拡張が出すので, 予定が変わらなくても検索し直す.
        if let Some(name) = self.ext.calendar_search(self.gen) {
            storage::log(&format!("ext: rerun {name} after calendar"));
            self.ext.cancel_delayed_search(self.hwnd);
            self.refresh();
        }
    }
}

const WM_APP_ASK_AUTOSTART: u32 = 0x8000 + 4;
/// 入力欄に入る長さ
const EDIT_LIMIT: usize = 4096;

fn group(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // パニックがWindowsの呼び出しを越えると落ちるので, ここで止めて記録する
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| wndproc_inner(hwnd, msg, wparam, lparam))) {
        Ok(r) => r,
        Err(_) => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn wndproc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // 止まっていないかの合図(K29). Appを借りていても返事する
    if msg == diag::WM_APP_PING {
        diag::pong(wparam.0 as u64);
        return LRESULT(0);
    }
    // 入力欄の色. 文字を入れ替えている途中(Appを借りている間)にも聞かれるので, 先に答える(白い地に黒い字で描かれないように. K43)
    if msg == WM_CTLCOLOREDIT {
        return LRESULT(paint::edit_colors(windows::Win32::Graphics::Gdi::HDC(wparam.0 as *mut _)).0 as isize);
    }
    if msg == WM_COPYDATA {
        if let Some(packet) = unsafe { (lparam.0 as *const COPYDATASTRUCT).as_ref() } {
            if let Some(result) = settings_transfer::receive(hwnd, wparam, packet) {
                return result;
            }
        }
    }
    if msg == WM_APP_EXT_FILE_CHOOSE {
        choose_extension_file(hwnd);
        return LRESULT(0);
    }
    // 書く窓の中身の高さ. 整えている途中(Appを借りている間)にも届くので, 先にここで受け取る
    let mut notify_code = 0u32;
    if msg == WM_NOTIFY && lparam.0 != 0 {
        let hdr = unsafe { std::ptr::read_unaligned(lparam.0 as *const NMHDR) };
        notify_code = hdr.code;
        if hdr.code == EN_REQUESTRESIZE {
            let rr = unsafe { std::ptr::read_unaligned(lparam.0 as *const REQRESIZE) };
            let rc = rr.rc;
            REQ_H.set(Some(rc.bottom - rc.top));
        }
    }
    let handled: Option<Option<LRESULT>> = with_app(|app| -> Option<LRESULT> {
        match msg {
            WM_PAINT => {
                paint::paint(app);
                Some(LRESULT(0))
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_HOTKEY => {
                if app.ext_file_dialog_open {
                    return Some(LRESULT(0));
                }
                storage::log(&format!("hotkey pressed (visible: {})", app.visible()));
                if wparam.0 as i32 == system::HOTKEY_ID {
                    app.stats.hotkey_at = Some(Instant::now());
                    app.toggle();
                } else if wparam.0 as i32 == system::HOTKEY_SELECTION_ID {
                    app.on_selection_hotkey();
                }
                Some(LRESULT(0))
            }
            // ChatGPTの先読みはやめた(K121). 設定画面からの知らせは受けて何もしない
            settings::WM_APP_AI_PRELOAD => Some(LRESULT(0)),
            settings::WM_APP_AI_ASK => {
                if let Some((prompt, watch_answer)) = settings::take_ai_prompt() {
                    app.ask_ai(&prompt, watch_answer);
                }
                Some(LRESULT(0))
            }
            WM_CLIPBOARDUPDATE => {
                app.on_clipboard_update();
                Some(LRESULT(0))
            }
            WM_COPYDATA => {
                // `Hikidashi.exe --query "文字"`から. 文字(UTF-16)を入れて窓を出す
                let cds = lparam.0 as *const COPYDATASTRUCT;
                if cds.is_null() {
                    return None;
                }
                let (magic, len, ptr) = unsafe { ((*cds).dwData, (*cds).cbData as usize, (*cds).lpData as *const u16) };
                if magic != QUERY_MAGIC || ptr.is_null() {
                    return None;
                }
                let text = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(ptr, len / 2) });
                app.on_query(&text);
                Some(LRESULT(1))
            }
            scripts::WM_APP_SCRIPT => {
                app.on_script_done();
                Some(LRESULT(0))
            }
            kind_actions::WM_APP_ACTION => {
                app.on_action_done();
                Some(LRESULT(0))
            }
            ext::WM_APP_EXT => {
                app.on_ext();
                Some(LRESULT(0))
            }
            ext::WM_APP_EXT_RELOAD => {
                if app.visible() && !app.composing() && !app.entering_action()
                    && (matches!(app.mode, Mode::All | Mode::Calc) || app.mode.extension_name().is_some()) {
                    if let Some(name) = app.mode.extension_name() {
                        app.lists.invalidate_extension(name);
                        app.list_view = None;
                    }
                    app.refresh();
                }
                Some(LRESULT(0))
            }
            ext_detail::WM_APP_EXT_DETAIL => {
                app.on_ext_detail();
                Some(LRESULT(0))
            }
            dict::WM_APP_USER_DICT => {
                app.on_user_dict();
                Some(LRESULT(0))
            }
            dict::WM_APP_MAIN_DICT => {
                if app.mode == Mode::Dict {
                    app.on_dict_changed();
                }
                Some(LRESULT(0))
            }
            lists::WM_APP_LIST => {
                app.refresh_argument_source(msg);
                app.on_list();
                settings::refresh_extension_file_table();
                Some(LRESULT(0))
            }
            file_open::WM_APP_FILE_OPEN => {
                app.on_file_open_ready();
                Some(LRESULT(0))
            }
            netprobe::WM_APP_NETPROBE => {
                app.on_netprobe();
                Some(LRESULT(0))
            }
            outlook::WM_APP_CALENDAR => {
                app.on_calendar();
                Some(LRESULT(0))
            }
            WM_ACTIVATE => {
                let activation = loword(wparam.0) as u32;
                if matches!(activation, WA_ACTIVE | WA_CLICKACTIVE) && app.visible() {
                    app.focus_input();
                    return Some(LRESULT(0));
                }
                let to = HWND(lparam.0 as *mut _);
                let to = if to.is_invalid() { unsafe { GetForegroundWindow() } } else { to };
                // ホットキーを聞いている間は隠さない. 隠すとホットキーが決まらないまま残る
                // (押したキーをほかのアプリが登録していると, そのアプリの窓が前に出る. X70)
                if activation == WA_INACTIVE && app.capture && app.visible() {
                    storage::log("hotkey: kept the prompt while another window is in front");
                    return None;
                }
                if activation == WA_INACTIVE && !app.composing() && app.visible()
                    && app.kind_actions.hide_at.is_none()
                    && !app.ext_file_dialog_open
                    && app.file_open.opening_name().is_none()
                    && !app.ext_actions.arranging()
                    && !app.mode_ring.as_ref().is_some_and(|ring| to == ring.hwnd)
                {
                    // 検索の窓は, ほかの窓をクリックしたら隠す(A3)
                    // 出して10秒以内なら, その窓を書く(確認18のA6: 貼ったら消えた. 再現しない)
                    if app.stats.shown_at.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(10)) {
                        let mut buf = [0u16; 256];
                        let n = unsafe { GetWindowTextW(to, &mut buf) }.max(0) as usize;
                        let title: String = String::from_utf16_lossy(&buf[..n]).chars().take(60).collect();
                        storage::log(&format!("hide: another window came to the front {} ms after showing ('{title}', class {})", app.stats.shown_at.map_or(0, |t| t.elapsed().as_millis()), dark::class_name(to)));
                    }
                    app.dismiss();
                }
                None
            }
            WM_NOTIFY => {
                if !app.composing() {
                    return None;
                }
                if notify_code == EN_REQUESTRESIZE {
                    if let Some(h) = REQ_H.take() {
                        if h != app.compose_h {
                            app.compose_h = h;
                            app.layout();
                        }
                    }
                } else if notify_code == EN_SELCHANGE {
                    app.schedule_restyle(false);
                }
                Some(LRESULT(0))
            }
            WM_APP_COMPOSE => {
                app.on_compose_posted();
                Some(LRESULT(0))
            }
            WM_APP_FAVICONS => {
                app.icons.clear_favicons();
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                Some(LRESULT(0))
            }
            WM_COMMAND => {
                if app.compose.as_ref().is_some_and(|c| HWND(lparam.0 as *mut _) == c.hwnd) && hiword(wparam.0) as u32 == EN_CHANGE {
                    if app.composing() {
                        app.compose_changed();
                    }
                    return Some(LRESULT(0));
                }
                if HWND(lparam.0 as *mut _) == app.edit && hiword(wparam.0) as u32 == EN_CHANGE {
                    if !app.capture {
                        app.on_text_changed();
                    }
                    return Some(LRESULT(0));
                }
                None
            }
            WM_MOUSEMOVE => {
                // wparamの1はMK_LBUTTON(左ボタンを押している)
                if matches!(app.drag_move(wparam.0 & 1 != 0), DragStep::Started(_) | DragStep::Moving) {
                    return Some(LRESULT(0));
                }
                app.on_mouse_move(loword(lparam.0 as usize) as i16 as i32, hiword(lparam.0 as usize) as i16 as i32);
                Some(LRESULT(0))
            }
            WM_MOUSEHOVER => {
                app.on_mouse_hover();
                Some(LRESULT(0))
            }
            WM_MOUSELEAVE => {
                app.hide_path_tip();
                app.set_chip_hover(false);
                Some(LRESULT(0))
            }
            WM_SETCURSOR if HWND(wparam.0 as *mut _) == hwnd => {
                if app.drag.is_some_and(|d| d.moving) {
                    if let Ok(cursor) = unsafe { LoadCursorW(None, IDC_SIZEALL) } {
                        unsafe { SetCursor(Some(cursor)) };
                        return Some(LRESULT(1));
                    }
                }
                let mut p = POINT::default();
                unsafe {
                    if GetCursorPos(&mut p).is_ok()
                        && windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut p).as_bool()
                        && app.chip_at(p.x, p.y)
                    {
                        if let Ok(cursor) = LoadCursorW(None, IDC_HAND) {
                            SetCursor(Some(cursor));
                            return Some(LRESULT(1));
                        }
                    }
                }
                None
            }
            WM_CAPTURECHANGED => {
                app.chip_pressed = false;
                // ほかのウィンドウにマウスを取られたら, 動かすのをやめる(位置はそのまま)
                app.drag = None;
                None
            }
            WM_LBUTTONDOWN => {
                // 押したまま動かすとウィンドウを動かすので, ウィンドウの外へ出てもマウスを受け取る(K119)
                app.drag_press(None);
                if app.drag.is_some() {
                    unsafe { SetCapture(hwnd) };
                }
                app.on_click(loword(lparam.0 as usize) as i16 as i32, hiword(lparam.0 as usize) as i16 as i32, true);
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                if !app.drag_release() {
                    app.on_click(loword(lparam.0 as usize) as i16 as i32, hiword(lparam.0 as usize) as i16 as i32, false);
                }
                unsafe {
                    if GetCapture() == hwnd {
                        let _ = ReleaseCapture();
                    }
                }
                Some(LRESULT(0))
            }
            WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN if app.mode_ring.is_some() => {
                let x = loword(lparam.0 as usize) as i16 as i32;
                let y = hiword(lparam.0 as usize) as i16 as i32;
                if !app.chip_at(x, y) {
                    app.close_mode_ring("click");
                }
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL => {
                let delta = hiword(wparam.0) as i16 as i32;
                let lines = if delta > 0 { -3 } else if delta < 0 { 3 } else { 0 };
                app.scroll(lines * (delta.abs() / 120).max(1));
                Some(LRESULT(0))
            }
            WM_TIMER => {
                match wparam.0 {
                    TIMER_GLOW => {
                        let done = app.glow.map_or(true, |g| g.elapsed().as_millis() > 700);
                        if done {
                            app.glow = None;
                            unsafe {
                                let _ = KillTimer(Some(hwnd), TIMER_GLOW);
                            }
                        }
                        paint::invalidate_line(app);
                    }
                    TIMER_QUICK => app.on_quick_timer(),
                    TIMER_MODE_RING => app.tick_mode_ring(),
                    TIMER_SELECTION => app.on_selection_timer(),
                    ai_actions::TIMER_AI_WATCH => app.expire_ai_watch(),
                    kind_actions::TIMER_ACTION_HIDE => app.on_action_hide(),
                    kind_actions::TIMER_ACTION_ARGUMENT => app.on_action_argument_timer(),
                    ext_actions::TIMER => app.on_ext_action_timer(),
                    ext::TIMER_SEARCH => {
                        app.ext.advance_search(hwnd);
                        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
                    }
                    ext_detail::TIMER => app.on_ext_detail_timer(),
                    _ => {}
                }
                Some(LRESULT(0))
            }
            searcher::WM_APP_FILES => {
                app.on_files(wparam.0 as u64);
                Some(LRESULT(0))
            }
            argrows::WM_APP_ARGUMENT_SCAN => {
                app.refresh_argument_source(msg);
                Some(LRESULT(0))
            }
            indexer::WM_APP_INDEX => {
                app.refresh_argument_source(msg);
                if let Some(n) = app.rebuild_wait {
                    if app.shared.user_scans.load(std::sync::atomic::Ordering::Relaxed) > n {
                        app.rebuild_wait = None;
                        let files: usize = app.shared.snapshot().iter().map(|t| t.len()).sum();
                        app.message = Some((format!("Index rebuilt: {} files", group(files)), false));
                    }
                }
                if app.visible() {
                    app.layout();
                }
                Some(LRESULT(0))
            }
            icons::WM_APP_ICONS => {
                if app.icons.take_loaded() && app.visible() {
                    unsafe {
                        let _ = InvalidateRect(Some(app.hwnd), None, false);
                    }
                }
                Some(LRESULT(0))
            }
            indexer::WM_APP_APPS => {
                app.apply_apps();
                // アプリのアイコンは先に裏で読んでおく(K29)
                let paths: Vec<String> = app.apps.items.iter().map(|it| it.target.clone()).collect();
                app.icons.prefetch(paths.iter().map(String::as_str));
                if app.visible() && !app.script_view && !app.entering_action() {
                    app.refresh();
                }
                Some(LRESULT(0))
            }
            indexer::WM_APP_CONFIG => {
                app.reload_config();
                Some(LRESULT(0))
            }
            settings_transfer::WM_APP_IMPORTED => {
                app.on_settings_import();
                Some(LRESULT(0))
            }
            indexer::WM_APP_STATE => {
                app.reload_hotkey();
                Some(LRESULT(0))
            }
            system::WM_APP_TRAY => {
                match loword(lparam.0 as usize) as u32 {
                    WM_LBUTTONUP => app.show(),
                    WM_RBUTTONUP | WM_CONTEXTMENU => app.tray_menu(),
                    NIN_BALLOONUSERCLICK => app.on_action_notice_closed(true),
                    NIN_BALLOONHIDE | NIN_BALLOONTIMEOUT => app.on_action_notice_closed(false),
                    _ => {}
                }
                Some(LRESULT(0))
            }
            WM_APP_SHOW => {
                if !app.visible() {
                    app.show();
                }
                Some(LRESULT(0))
            }
            WM_APP_QUIT => {
                app.shared.quit.store(true, std::sync::atomic::Ordering::Relaxed);
                system::tray_remove(hwnd);
                unsafe { PostQuitMessage(0) };
                Some(LRESULT(0))
            }
            WM_APP_ASK_AUTOSTART => {
                let on = system::message_box_yes_no(hwnd, "Start Hikidashi when Windows starts?\nYou can change this later from the tray icon.", "Hikidashi");
                // Appを借りたまま質問している間はWM_ACTIVATEで入力欄に戻せない
                if app.visible() && unsafe { GetForegroundWindow() } == hwnd {
                    app.focus_input();
                }
                system::set_autostart(on, &app.exe_path);
                Some(LRESULT(0))
            }
            WM_SETTINGCHANGE => {
                if wparam.0 as u32 == SPI_SETCLIENTAREAANIMATION.0 {
                    app.animations = client_area_animation();
                    if !app.animations {
                        if let Some(ring) = &mut app.mode_ring {
                            ring.finish_animation();
                        }
                    }
                }
                // Windowsのアプリのモード(ライト/ダーク)が変わった. 設定が「自動」なら追いかける(K39)
                let what = if lparam.0 != 0 { unsafe { PCWSTR(lparam.0 as *const u16).to_string().unwrap_or_default() } } else { String::new() };
                if what == "ImmersiveColorSet" {
                    theme::set_theme(&app.config.ui.theme);
                    app.sync_theme();
                }
                i18n::set_language(&app.config.ui.language);
                app.sync_tray_tip(false);
                None
            }
            WM_DPICHANGED => {
                app.set_dpi(hiword(wparam.0) as u32);
                app.layout();
                Some(LRESULT(0))
            }
            m if m == app.taskbar_msg && m != 0 => {
                app.sync_tray_tip(true);
                app.on_action_notice_closed(false);
                Some(LRESULT(0))
            }
            WM_DESTROY => {
                app.hide_path_tip();
                app.remove_mode_ring();
                unsafe { PostQuitMessage(0) };
                Some(LRESULT(0))
            }
            _ => None,
        }
    });
    if msg == WM_HOTKEY && handled.is_none() {
        // 画面の処理の途中(Appを借りている間)にホットキーが来た
        storage::log("hotkey pressed while busy");
    }
    match handled {
        Some(Some(r)) => r,
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn choose_extension_file(hwnd: HWND) {
    let Some((meta, spec)) = with_app(|app| {
        if !app.visible() || app.ext_file_dialog_open {
            return None;
        }
        let choice = app.ext.file_choice.clone()
            .or_else(|| app.list_file_choice().map(|(meta, spec)| (meta.clone(), spec.clone())))?;
        app.ext_file_dialog_open = true;
        Some(choice)
    }).flatten() else { return };
    let selected = ext_permission::choose_file(hwnd, &meta, &spec, false);
    with_app(|app| {
        app.ext_file_dialog_open = false;
        if app.visible() && unsafe { GetForegroundWindow() } == hwnd {
            app.focus_input();
        }
        let result = match selected {
            Ok(Some(path)) if app.ext.host().is_some_and(|host| host.list().contains(&meta))
                && !matches!(app.ext.access(&meta), None | Some(hikidashi_ext::Access::Off)) => {
                app.ext.settings.permissions.choose_file(&meta, &spec, path)
            }
            Ok(_) => return,
            Err(error) => Err(error),
        };
        match result {
            Ok(()) => {
                app.lists.invalidate_extension(&meta.name);
                app.list_view = None;
                app.ext.file_choice_status = Some((format!("Allowed {}: reads {}", meta.title, spec.label), false));
                app.refresh();
            }
            Err(error) => {
                app.ext.file_choice_status = Some((format!("Could not choose the location: {error}"), true));
                app.layout();
            }
        }
    });
}

const CUE_SEARCH: &str = "Search apps, files, bookmarks, or paste a path";

/// 入力欄が空のときの案内(種類ごと. K51)
fn cue_for(m: Mode) -> &'static str {
    match m {
        Mode::All | Mode::ChatGpt => CUE_SEARCH,
        Mode::App => "Search apps",
        Mode::File => "Search files and folders",
        Mode::Bookmark => "Search bookmarks",
        Mode::Kill => "Choose a running app to end",
        Mode::Wsl => "Search your WSL home",
        Mode::Box => "Search Box",
        Mode::Google => "Search Google",
        Mode::Clipboard => "Search clipboard history",
        Mode::Calc => "Calculate: 0x1F, 10dBm, (12+3)*4, mipi",
        Mode::Snapshot => "Search saved results",
        Mode::Calendar => "Search your Outlook calendar",
        Mode::Dict => "Search dictionary",
    }
}

thread_local! {
    /// 入力欄が空のときの案内の文字. 標準の案内はダークで色が暗く, 欠けることもあったので自分で描く(K43)
    static CUE: std::cell::RefCell<std::borrow::Cow<'static, str>> =
        const { std::cell::RefCell::new(std::borrow::Cow::Borrowed(CUE_SEARCH)) };
    /// 前に描いたときに案内を出していたか
    static CUE_SHOWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// キーの処理に続いて届く制御文字を捨てる(Backspaceや, 繰り返しのCtrl+V)
    static EAT_EDIT_CHAR: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
    /// 日本語入力で変換している間は案内を出さない
    static EDIT_IME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn set_cue(edit: HWND, text: impl Into<std::borrow::Cow<'static, str>>) {
    CUE.replace(text.into());
    unsafe {
        let _ = InvalidateRect(Some(edit), None, true);
    }
}

/// 入力欄が空で, 案内の文字を出すか
fn cue_wanted(edit: HWND) -> bool {
    !EDIT_IME.get() && unsafe { DefSubclassProc(edit, WM_GETTEXTLENGTH, WPARAM(0), LPARAM(0)) }.0 == 0
}

fn draw_cue(edit: HWND) {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let mut rc = RECT::default();
        SendMessageW(edit, EM_GETRECT, None, Some(LPARAM(&mut rc as *mut _ as isize)));
        let _ = HideCaret(Some(edit));
        let hdc = GetDC(Some(edit));
        let font = HFONT(SendMessageW(edit, WM_GETFONT, None, None).0 as *mut _);
        let old = SelectObject(hdc, font.into());
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, util::rgb(theme::pal().text_tertiary));
        let mut t: Vec<u16> = CUE.with_borrow(|text| text.encode_utf16().collect());
        DrawTextW(hdc, &mut t, &mut rc, DT_SINGLELINE | DT_TOP | DT_LEFT | DT_NOPREFIX | DT_END_ELLIPSIS);
        SelectObject(hdc, old);
        ReleaseDC(Some(edit), hdc);
        let _ = ShowCaret(Some(edit));
    }
}

/// 入力欄のキーを横取りする
extern "system" fn edit_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, id: usize, data: usize) -> LRESULT {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| edit_proc_inner(hwnd, msg, wparam, lparam, id, data))) {
        Ok(r) => r,
        Err(_) => unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) },
    }
}

fn edit_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_PAINT => {
            let overlay = if EDIT_IME.get() {
                None
            } else {
                with_app(|app| app.argument_overlay().map(|(suffix, hint)| (app.edit_text(), suffix, hint, app.fonts.sub))).flatten()
            };
            let cue = overlay.is_none() && cue_wanted(hwnd);
            // 案内を出す(出していた)ときは全体を描き直す. 一部だけ描くと欠けや重ね描きになる
            if cue || overlay.is_some() || CUE_SHOWN.get() {
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, true);
                }
            }
            let r = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            if let Some((text, suffix, hint, small)) = &overlay {
                paint::draw_argument_overlay(hwnd, text, suffix, *hint, *small);
            } else if cue {
                draw_cue(hwnd);
            }
            CUE_SHOWN.set(cue || overlay.is_some());
            // 変換中の文字は, 日本語入力の小窓でなく入力欄の中に描く(K123. 変換中は薄い続きの字を出さない)
            if ime_inline::active() {
                ime_inline::paint(hwnd);
            }
            return r;
        }
        WM_IME_SETCONTEXT => {
            let changed = ime_inline::set_context(lparam);
            ime_inline::log_once(&format!("ime: set context (active {}, {:#x} -> {:#x})", wparam.0 != 0, lparam.0 as u32, changed.0 as u32));
            return unsafe { DefSubclassProc(hwnd, msg, wparam, changed) };
        }
        // 変換中の文字はHikidashiが描く. 日本語入力の小窓を出さないよう, 変換の知らせは既定の処理に渡さず,
        // 確定した文字は自分で入れる(K123. ISC_SHOWUICOMPOSITIONWINDOWを外すだけでは小窓が出た. v0.2.41)
        WM_IME_COMPOSITION => {
            ime_inline::composition(hwnd, lparam.0 as u32);
            redraw_cue(hwnd);
            return LRESULT(0);
        }
        WM_IME_ENDCOMPOSITION => {
            EDIT_IME.set(false);
            ime_inline::clear(hwnd);
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            with_app(|app| app.hide_path_tip());
            // 入力欄を押したまま動かしても, ウィンドウを動かす(K119)
            match with_app(|app| app.drag_move(wparam.0 & 1 != 0)) {
                Some(DragStep::Started(edit)) => {
                    unsafe {
                        if let Some((pt, start, end)) = edit {
                            // 文字を選ぶ操作を終わらせて(マウスも放す), 押した直後の選択に戻す
                            DefSubclassProc(hwnd, WM_LBUTTONUP, WPARAM(0), pt);
                            SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(start)), Some(LPARAM(end as isize)));
                        }
                        // ここから先のマウスは本体のウィンドウで受け取る(離すまで)
                        if let Ok(parent) = GetParent(hwnd) {
                            SetCapture(parent);
                        }
                    }
                    return LRESULT(0);
                }
                Some(DragStep::Moving) => return LRESULT(0),
                _ => {}
            }
        }
        WM_LBUTTONDOWN => {
            with_app(|app| app.close_mode_ring("click"));
            let r = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            let (mut start, mut end) = (0u32, 0u32);
            unsafe {
                SendMessageW(hwnd, EM_GETSEL, Some(WPARAM(&mut start as *mut _ as usize)), Some(LPARAM(&mut end as *mut _ as isize)));
            }
            with_app(|app| app.drag_press(Some((lparam, start as usize, end as usize))));
            return r;
        }
        WM_LBUTTONUP => {
            with_app(|app| app.drag = None);
        }
        WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => {
            with_app(|app| {
                app.drag = None;
                app.close_mode_ring("click");
            });
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let sys = msg == WM_SYSKEYDOWN;
            let repeat = (lparam.0 >> 30) & 1 == 1;
            // 前のキーの文字が届かなかったときに, 次のキーの文字を捨てないように
            EAT_EDIT_CHAR.set(None);
            if let Some(true) = with_app(|app| app.on_key(wparam.0 as u16, sys, repeat)) {
                return LRESULT(0);
            }
        }
        WM_KEYUP | WM_SYSKEYUP if wparam.0 as u16 == VK_RETURN.0 => {
            with_app(|app| app.menu_enter_held = false);
        }
        WM_MOUSEWHEEL => {
            // 入力欄にフォーカスがあってもホイールで一覧を動かす(C2)
            if let Ok(parent) = unsafe { GetParent(hwnd) } {
                unsafe { SendMessageW(parent, msg, Some(wparam), Some(lparam)) };
                return LRESULT(0);
            }
        }
        WM_PASTE => {
            if let Some(true) = with_app(|app| app.paste_multiline()) {
                return LRESULT(0);
            }
            // 標準の貼り付けは, クリップボードを開いたままEN_CHANGEを送る. その中で拡張に渡す文字を読むと
            // 途中で閉じてしまうので, 先に読んで閉じてから入れる(K50)
            if let Some(Some(t)) = with_app(|app| app.paste_line()) {
                let w = util::wide(&t);
                unsafe { SendMessageW(hwnd, windows::Win32::UI::Controls::EM_REPLACESEL, Some(WPARAM(1)), Some(LPARAM(w.as_ptr() as isize))) };
                redraw_cue(hwnd);
                return LRESULT(0);
            }
        }
        WM_IME_STARTCOMPOSITION => {
            with_app(|app| app.hide_path_tip());
            EDIT_IME.set(true);
            ime_inline::log_once("ime: start composition (drawn by Hikidashi)");
            redraw_cue(hwnd);
            return LRESULT(0);
        }
        WM_CHAR | WM_SYSCHAR => {
            let c = wparam.0 as u32;
            if EAT_EDIT_CHAR.get() == Some(c) {
                EAT_EDIT_CHAR.set(None);
                return LRESULT(0);
            }
            // 書く窓にしたあとに届いた文字(Ctrl+Vなど)は入れない
            let capture = with_app(|app| {
                app.capture || app.composing() || app.kind_actions.confirmation.is_some() || app.kind_actions.hide_at.is_some()
            }).unwrap_or(false);
            // Enter, Tab, Esc, Ctrl+Backspace, Ctrl+A, Ctrl+N/P, Ctrl+S の文字は入力欄に入れない(鳴らさない)
            if capture || matches!(c, 0x0D | 0x09 | 0x1B | 0x7F | 0x01 | 0x0E | 0x10 | 0x0A | 0x13) {
                return LRESULT(0);
            }
            if msg == WM_SYSCHAR {
                return LRESULT(0);
            }
        }
        _ => {}
    }
    let r = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
    // 空になった, 空でなくなったときは描き直す(入力欄は変わった文字のところしか描かないことがある)
    if matches!(
        msg,
        WM_SETTEXT | WM_KEYDOWN | WM_CHAR | WM_PASTE | WM_CUT | WM_CLEAR | WM_UNDO | WM_IME_STARTCOMPOSITION | WM_IME_ENDCOMPOSITION | WM_IME_COMPOSITION | WM_IME_CHAR
            | WM_SETFOCUS | WM_KILLFOCUS | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | EM_SETSEL
    ) {
        let argument = with_app(|app| {
            let argument = app.kind_actions.arguments.is_some() || app.kind_actions.inline.is_some();
            if argument {
                app.redraw_action_hint();
            }
            argument
        });
        if argument != Some(true) {
            redraw_cue(hwnd);
        }
    }
    r
}

/// 案内を出すか消すかが変わったら, 入力欄を描き直す
fn redraw_cue(hwnd: HWND) {
    if cue_wanted(hwnd) != CUE_SHOWN.get() {
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, true);
        }
    }
}

/// 書く窓(RichEdit)のキーを横取りする(K22)
extern "system" fn compose_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, id: usize, data: usize) -> LRESULT {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| compose_proc_inner(hwnd, msg, wparam, lparam, id, data))) {
        Ok(r) => r,
        Err(_) => unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) },
    }
}

fn compose_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        // RichEditが描いたあとに, 箇条書きの「•」などを上から描く
        WM_PAINT => {
            let r = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            compose::paint_decos(hwnd);
            return r;
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            EAT_CHAR.set(false);
            if let Some(true) = with_app(|app| app.compose_key(wparam.0 as u16, msg == WM_SYSKEYDOWN, (lparam.0 >> 30) & 1 == 1)) {
                EAT_CHAR.set(true);
                return LRESULT(0);
            }
        }
        WM_CHAR | WM_SYSCHAR => {
            if EAT_CHAR.replace(false) {
                return LRESULT(0);
            }
        }
        // 日本語入力で変換している間は整えない(整えると変換が切れる)
        WM_IME_STARTCOMPOSITION => {
            with_app(|app| {
                if let Some(c) = &mut app.compose {
                    c.ime = true;
                }
            });
        }
        WM_IME_ENDCOMPOSITION => {
            with_app(|app| {
                if let Some(c) = &mut app.compose {
                    c.ime = false;
                }
                app.schedule_restyle(true);
            });
        }
        WM_PASTE => {
            with_app(|app| app.compose_paste());
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// 窓の枠の色(Windows 11). ライトとダークで変える(K39)
fn set_border_color(hwnd: HWND) {
    let border: u32 = util::rgb(theme::pal().border).0;
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, windows::Win32::Graphics::Dwm::DWMWA_BORDER_COLOR, &border as *const _ as *const _, 4);
    }
}

/// 別の場所の(または前の版が写した)Hikidashiが動いていたら, 終わってもらう(K47). 終わらせたらtrue.
/// 同じexeなら何もしない(動いている方の窓を出す)
fn take_over(class: PCWSTR) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    unsafe {
        let Ok(h) = FindWindowW(class, PCWSTR::null()) else { return false };
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let other = winlist::process_path(pid);
        if other.is_empty() || other.eq_ignore_ascii_case(&exe.to_string_lossy()) {
            return false;
        }
        storage::log(&format!("taking over from {other}"));
        let _ = PostMessageW(Some(h), WM_APP_QUIT, WPARAM(0), LPARAM(0));
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if FindWindowW(class, PCWSTR::null()).is_err() {
                return true;
            }
        }
    }
    false
}

/// 自作コマンドの一覧. ファイルとフォルダーのエイリアス(K71)のパスは, 手で書いた`%USERPROFILE%`などを展開する
fn command_items(cfg: &Config) -> Vec<hikidashi_core::catalog::Item> {
    let mut items = router::command_items(cfg);
    for it in items.iter_mut().filter(|it| it.args == router::ALIAS_ARG) {
        it.target = storage::expand(&it.target);
        it.sub.clone_from(&it.target);
    }
    items
}

/// 動いているHikidashiの窓に`--query`の文字を`WM_COPYDATA`で送る. 送れたらtrue
fn send_query(class: PCWSTR, text: &str) -> bool {
    unsafe {
        let Ok(h) = FindWindowW(class, PCWSTR::null()) else { return false };
        // 動いている方が前に出られるようにする
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let data = util::wide(text);
        let cds = COPYDATASTRUCT { dwData: QUERY_MAGIC, cbData: (data.len() * 2) as u32, lpData: data.as_ptr() as *mut _ };
        // 窓が出るまで待つ(相手が忙しければ待たされる)ので, 返ってきたら届いたとみなす
        SendMessageW(h, WM_COPYDATA, Some(WPARAM(0)), Some(LPARAM(&cds as *const _ as isize))).0 != 0
    }
}

fn log_config(cfg: &Config, err: Option<&config::ConfigError>) {
    if let Some(err) = err {
        storage::log(&format!("config error: {}", err.0));
    } else if cfg.ui.mode_buttons.is_empty() {
        storage::log("config: mode buttons (none)");
    } else {
        storage::log(&format!("config: mode buttons {}", cfg.ui.mode_buttons.join(", ")));
    }
}

pub fn run() {
    let class_name = WStr::new(&format!("{APP_NAME}Window"));
    let class = class_name.pcwstr();
    if let Some(code) = settings_transfer::cli(class) {
        std::process::exit(code);
    }
    if let Some(code) = ext_test::run() {
        std::process::exit(code);
    }
    std::panic::set_hook(Box::new(|info| {
        storage::log(&format!("panic: {info}"));
    }));
    diag::log_crashes();
    // `--query 文字`: 動いていればその窓に渡して終わる(置き換えのための入れ替えもしない). 動いていなければ, ふつうに起動して, その文字で窓を出す
    let query = csel::query_arg(std::env::args().skip(1));
    if let Some(q) = &query {
        if send_query(class, q) {
            return;
        }
    }
    // 置いた場所のexeがそのまま動く(K47. wakudoriと同じ)
    let updated = take_over(class);
    // `--restart`(K62)は, 前のものが終わるのを待ってから始める(置き換えと同じ)
    let restarting = std::env::args().any(|a| a == "--restart");
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    // 2つ目は起動せず, 動いているものの窓を出す
    let mut first = false;
    let started = std::time::Instant::now();
    let mutex_name = settings_transfer::instance_mutex_name();
    // 前のものは片付け(索引や拡張のスレッドを止める)に数秒かかることがあるので, 置き換えと起動し直しは10秒まで待つ
    for _ in 0..100 {
        let m = unsafe { CreateMutexW(None, true, mutex_name.pcwstr()) };
        let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if let Ok(h) = m {
            if !exists {
                // 持ったまま動く(プロセスが終わると放される)
                first = true;
                break;
            }
            // 自分で開いた分は閉じる. 閉じないと, 前のものが終わっても自分の分で印が残り続け,
            // 10秒待って起動し直せなかった(確認17のV2. e2eで再現. K75)
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(h);
            }
        }
        if !updated && !restarting {
            break;
        }
        // 前のものが終わるのを待つ
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    if restarting {
        storage::log(&format!("restart: {} after {} ms", if first { "previous Hikidashi quit" } else { "previous Hikidashi did not quit" }, started.elapsed().as_millis()));
    }
    if !first {
        if let Some(q) = &query {
            if send_query(class, q) {
                return;
            }
        }
        unsafe {
            if let Ok(h) = FindWindowW(class, PCWSTR::null()) {
                // 動いている方が前に出られるようにする
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let _ = PostMessageW(Some(h), WM_APP_SHOW, WPARAM(0), LPARAM(0));
            }
        }
        return;
    }
    let autostart = std::env::args().any(|a| a == "--autostart");
    // 使うフォント(Noto Sans JPがなければYu Gothic UIなど. 見た目の違いを調べるため)
    storage::log(&format!("fonts: {} (icons: {})", paint::body_face(), paint::icon_face()));

    let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_DROPSHADOW,
        lpfnWndProc: Some(wndproc),
        hInstance: hinst.into(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        hbrBackground: HBRUSH::default(),
        lpszClassName: class,
        hIcon: system::app_icon(),
        ..Default::default()
    };
    unsafe { RegisterClassExW(&wc) };
    // テーマを決めてから窓と書く窓を作る(後で読むと, 書く窓の地がライトのままになる. K50)
    let (config, err) = storage::load_config();
    log_config(&config, err.as_ref());
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class,
            PRODUCT_NAME,
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            scale(theme::WIDTH, 96),
            scale(theme::INPUT_H, 96),
            None,
            None,
            Some(hinst.into()),
            None,
        )
    };
    let Ok(hwnd) = hwnd else { return };
    unsafe {
        // Windows 11では角を丸くする
        let pref: u32 = 2;
        let _ = DwmSetWindowAttribute(hwnd, windows::Win32::Graphics::Dwm::DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as *const _, 4);
    }
    let edit = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            0,
            0,
            100,
            30,
            Some(hwnd),
            None,
            Some(hinst.into()),
            None,
        )
    };
    let Ok(edit) = edit else { return };
    unsafe {
        let _ = SetWindowSubclass(edit, Some(edit_proc), 1, 0);
        SendMessageW(edit, EM_SETLIMITTEXT, Some(WPARAM(EDIT_LIMIT)), Some(LPARAM(0)));
    }

    let compose = compose::Compose::create(hwnd);
    match &compose {
        Some(c) => unsafe {
            let _ = SetWindowSubclass(c.hwnd, Some(compose_proc), 2, 0);
        },
        None => storage::log("compose: could not create the RichEdit control; Shift+Enter sends to ChatGPT right away"),
    }

    set_border_color(hwnd);
    let shared = Shared::new(config.clone());
    let dict: Arc<OnceLock<Dict>> = Arc::new(OnceLock::new());
    dict::start(hwnd, shared.clone(), dict.clone());
    let searcher = Searcher::new(hwnd, dict.clone());
    let state = storage::load_state();
    let hotkey = state.hotkey.as_deref().and_then(Hotkey::parse);
    let exe_path = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let animations = client_area_animation();
    let taskbar_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    let app = App {
        hwnd,
        edit,
        shared: shared.clone(),
        searcher,
        dict,
        user_dict: dict::UserDictionary::start(hwnd),
        dict_refresh_pending: false,
        commands: Catalog::new(command_items(&config)),
        sel_hotkey: None,
        sel_registered: false,
        capture_sel: false,
        clips: Default::default(),
        snaps: storage::load_snapshots(),
        snap_view: None,
        clip_listening: false,
        ai_offer: ai_actions::State::default(),
        clip_ignore: None,
        cal: Default::default(),
        outlook_installed: outlook::installed(),
        ext_top: None,
        prev_fg: 0,
        selection_wait: None,
        scripts: vec![],
        scripts_sig: vec![],
        lists: lists::Lists::default(),
        list_view: None,
        script_job: 0,
        script_view: false,
        unpicked_view: false,
        script_all: String::new(),
        script_result: Arc::new(std::sync::Mutex::new(None)),
        ext: ext::Ext::new(),
        ext_actions: ext_actions::State::default(),
        ext_detail: ext_detail::State::default(),
        folders: Catalog::new(builtin::folder_items(
            &builtin::FOLDER_VARS
                .iter()
                .filter_map(|v| std::env::var(v).ok().filter(|p| Path::new(p).is_dir()).map(|p| (v.to_string(), p)))
                .collect::<Vec<_>>(),
        )),
        favicons: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        favicons_at: None,
        config,
        config_error: err.map(|e| e.0),
        themed_dark: theme::is_dark(),
        apps: Catalog::new(vec![]),
        bookmarks: Catalog::new(vec![]),
        bookmarks_mtime: vec![],
        windows: Catalog::new(vec![]),
        settings: Catalog::new(builtin::settings_items()),
        system: Catalog::new(builtin::system_items()),
        learn: Arc::new(storage::load_learn()),
        history: storage::load_history(),
        state,
        mode: Mode::All,
        rows: vec![],
        sel: 0,
        menu_enter_held: false,
        ext_file_dialog_open: false,
        top: 0,
        preview_scroll: PreviewScroll::default(),
        last_mouse: (i32::MIN, i32::MIN),
        path_tip_tracking: false,
        path_tip: None,
        press_row: None,
        chip_pressed: false,
        chip_hover: false,
        drag: None,
        mode_ring: None,
        dismiss_esc_held: false,
        ring_query: false,
        tables: vec![],
        gen: 0,
        pending: None,
        menu: None,
        assoc: Vec::new(),
        confirm: None,
        kind_actions: kind_actions::State::default(),
        file_open: file_open::State::default(),
        capture: false,
        message: None,
        hotkey: None,
        tray_tip: None,
        glow: None,
        animations,
        dpi: 0,
        fonts: Fonts::new(96),
        icons: icons::Icons::new(scale(theme::ICON, 96)),
        stats: Stats::default(),
        from_history: false,
        user_moved: false,
        rebuild_wait: None,
        taskbar_msg,
        exe_path,
        compose,
        drafts: storage::load_drafts(),
        editor: Editor::default(),
        browse: Browse::default(),
        recalled: String::new(),
        compose_h: 0,
        restyle_text: false,
        restyle_sel: false,
    };
    APP.with(|a| *a.borrow_mut() = Some(app));
    with_app(|app| {
        app.set_dpi(96);
        app.register_main_hotkey(hotkey);
        app.sync_tray_tip(true);
        // フォルダーを移したときは, 自動起動の登録先を今の場所に直す
        system::fix_autostart(&app.exe_path);
        std::thread::spawn(storage::remove_old_copy);
        indexer::start(&app.shared, hwnd);
        app.ext.settings.set_options(&app.config.ext);
        app.ext.settings.set_off(&app.config.extensions.off);
        app.ext.start(hwnd, app.lists.clone(), Arc::new(ext_services::WindowsServices::launcher(
            hwnd, app.clips.clone(), app.cal.clone(), app.shared.clone(), app.ext.settings.permissions.clone(),
        )));
        diag::start(hwnd);
        app.icons.start(hwnd);
        app.reload_bookmarks();
        app.sync_clip_listener();
        match hotkey {
            Some(_) if app.hotkey.is_some() => {
                if updated {
                    app.message = Some(("Hikidashi was updated".into(), false));
                }
                app.apply_selection_hotkey();
                if let Some(q) = &query {
                    app.on_query(q);
                } else if !autostart {
                    app.show();
                }
            }
            Some(h) => {
                app.start_capture(false);
                app.message = Some((format!("{} is used by another app. Press another hotkey.", h.format()), true));
                app.layout();
            }
            None => app.start_capture(false),
        }
    });
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if settings::pre_translate(&msg) {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    with_app(|app| {
        app.save_draft();
        storage::save_learn(&app.learn);
        storage::save_history(&app.history);
        system::tray_remove(app.hwnd);
    });
    // スレッドが動いているうちに片付ける(プロセスの終わりでは, 待つ相手がもういない. K51)
    // 片付けが長引いても終わる(確認17のV2: 前のものが10秒たっても終わらず, 起動し直しが止まった. K73).
    // 保存は上で済んでいるので, 3秒たったらプロセスごと終える
    let started = std::time::Instant::now();
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(3));
        storage::log("quit: cleanup did not finish in 3000 ms, so Hikidashi ends now");
        unsafe {
            let _ = windows::Win32::System::Threading::TerminateProcess(windows::Win32::System::Threading::GetCurrentProcess(), 0);
        }
    });
    let app = APP.with(|a| a.borrow_mut().take());
    drop(app);
    let ms = started.elapsed().as_millis();
    if ms >= 500 {
        storage::log(&format!("quit: cleanup took {ms} ms"));
    }
}
