use super::*;
use serde_json::json;
use std::fs;

fn write_file(dir: &Path, value: Value) {
    fs::write(
        dir.join("settings.json"),
        serde_json::to_string_pretty(&value).unwrap(),
    )
    .unwrap();
}

fn on_disk(dir: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(dir.join("settings.json")).unwrap()).unwrap()
}

fn patch(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

fn older_build() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write_file(
        dir.path(),
        json!({
            "theme": "dark", "textScale": 1.25, "apiKeyEnc": "BASE64-SECRET",
            "apiKey": "sk-plaintext-leftover", "model": "gpt-4o-mini", "provider": "openai"
        }),
    );
    dir
}

#[test]
fn read_never_hands_the_key_back() {
    let dir = older_build();
    let read = SettingsStore::new(dir.path()).read();
    assert!(!read.extra.contains_key("apiKey"));
    assert!(!read.extra.contains_key("apiKeyEnc"));
    assert!(!read.extra.contains_key("hasApiKey"));
}

#[test]
fn read_keeps_the_settings_that_are_still_used() {
    let dir = older_build();
    let read = SettingsStore::new(dir.path()).read();
    assert_eq!(read.theme, "dark");
    assert_eq!(read.text_scale, 1.25);
}

#[test]
fn saving_a_setting_takes_the_retired_keys_off_disk() {
    let dir = older_build();
    let store = SettingsStore::new(dir.path());
    store.write(patch(json!({"theme": "light"}))).unwrap();
    let after = on_disk(dir.path());
    assert_eq!(after.get("apiKeyEnc"), None);
    assert_eq!(after.get("apiKey"), None);
    assert_eq!(after.get("model"), None);
    assert_eq!(after.get("provider"), None);
    assert_eq!(after["theme"], "light");
}

#[test]
fn a_key_this_version_does_not_know_survives_a_save() {
    let dir = tempfile::tempdir().unwrap();
    write_file(
        dir.path(),
        json!({"theme": "dark", "someSettingFromANewerBuild": {"nested": true}}),
    );
    let store = SettingsStore::new(dir.path());
    let back = store.write(patch(json!({"sendOnEnter": false}))).unwrap();
    let after = on_disk(dir.path());
    assert_eq!(after["someSettingFromANewerBuild"]["nested"], true);
    assert_eq!(after["sendOnEnter"], false);
    assert_eq!(after["theme"], "dark");
    assert_eq!(back.extra["someSettingFromANewerBuild"]["nested"], true);
}

#[test]
fn a_store_with_no_file_reads_as_the_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let fresh = SettingsStore::new(dir.path()).read();
    assert_eq!(fresh, Settings::default());
    assert!(fresh.mark_read_on_open);
    assert!(fresh.send_on_enter);
    assert_eq!(fresh.theme, "system");
    assert_eq!(fresh.text_scale, 1.0);
    assert_eq!(fresh.sidebar_width, 300.0);
    assert_eq!(fresh.window_bounds, None);
    assert!(!fresh.window_maximized);
    assert_eq!(fresh.search_results_bounds, None);
    assert_eq!(fresh.player_bounds, None);
    assert_eq!(fresh.viewer_bounds, None);
    assert!(fresh.mute_until.is_empty());
    assert!(!fresh.start_with_windows);
    assert!(fresh.chat_notify.is_empty());
    assert!(!fresh.export_pictures_inline);
    assert_eq!(fresh.favorite_reactions.len(), 6);
    assert_eq!(fresh.favorite_reactions[0], "\u{1F44D}");
    assert!(!fresh.drag_scroll_reversed);
    assert!(!fresh.compact_density);
    assert!(!fresh.minimize_to_tray);
    assert_eq!(fresh.drag_scroll_speed, 1.0);
    assert!(fresh.pinned_chats.is_empty());
    assert!(fresh.archived_chats.is_empty());
    assert!(fresh.hidden_messages.is_empty());
    assert!(fresh.deleted_messages.is_empty());
    assert!(fresh.notify_enabled);
    assert_eq!(fresh.notify_preview, "full");
    assert!(!fresh.notify_muted_chats);
    assert!(fresh.notify_sound);
    assert!(!fresh.notify_when_focused);
    assert!(fresh.auto_updates);
}

