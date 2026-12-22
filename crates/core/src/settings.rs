//! Preferences, in the same `settings.json` the Electron app writes.
//!
//! The file is forward compatible by construction. The app writes the whole
//! file, so a build that rewrote it from its own defaults alone would destroy
//! settings written by a newer one. A key this build does not know is carried
//! through a save untouched.
//!
//! The one exception is the retired keys. An older build's assistant stored
//! an API key here, encrypted where it could and in the clear where it could
//! not. Nothing reads those keys any more, so they are dropped on every read
//! and removed from the file on every save, by name.

use crate::Result;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use std::fs;
use std::path::{Path, PathBuf};

/// Keys the removed assistant used to write. `apiKey` was a real secret.
///
/// The list is explicit. Stripping anything not in the defaults would also
/// throw away settings written by a newer build, which is a worse failure
/// than leaving a stale model name on disk.
pub const RETIRED: [&str; 8] = [
    "apiKeyEnc",
    "apiKey",
    "hasApiKey",
    "model",
    "provider",
    "baseUrl",
    "baseUrlOverride",
    "maxTokens",
];

/// The defaults, in the order the Electron app writes them.
fn defaults() -> Map<String, Value> {
    let value = json!({
        "markReadOnOpen": true,
        "sendOnEnter": true,
        "theme": "system",
        // Text size, as a scale factor. 1 is the size the UI was designed at.
        "textScale": 1,
        "sidebarWidth": 300,
        "windowBounds": null,
        // The bounds alone are not enough: they are the pre-maximize rectangle.
        "windowMaximized": false,
        // Where the search results window was last left.
        "searchResultsBounds": null,
        // Where the video player's window was last left.
        "playerBounds": null,
        // Where the picture viewer's window was last left.
        "viewerBounds": null,
        // When a chat that was muted for a time is unmuted again: chat
        // id to the moment, in milliseconds since 1970.
        "muteUntil": {},
        // What a chat notifies of, where that is not everything: chat id
        // to "mentions", "quiet" or "off".
        "chatNotify": {},
        // An exported page holds the chat's pictures itself, not in a
        // folder beside it.
        "exportPicturesInline": false,
        // The reactions given with Alt+1 to Alt+9, in the order of
        // their keys.
        "favoriteReactions": ["\u{1F44D}", "\u{2764}\u{FE0F}", "\u{1F602}", "\u{1F389}", "\u{1F440}", "\u{1F64F}"],
        // A part of each day with no notifications, and the end of a
        // pause asked for by hand.
        "quietHoursEnabled": false,
        "quietHoursFrom": "22:00",
        "quietHoursTo": "07:00",
        "notifyPausedUntil": 0,
        // Reminders about messages: the chat, the message and when.
        "reminders": [],
        // Short texts kept to be put in the message box.
        "savedReplies": [],
        // Messages written now and sent later: the chat, the text, when.
        "scheduledMessages": [],
        // Messages marked to be found again.
        "starredMessages": [],
        // Chats kept out of the list until a time: chat id to its end.
        "snoozedUntil": {},
        // Start the app when the user signs in to Windows.
        "startWithWindows": false,
        // Scrolling a list by holding the right mouse button and dragging.
        // Reversed: the list goes against the pointer, as under a scroll
        // bar's thumb. The speed multiplies how far it goes.
        "dragScrollReversed": false,
        "dragScrollSpeed": 1,
        // Less room around the rows of the chat list and the messages.
        "compactDensity": false,
        // An icon in the notification area; a minimized window goes there
        // and leaves the taskbar.
        "minimizeToTray": false,
        // chatID -> the user's pin choice. Beeper accepts isPinned and drops
        // it, so the choice is kept here.
        "pinnedChats": {},
        // chatIDs archived in this app where Beeper ignored the request.
        "archivedChats": [],
        // messageIDs hidden or deleted for this user only. Beeper is never told.
        "hiddenMessages": [],
        "deletedMessages": [],
        "notifyEnabled": true,
        // "full" = sender and message text, "sender" = who wrote, "none" = "New message"
        "notifyPreview": "full",
        "notifyMutedChats": false,
        "notifySound": true,
        "notifyWhenFocused": false,
        // Check for a newer release once a day and ask before downloading.
        "autoUpdates": true,
    });
    match value {
        Value::Object(map) => map,
        _ => unreachable!("the defaults are an object"),
    }
}

/// The settings as the app reads them.
///
/// A value of the wrong type reads as its default. Keys this build does not
/// know are in `extra`.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub mark_read_on_open: bool,
    pub send_on_enter: bool,
    /// `system`, `dark` or `light`.
    pub theme: String,
    pub text_scale: f64,
    pub sidebar_width: f64,
    pub window_bounds: Option<Value>,
    pub window_maximized: bool,
    pub search_results_bounds: Option<Value>,
    pub player_bounds: Option<Value>,
    pub viewer_bounds: Option<Value>,
    pub mute_until: Map<String, Value>,
    pub start_with_windows: bool,
    pub chat_notify: Map<String, Value>,
    pub export_pictures_inline: bool,
    pub favorite_reactions: Vec<String>,
    pub quiet_hours_enabled: bool,
    pub quiet_hours_from: String,
    pub quiet_hours_to: String,
    pub notify_paused_until: i64,
    pub reminders: Vec<Value>,
    pub snoozed_until: Map<String, Value>,
    pub saved_replies: Vec<String>,
    pub scheduled_messages: Vec<Value>,
    pub starred_messages: Vec<Value>,
    pub drag_scroll_reversed: bool,
    pub drag_scroll_speed: f64,
    pub compact_density: bool,
    pub minimize_to_tray: bool,
    pub pinned_chats: Map<String, Value>,
    pub archived_chats: Vec<String>,
    pub hidden_messages: Vec<String>,
    pub deleted_messages: Vec<String>,
    pub notify_enabled: bool,
    /// `full`, `sender` or `none`.
    pub notify_preview: String,
    pub notify_muted_chats: bool,
    pub notify_sound: bool,
    pub notify_when_focused: bool,
    pub auto_updates: bool,
    pub extra: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings::from_map(defaults())
    }
}

