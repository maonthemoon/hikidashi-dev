//! アイコン(K2): アプリ・ファイル・フォルダーはWindowsのアイコン(Explorerと同じ), ほかはWindowsのアイコン用の文字.
//! ふつうのファイルとフォルダーは拡張子だけで引く(ファイルを開かないので, Boxや共有フォルダーでも待たされない).

use super::util::WStr;
use std::collections::HashMap;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    AlphaBlend, CreateCompatibleDC, DeleteDC, DeleteObject, GetObjectW, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAP, BLENDFUNCTION, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SHGetFileInfoW, SHGetImageList, SHFILEINFOW, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES, SHIL_EXTRALARGE,
    SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL, HICON};

/// 種類ごとの決まったアイコン(Segoe Fluent Icons / Segoe MDL2 Assets の文字)
pub mod glyph {
    pub const BOOKMARK: char = '\u{E734}';
    pub const WINDOW: char = '\u{E8A7}';
    pub const KILL: char = '\u{E711}';
    pub const SETTING: char = '\u{E713}';
    pub const POWER: char = '\u{E7E8}';
    pub const CALC: char = '\u{E8EF}';
    pub const CHAT: char = '\u{E8BD}';
    pub const GLOBE: char = '\u{E774}';
    pub const COMMAND: char = '\u{E756}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const FILE: char = '\u{E8A5}';
    pub const COPY: char = '\u{E8C8}';
    pub const OPEN: char = '\u{E8DA}';
    pub const CODE: char = '\u{E943}';
    pub const ADMIN: char = '\u{E7EF}';
    pub const CLOSE: char = '\u{E8BB}';
    pub const SWITCH: char = '\u{E8AB}';
    pub const LINK: char = '\u{E71B}';
}

/// フォルダーのアイコンを引くときの名前
pub const FOLDER_KEY: &str = ":folder";

#[derive(Clone, Copy)]
enum Img {
    Bitmap(isize),
    Icon(isize),
}

pub struct Icons {
    cache: HashMap<String, Option<Img>>,
    size: i32,
}

impl Icons {
    pub fn new(size: i32) -> Icons {
        Icons { cache: HashMap::new(), size }
    }

    /// 画面の拡大率が変わったら作り直す
    pub fn set_size(&mut self, size: i32) {
        if size != self.size {
            self.clear();
            self.size = size;
        }
    }

    pub fn clear(&mut self) {
        for (_, v) in self.cache.drain() {
            unsafe {
                match v {
                    Some(Img::Bitmap(h)) => {
                        let _ = DeleteObject(HGDIOBJ(h as *mut _));
                    }
                    Some(Img::Icon(h)) => {
                        let _ = DestroyIcon(HICON(h as *mut _));
                    }
                    None => {}
                }
            }
        }
    }

    /// 覚えるときの名前. アプリやショートカットはパスごと, ふつうのファイルは拡張子ごと
    fn key(path: &str) -> String {
        if path == FOLDER_KEY {
            return path.into();
        }
        let l = path.to_lowercase();
        let name = l.rsplit(['\\', '/']).next().unwrap_or(&l);
        let ext = name.rsplit_once('.').map(|x| x.1).unwrap_or("");
        let per_path = l.starts_with("shell:") || ["exe", "lnk", "url", "ico", "appref-ms", "msc", "cpl"].contains(&ext);
        if per_path { l } else { format!("*.{ext}") }
    }

    /// 拡張子(またはフォルダー)のアイコンをシステムのイメージリストから引く
    fn load_by_type(&self, key: &str) -> Option<Img> {
        unsafe {
            let (name, attr) = if key == FOLDER_KEY { ("folder".to_string(), FILE_ATTRIBUTE_DIRECTORY) } else { (format!("x{}", &key[1..]), FILE_ATTRIBUTE_NORMAL) };
            let w = WStr::new(&name);
            let mut info = SHFILEINFOW::default();
            let r = SHGetFileInfoW(w.pcwstr(), attr, Some(&mut info), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES);
            if r == 0 {
                return None;
            }
            let list: IImageList = SHGetImageList(SHIL_EXTRALARGE as i32).ok()?;
            let icon = list.GetIcon(info.iIcon, ILD_TRANSPARENT.0).ok()?;
            Some(Img::Icon(icon.0 as isize))
        }
    }

    /// アプリなどのアイコン(パスのものを読む)
    fn load_by_path(&self, path: &str) -> Option<Img> {
        unsafe {
            let p = WStr::new(path);
            let f: IShellItemImageFactory = SHCreateItemFromParsingName(p.pcwstr(), None).ok()?;
            let bmp = f.GetImage(SIZE { cx: self.size, cy: self.size }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok()?;
            Some(Img::Bitmap(bmp.0 as isize))
        }
    }

    /// アイコンを描く. 描けなければfalse(呼ぶ側が文字のアイコンを描く)
    pub fn draw(&mut self, hdc: HDC, path: &str, x: i32, y: i32) -> bool {
        let key = Self::key(path);
        let img = match self.cache.get(&key) {
            Some(v) => *v,
            None => {
                let v = if key.starts_with('*') || key == FOLDER_KEY { self.load_by_type(&key) } else { self.load_by_path(path) };
                self.cache.insert(key, v);
                v
            }
        };
        let Some(img) = img else { return false };
        unsafe {
            match img {
                Img::Icon(h) => {
                    let _ = DrawIconEx(hdc, x, y, HICON(h as *mut _), self.size, self.size, 0, None, DI_NORMAL);
                }
                Img::Bitmap(h) => {
                    let bmp = HBITMAP(h as *mut _);
                    let mut info = BITMAP::default();
                    GetObjectW(bmp.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut info as *mut _ as *mut _));
                    let mem = CreateCompatibleDC(Some(hdc));
                    let old = SelectObject(mem, bmp.into());
                    let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                    let _ = AlphaBlend(hdc, x, y, self.size, self.size, mem, 0, 0, info.bmWidth, info.bmHeight.abs(), bf);
                    SelectObject(mem, old);
                    let _ = DeleteDC(mem);
                }
            }
        }
        true
    }
}

impl Drop for Icons {
    fn drop(&mut self) {
        self.clear();
    }
}
