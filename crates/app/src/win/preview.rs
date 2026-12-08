//! 試し版の初回起動で, 通常版のデータを写す.

use super::{storage, util::WStr, APP_NAME};
use hikidashi_core::{preview, PREVIEW_APP_NAME, REGULAR_APP_NAME};
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::os::windows::{ffi::OsStrExt, fs::MetadataExt};
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::{
    MoveFileExW, FILE_ATTRIBUTE_REPARSE_POINT, MOVE_FILE_FLAGS,
};
use windows::Win32::System::Threading::{
    CreateMutexW, ReleaseMutex, WaitForSingleObject, INFINITE,
};

pub(super) fn copy_on_first_run() {
    if APP_NAME != PREVIEW_APP_NAME {
        return;
    }
    let base = storage::env("APPDATA");
    if base.is_empty() {
        return;
    }
    let base = Path::new(&base);
    let from = base.join(REGULAR_APP_NAME);
    let to = base.join(APP_NAME);
    // 試し版のフォルダーが通常版へのリンクなら, ログも書かない.
    if fs::symlink_metadata(&to)
        .is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0)
    {
        return;
    }

    // 拡張のテストも通常起動も, 先に始まったコピーが終わってから設定を読む.
    let lock_name = WStr::new(&format!(r"Local\{APP_NAME}PreviewCopy"));
    let lock = match unsafe { CreateMutexW(None, false, lock_name.pcwstr()) } {
        Ok(lock) => lock,
        Err(error) => {
            log_error(preview::CONFIG, error);
            return;
        }
    };
    match unsafe { WaitForSingleObject(lock, INFINITE) } {
        WAIT_OBJECT_0 | WAIT_ABANDONED => {
            if let Err(error) = copy_items(&from, &to) {
                log_error(preview::CONFIG, error);
            }
            let _ = unsafe { ReleaseMutex(lock) };
        }
        _ => log_error(preview::CONFIG, io::Error::last_os_error()),
    }
    let _ = unsafe { CloseHandle(lock) };
}

fn copy_items(from: &Path, to: &Path) -> io::Result<()> {
    if fs::symlink_metadata(to.join(preview::CONFIG)).is_ok() {
        return Ok(());
    }
    match fs::symlink_metadata(from.join(preview::CONFIG)) {
        Ok(metadata) if metadata.is_dir() => return Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        _ => {}
    }
    let destination = names(to)?;
    let source = names(from)?;
    let items = preview::items_to_copy(&source, &destination);
    if items.is_empty() {
        return Ok(());
    }
    fs::create_dir_all(to)?;
    let mut copied = Vec::new();
    for name in items {
        let from = from.join(name);
        let to = to.join(name);
        let result = if preview::DIRECTORIES.contains(&name) {
            copy_directory(&from, &to, name)
        } else {
            copy_file(&from, &to)
        };
        match result {
            Ok(true) => copied.push(name),
            Ok(false) => {}
            Err(error) => log_error(name, error),
        }
    }
    if !copied.is_empty() {
        let from = from.to_string_lossy();
        let from = if let Some(unc) = from.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{unc}")
        } else {
            from.strip_prefix(r"\\?\").unwrap_or(&from).to_owned()
        };
        storage::log(&format!("preview: copied {} from {from}", copied.join(", ")));
    }
    Ok(())
}

fn names(dir: &Path) -> io::Result<Vec<String>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut names = Vec::new();
    for entry in entries {
        if let Ok(name) = entry?.file_name().into_string() {
            names.push(name);
        }
    }
    Ok(names)
}

fn copy_directory(from: &Path, to: &Path, name: &str) -> io::Result<bool> {
    check_directory(from)?;
    let entries = fs::read_dir(from)?;
    let mut copied = match fs::create_dir(to) {
        Ok(()) => true,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            check_directory(to)?;
            false
        }
        Err(error) => return Err(error),
    };
    for entry in entries {
        let result = entry.and_then(|entry| {
            let from = entry.path();
            let to = to.join(entry.file_name());
            let result = if entry.file_type()?.is_dir() {
                copy_directory(&from, &to, name)
            } else {
                copy_file(&from, &to)
            };
            result.map_err(|error| {
                io::Error::new(error.kind(), format!("{}: {error}", from.display()))
            })
        });
        match result {
            Ok(changed) => copied |= changed,
            Err(error) => log_error(name, error),
        }
    }
    Ok(copied)
}

fn check_directory(dir: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(dir)?;
    if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("{} is not a regular directory", dir.display()),
        ));
    }
    Ok(())
}

fn copy_file(from: &Path, to: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(to) {
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    if !fs::symlink_metadata(from)?.is_file() {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "source is not a regular file",
        ));
    }
    let mut source = File::open(from)?;
    // コピー中のファイルが設定として読まれないよう, 同じフォルダーの一時ファイルに書く.
    let dir = to.parent().unwrap().canonicalize()?;
    let to = dir.join(to.file_name().unwrap());
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = dir.join(format!(".hikidashi-preview-{}-{stamp}.tmp", std::process::id()));
    let mut output = File::create_new(&temp)?;
    let written = io::copy(&mut source, &mut output);
    drop(output);
    let result = written.and_then(|_| {
        let wide = |path: &Path| path.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
        let source = wide(&temp);
        let target = wide(&to);
        // 置き換えを許さない. コピー中に同名のファイルができてもそのまま残す.
        let result = unsafe {
            MoveFileExW(PCWSTR(source.as_ptr()), PCWSTR(target.as_ptr()), MOVE_FILE_FLAGS(0))
        };
        match result {
            Ok(()) => Ok(true),
            Err(error)
                if error.code() == ERROR_ALREADY_EXISTS.to_hresult()
                    || error.code() == ERROR_FILE_EXISTS.to_hresult() =>
            {
                Ok(false)
            }
            Err(error) => Err(io::Error::other(error)),
        }
    });
    if !matches!(result, Ok(true)) {
        let _ = fs::remove_file(temp);
    }
    result
}

fn log_error(name: &str, error: impl std::fmt::Display) {
    storage::log(&format!("preview: could not copy {name}: {error}"));
}
