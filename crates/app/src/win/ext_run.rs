//! 拡張が宣言した実行ファイルを, 標準入出力とジョブを付けて起動する.

use super::{scripts, storage, util::{from_wide, wide, WStr}};
use hikidashi_core::scripts::decode;
use hikidashi_ext::{blocked_program, is_absolute_program_path, windows_command_line, RunCommand, RunError, RunResult};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    SetHandleInformation, ERROR_BROKEN_PIPE, HANDLE, HANDLE_FLAGS, HANDLE_FLAG_INHERIT,
};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::Storage::FileSystem::{ReadFile, SearchPathW};
use windows::Win32::System::JobObjects::{
    CreateJobObjectW, SetInformationJobObject, TerminateJobObject,
    JobObjectExtendedLimitInformation, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::Pipes::{CreatePipe, PeekNamedPipe};
use windows::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess, InitializeProcThreadAttributeList,
    UpdateProcThreadAttribute, CREATE_NO_WINDOW, EXTENDED_STARTUPINFO_PRESENT, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST, WaitForSingleObject,
    STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

const MAX_OUTPUT: usize = 1024 * 1024;
const POLL: Duration = Duration::from_millis(10);

pub(super) fn run(
    command: &RunCommand, deadline: Option<Instant>, cancel: &AtomicBool,
) -> Result<RunResult, RunError> {
    let start = Instant::now();
    let outcome = execute(command, deadline, cancel);
    log_result(command, &outcome, start.elapsed());
    outcome
}

pub(super) fn log_result(command: &RunCommand, outcome: &Result<RunResult, RunError>, elapsed: Duration) {
    let status = match outcome {
        Ok(result) => format!("exit {}", result.code),
        Err(RunError::Cancelled) => "cancelled".into(),
        Err(RunError::TimedOut) => "failed: timed out".into(),
        Err(RunError::Failed(reason)) => format!("failed: {reason}"),
    };
    storage::log(&format!("ext: run {}.{} {status} {}ms", command.extension, command.name, elapsed.as_millis()));
}

fn execute(command: &RunCommand, deadline: Option<Instant>, cancel: &AtomicBool) -> Result<RunResult, RunError> {
    let check = || {
        if cancel.load(Ordering::Acquire) {
            Err(RunError::Cancelled)
        } else if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            Err(RunError::TimedOut)
        } else {
            Ok(())
        }
    };
    check()?;
    let program = program_path(&command.program)?;
    let application = WStr::new(&program);
    let mut line = wide(&windows_command_line(&program, &command.args));
    let home = storage::env("USERPROFILE");
    if home.is_empty() {
        return Err(RunError::Failed("USERPROFILE is not set".into()));
    }
    let cwd = WStr::new(&home);
    let job = new_job()?;
    let stdin: OwnedHandle = std::fs::File::open("NUL")
        .map_err(|err| RunError::Failed(format!("open empty input: {err}")))?.into();
    unsafe { SetHandleInformation(handle(&stdin), HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }
        .map_err(|err| failed("set input handle flags", err))?;
    let (stdout, out_writer) = output_pipe()?;
    let (stderr, err_writer) = output_pipe()?;

    let handles = [handle(&stdin), handle(&out_writer), handle(&err_writer)];
    let jobs = [handle(&job)];
    let attrs = Attributes::new(&handles, &jobs)?;
    let mut info = STARTUPINFOEXW::default();
    info.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    info.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    info.StartupInfo.hStdInput = handles[0];
    info.StartupInfo.hStdOutput = handles[1];
    info.StartupInfo.hStdError = handles[2];
    info.lpAttributeList = attrs.list;
    let mut process = PROCESS_INFORMATION::default();
    check()?;
    unsafe {
        CreateProcessW(application.pcwstr(), Some(PWSTR(line.as_mut_ptr())), None, None, true,
            CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT, None, cwd.pcwstr(), (&raw const info).cast(), &mut process)
    }.map_err(|err| failed("create process", err))?;
    let process_handle = unsafe { OwnedHandle::from_raw_handle(process.hProcess.0) };
    drop(unsafe { OwnedHandle::from_raw_handle(process.hThread.0) });
    drop((stdin, out_writer, err_writer, attrs));

    // 同じループで両方のパイプを読み, 片方に大量の出力が来ても打ち切りを確認する.
    let mut out = Vec::new();
    let mut err = Vec::new();
    loop {
        if let Err(reason) = check() {
            unsafe { let _ = TerminateJobObject(handle(&job), 1); }
            return Err(reason);
        }
        let finished = unsafe { WaitForSingleObject(handle(&process_handle), 0) } == windows::Win32::Foundation::WAIT_OBJECT_0;
        let got_out = drain(&stdout, &mut out)?;
        let got_err = drain(&stderr, &mut err)?;
        if !got_out && !got_err {
            if finished {
                break;
            }
            let delay = deadline.map_or(POLL, |end| POLL.min(end.saturating_duration_since(Instant::now())));
            std::thread::sleep(delay);
        }
    }
    let mut code = 0;
    unsafe { GetExitCodeProcess(handle(&process_handle), &mut code) }
        .map_err(|err| failed("read exit code", err))?;
    let result = RunResult { code: code as i32, stdout: decode(&out, scripts::console_cp), stderr: decode(&err, scripts::console_cp) };
    check()?;
    let limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    unsafe { SetInformationJobObject(handle(&job), JobObjectExtendedLimitInformation,
        (&raw const limits).cast(), size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32) }
        .map_err(|err| failed("release child processes", err))?;
    Ok(result)
}

fn program_path(declared: &str) -> Result<String, RunError> {
    if declared.contains('\0') {
        return Err(RunError::Failed("invalid program path".into()));
    }
    let program = storage::expand(declared);
    if program.trim().is_empty() || program.contains(['\0', '"']) {
        return Err(RunError::Failed("invalid program path".into()));
    }
    if blocked_program(&program).is_some() {
        return Err(RunError::Failed("program can run any command. Use a script in the scripts folder instead.".into()));
    }
    if is_absolute_program_path(&program) {
        return Ok(program);
    }
    if program.contains(['\\', '/', ':']) {
        return Err(RunError::Failed("program must be a file name or an absolute path".into()));
    }
    let filename = WStr::new(&program);
    let mut buffer = vec![0; 32768];
    let len = unsafe { SearchPathW(PCWSTR::null(), filename.pcwstr(), w!(".exe"), Some(&mut buffer), None) };
    if len == 0 || len as usize >= buffer.len() {
        return Err(RunError::Failed("program not found".into()));
    }
    Ok(from_wide(&buffer[..len as usize]))
}

fn handle(owned: &OwnedHandle) -> HANDLE {
    HANDLE(owned.as_raw_handle())
}

fn failed(step: &str, error: windows::core::Error) -> RunError {
    RunError::Failed(format!("{step}: {error}"))
}

fn output_pipe() -> Result<(OwnedHandle, OwnedHandle), RunError> {
    let mut read = HANDLE::default();
    let mut write = HANDLE::default();
    let security = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        bInheritHandle: true.into(),
        ..Default::default()
    };
    unsafe {
        CreatePipe(&mut read, &mut write, Some(&security), 0).map_err(|err| failed("create pipe", err))?;
        let read = OwnedHandle::from_raw_handle(read.0);
        let write = OwnedHandle::from_raw_handle(write.0);
        SetHandleInformation(handle(&read), HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0))
            .map_err(|err| failed("set output pipe handle flags", err))?;
        Ok((read, write))
    }
}