impl Settings {
    /// Reads the typed view out of a settings object already merged over the
    /// defaults.
    fn from_map(mut map: Map<String, Value>) -> Self {
        let fallback = defaults();
        let mut take = |key: &str| -> (Value, Value) {
            let stored = map.remove(key).unwrap_or(Value::Null);
            (stored, fallback.get(key).cloned().unwrap_or(Value::Null))
        };
        fn pick<T: DeserializeOwned>((stored, fallback): (Value, Value)) -> T {
            serde_json::from_value(stored)
                .or_else(|_| serde_json::from_value(fallback))
                .expect("every default deserializes as its own type")
        }
        fn nullable((stored, _): (Value, Value)) -> Option<Value> {
            (!stored.is_null()).then_some(stored)
        }
        Settings {
            mark_read_on_open: pick(take("markReadOnOpen")),
            send_on_enter: pick(take("sendOnEnter")),
            theme: pick(take("theme")),
            text_scale: pick(take("textScale")),
            sidebar_width: pick(take("sidebarWidth")),
            window_bounds: nullable(take("windowBounds")),
            window_maximized: pick(take("windowMaximized")),
            search_results_bounds: nullable(take("searchResultsBounds")),
            player_bounds: nullable(take("playerBounds")),
            viewer_bounds: nullable(take("viewerBounds")),
            mute_until: pick(take("muteUntil")),
            start_with_windows: pick(take("startWithWindows")),
            chat_notify: pick(take("chatNotify")),
            export_pictures_inline: pick(take("exportPicturesInline")),
            favorite_reactions: pick(take("favoriteReactions")),
            quiet_hours_enabled: pick(take("quietHoursEnabled")),
            quiet_hours_from: pick(take("quietHoursFrom")),
            quiet_hours_to: pick(take("quietHoursTo")),
            notify_paused_until: pick(take("notifyPausedUntil")),
            reminders: pick(take("reminders")),
            snoozed_until: pick(take("snoozedUntil")),
            saved_replies: pick(take("savedReplies")),
            scheduled_messages: pick(take("scheduledMessages")),
            starred_messages: pick(take("starredMessages")),
            drag_scroll_reversed: pick(take("dragScrollReversed")),
            drag_scroll_speed: pick(take("dragScrollSpeed")),
            compact_density: pick(take("compactDensity")),
            minimize_to_tray: pick(take("minimizeToTray")),
            pinned_chats: pick(take("pinnedChats")),
            archived_chats: pick(take("archivedChats")),
            hidden_messages: pick(take("hiddenMessages")),
            deleted_messages: pick(take("deletedMessages")),
            notify_enabled: pick(take("notifyEnabled")),
            notify_preview: pick(take("notifyPreview")),
            notify_muted_chats: pick(take("notifyMutedChats")),
            notify_sound: pick(take("notifySound")),
            notify_when_focused: pick(take("notifyWhenFocused")),
            auto_updates: pick(take("autoUpdates")),
            extra: map,
        }
    }
}

/// `settings.json` in a data folder.
pub struct SettingsStore {
    file: PathBuf,
    /// Held across a write, so two writers cannot lose each other's change
    /// or share the temporary file.
    writing: std::sync::Mutex<()>,
}

impl SettingsStore {
    pub fn new(dir: &Path) -> Self {
        SettingsStore {
            file: dir.join("settings.json"),
            writing: std::sync::Mutex::new(()),
        }
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// The file exactly as stored, including keys nothing reads any more.
    /// Anything that cannot be read as a JSON object is an empty one.
    pub fn raw(&self) -> Map<String, Value> {
        fs::read_to_string(&self.file)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|value| match value {
                Value::Object(map) => Some(map),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// The stored settings over the defaults, without the retired keys.
    fn merged(&self) -> Map<String, Value> {
        let mut merged = defaults();
        for (key, value) in self.raw() {
            if !RETIRED.contains(&key.as_str()) {
                merged.insert(key, value);
            }
        }
        merged
    }

    pub fn read(&self) -> Settings {
        Settings::from_map(self.merged())
    }

    /// Applies `patch` and writes the whole file, through a temporary file
    /// and a rename so a crash cannot leave half a file behind.
    pub fn write(&self, patch: Map<String, Value>) -> Result<Settings> {
        let _writing = self
            .writing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut payload = self.merged();
        for (key, value) in patch {
            payload.insert(key, value);
        }

        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = self.file.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(&Value::Object(payload))?)?;
        fs::rename(&tmp, &self.file)?;

        Ok(self.read())
    }
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
