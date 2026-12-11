//! 開いている窓を, 保存できるファイル・フォルダー・URLに対応付ける.

use super::{file_open, storage, winlist::Win};
use hikidashi_core::{
    files::FileTable,
    window_document::{self, Browser, FileTitle},
};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use windows::core::Interface;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::{
    Com::{CoCreateInstance, CoTaskMemFree, IServiceProvider, CLSCTX_ALL},
    Variant::VARIANT,
};
use windows::Win32::UI::{
    Shell::{IFolderView, IPersistFolder2, IShellBrowser, IShellWindows, IWebBrowserApp, ShellWindows,
        SHGetNameFromIDList, SID_STopLevelBrowser, SIGDN_FILESYSPATH},
    WindowsAndMessaging::{GetAncestor, IsWindowVisible, GA_ROOT},
};

enum Source<'a> {
    Explorer,
    History(Browser, &'a str),
    File(FileTitle<'a>),
    None,
}

fn source(win: &Win) -> Source<'_> {
    let exe = win.exe.rsplit(['\\', '/']).next().unwrap_or(&win.exe);
    if exe.eq_ignore_ascii_case("explorer.exe") {
        return Source::Explorer;
    }
    for (name, browser) in [("chrome.exe", Browser::Chrome), ("msedge.exe", Browser::Edge)] {
        if exe.eq_ignore_ascii_case(name) {
            return Source::History(browser, browser.page_title(&win.title));
        }
    }
    window_document::file_title(&win.title).map_or(Source::None, Source::File)
}

pub(super) fn resolve(windows: &[Win], tables: &[Arc<FileTable>]) -> Vec<Option<String>> {
    let sources: Vec<_> = windows.iter().map(source).collect();
    let explorer_handles: HashSet<_> = windows.iter().zip(&sources).filter_map(|(window, source)| {
        matches!(source, Source::Explorer).then_some(window.hwnd)
    }).collect();
    let folders = if explorer_handles.is_empty() {
        HashMap::new()
    } else {
        file_open::in_sta(|| Ok(explorer_folders(&explorer_handles))).unwrap_or_default()
    };
    let history = |browser| {
        let mut titles: Vec<_> = sources.iter().filter_map(|source| match source {
            Source::History(kind, title) if *kind == browser && !title.is_empty() => Some(*title),
            _ => None,
        }).collect();
        titles.sort_unstable();
        titles.dedup();
        browser_history(browser, &titles)
    };
    let chrome = history(Browser::Chrome);
    let edge = history(Browser::Edge);
    let names = sources.iter().filter_map(|source| match source {
        Source::File(FileTitle::Name(name)) => Some(*name),
        _ => None,
    });
    let files = window_document::indexed_documents(tables.iter().map(Arc::as_ref), names);
    windows.iter().zip(sources).map(|(window, source)| match source {
        Source::Explorer => folders.get(&window.hwnd).cloned(),
        Source::History(Browser::Chrome, title) => chrome.get(title).map(|(_, url)| url.clone()),
        Source::History(Browser::Edge, title) => edge.get(title).map(|(_, url)| url.clone()),
        Source::File(FileTitle::Path(path)) => Some(path.to_string()),
        Source::File(FileTitle::Name(name)) => files.get(&name.to_lowercase()).cloned(),
        Source::None => None,
    }).collect()
}

fn explorer_folders(handles: &HashSet<isize>) -> HashMap<isize, String> {
    let mut folders = HashMap::new();
    unsafe {
        let Ok(shell): windows::core::Result<IShellWindows> = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL) else {
            return folders;
        };
        for i in 0..shell.Count().unwrap_or(0) {
            let entry = || -> windows::core::Result<Option<(isize, String)>> {
                let app: IWebBrowserApp = shell.Item(&VARIANT::from(i))?.cast()?;
                let hwnd = app.HWND()?.0;
                if !handles.contains(&hwnd) || folders.contains_key(&hwnd) {
                    return Ok(None);
                }
                let service: IServiceProvider = app.cast()?;
                let browser: IShellBrowser = service.QueryService(&SID_STopLevelBrowser)?;
                let view = browser.QueryActiveShellView()?;
                // Explorerが同じ親HWNDで複数のタブを返すときは, 表示中のビューだけを使う.
                let view_hwnd = view.GetWindow()?;
                if view_hwnd.is_invalid() || !IsWindowVisible(view_hwnd).as_bool()
                    || GetAncestor(view_hwnd, GA_ROOT) != HWND(hwnd as *mut _)
                {
                    return Ok(None);
                }
                let view: IFolderView = view.cast()?;
                let folder: IPersistFolder2 = view.GetFolder()?;
                let pidl = folder.GetCurFolder()?;
                if pidl.is_null() {
                    return Ok(None);
                }
                let path = SHGetNameFromIDList(pidl, SIGDN_FILESYSPATH);
                CoTaskMemFree(Some(pidl.cast()));
                let path = path?;
                let text = path.to_string();
                CoTaskMemFree(Some(path.0.cast()));
                Ok(Some((hwnd, text?)))
            };
            if let Ok(Some((hwnd, path))) = entry() {
                folders.insert(hwnd, path);
            }
        }
    }
    folders
}

fn browser_history(browser: Browser, titles: &[&str]) -> HashMap<String, (i64, String)> {
    let mut latest = HashMap::new();
    if titles.is_empty() {
        return latest;
    }
    let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|path| !path.is_empty()) else { return latest };
    let root = PathBuf::from(local).join(match browser {
        Browser::Chrome => r"Google\Chrome\User Data",
        Browser::Edge => r"Microsoft\Edge\User Data",
    });
    let Ok(profiles) = fs::read_dir(root) else { return latest };
    for profile in profiles.flatten() {
        let history = profile.path().join("History");
        if history.is_file() {
            let _ = HistoryCopy::read(&history, titles, &mut latest);
        }
    }
    latest
}

struct HistoryCopy(PathBuf);

impl HistoryCopy {
    fn read(history: &Path, titles: &[&str], latest: &mut HashMap<String, (i64, String)>) -> Result<(), Box<dyn std::error::Error>> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let base = storage::temp_dir();
        fs::create_dir_all(&base)?;
        let copy = loop {
            let dir = base.join(format!("history-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            match fs::create_dir(&dir) {
                Ok(()) => break Self(dir),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error.into()),
            }
        };
        let db = copy.0.join("History");
        fs::copy(history, &db)?;
        // ブラウザーが本体へまだ書き戻していない履歴も, WALがあれば写す.
        let wal = history.with_file_name("History-wal");
        match fs::copy(wal, copy.0.join("History-wal")) {
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
        window_document::read_history(&db, titles, latest)?;
        Ok(())
    }
}

impl Drop for HistoryCopy {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
