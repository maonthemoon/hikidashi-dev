//! ファイルの操作メニュー(→)の, Windowsのシェルに頼る2つ: プログラムから開く, Outlookの新しいメールに添付(共有はK68で消した).

use super::file_open;
use hikidashi_core::file_open::Failure;
use super::util::{from_wide, wide, WStr};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx, IDataObject};
use windows::Win32::System::Registry::{RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_ROUTINE_FLAGS, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6432KEY};
use windows::Win32::UI::Shell::{
    AssocQueryStringW, IAssocHandler, IShellItem, SHAssocEnumHandlers, SHCreateItemFromParsingName, SHOpenWithDialog, ASSOCF_NONE, ASSOCSTR_FRIENDLYAPPNAME,
    ASSOC_FILTER_RECOMMENDED, BHID_DataObject, OAIF_EXEC, OPENASINFO,
};

/// 「プログラムから開く」の1件
struct Handler {
    choice: AppChoice,
    handler: IAssocHandler,
}

#[derive(Clone, PartialEq, Eq)]
pub struct AppChoice {
    pub name: String,
    key: String,
}

pub fn open_with_choices(path: &str) -> Result<Vec<AppChoice>, String> {
    Ok(open_with_handlers(path)?.into_iter().map(|handler| handler.choice).collect())
}

/// COMが返した文字列を取り出して解放する
unsafe fn take_pwstr(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let s = unsafe { p.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
    s
}

/// 拡張子(`.pdf`など)に関連付いたおすすめのアプリ. 既定のアプリを先頭にする
fn open_with_handlers(path: &str) -> Result<Vec<Handler>, String> {
    let ext = std::path::Path::new(path).extension().map(|e| format!(".{}", e.to_string_lossy())).ok_or("This file has no extension")?;
    let e = WStr::new(&ext);
    let mut out: Vec<Handler> = Vec::new();
    unsafe {
        let en = SHAssocEnumHandlers(e.pcwstr(), ASSOC_FILTER_RECOMMENDED).map_err(|er| format!("Could not list apps for {ext}: {er}"))?;
        loop {
            let mut buf: [Option<IAssocHandler>; 1] = [None];
            let mut got = 0u32;
            if en.Next(&mut buf, Some(&mut got)).is_err() || got == 0 {
                break;
            }
            let Some(h) = buf[0].take() else { break };
            let name = take_pwstr(h.GetUIName().unwrap_or(PWSTR::null()));
            if name.is_empty() {
                continue;
            }
            // おすすめだけ並べる(IsRecommendedはS_OKのとき0)
            if h.IsRecommended().0 != 0 {
                continue;
            }
            let key = take_pwstr(h.GetName().unwrap_or(PWSTR::null()));
            out.push(Handler { choice: AppChoice { name, key }, handler: h });
        }
    }
    // 既定のアプリ(名前で比べる)を先頭へ
    if let Some(def) = default_app_name(&ext) {
        if let Some(i) = out.iter().position(|h| h.choice.name.eq_ignore_ascii_case(&def)) {
            let h = out.remove(i);
            out.insert(0, h);
        }
    }
    Ok(out)
}

fn default_app_name(ext: &str) -> Option<String> {
    let e = WStr::new(ext);
    let mut buf = [0u16; 260];
    let mut n = buf.len() as u32;
    let r = unsafe { AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_FRIENDLYAPPNAME, e.pcwstr(), PCWSTR::null(), Some(PWSTR(buf.as_mut_ptr())), &mut n) };
    if r.is_ok() {
        Some(from_wide(&buf))
    } else {
        None
    }
}

/// 選んだアプリでファイルを開く. `Invoke`にはファイルの`IDataObject`を渡す
pub fn invoke_handler(choice: &AppChoice, path: &str) -> Result<(), String> {
    // COMオブジェクトを別のSTAに持ち出さず, 選んだ項目をこのワーカーで引き直す.
    let handler = open_with_handlers(path)?.into_iter()
        .find(|handler| handler.choice == *choice)
        .ok_or_else(|| format!("{} was not found", choice.name))?;
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(WStr::new(path).pcwstr(), None::<&IBindCtx>).map_err(|e| format!("Could not open {path}: {e}"))?;
        let data: IDataObject = item.BindToHandler(None::<&IBindCtx>, &BHID_DataObject).map_err(|e| format!("Could not read {path}: {e}"))?;
        handler.handler.Invoke(&data).map_err(|e| format!("Could not open with the app: {e}"))
    }
}

/// Windowsの「別のアプリを選ぶ」画面で開く
pub fn choose_another_app(path: &str) -> Result<(), String> {
    let p = wide(path);
    let info = OPENASINFO { pcszFile: PCWSTR(p.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_EXEC };
    unsafe { SHOpenWithDialog(None, &info) }.map_err(|e| format!("Could not show the app list: {e}"))
}

/// `App Paths\OUTLOOK.EXE`の既定値(HKLMとHKCU, 32ビット側も)からOutlookのexeを探す
pub fn outlook_exe() -> Option<String> {
    let key = WStr::new(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\OUTLOOK.EXE");
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        for wow in [0, RRF_SUBKEY_WOW6432KEY.0] {
            if let Some(s) = reg_default(root, &key, wow) {
                let p = s.trim().trim_matches('"').to_string();
                if !p.is_empty() && std::path::Path::new(&p).is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn reg_default(root: HKEY, key: &WStr, wow: u32) -> Option<String> {
    let flags = REG_ROUTINE_FLAGS(RRF_RT_REG_SZ.0 | RRF_RT_REG_EXPAND_SZ.0 | wow);
    let mut buf = [0u16; 520];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(root, key.pcwstr(), PCWSTR::null(), flags, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size)) };
    if r.is_ok() {
        Some(from_wide(&buf))
    } else {
        None
    }
}

/// Outlookの新しいメールにファイルを付けて開く(`outlook.exe /a "<パス>"`)
pub fn attach_to_new_mail(path: &str) -> Result<(), Failure> {
    let exe = outlook_exe().ok_or_else(|| "Outlook was not found".to_string())?;
    super::storage::log(&format!("attach to new mail: {exe} {path}"));
    file_open::execute(&exe, "open", &format!("/a \"{path}\""), file_open::parent(path), false)
}
