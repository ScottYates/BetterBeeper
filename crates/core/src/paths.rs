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

        // The database and, when the Electron app is running, the two files
        // that hold what it has not yet folded into it.
        let history = legacy.join("history.db");
        if history.is_file() && !dirs.data.join("history.db").exists() {
            for suffix in ["", "-wal", "-shm"] {
                let from = legacy.join(format!("history.db{suffix}"));
                if from.is_file() {
                    fs::copy(&from, dirs.data.join(format!("history.db{suffix}")))?;
                }
            }
            report.history = true;
        }
    }
    fs::write(
        &marker,
        "The settings and message history of Better Beeper were copied here on first launch.\n",
    )?;
    Ok(report)
}

#[cfg(test)]
#[path = "paths_tests.rs"]
mod tests;
