use super::*;
use crate::Error;

/// A reversible stand-in for DPAPI: every byte is flipped. It can be told to
/// refuse to decrypt, like a blob written under another user.
struct Flip {
    refuse_unprotect: bool,
}

impl Protector for Flip {
    fn available(&self) -> bool {
        true
    }
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>> {
        Ok(plain.iter().map(|b| !b).collect())
    }
    fn unprotect(&self, cipher: &[u8]) -> Result<Vec<u8>> {
        if self.refuse_unprotect {
            return Err(Error::other("not this user"));
        }
        Ok(cipher.iter().map(|b| !b).collect())
    }
}

fn flip() -> Box<dyn Protector> {
    Box::new(Flip {
        refuse_unprotect: false,
    })
}

fn credentials() -> Value {
    json!({"accessToken": "secret-token", "tokenType": "Bearer", "scope": "read write", "obtainedAt": 1})
}

#[test]
fn credentials_round_trip_and_are_not_on_disk_in_the_clear() {
    let dir = tempfile::tempdir().unwrap();
    let store = TokenStore::new(dir.path(), flip());
    assert!(store.is_encrypted());
    assert_eq!(store.read(), None);
    store.write(&credentials()).unwrap();

    let on_disk = fs::read_to_string(dir.path().join("auth.json")).unwrap();
    assert!(!on_disk.contains("secret-token"), "{on_disk}");
    let packed: Value = serde_json::from_str(&on_disk).unwrap();
    assert_eq!(
        (&packed["version"], &packed["encrypted"]),
        (&json!(2), &json!(true))
    );

    // A second store reads the file, not a cache.
    let again = TokenStore::new(dir.path(), flip());
    assert_eq!(again.read(), Some(credentials()));
    assert_eq!(again.access_token().as_deref(), Some("secret-token"));
}

#[test]
fn a_file_that_cannot_be_decrypted_is_removed() {
    let dir = tempfile::tempdir().unwrap();
    TokenStore::new(dir.path(), flip())
        .write(&credentials())
        .unwrap();
    let other_user = TokenStore::new(
        dir.path(),
        Box::new(Flip {
            refuse_unprotect: true,
        }),
    );
    assert_eq!(other_user.read(), None);
    assert!(!dir.path().join("auth.json").exists());
}

#[test]
fn the_electron_apps_file_and_other_junk_are_removed() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("auth.json");
    for junk in [
        r#"{"version": 1, "encrypted": true, "data": "djEwAAAA"}"#,
        "not json",
        "[]",
        r#"{"version": 2, "encrypted": true, "data": "@@@"}"#,
    ] {
        fs::write(&file, junk).unwrap();
        assert_eq!(TokenStore::new(dir.path(), flip()).read(), None, "{junk}");
        assert!(!file.exists(), "{junk}");
    }
}

#[test]
fn without_protection_the_file_is_still_written_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let store = TokenStore::new(dir.path(), Box::new(NoProtector));
    assert!(!store.is_encrypted());
    store.write(&credentials()).unwrap();
    let packed: Value = serde_json::from_str(&fs::read_to_string(store.file()).unwrap()).unwrap();
    assert_eq!(packed["encrypted"], false);
    assert_eq!(packed["data"], credentials());
    assert_eq!(
        TokenStore::new(dir.path(), Box::new(NoProtector)).read(),
        Some(credentials())
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(store.file()).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}

#[test]
fn an_encrypted_file_is_not_readable_without_protection() {
    let dir = tempfile::tempdir().unwrap();
    TokenStore::new(dir.path(), flip())
        .write(&credentials())
        .unwrap();
    assert_eq!(
        TokenStore::new(dir.path(), Box::new(NoProtector)).read(),
        None
    );
}

#[test]
fn clear_removes_the_file_and_the_cache() {
    let dir = tempfile::tempdir().unwrap();
    let store = TokenStore::new(dir.path(), flip());
    store.write(&credentials()).unwrap();
    assert!(store.read().is_some());
    store.clear();
    assert_eq!(store.read(), None);
    assert_eq!(store.access_token(), None);
    assert!(!store.file().exists());
    store.clear();
}

#[test]
fn a_save_leaves_no_temp_file() {
    let dir = tempfile::tempdir().unwrap();
    TokenStore::new(dir.path(), flip())
        .write(&credentials())
        .unwrap();
    let names: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["auth.json"]);
}

#[test]
fn the_systems_own_protection_round_trips_when_there_is_any() {
    let protector = os_protector();
    let cipher = protector.protect(b"token").unwrap();
    assert_eq!(protector.unprotect(&cipher).unwrap(), b"token");
    if protector.available() {
        assert_ne!(cipher, b"token");
    }
}
