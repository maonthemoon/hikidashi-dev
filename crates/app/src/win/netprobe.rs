//! rustyfilesの`crates/rf-win/src/netprobe.rs`(commit 0426584, MIT)を元にしたSMBの接続確認.

use super::{indexer, storage, util::{from_wide, WStr}};
use hikidashi_core::file_open::Failure;
use hikidashi_core::netpath::{self, ListingCheck, Prefix, Reachability};
use std::collections::HashMap;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::{mpsc, Arc, LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA};
use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, QueryDosDeviceW};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW};

const DEADLINE: Duration = Duration::from_secs(2);
const RETRY_UNKNOWN: Duration = Duration::from_secs(5);
const PORTS: [u16; 2] = [445, 139];
pub(super) const WM_APP_NETPROBE: u32 = 0x8000 + 53;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Listing {
    hwnd: isize,
    input: Arc<str>,
}

static READY: Mutex<Vec<Listing>> = Mutex::new(Vec::new());

impl Listing {
    pub(super) fn new(hwnd: isize, input: String) -> Self {
        Self { hwnd, input: input.into() }
    }

    /// 画面のスレッドからファイルを調べる入口. Noneなら, 一覧ではパスがあるものとして扱う.
    pub(super) fn check_for_listing<T>(&self, path: &str, check: impl FnOnce(&Path) -> T) -> Option<T> {
        let can_check = match netpath::listing_check(path) {
            ListingCheck::Windows => true,
            ListingCheck::Smb(server) => server_is_reachable(server, self),
            ListingCheck::Drive(letter) => drive_can_check(letter, self),
        };
        can_check.then(|| check(Path::new(path)))
    }

    fn notify(self) {
        let hwnd = self.hwnd;
        let mut ready = READY.lock().unwrap();
        if !ready.contains(&self) {
            ready.push(self);
            indexer::post_to(hwnd, WM_APP_NETPROBE);
        }
    }

    pub(super) fn take_ready(&self) -> bool {
        let mut ready = READY.lock().unwrap();
        let matches = ready.contains(self);
        ready.retain(|listing| listing.hwnd != self.hwnd);
        matches
    }
}

enum DriveState {
    LookingUp,
    Local,
    OtherNetwork,
    Smb(String),
    RetryAt(Instant),
}

struct Drive {
    device: String,
    state: DriveState,
    listing: Option<Listing>,
}

static DRIVES: LazyLock<Mutex<HashMap<char, Drive>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn drive_can_check(letter: char, listing: &Listing) -> bool {
    let device = match drive_device(letter) {
        Ok(device) => device.to_ascii_lowercase(),
        // 割り当てのない文字では, 今までどおりファイル側のエラーを使う.
        Err(error) => return error == ERROR_FILE_NOT_FOUND,
    };
    if [r"\device\harddiskvolume", r"\device\cdrom", r"\device\floppy"].iter().any(|prefix| device.starts_with(prefix)) {
        return true;
    }

    let mut drives = DRIVES.lock().unwrap();
    if let Some(drive) = drives.get_mut(&letter).filter(|d| d.device == device) {
        match &drive.state {
            DriveState::Local | DriveState::OtherNetwork => return true,
            DriveState::Smb(server) => {
                let server = server.clone();
                drop(drives);
                return server_is_reachable(&server, listing);
            }
            DriveState::LookingUp => {
                drive.listing = Some(listing.clone());
                return false;
            }
            DriveState::RetryAt(at) if Instant::now() >= *at => {}
            _ => return false,
        }
    }
    drives.insert(letter, Drive {
        device: device.clone(),
        state: DriveState::LookingUp,
        listing: Some(listing.clone()),
    });
    drop(drives);
    if thread::Builder::new().spawn(move || {
        let state = look_up_drive(letter, &device);
        let mut drives = DRIVES.lock().unwrap();
        let Some(drive) = drives.get_mut(&letter).filter(|d| d.device == device) else { return };
        let Some(listing) = drive.listing.take() else { return };
        let ready = match &state {
            DriveState::Smb(server) => server_is_reachable(server, &listing),
            DriveState::Local | DriveState::OtherNetwork => true,
            _ => false,
        };
        drive.state = state;
        drop(drives);
        if ready {
            listing.notify();
        }
    }).is_err() {
        DRIVES.lock().unwrap().remove(&letter);
    }
    false
}