fn new_job() -> Result<OwnedHandle, RunError> {
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null()).map_err(|err| failed("create job", err))?;
        let job = OwnedHandle::from_raw_handle(job.0);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(handle(&job), JobObjectExtendedLimitInformation,
            (&raw const limits).cast(), size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32)
            .map_err(|err| failed("set job limits", err))?;
        Ok(job)
    }
}

fn drain(pipe: &OwnedHandle, output: &mut Vec<u8>) -> Result<bool, RunError> {
    let mut available = 0;
    let pipe = handle(pipe);
    if let Err(err) = unsafe { PeekNamedPipe(pipe, None, 0, None, Some(&mut available), None) } {
        if err.code() == ERROR_BROKEN_PIPE.to_hresult() {
            return Ok(false);
        }
        return Err(failed("query output pipe", err));
    }
    if available == 0 {
        return Ok(false);
    }
    let mut bytes = [0u8; 16384];
    let need = (available as usize).min(bytes.len());
    let mut read = 0;
    unsafe { ReadFile(pipe, Some(&mut bytes[..need]), Some(&mut read), None) }
        .map_err(|err| failed("read output pipe", err))?;
    output.extend_from_slice(&bytes[..(read as usize).min(MAX_OUTPUT - output.len())]);
    Ok(read > 0)
}

struct Attributes<'a> {
    list: LPPROC_THREAD_ATTRIBUTE_LIST,
    _buffer: Vec<usize>,
    _handles: &'a [HANDLE],
    _jobs: &'a [HANDLE],
}

impl<'a> Attributes<'a> {
    fn new(handles: &'a [HANDLE], jobs: &'a [HANDLE]) -> Result<Self, RunError> {
        let mut bytes = 0;
        // 最初の呼び出しは必要なバイト数を返す.
        let _ = unsafe { InitializeProcThreadAttributeList(None, 2, None, &mut bytes) };
        let mut buffer = vec![0usize; bytes.div_ceil(size_of::<usize>())];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(buffer.as_mut_ptr().cast());
        unsafe { InitializeProcThreadAttributeList(Some(list), 2, None, &mut bytes) }
            .map_err(|err| failed("initialize process attributes", err))?;
        let attrs = Self { list, _buffer: buffer, _handles: handles, _jobs: jobs };
        // 属性の更新後も, CreateProcessWが返るまで配列を参照できるようにする.
        for (attribute, handles) in [(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, handles), (PROC_THREAD_ATTRIBUTE_JOB_LIST, jobs)] {
            unsafe { UpdateProcThreadAttribute(list, 0, attribute as usize,
                Some(handles.as_ptr().cast()), size_of_val(handles), None, None) }
                .map_err(|err| failed("set process attributes", err))?;
        }
        Ok(attrs)
    }
}

impl Drop for Attributes<'_> {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.list); }
    }
}