#[test]
fn every_default_is_written_out_by_name() {
    let dir = tempfile::tempdir().unwrap();
    SettingsStore::new(dir.path()).write(Map::new()).unwrap();
    let after = on_disk(dir.path());
    let keys: Vec<&str> = after
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "markReadOnOpen",
            "sendOnEnter",
            "theme",
            "textScale",
            "sidebarWidth",
            "windowBounds",
            "windowMaximized",
            "searchResultsBounds",
            "playerBounds",
            "viewerBounds",
            "muteUntil",
            "chatNotify",
            "exportPicturesInline",
            "favoriteReactions",
            "quietHoursEnabled",
            "quietHoursFrom",
            "quietHoursTo",
            "notifyPausedUntil",
            "reminders",
            "savedReplies",
            "scheduledMessages",
            "starredMessages",
            "snoozedUntil",
            "startWithWindows",
            "dragScrollReversed",
            "dragScrollSpeed",
            "compactDensity",
            "minimizeToTray",
            "pinnedChats",
            "archivedChats",
            "hiddenMessages",
            "deletedMessages",
            "notifyEnabled",
            "notifyPreview",
            "notifyMutedChats",
            "notifySound",
            "notifyWhenFocused",
            "autoUpdates"
        ]
    );
    assert_eq!(after["windowBounds"], Value::Null);
    assert_eq!(after["pinnedChats"], json!({}));
}

#[test]
fn a_corrupt_file_reads_as_the_defaults() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("settings.json"), "this is not json").unwrap();
    assert_eq!(SettingsStore::new(dir.path()).read(), Settings::default());
    fs::write(dir.path().join("settings.json"), "[1,2]").unwrap();
    assert_eq!(SettingsStore::new(dir.path()).read(), Settings::default());
}

#[test]
fn a_normal_setting_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let store = SettingsStore::new(dir.path());
    store
        .write(patch(json!({"theme": "dark", "textScale": 1.1})))
        .unwrap();
    let back = store.read();
    assert_eq!(back.theme, "dark");
    assert_eq!(back.text_scale, 1.1);
}

#[test]
fn a_save_leaves_no_temp_file_and_indents_by_two() {
    let dir = tempfile::tempdir().unwrap();
    let store = SettingsStore::new(dir.path());
    store.write(patch(json!({"theme": "dark"}))).unwrap();
    let names: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["settings.json"]);
    let text = fs::read_to_string(dir.path().join("settings.json")).unwrap();
    assert!(text.starts_with("{\n  \"markReadOnOpen\": true,"), "{text}");
}

#[test]
fn a_setting_of_the_wrong_type_reads_as_its_default() {
    let dir = tempfile::tempdir().unwrap();
    write_file(
        dir.path(),
        json!({"theme": 7, "sendOnEnter": "no", "sidebarWidth": 412, "pinnedChats": []}),
    );
    let read = SettingsStore::new(dir.path()).read();
    assert_eq!(read.theme, "system");
    assert!(read.send_on_enter);
    assert_eq!(read.sidebar_width, 412.0);
    assert!(read.pinned_chats.is_empty());
}

#[test]
fn pins_and_lists_are_read() {
    let dir = tempfile::tempdir().unwrap();
    write_file(
        dir.path(),
        json!({"pinnedChats": {"c1": true, "c2": false}, "archivedChats": ["n1"], "hiddenMessages": ["m1", "m2"]}),
    );
    let read = SettingsStore::new(dir.path()).read();
    assert_eq!(read.pinned_chats.get("c1"), Some(&json!(true)));
    assert_eq!(read.pinned_chats.get("c2"), Some(&json!(false)));
    assert_eq!(read.archived_chats, ["n1"]);
    assert_eq!(read.hidden_messages, ["m1", "m2"]);
}

#[test]
fn writes_from_two_threads_do_not_lose_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let store = std::sync::Arc::new(SettingsStore::new(dir.path()));
    let writers: Vec<_> = (0..4)
        .map(|writer| {
            let store = store.clone();
            std::thread::spawn(move || {
                for step in 0..40 {
                    let key = format!("key{writer}_{step}");
                    store.write(patch(json!({ key: step }))).unwrap();
                }
            })
        })
        .collect();
    for writer in writers {
        writer.join().unwrap();
    }
    let raw = store.raw();
    for writer in 0..4 {
        for step in 0..40 {
            let key = format!("key{writer}_{step}");
            assert_eq!(raw.get(&key), Some(&json!(step)), "{key} was lost");
        }
    }
}
