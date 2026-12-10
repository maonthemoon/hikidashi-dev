//! 設定の書き出しと読み込みの確認, ファイルを選ぶ窓.

use super::*;
use super::super::settings_transfer as transfer;
use hikidashi_core::settings_transfer::{self, ImportKind, PreparedImport};
use hikidashi_ext::SettingKind;
use std::cell::Cell;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::ERROR_CANCELLED;
use windows::Win32::System::SystemServices::SS_RIGHT;
use windows::Win32::UI::Shell::{
    FileSaveDialog, IFileDialog, IFileSaveDialog, IShellItem, SHGetKnownFolderItem,
    FOLDERID_Desktop, FOS_FILEMUSTEXIST, FOS_OVERWRITEPROMPT, FOS_STRICTFILETYPES, KF_FLAG_DEFAULT,
};

pub(super) fn export(hwnd: HWND) {
    let result = (|| {
        let counts = settings_transfer::export_counts(&storage::data_dir()).map_err(|err| err.to_string())?;
        let rows = [
            ("Settings, aliases and keywords", "config.toml".into()),
            ("Extensions and their settings", format!("{} extensions · secrets are not included", counts.extensions)),
            ("Scripts", format!("{} scripts", counts.scripts)),
            ("Dictionaries", format!("{} files", counts.dictionaries)),
            ("Workspaces", format!("{} workspaces", counts.workspaces)),
        ];
        let note = "Paths in your user folder are saved as %USERPROFILE%. Secrets such as API tokens are not saved; enter them again after importing.";
        if !confirm(hwnd, "Export settings", "These are saved:", &rows, true, note, "Export…") {
            return Ok(());
        }
        if let Some(path) = choose_file(hwnd, true).map_err(|err| err.to_string())? {
            transfer::export(&path)?;
            with_settings(|st| st.say(Status::Ok(tr(&format!("Exported settings to {}", transfer::file_name(&path))))));
        }
        Ok::<_, String>(())
    })();
    if let Err(err) = result {
        with_settings(|st| st.say(Status::Error(tr(&format!("Could not export settings: {err}")))));
    }
}

pub(super) fn import(hwnd: HWND) {
    let result = (|| {
        let Some(path) = choose_file(hwnd, false).map_err(|err| err.to_string())? else { return Ok(()) };
        let prepared = transfer::prepare_import(&path)?;
        let backup = transfer::backup_name();
        if !confirm_import(hwnd, &path, &prepared, &backup) {
            return Ok(());
        }
        let launcher = with_settings(|st| st.launcher).ok_or("Settings window is closed.")?;
        let kind = transfer::import(&path, prepared, &backup)?;
        transfer::reload(launcher, &path, kind);
        Ok::<_, String>(())
    })();
    if let Err(err) = result {
        with_settings(|st| st.say(Status::Error(tr(&err))));
    }
}

fn confirm_import(hwnd: HWND, path: &Path, prepared: &PreparedImport, backup: &str) -> bool {
    let kind = prepared.kind();
    let file = transfer::file_name(path);
    let title = "Import settings";
    if kind.replaces_all() {
        let name = if kind == ImportKind::Folder {
            path.parent().map(transfer::file_name).unwrap_or(file)
        } else {
            path.file_stem().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
        };
        let from = match prepared.manifest.as_ref().and_then(|m| m.month_day()) {
            Some(date) => format!("From {name} (exported {date} on another PC)."),
            None => format!("From {name}."),
        };
        let secret_names: Vec<_> = prepared.extensions().filter_map(|p| hikidashi_ext::inspect_file(&p))
            .filter(|meta| meta.settings.iter().any(|s| s.kind == SettingKind::Secret))
            .map(|meta| meta.title).collect();
        let mut note = tr(&format!("A copy of the current settings is kept in {backup}."));
        if !secret_names.is_empty() {
            note.push('\n');
            note.push_str(&tr(&format!("{} need their secrets again.", secret_names.join(", "))));
        }
        return confirm(hwnd, title, &from, &[("Your current settings are replaced with the imported ones.", String::new())],
            false, &note, "Replace");
    }
    match kind {
        ImportKind::Config => confirm(hwnd, title, &format!("From {file}."), &[], false,
            &format!("Your current settings are replaced. A copy is kept in {backup}."), "Replace"),
        ImportKind::Extension => {
            let row = prepared.extensions().next().and_then(|p| hikidashi_ext::inspect_file(&p))
                .map(|meta| (format!("+1 extension: {}", meta.title), format!("(keyword {})", meta.keyword)))
                .unwrap_or_else(|| (format!("+1 extension: {file}"), String::new()));
            confirm(hwnd, title, &format!("From {file} (an extension)."), &[(row.0.as_str(), row.1)], false,
                "Your other settings stay as they are. It asks for permission the first time you use it.", "Add")
        }
        ImportKind::Dict => confirm(hwnd, title, &format!("From {file} (a dictionary)."), &[], false,
            "Your other settings stay as they are.", "Add"),
        ImportKind::Script => confirm(hwnd, title, &format!("From {file} (a script)."), &[], false,
            "Your other settings stay as they are. It asks for permission the first time you use it.", "Add"),
        _ => unreachable!(),
    }
}

