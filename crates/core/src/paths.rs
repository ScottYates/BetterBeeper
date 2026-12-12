//! Where the app keeps its files.
//!
//! While the Rust app runs beside the Electron app it has a data folder of
//! its own, `Better Beeper Rust`, next to the Electron app's `Better Beeper`.
//! On first launch it copies the settings and the message history across, so
//! pins and history carry over. The Electron app's folder is read and never
//! written: nothing in it is created, changed or removed.
//!
//! The token is not copied. The Electron app's `auth.json` is encrypted to
//! that program and cannot be read by another.

use crate::Result;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub const PRODUCT_NAME: &str = "Better Beeper Rust";
/// The Electron app's folder name.
pub const LEGACY_PRODUCT_NAME: &str = "Better Beeper";
/// Written once the first-launch copy has been attempted.
const SEED_MARKER: &str = "seeded-from-electron";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataDirs {
    /// This app's own folder.
    pub data: PathBuf,
    /// The Electron app's folder, when it exists.
    pub legacy: Option<PathBuf>,
    /// The folder Beeper Desktop keeps `BeeperTexts` in.
    pub beeper_app_data: PathBuf,
}

/// The per-user application data root: `%APPDATA%` on Windows,
/// `~/Library/Application Support` on macOS, `$XDG_CONFIG_HOME` or
/// `~/.config` elsewhere. These are the folders Electron uses.
pub fn app_data_root() -> PathBuf {
    let var = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let home = || {
        var("HOME")
            .or_else(|| var("USERPROFILE"))
            .unwrap_or_else(|| PathBuf::from("."))
    };
    if cfg!(windows) {
        var("APPDATA").unwrap_or_else(|| home().join("AppData").join("Roaming"))
    } else if cfg!(target_os = "macos") {
        home().join("Library").join("Application Support")
    } else {
        var("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config"))
    }
}

/// The folders under a given application data root.
pub fn data_dirs_under(root: &Path) -> DataDirs {
    let legacy = root.join(LEGACY_PRODUCT_NAME);
    DataDirs {
        data: root.join(PRODUCT_NAME),
        legacy: legacy.is_dir().then_some(legacy),
        beeper_app_data: root.to_path_buf(),
    }
}

pub fn data_dirs() -> DataDirs {
    data_dirs_under(&app_data_root())
}

/// What the first-launch copy did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeedReport {
    /// The copy had already been attempted, so nothing was looked at.
    pub already_done: bool,
    pub settings: bool,
    pub history: bool,
}

/// Copies `settings.json` and `history.db` out of the Electron app's folder,
/// once. A second call does nothing, whatever has changed since.
///
/// A settings file that is not a JSON object is left behind, so the app
/// starts from its defaults. A history database that turns out to be
/// unreadable is dealt with when it is opened.
pub fn seed_from_legacy(dirs: &DataDirs) -> Result<SeedReport> {
    fs::create_dir_all(&dirs.data)?;
    let marker = dirs.data.join(SEED_MARKER);
    if marker.exists() {
        return Ok(SeedReport {
            already_done: true,
            ..SeedReport::default()
        });
    }
    let mut report = SeedReport::default();
    if let Some(legacy) = &dirs.legacy {
        let settings = legacy.join("settings.json");
        let ours = dirs.data.join("settings.json");
        let usable = fs::read_to_string(&settings)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .is_some_and(|value| value.is_object());
        if usable && !ours.exists() {
            fs::copy(&settings, &ours)?;
            report.settings = true;
        }

        report.history = copy_history(legacy, &dirs.data);
    }
    fs::write(
        &marker,
        "The settings and message history of Better Beeper were copied here on first launch.\n",
    )?;
    Ok(report)
}

/// The files that make up the database: the file itself and the log of
/// what the Electron app has not yet folded into it. The third file SQLite
/// keeps beside them is an index it rebuilds, and is not copied.
const HISTORY_FILES: [&str; 2] = ["history.db", "history.db-wal"];

/// Whether a database file can be read all the way through.
fn history_checks_out(file: &Path) -> bool {
    let check = || -> rusqlite::Result<String> {
        let db = rusqlite::Connection::open(file)?;
        db.query_row("PRAGMA quick_check", [], |row| row.get(0))
    };
    check().is_ok_and(|answer| answer == "ok")
}

fn remove_history(data: &Path) {
    for name in ["history.db", "history.db-wal", "history.db-shm"] {
        let _ = fs::remove_file(data.join(name));
    }
}

/// Copies the Electron app's history and keeps the copy only if it reads
/// cleanly. Returns whether there is now a history in `data`.
///
/// The Electron app may be writing while the copy is made, and a copy
/// caught between two of its writes can open and then fail on every read.
/// So the copy is checked, made once more if it fails, and thrown away if
/// it fails again: the app then starts with an empty history and fills it
/// from Beeper. Nothing here is allowed to stop the app from starting.
fn copy_history(legacy: &Path, data: &Path) -> bool {
    if !legacy.join("history.db").is_file() || data.join("history.db").exists() {
        return false;
    }
    for _attempt in 0..2 {
        let copied = HISTORY_FILES.iter().all(|name| {
            let from = legacy.join(name);
            !from.is_file() || fs::copy(&from, data.join(name)).is_ok()
        });
        if copied && history_checks_out(&data.join("history.db")) {
            return true;
        }
        remove_history(data);
    }
    false
}

#[cfg(test)]
#[path = "paths_tests.rs"]
mod tests;
