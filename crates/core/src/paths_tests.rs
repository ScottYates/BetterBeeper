use super::*;
use std::time::SystemTime;

fn listing(dir: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        for entry in fs::read_dir(&next).unwrap().flatten() {
            let meta = entry.metadata().unwrap();
            if meta.is_dir() {
                stack.push(entry.path());
            }
            // A folder's own time is left out: Windows sets it some time
            // after a file is written into the folder, which reads as a
            // change nobody made. A file added or removed still shows.
            let modified = if meta.is_dir() {
                SystemTime::UNIX_EPOCH
            } else {
                meta.modified().unwrap()
            };
            out.push((entry.path(), meta.len(), modified));
        }
    }
    out.sort();
    out
}

/// An application data root with an Electron folder in it.
fn with_electron(settings: &str) -> (tempfile::TempDir, DataDirs) {
    let root = tempfile::tempdir().unwrap();
    let legacy = root.path().join("Better Beeper");
    fs::create_dir_all(legacy.join("history-media").join("ab")).unwrap();
    fs::write(legacy.join("settings.json"), settings).unwrap();
    fs::write(
        legacy.join("auth.json"),
        r#"{"version":1,"encrypted":true,"data":"djEw"}"#,
    )
    .unwrap();
    fs::write(
        legacy.join("history-media").join("ab").join("abcd.png"),
        "png",
    )
    .unwrap();
    {
        let store = crate::history::Store::open(&legacy, |_, _| {}).unwrap();
        let message =
            serde_json::json!({"id": "m1", "timestamp": 1000, "text": "from the electron app"});
        store.upsert_messages("c1", &[message], None).unwrap();
    }
    let dirs = data_dirs_under(root.path());
    (root, dirs)
}

#[test]
fn the_folders_sit_side_by_side_under_the_application_data_root() {
    let (root, dirs) = with_electron("{}");
    assert_eq!(dirs.data, root.path().join("Better Beeper Rust"));
    assert_eq!(
        dirs.legacy.as_deref(),
        Some(root.path().join("Better Beeper").as_path())
    );
    assert_eq!(dirs.beeper_app_data, root.path());
    assert!(app_data_root().is_absolute() || app_data_root().starts_with("."));
}

#[test]
fn with_no_electron_folder_nothing_is_copied_and_nothing_fails() {
    let root = tempfile::tempdir().unwrap();
    let dirs = data_dirs_under(root.path());
    assert_eq!(dirs.legacy, None);
    assert_eq!(seed_from_legacy(&dirs).unwrap(), SeedReport::default());
    assert!(dirs.data.is_dir());
    assert!(!dirs.data.join("settings.json").exists());
    assert!(!root.path().join("Better Beeper").exists());
    assert_eq!(
        crate::settings::SettingsStore::new(&dirs.data).read(),
        crate::settings::Settings::default()
    );
}

