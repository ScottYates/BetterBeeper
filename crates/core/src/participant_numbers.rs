//! The phone numbers of the people in a chat.
//!
//! The bridge does not send them. A chat's participants arrive with an id
//! and a name and nothing else; measured against a live account, not one of
//! 492 participants across 200 chats carried a number.
//!
//! The number is in Beeper Desktop's own store, in `participant_identifiers`,
//! keyed by the very id the bridge hands out, so the join is exact and not a
//! guess by name. This is where Beeper Desktop itself reads the number from.
//!
//! The store belongs to another program. It is opened read-only, and every
//! failure (the file is not there, it is locked, Beeper changed the schema)
//! is reported as "no numbers" and never as an error. The people list is
//! still a people list without them.

use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OpenFlags};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Where the store is, under the user's roaming application data.
pub const STORE_RELATIVE_PATH: [&str; 2] = ["BeeperTexts", "index.db"];
/// How long one read of the store is reused.
pub const CACHE_MS: i64 = 60_000;
/// How long to leave the store alone after a failed read.
pub const RETRY_AFTER_MS: i64 = 10_000;

#[derive(Default)]
struct Cached {
    numbers: Option<(HashMap<String, String>, i64)>,
    failed_at: Option<i64>,
}

/// Reads phone numbers out of Beeper Desktop's store, with a short cache.
pub struct PhoneNumbers {
    store: PathBuf,
    cached: Mutex<Cached>,
}

fn text(value: SqlValue) -> String {
    match value {
        SqlValue::Text(text) => text.trim().to_owned(),
        _ => String::new(),
    }
}

fn read_store(store: &Path) -> rusqlite::Result<HashMap<String, String>> {
    if !store.is_file() {
        return Err(rusqlite::Error::InvalidPath(store.to_path_buf()));
    }
    let db = Connection::open_with_flags(
        store,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.busy_timeout(std::time::Duration::from_millis(250))?;
    let mut numbers = HashMap::new();
    let mut select =
        db.prepare("SELECT participant_id, identifier FROM participant_identifiers WHERE identifier_type = 'phone'")?;
    let rows = select.query_map([], |row| {
        Ok((row.get::<_, SqlValue>(0)?, row.get::<_, SqlValue>(1)?))
    })?;
    for row in rows {
        let (id, number) = row?;
        let (id, number) = (text(id), text(number));
        // The first number listed for a person is the one kept.
        if !id.is_empty() && !number.is_empty() {
            numbers.entry(id).or_insert(number);
        }
    }
    Ok(numbers)
}

impl PhoneNumbers {
    /// `app_data` is the user's roaming application data folder, the one
    /// Beeper Desktop keeps `BeeperTexts` in.
    pub fn new(app_data: &Path) -> Self {
        PhoneNumbers {
            store: STORE_RELATIVE_PATH
                .iter()
                .fold(app_data.to_path_buf(), |path, part| path.join(part)),
            cached: Mutex::new(Cached::default()),
        }
    }

    /// Every participant id with a phone number. `now_ms` is the current
    /// time; a read is reused for a minute, and a failed read is not
    /// retried for ten seconds.
    pub fn read(&self, now_ms: i64) -> HashMap<String, String> {
        let mut cached = self.cached.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((numbers, at)) = &cached.numbers
            && now_ms - at < CACHE_MS
        {
            return numbers.clone();
        }
        if cached
            .failed_at
            .is_some_and(|at| now_ms - at < RETRY_AFTER_MS)
        {
            return HashMap::new();
        }
        match read_store(&self.store) {
            Ok(numbers) => {
                cached.numbers = Some((numbers.clone(), now_ms));
                cached.failed_at = None;
                numbers
            }
            Err(_) => {
                cached.failed_at = Some(now_ms);
                HashMap::new()
            }
        }
    }

    /// The numbers of these participants, matched on the exact id.
    pub fn numbers_for(&self, ids: &[String], now_ms: i64) -> HashMap<String, String> {
        let all = self.read(now_ms);
        ids.iter()
            .map(|id| id.trim())
            .filter(|id| !id.is_empty())
            .filter_map(|id| Some((id.to_owned(), all.get(id)?.clone())))
            .collect()
    }

    pub fn clear_cache(&self) {
        *self.cached.lock().unwrap_or_else(|e| e.into_inner()) = Cached::default();
    }
}

#[cfg(test)]
#[path = "participant_numbers_tests.rs"]
mod tests;
