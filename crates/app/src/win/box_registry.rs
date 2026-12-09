//! rustyfilesの`crates/rf-win/src/syncroots.rs`と`crates/rf-win/src/dock/startuser.rs`
//! (commit 0426584, MIT)を元に, Boxの同期フォルダーをレジストリから読む.

use super::util::{from_wide, WStr};
use hikidashi_core::boxdrive;
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE,
    KEY_READ, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

pub(super) fn sync_root() -> Option<String> {
    let sid = WStr::new(&current_sid()?);
    let mut key = HKEY::default();
    unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager"),
            None,
            KEY_READ,
            &mut key,
        )
        .ok()
        .ok()?;
    }
    // レジストリのキー名は最大255文字. 終端の0の分も用意する.
    let mut name = [0u16; 256];
    let ids = (0..).map_while(|index| {
        let mut len = name.len() as u32;
        unsafe {
            RegEnumKeyExW(
                key,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
            .ok()
            .ok()?;
        }
        Some(from_wide(&name[..len as usize]))
    });
    let path = boxdrive::registry_sync_root(ids, |id| read_user_root(key, id, sid.pcwstr()));
    unsafe {
        let _ = RegCloseKey(key);
    }
    path
}

fn read_user_root(key: HKEY, id: &str, sid: PCWSTR) -> Option<String> {
    let subkey = WStr::new(&format!(r"{id}\UserSyncRoots"));
    // 展開が必要な変数は, 設定やデータファイルと同じ処理であとから展開する.
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    let mut bytes = 0;
    unsafe {
        RegGetValueW(key, subkey.pcwstr(), sid, flags, None, None, Some(&mut bytes))
            .ok()
            .ok()?;
    }
    // レジストリの値に終端の0がなくても, RegGetValueWが付けられるようにする.
    let mut value = vec![0u16; (bytes as usize).div_ceil(2) + 1];
    bytes = (value.len() * 2) as u32;
    unsafe {
        RegGetValueW(
            key,
            subkey.pcwstr(),
            sid,
            flags,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
        .ok()
        .ok()?;
    }
    Some(from_wide(&value))
}

fn current_sid() -> Option<String> {
    let mut token = HANDLE::default();
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
    }
    let sid = sid_of_token(token);
    unsafe {
        let _ = CloseHandle(token);
    }
    sid
}

fn sid_of_token(token: HANDLE) -> Option<String> {
    let mut bytes = 0;
    unsafe {
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut bytes);
    }
    if (bytes as usize) < std::mem::size_of::<TOKEN_USER>() {
        return None;
    }
    // TOKEN_USERはポインターを含むので, バッファーもポインターの境界にそろえる.
    let mut buf = vec![0usize; (bytes as usize).div_ceil(std::mem::size_of::<usize>())];
    unsafe {
        GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr().cast()), bytes, &mut bytes).ok()?;
        let user = &*buf.as_ptr().cast::<TOKEN_USER>();
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text).ok()?;
        let sid = text.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        sid
    }
}