// ドライブ文字のリンク先を読むだけで, 共有フォルダーには触れない.
fn drive_device(letter: char) -> Result<String, windows::Win32::Foundation::WIN32_ERROR> {
    let name = [letter as u16, b':' as u16, 0];
    let mut buf = [0u16; 1024];
    let len = unsafe { QueryDosDeviceW(PCWSTR(name.as_ptr()), Some(&mut buf)) } as usize;
    if len == 0 {
        Err(unsafe { GetLastError() })
    } else {
        Ok(from_wide(&buf[..len]))
    }
}

// 再接続待ちのSMBドライブでは, ドライブ文字のリンク自体がないことがある.
fn saved_smb_server(letter: char) -> Option<String> {
    const WNNC_NET_LANMAN: u32 = 0x0002_0000;
    let key = WStr::new(&format!(r"Network\{letter}"));
    let mut provider = 0u32;
    let mut size = std::mem::size_of_val(&provider) as u32;
    let result = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.pcwstr(), windows::core::w!("ProviderType"), RRF_RT_REG_DWORD,
            None, Some((&mut provider as *mut u32).cast()), Some(&mut size))
    };
    if !result.is_ok() || provider != WNNC_NET_LANMAN {
        return None;
    }
    let mut path = [0u16; 1024];
    let mut size = std::mem::size_of_val(&path) as u32;
    let result = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.pcwstr(), windows::core::w!("RemotePath"), RRF_RT_REG_SZ,
            None, Some(path.as_mut_ptr().cast()), Some(&mut size))
    };
    if !result.is_ok() {
        return None;
    }
    let path = from_wide(&path);
    let Prefix::Unc(server) = netpath::prefix(&path) else { return None };
    netpath::smb_server(server).map(str::to_owned)
}

