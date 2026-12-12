//! The Beeper token at rest.
//!
//! The access token is a bearer credential for the user's whole Beeper
//! account. It is kept in `auth.json`, encrypted with a key only this
//! Windows user can use (DPAPI). Where no such protection is available the
//! file is still written, readable by the owner only, and the store says so,
//! so the interface can tell the user the token is stored unencrypted.
//!
//! The Electron app's `auth.json` cannot be read here: its ciphertext is
//! bound to that program. This store has its own file format, and a file it
//! cannot read is removed so the user is asked to connect once instead of
//! seeing the same failure on every launch.

use crate::Result;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Encrypts bytes so that only this user on this machine can read them.
pub trait Protector: Send + Sync {
    /// Whether protection can be used at all on this system.
    fn available(&self) -> bool;
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>>;
    fn unprotect(&self, cipher: &[u8]) -> Result<Vec<u8>>;
}

/// No protection. The token is stored as it is.
pub struct NoProtector;

impl Protector for NoProtector {
    fn available(&self) -> bool {
        false
    }
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>> {
        Ok(plain.to_vec())
    }
    fn unprotect(&self, cipher: &[u8]) -> Result<Vec<u8>> {
        Ok(cipher.to_vec())
    }
}

#[cfg(windows)]
mod dpapi {
    use super::Protector;
    use crate::{Error, Result};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };

    /// The Windows Data Protection API, scoped to the current user.
    pub struct Dpapi;

    fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: bytes.len() as u32,
            pbData: bytes.as_ptr() as *mut u8,
        }
    }

    /// Copies the bytes Windows returned and frees its buffer.
    fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        if out.pbData.is_null() {
            return Vec::new();
        }
        // SAFETY: on success Windows hands back a buffer of exactly cbData
        // bytes, allocated with LocalAlloc, which we own until LocalFree.
        unsafe {
            let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData.cast());
            bytes
        }
    }

    impl Protector for Dpapi {
        fn available(&self) -> bool {
            true
        }

        fn protect(&self, plain: &[u8]) -> Result<Vec<u8>> {
            let input = blob(plain);
            let mut out = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: null_mut(),
            };
            // SAFETY: `input` points at `plain`, which outlives the call, and
            // `out` is a valid place for the result. No UI is allowed.
            let ok = unsafe {
                CryptProtectData(
                    &input,
                    null(),
                    null(),
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            };
            if ok == 0 {
                return Err(Error::other("Windows could not encrypt the Beeper token."));
            }
            Ok(take(out))
        }

        fn unprotect(&self, cipher: &[u8]) -> Result<Vec<u8>> {
            let input = blob(cipher);
            let mut out = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: null_mut(),
            };
            // SAFETY: as in `protect`.
            let ok = unsafe {
                CryptUnprotectData(
                    &input,
                    null_mut(),
                    null(),
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            };
            if ok == 0 {
                return Err(Error::other(
                    "Windows could not decrypt the stored Beeper token.",
                ));
            }
            Ok(take(out))
        }
    }
}

/// The protection this system offers: DPAPI on Windows, none elsewhere.
pub fn os_protector() -> Box<dyn Protector> {
    #[cfg(windows)]
    {
        Box::new(dpapi::Dpapi)
    }
    #[cfg(not(windows))]
    {
        Box::new(NoProtector)
    }
}

const FORMAT_VERSION: u64 = 2;

pub struct TokenStore {
    file: PathBuf,
    protector: Box<dyn Protector>,
    cached: Mutex<Option<Value>>,
}

impl TokenStore {
    /// `auth.json` in a data folder.
    pub fn new(dir: &Path, protector: Box<dyn Protector>) -> Self {
        TokenStore {
            file: dir.join("auth.json"),
            protector,
            cached: Mutex::new(None),
        }
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Whether what is written is encrypted.
    pub fn is_encrypted(&self) -> bool {
        self.protector.available()
    }

    fn unpack(&self, text: &str) -> Option<Value> {
        let packed: Value = serde_json::from_str(text).ok()?;
        if packed.get("version").and_then(Value::as_u64) != Some(FORMAT_VERSION) {
            return None;
        }
        if packed.get("encrypted").and_then(Value::as_bool) != Some(true) {
            return packed.get("data").filter(|data| data.is_object()).cloned();
        }
        if !self.protector.available() {
            return None;
        }
        let cipher = STANDARD.decode(packed.get("data")?.as_str()?).ok()?;
        serde_json::from_slice(&self.protector.unprotect(&cipher).ok()?).ok()
    }

    /// The stored credentials, or nothing. A file that cannot be read back
    /// will never become readable, so it is removed.
    pub fn read(&self) -> Option<Value> {
        let mut cached = self.cached.lock().unwrap_or_else(|e| e.into_inner());
        if cached.is_some() {
            return cached.clone();
        }
        let text = match fs::read_to_string(&self.file) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) => {
                drop(cached);
                self.clear();
                return None;
            }
        };
        match self.unpack(&text) {
            Some(data) => {
                *cached = Some(data.clone());
                Some(data)
            }
            None => {
                drop(cached);
                self.clear();
                None
            }
        }
    }

    /// The access token of the stored credentials.
    pub fn access_token(&self) -> Option<String> {
        self.read()?
            .get("accessToken")?
            .as_str()
            .filter(|token| !token.is_empty())
            .map(str::to_owned)
    }

    pub fn write(&self, data: &Value) -> Result<()> {
        let packed = if self.protector.available() {
            let cipher = self.protector.protect(data.to_string().as_bytes())?;
            json!({"version": FORMAT_VERSION, "encrypted": true, "data": STANDARD.encode(cipher)})
        } else {
            json!({"version": FORMAT_VERSION, "encrypted": false, "data": data})
        };
        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = self.file.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(&packed)?)?;
        owner_only(&tmp);
        fs::rename(&tmp, &self.file)?;
        *self.cached.lock().unwrap_or_else(|e| e.into_inner()) = Some(data.clone());
        Ok(())
    }

    pub fn clear(&self) {
        // The lock is held until the file is gone. A reader let in between
        // the two steps would find the file and cache the token again.
        let mut cached = self.cached.lock().unwrap_or_else(|e| e.into_inner());
        *cached = None;
        let _ = fs::remove_file(&self.file);
    }
}

/// Makes a file readable and writable by its owner only, where the platform
/// has such a thing. On Windows the data folder is already per-user.
fn owner_only(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

#[cfg(test)]
#[path = "token_store_tests.rs"]
mod tests;