#[test]
fn settings_and_history_are_copied_and_the_token_is_not() {
    let (_root, dirs) = with_electron(r#"{"theme": "dark", "pinnedChats": {"c1": true}}"#);
    let report = seed_from_legacy(&dirs).unwrap();
    assert_eq!(
        report,
        SeedReport {
            already_done: false,
            settings: true,
            history: true
        }
    );

    let settings = crate::settings::SettingsStore::new(&dirs.data).read();
    assert_eq!(settings.theme, "dark");
    assert_eq!(
        settings.pinned_chats.get("c1"),
        Some(&serde_json::json!(true))
    );

    let store = crate::history::Store::open(&dirs.data, |_, _| {
        panic!("the copied history was unreadable")
    })
    .unwrap();
    assert_eq!(
        store.page("c1", None, 10).unwrap()[0].text.as_deref(),
        Some("from the electron app")
    );

    assert!(
        !dirs.data.join("auth.json").exists(),
        "the Electron app's token file was copied"
    );
    assert!(
        !dirs.data.join("history-media").exists(),
        "stored media was copied instead of read in place"
    );
}

#[test]
fn the_electron_folder_is_left_exactly_as_it_was() {
    let (_root, dirs) = with_electron(r#"{"theme": "dark"}"#);
    let legacy = dirs.legacy.clone().unwrap();
    let before = listing(&legacy);
    seed_from_legacy(&dirs).unwrap();
    seed_from_legacy(&dirs).unwrap();
    assert_eq!(listing(&legacy), before);
}

#[test]
fn a_settings_file_that_is_not_json_is_left_behind() {
    for broken in ["{{{", "[1, 2]", ""] {
        let (_root, dirs) = with_electron(broken);
        let report = seed_from_legacy(&dirs).unwrap();
        assert!(!report.settings, "{broken:?} was copied");
        assert!(report.history);
        assert!(!dirs.data.join("settings.json").exists());
        assert_eq!(
            crate::settings::SettingsStore::new(&dirs.data).read(),
            crate::settings::Settings::default()
        );
    }
}

#[test]
fn the_copy_happens_once_whatever_changes_afterwards() {
    let (_root, dirs) = with_electron(r#"{"theme": "dark"}"#);
    seed_from_legacy(&dirs).unwrap();
    // The user changes a setting here, and the Electron app's file changes too.
    crate::settings::SettingsStore::new(&dirs.data)
        .write(
            serde_json::json!({"theme": "light"})
                .as_object()
                .unwrap()
                .clone(),
        )
        .unwrap();
    fs::write(
        dirs.legacy.as_ref().unwrap().join("settings.json"),
        r#"{"theme": "system"}"#,
    )
    .unwrap();
    fs::remove_file(dirs.data.join("history.db")).unwrap();

    let again = seed_from_legacy(&dirs).unwrap();
    assert_eq!(
        again,
        SeedReport {
            already_done: true,
            settings: false,
            history: false
        }
    );
    assert_eq!(
        crate::settings::SettingsStore::new(&dirs.data).read().theme,
        "light"
    );
    assert!(
        !dirs.data.join("history.db").exists(),
        "the history was copied a second time"
    );
}

#[test]
fn files_already_here_are_not_overwritten() {
    let (_root, dirs) = with_electron(r#"{"theme": "dark"}"#);
    fs::create_dir_all(&dirs.data).unwrap();
    fs::write(dirs.data.join("settings.json"), r#"{"theme": "light"}"#).unwrap();
    let report = seed_from_legacy(&dirs).unwrap();
    assert!(!report.settings);
    assert_eq!(
        crate::settings::SettingsStore::new(&dirs.data).read().theme,
        "light"
    );
}

/// An Electron folder whose history is damaged past its first page: it
/// opens, and then fails when read.
fn with_damaged_history() -> (tempfile::TempDir, DataDirs) {
    let (root, dirs) = with_electron("{}");
    let legacy = dirs.legacy.clone().unwrap();
    {
        let store = crate::history::Store::open(&legacy, |_, _| {}).unwrap();
        let rows: Vec<serde_json::Value> = (0..3000)
            .map(|i| serde_json::json!({"id": format!("m{i}"), "timestamp": i, "text": "padding ".repeat(20)}))
            .collect();
        store.upsert_messages("big", &rows, None).unwrap();
    }
    for suffix in ["-wal", "-shm"] {
        let _ = fs::remove_file(legacy.join(format!("history.db{suffix}")));
    }
    let file = legacy.join("history.db");
    let mut bytes = fs::read(&file).unwrap();
    assert!(
        bytes.len() > 64 * 1024,
        "the fixture is too small to damage past its first pages"
    );
    for byte in &mut bytes[8192..] {
        *byte = 0x5a;
    }
    fs::write(&file, bytes).unwrap();
    (root, data_dirs_under(root_path(&dirs)))
}

fn root_path(dirs: &DataDirs) -> &Path {
    &dirs.beeper_app_data
}

#[test]
fn a_history_that_does_not_check_out_is_not_kept() {
    let (_root, dirs) = with_damaged_history();
    let legacy = dirs.legacy.clone().unwrap();
    let before = listing(&legacy);
    let report = seed_from_legacy(&dirs).unwrap();
    assert!(!report.history, "a damaged history was kept");
    assert!(!dirs.data.join("history.db").exists());
    assert_eq!(listing(&legacy), before);
    // The app starts with an empty history it can read and fill.
    let store = crate::history::Store::open(&dirs.data, |_, _| {
        panic!("a damaged copy was left to be found later")
    })
    .unwrap();
    assert_eq!(store.chat_status("big").unwrap().count, 0);
}

#[test]
fn only_the_database_and_its_log_are_copied() {
    let (_root, dirs) = with_electron("{}");
    let legacy = dirs.legacy.clone().unwrap();
    fs::write(legacy.join("history.db-shm"), vec![0_u8; 32768]).unwrap();
    assert!(seed_from_legacy(&dirs).unwrap().history);
    let store = crate::history::Store::open(&dirs.data, |_, _| panic!("unreadable")).unwrap();
    assert_eq!(store.page("c1", None, 10).unwrap().len(), 1);
}

#[test]
fn a_history_that_cannot_be_copied_does_not_stop_the_app_from_starting() {
    let (_root, dirs) = with_electron(r#"{"theme": "dark"}"#);
    // Something is in the way where the copy would go.
    fs::create_dir_all(dirs.data.join("history.db-wal")).unwrap();
    let legacy = dirs.legacy.clone().unwrap();
    fs::write(legacy.join("history.db-wal"), b"not a log").unwrap();
    let report = seed_from_legacy(&dirs).unwrap();
    assert!(report.settings);
    assert!(!report.history);
}