fn is_smb_device(device: &str) -> bool {
    device.starts_with(r"\device\lanmanredirector") || device.starts_with(r"\device\mup\;lanmanredirector\")
}

fn look_up_drive(letter: char, device: &str) -> DriveState {
    if is_smb_device(device) {
        return mapped_server(letter).unwrap_or_else(|| DriveState::RetryAt(Instant::now() + RETRY_UNKNOWN));
    }
    // GetDriveTypeWも裏で呼ぶ. WebDAVやWinFspなどの割り当てにはTCPで問い合わせない.
    let root = WStr::new(&format!("{letter}:\\"));
    match unsafe { GetDriveTypeW(root.pcwstr()) } {
        // DRIVE_REMOVABLE, DRIVE_FIXED, DRIVE_CDROM, DRIVE_RAMDISK
        2 | 3 | 5 | 6 => DriveState::Local,
        // DRIVE_REMOTE
        4 => DriveState::OtherNetwork,
        _ => DriveState::RetryAt(Instant::now() + RETRY_UNKNOWN),
    }
}

fn mapped_server(letter: char) -> Option<DriveState> {
    let drive = WStr::new(&format!("{letter}:"));
    let mut buf = vec![0u16; 1024];
    loop {
        let mut len = buf.len() as u32;
        let result = unsafe { WNetGetConnectionW(drive.pcwstr(), Some(PWSTR(buf.as_mut_ptr())), &mut len) };
        if result == ERROR_MORE_DATA && len as usize > buf.len() {
            buf.resize(len as usize, 0);
            continue;
        }
        if result.0 != 0 {
            return None;
        }
        let unc = from_wide(&buf);
        let Prefix::Unc(server) = netpath::prefix(&unc) else { return None };
        return Some(match netpath::smb_server(server) {
            Some(server) => DriveState::Smb(server.to_owned()),
            None => DriveState::OtherNetwork,
        });
    }
}

#[derive(Default)]
struct Server {
    listings: Vec<Listing>,
    waiters: Vec<mpsc::SyncSender<Option<Reachability>>>,
    running: bool,
    last_answer: Option<(Reachability, Instant)>,
    retry_at: Option<Instant>,
}

static SERVERS: LazyLock<Mutex<HashMap<String, Server>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn server_is_reachable(server: &str, listing: &Listing) -> bool {
    matches!(request(server, Some(listing), None), Some(Reachability::Reachable))
}

/// ファイルの操作用. 呼び出し元のワーカーで最大2秒, 一覧と同じ接続確認を待つ.
pub(super) fn check_for_open(path: &str) -> Result<(), Failure> {
    let mapped;
    let server = match netpath::listing_check(path) {
        ListingCheck::Windows => return Ok(()),
        ListingCheck::Smb(server) => server,
        ListingCheck::Drive(letter) => {
            mapped = match drive_device(letter) {
                Ok(device) if is_smb_device(&device.to_ascii_lowercase()) => {
                    match mapped_server(letter) {
                        Some(DriveState::Smb(server)) => Some(server),
                        Some(DriveState::OtherNetwork) => None,
                        _ => netpath::smb_device_server(&device).map(str::to_owned)
                            .or_else(|| saved_smb_server(letter)),
                    }
                }
                Ok(_) => None,
                Err(_) => saved_smb_server(letter),
            };
            let Some(server) = mapped.as_deref() else { return Ok(()) };
            server
        }
    };
    let (tx, rx) = mpsc::sync_channel(1);
    let answer = request(server, None, Some(tx)).or_else(|| rx.recv_timeout(DEADLINE).ok().flatten());
    if answer == Some(Reachability::Reachable) {
        Ok(())
    } else {
        Err(Failure::ServerNotResponding(server.into()))
    }
}

fn request(server: &str, listing: Option<&Listing>, waiter: Option<mpsc::SyncSender<Option<Reachability>>>) -> Option<Reachability> {
    let key = server.to_ascii_lowercase();
    let mut servers = SERVERS.lock().unwrap();
    let entry = servers.entry(key.clone()).or_default();
    if let Some((answer, _)) = entry.last_answer.filter(|(answer, at)| answer.is_fresh(at.elapsed())) {
        return Some(answer);
    }
    if entry.retry_at.is_some_and(|at| Instant::now() < at) {
        return None;
    }
    if let Some(listing) = listing.filter(|listing| !entry.listings.contains(listing)) {
        entry.listings.push(listing.clone());
    }
    if let Some(waiter) = waiter {
        entry.waiters.push(waiter);
    }
    if !entry.running {
        entry.running = true;
        let server = server.to_owned();
        let worker_key = key.clone();
        if thread::Builder::new().spawn(move || probe(&server, &worker_key)).is_err() {
            servers.remove(&key);
        }
    }
    None
}

fn probe(server: &str, key: &str) {
    let start = Instant::now();
    let answer = ask(server, start + DEADLINE);
    let elapsed = start.elapsed();
    let mut servers = SERVERS.lock().unwrap();
    let entry = servers.get_mut(key).unwrap();
    entry.running = false;
    let listings = std::mem::take(&mut entry.listings);
    let waiters = std::mem::take(&mut entry.waiters);
    let changed = answer.is_some_and(|answer| entry.last_answer.is_none_or(|(last, _)| last != answer));
    if let Some(answer) = answer {
        entry.last_answer = Some((answer, Instant::now()));
        entry.retry_at = None;
    } else {
        // DNSが答えない間, 一覧の描き直しのたびに問い合わせを起こさない.
        entry.retry_at = Some(Instant::now() + RETRY_UNKNOWN);
    }
    drop(servers);
    for waiter in waiters {
        let _ = waiter.send(answer);
    }
    if let Some(answer) = answer {
        if changed {
            storage::log(&answer.log_line(server, elapsed));
        }
        // 期限切れで確認を見送った一覧も, 接続が再確認できたら作り直す.
        if changed || answer == Reachability::Reachable {
            for listing in listings {
                listing.notify();
            }
        }
    }
}

fn ask(server: &str, deadline: Instant) -> Option<Reachability> {
    let addresses: Vec<_> = (server, PORTS[0]).to_socket_addrs().ok()?.collect();
    if addresses.is_empty() || Instant::now() >= deadline {
        return None;
    }

    // IPv6など, 先に引けたアドレスが応答しなくてもほかの接続を待たせない.
    let (tx, rx) = mpsc::channel();
    for mut address in addresses {
        for port in PORTS {
            address.set_port(port);
            let tx = tx.clone();
            let _ = thread::Builder::new().spawn(move || {
                let limit = deadline.saturating_duration_since(Instant::now());
                if !limit.is_zero() && TcpStream::connect_timeout(&address, limit).is_ok() {
                    let _ = tx.send(Instant::now());
                }
            });
        }
    }
    drop(tx);
    match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(connected_at) if connected_at <= deadline => Some(Reachability::Reachable),
        _ => Some(Reachability::NotResponding),
    }
}