fn choose_file(owner: HWND, export: bool) -> windows::core::Result<Option<PathBuf>> {
    unsafe {
        let dlg: IFileDialog = if export {
            let dlg: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
            let desktop: IShellItem = SHGetKnownFolderItem(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None)?;
            dlg.SetFolder(&desktop)?;
            dlg.SetFileName(WStr::new(&format!("Hikidashi-settings-{}.zip", transfer::today())).pcwstr())?;
            dlg.into()
        } else {
            let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dlg.into()
        };
        let (title, name, spec, opts) = if export {
            ("Export settings", "ZIP files (*.zip)", w!("*.zip"), FOS_STRICTFILETYPES | FOS_OVERWRITEPROMPT)
        } else {
            ("Import settings", "Hikidashi settings (*.zip, *.toml, *.js, *.ps1, *.py, *.bat, *.cmd, *.csv, *.tsv)",
                w!("*.zip;*.toml;*.js;*.ps1;*.py;*.bat;*.cmd;*.csv;*.tsv"), FOS_FILEMUSTEXIST)
        };
        let label = WStr::new(&tr(name));
        dlg.SetTitle(WStr::new(&tr(title)).pcwstr())?;
        dlg.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: label.pcwstr(), pszSpec: spec }])?;
        dlg.SetOptions(dlg.GetOptions()? | FOS_FORCEFILESYSTEM | opts)?;
        if export {
            dlg.SetDefaultExtension(w!("zip"))?;
        }
        match dlg.Show(Some(owner)) {
            Err(err) if err.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
            result => result?,
        }
        let name = dlg.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = PathBuf::from(OsString::from_wide(name.as_wide()));
        CoTaskMemFree(Some(name.0.cast()));
        Ok(Some(path))
    }
}

struct Confirmation<'a> {
    title: &'a str,
    intro: &'a str,
    rows: &'a [(&'a str, String)],
    bullets: bool,
    note: &'a str,
    action: &'a str,
    fonts: Cell<Option<[HFONT; 5]>>,
    controls: RefCell<Vec<HWND>>,
}

fn confirm(owner: HWND, title: &str, intro: &str, rows: &[(&str, String)], bullets: bool, note: &str, action: &str) -> bool {
    #[repr(C, align(4))]
    struct Template {
        header: DLGTEMPLATE,
        menu_class_title: [u16; 3],
    }
    let template = Template {
        header: DLGTEMPLATE {
            style: (WS_POPUP | WS_BORDER | WS_CLIPCHILDREN).0,
            dwExtendedStyle: WS_EX_DLGMODALFRAME.0,
            ..Default::default()
        },
        menu_class_title: [0; 3],
    };
    let data = Confirmation { title, intro, rows, bullets, note, action, fonts: Cell::new(None), controls: RefCell::new(vec![]) };
    let result = unsafe {
        DialogBoxIndirectParamW(GetModuleHandleW(None).ok().map(Into::into), &template.header, Some(owner),
            Some(dialog_proc), LPARAM(&data as *const _ as isize))
    };
    for hwnd in data.controls.into_inner() {
        parts::forget(hwnd);
    }
    if let Some(fonts) = data.fonts.take() {
        delete_fonts(&fonts);
    }
    result == ID_SAVE as isize
}

unsafe extern "system" fn dialog_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dialog_inner(hwnd, msg, wparam, lparam))) {
        Ok(value) => value,
        Err(_) => {
            let _ = unsafe { EndDialog(hwnd, ID_CANCEL as isize) };
            1
        }
    }
}

