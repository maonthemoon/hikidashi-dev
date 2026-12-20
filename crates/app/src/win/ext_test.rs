//! 窓を作らずに拡張を試し, 呼び出し元へ結果を返す.

use super::{ext_services::WindowsServices, net, secrets, storage, util};
use hikidashi_core::{config::Config, ext_test, learn::Learn, scripts::ListCache};
use hikidashi_ext::{test_extension, ExtItem, TestOptions, TestReport};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{GetFileType, FILE_TYPE_DISK, FILE_TYPE_PIPE};
use windows::Win32::System::Console::{
    AttachConsole, GetConsoleMode, GetStdHandle, WriteConsoleW, ATTACH_PARENT_PROCESS,
    CONSOLE_MODE, STD_OUTPUT_HANDLE,
};

pub(super) fn run() -> Option<i32> {
    let args = match ext_test::parse(std::env::args_os().skip(1)) {
        Ok(args) => args?,
        Err(code) => {
            output(ext_test::USAGE);
            return Some(code);
        }
    };
    let mut opts = TestOptions {
        inputs: args.inputs, online: args.online, filter_items: Some(&filter_items),
        local_today: Some(hikidashi_core::calendar::local_now(util::now_secs(), util::tz_offset_secs()).div_euclid(86_400)),
        utc_offset: Some(util::tz_offset_secs()),
        services: Some(Arc::new(WindowsServices::command_line())),
        ..TestOptions::default()
    };
    if opts.online {
        let name = args.file.file_stem().unwrap_or_default().to_string_lossy();
        let config = std::fs::read_to_string(storage::config_path()).ok()
            .and_then(|text| Config::parse(text.trim_start_matches('\u{feff}')).ok());
        opts.settings = config.and_then(|mut config| config.ext.remove(name.as_ref())).unwrap_or_default();
        opts.secrets = secrets::load().remove(name.as_ref()).unwrap_or_default();
        opts.http = Some(Arc::new(net::Transport));
    }
    let report = test_extension(&args.file, &opts);
    let text = if args.json { report.to_json().to_string() } else { report.to_string() };
    output(&text);
    let file = args.file.file_name().map(|name| name.to_string_lossy());
    storage::log(&format!("ext-test: {} {}", file.as_deref().unwrap_or("(no filename)"),
        if report.ok { "ok" } else { "failed" }));
    Some(i32::from(!report.ok))
}

pub(super) fn test_offline(path: &Path) -> TestReport {
    test_extension(path, &TestOptions {
        filter_items: Some(&filter_items),
        local_today: Some(hikidashi_core::calendar::local_now(util::now_secs(), util::tz_offset_secs()).div_euclid(86_400)),
        utc_offset: Some(util::tz_offset_secs()),
        services: Some(Arc::new(WindowsServices::command_line())),
        ..TestOptions::default()
    })
}

fn filter_items(query: &str, rows: &[ExtItem]) -> Vec<usize> {
    let entries = rows.iter().map(hikidashi_ext::presentation::list_entry).collect();
    ListCache::new(entries, "ext-test").rows_with_indices(query, Default::default(),
        &Learn::default().for_query(query, 0), |_| true).into_iter().map(|(index, _)| index).collect()
}

enum Output {
    Redirected,
    Console(HANDLE),
}

fn stdout() -> Option<Output> {
    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE).ok().filter(|h| !h.is_invalid())?;
        if matches!(GetFileType(handle), FILE_TYPE_DISK | FILE_TYPE_PIPE) {
            Some(Output::Redirected)
        } else {
            GetConsoleMode(handle, &mut CONSOLE_MODE::default()).ok()?;
            Some(Output::Console(handle))
        }
    }
}

fn output(text: &str) {
    let destination = stdout().or_else(|| {
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS).ok()? };
        stdout()
    });
    match destination {
        Some(Output::Redirected) => {
            let mut out = std::io::stdout().lock();
            let _ = writeln!(out, "{text}");
            let _ = out.flush();
        }
        Some(Output::Console(handle)) => {
            let text: Vec<u16> = text.replace('\n', "\r\n").encode_utf16().chain([13, 10]).collect();
            let mut remaining = text.as_slice();
            while !remaining.is_empty() {
                let mut end = remaining.len().min(8192);
                if end < remaining.len() && (0xd800..=0xdbff).contains(&remaining[end - 1]) {
                    end -= 1;
                }
                let mut written = 0;
                if unsafe { WriteConsoleW(handle, &remaining[..end], Some(&mut written), None) }.is_err() || written == 0 {
                    break;
                }
                remaining = &remaining[written as usize..];
            }
        }
        None => {}
    }
}
