//! 拡張の秘密を今の利用者のDPAPIで保護する.

use super::storage;
use hikidashi_ext::{secrets, Options};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

const FILE: &str = "secrets.dat";
const UNREADABLE: &str = "secrets.dat.unreadable";
static UNREADABLE_ON_LOAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn load() -> Options {
    let read = || -> Result<Options, String> {
        let bytes = match std::fs::read(storage::data_dir().join(FILE)) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                UNREADABLE_ON_LOAD.store(false, std::sync::atomic::Ordering::Relaxed);
                return Ok(Options::new());
            }
            Err(error) => return Err(error.to_string()),
        };
        let values = secrets::decode(&crypt(&bytes, false)?)?;
        UNREADABLE_ON_LOAD.store(false, std::sync::atomic::Ordering::Relaxed);
        Ok(values)
    };
    read().unwrap_or_else(|error| {
        UNREADABLE_ON_LOAD.store(true, std::sync::atomic::Ordering::Relaxed);
        storage::log(&format!("secrets: could not read ({error})"));
        Options::new()
    })
}

pub(super) fn save(values: &Options) -> Result<(), String> {
    if UNREADABLE_ON_LOAD.load(std::sync::atomic::Ordering::Relaxed) {
        let path = storage::data_dir().join(FILE);
        let backup = storage::data_dir().join(UNREADABLE);
        if path.exists() {
            if backup.exists() {
                std::fs::remove_file(&backup).map_err(|error| error.to_string())?;
            }
            std::fs::rename(&path, &backup).map_err(|error| error.to_string())?;
        }
        UNREADABLE_ON_LOAD.store(false, std::sync::atomic::Ordering::Relaxed);
    }
    let encrypted = crypt(&secrets::encode(values)?, true)?;
    storage::write_atomic(FILE, &encrypted).map_err(|error| error.to_string())
}

fn crypt(bytes: &[u8], protect: bool) -> Result<Vec<u8>, String> {
    let cb_data = u32::try_from(bytes.len()).map_err(|_| "secrets file is too large")?;
    let mut bytes = bytes.to_vec();
    let input = CRYPT_INTEGER_BLOB { cbData: cb_data, pbData: bytes.as_mut_ptr() };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let result = if protect {
            CryptProtectData(&input, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        } else {
            CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        };
        result.map_err(|error| error.to_string())?;
        if output.pbData.is_null() {
            return Ok(Vec::new());
        }
        let data = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        Ok(data)
    }
}