fn dialog_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    unsafe {
        match msg {
            WM_INITDIALOG => {
                let data = &*(lparam.0 as *const Confirmation<'_>);
                init_dialog(hwnd, data);
                1
            }
            WM_CTLCOLORDLG => brush(pal().bg).0 as isize,
            WM_CLOSE => {
                let _ = EndDialog(hwnd, ID_CANCEL as isize);
                1
            }
            WM_COMMAND if matches!(loword(wparam.0) as i32, ID_SAVE | ID_CANCEL) && hiword(wparam.0) as u32 == BN_CLICKED => {
                let _ = EndDialog(hwnd, loword(wparam.0) as isize);
                1
            }
            _ => common_proc(hwnd, msg, wparam, lparam).map_or(0, |result| result.0),
        }
    }
}

fn init_dialog(hwnd: HWND, data: &Confirmation<'_>) {
    let owner = unsafe { GetWindow(hwnd, GW_OWNER) }.unwrap_or(hwnd);
    let dpi = unsafe { GetDpiForWindow(owner) }.max(96);
    let mut maker = Maker { parent: hwnd, hinst: unsafe { GetModuleHandleW(None).unwrap_or_default() }.into(), made: vec![] };
    let mut positions = Vec::new();
    const WIDTH: i32 = 540;
    const INSET: i32 = 22;
    const BODY: i32 = WIDTH - INSET * 2;
    let mut add = |hwnd, x, y, w, h| positions.push(Pos { hwnd, x, y, w, h });
    add(maker.head(data.title), INSET, 15, BODY, 30);
    add(maker.hint(data.intro), INSET, 53, BODY, 36);
    let mut y = 84;
    for (left, right) in data.rows {
        let full = if data.bullets { format!("· {}", tr(left)) } else { tr(left) };
        let name = maker.raw_label(&full, F_BODY);
        add(name, INSET, y, if right.is_empty() { BODY } else { 226 }, 30);
        if !right.is_empty() {
            let text = tr(right);
            let detail = maker.raw(w!("STATIC"), &text, (SS_RIGHT.0 | SS_CENTERIMAGE.0 | SS_NOPREFIX.0) as u32, WINDOW_EX_STYLE(0), -1, F_HINT);
            tint(detail, |p| p.text_tertiary);
            add(detail, INSET + 230, y, BODY - 230, 30);
        }
        y += 32;
    }
    let note = maker.hint(data.note);
    let note_h = if data.note.contains('\n') { 76 } else { 49 };
    add(note, INSET, y + 4, BODY, note_h);
    y += note_h + 10;
    let cancel = maker.button(ID_CANCEL, "Cancel");
    let action = maker.button(ID_SAVE, data.action);
    add(cancel, WIDTH - INSET - 206, y, 96, 32);
    add(action, WIDTH - INSET - 100, y, 100, 32);
    let fonts = fonts_for(dpi);
    apply_fonts(&maker.made, &fonts);
    data.fonts.set(Some(fonts));
    data.controls.replace(maker.made.iter().map(|(h, _)| *h).collect());
    let mut frame = RECT { left: 0, top: 0, right: s(WIDTH, dpi), bottom: s(y + 48, dpi) };
    let mut owner_rect = RECT::default();
    unsafe {
        let _ = SetWindowTextW(hwnd, WStr::new(&tr(data.title)).pcwstr());
        let _ = AdjustWindowRectExForDpi(&mut frame, WS_POPUP | WS_BORDER, false, WS_EX_DLGMODALFRAME, dpi);
        let _ = GetWindowRect(owner, &mut owner_rect);
        let width = frame.right - frame.left;
        let height = frame.bottom - frame.top;
        let _ = SetWindowPos(hwnd, None, (owner_rect.left + owner_rect.right - width) / 2,
            (owner_rect.top + owner_rect.bottom - height) / 2, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
        place(&positions, 0, 0, dpi);
        for pos in &positions {
            let _ = ShowWindow(pos.hwnd, SW_SHOW);
        }
        dark::apply(hwnd);
        parts::hide_focus(hwnd);
        SendMessageW(hwnd, DM_SETDEFID, Some(WPARAM(ID_CANCEL as usize)), None);
    }
}
