//! What the settings dialog shows and saves. Ported from `openSettings`,
//! `historyStatRow` and their helpers in `modals.js`.

use bb_core::events::EventStatus;
use bb_core::service::HistoryStatus;
use bb_core::settings::Settings;
use serde_json::{Map, Value};

use super::sidebar::live_label;
use super::theme::text_scale_from_setting;

pub const THEMES: [&str; 3] = ["system", "dark", "light"];

/// Which way a list goes when it is dragged with the right mouse button.
pub const DRAG_DIRECTIONS: [(&str, &str); 2] = [
    ("follow", "The list follows the pointer"),
    ("reverse", "The list goes against the pointer"),
];
/// How far a dragged list goes for the pointer's travel.
pub const DRAG_SPEEDS: [(f32, &str); 5] = [
    (0.5, "Half"),
    (1.0, "Normal"),
    (1.5, "1.5 times"),
    (2.0, "Double"),
    (3.0, "Triple"),
];
/// Who plays the videos, and under which licence, as About says it.
pub const MPV_NOTE: &str = "Videos are played by mpv (mpv.io), used as a library under the LGPL. A libmpv-2.dll placed beside the program is used in its place.";
pub const TRAY_LABEL: &str = "Minimize to the notification area";
pub const TRAY_HINT: &str = "Shows an icon beside the clock with the unread count. A minimized window leaves the taskbar; a click on the icon brings it back.";
pub const COMPACT_LABEL: &str = "Compact rows in the chat list and in chats";

pub const DRAG_HINT: &str = "Hold the right mouse button on a list and drag to scroll it.";

/// The speed a saved value stands for. A value that is no speed gives the
/// usual one.
pub fn drag_speed_from_setting(value: f64) -> f32 {
    if !value.is_finite() || value <= 0.0 {
        return 1.0;
    }
    (value as f32).clamp(0.25, 5.0)
}

/// What a notification may show, with the Electron app's wording.
pub const NOTIFY_PREVIEWS: [(&str, &str); 3] = [
    ("full", "Sender and message text"),
    ("sender", "Sender only"),
    ("none", "Nothing \u{2014} just \"New message\""),
];

pub const HISTORY_HINT: &str = "Every message you open is kept on this computer, so history survives a restart and search reaches further back than Beeper can. Beeper still decides what exists.";
pub const DELETED_HINT: &str = "Deleting on this device removes a message from this app only; Beeper keeps it. Clearing the list makes those messages visible again.";
pub const UPDATES_HINT: &str = "Once a day. When a newer build is found, a bar at the top links to its download page. Nothing is downloaded by itself.";
pub const NOTIFY_PENDING_HINT: &str = "Notifications are not in this build yet. These choices are saved and shared with the Electron app's format.";

/// The choices in the dialog before they are saved.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub theme: String,
    pub text_scale: f32,
    pub send_on_enter: bool,
    pub mark_read_on_open: bool,
    pub notify_enabled: bool,
    pub notify_preview: String,
    pub notify_muted_chats: bool,
    pub notify_sound: bool,
    pub notify_when_focused: bool,
    pub auto_updates: bool,
    pub drag_reversed: bool,
    pub drag_speed: f32,
    pub compact: bool,
    pub tray: bool,
    pub autostart: bool,
    pub export_inline: bool,
    pub quiet_enabled: bool,
    pub quiet_from: String,
    pub quiet_to: String,
    pub favourites: Vec<String>,
}

impl Draft {
    pub fn from_settings(settings: &Settings) -> Draft {
        let known = |value: &str, among: &[&str], otherwise: &str| {
            if among.contains(&value) {
                value.to_owned()
            } else {
                otherwise.to_owned()
            }
        };
        Draft {
            theme: known(&settings.theme, &THEMES, "system"),
            text_scale: text_scale_from_setting(settings.text_scale),
            send_on_enter: settings.send_on_enter,
            mark_read_on_open: settings.mark_read_on_open,
            notify_enabled: settings.notify_enabled,
            notify_preview: known(
                &settings.notify_preview,
                &NOTIFY_PREVIEWS.map(|(value, _)| value),
                "full",
            ),
            notify_muted_chats: settings.notify_muted_chats,
            notify_sound: settings.notify_sound,
            notify_when_focused: settings.notify_when_focused,
            auto_updates: settings.auto_updates,
            drag_reversed: settings.drag_scroll_reversed,
            drag_speed: drag_speed_from_setting(settings.drag_scroll_speed),
            compact: settings.compact_density,
            tray: settings.minimize_to_tray,
            autostart: settings.start_with_windows,
            export_inline: settings.export_pictures_inline,
            quiet_enabled: settings.quiet_hours_enabled,
            // Hours that cannot be read are shown as the usual ones.
            quiet_from: crate::model::quiet::minutes(&settings.quiet_hours_from)
                .map_or_else(|| "22:00".to_owned(), crate::model::quiet::clock),
            quiet_to: crate::model::quiet::minutes(&settings.quiet_hours_to)
                .map_or_else(|| "07:00".to_owned(), crate::model::quiet::clock),
            favourites: crate::model::quick_reactions::cleaned(&settings.favorite_reactions),
        }
    }

    /// The settings the Save button writes: the same ten keys as the
    /// Electron app, so the two apps read each other's files, and the
    /// ones only this app has: two for scrolling by a drag, and the
    /// compact rows.
    pub fn patch(&self) -> Map<String, Value> {
        let mut patch = Map::new();
        // Kept to two decimals: 1.15 as f32 is not exactly 1.15 as f64.
        let scale = (f64::from(self.text_scale) * 100.0).round() / 100.0;
        patch.insert("theme".into(), Value::from(self.theme.clone()));
        patch.insert("textScale".into(), Value::from(scale));
        patch.insert("sendOnEnter".into(), Value::from(self.send_on_enter));
        patch.insert("markReadOnOpen".into(), Value::from(self.mark_read_on_open));
        patch.insert("notifyEnabled".into(), Value::from(self.notify_enabled));
        patch.insert(
            "notifyPreview".into(),
            Value::from(self.notify_preview.clone()),
        );
        patch.insert(
            "notifyMutedChats".into(),
            Value::from(self.notify_muted_chats),
        );
        patch.insert("notifySound".into(), Value::from(self.notify_sound));
        patch.insert(
            "notifyWhenFocused".into(),
            Value::from(self.notify_when_focused),
        );
        patch.insert("autoUpdates".into(), Value::from(self.auto_updates));
        patch.insert("dragScrollReversed".into(), Value::from(self.drag_reversed));
        let speed = (f64::from(self.drag_speed) * 100.0).round() / 100.0;
        patch.insert("dragScrollSpeed".into(), Value::from(speed));
        patch.insert("compactDensity".into(), Value::from(self.compact));
        patch.insert("minimizeToTray".into(), Value::from(self.tray));
        patch.insert(
            crate::model::autostart::KEY.into(),
            Value::from(self.autostart),
        );
        patch.insert(
            crate::model::export::INLINE_KEY.into(),
            Value::from(self.export_inline),
        );
        patch.insert(
            crate::model::quiet::ENABLED_KEY.into(),
            Value::from(self.quiet_enabled),
        );
        patch.insert(
            crate::model::quiet::FROM_KEY.into(),
            Value::from(self.quiet_from.clone()),
        );
        patch.insert(
            crate::model::quiet::TO_KEY.into(),
            Value::from(self.quiet_to.clone()),
        );
        patch.insert(
            crate::model::quick_reactions::KEY.into(),
            Value::from(self.favourites.clone()),
        );
        patch
    }
}

impl Draft {
    /// The settings Save writes: only what was changed in the dialog
    /// since it opened as `opened`. A setting changed elsewhere in the
    /// meantime is left as it is.
    pub fn patch_since(&self, opened: &Draft) -> Map<String, Value> {
        let before = opened.patch();
        self.patch()
            .into_iter()
            .filter(|(key, value)| before.get(key) != Some(value))
            .collect()
    }
}

fn plural(count: u64, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

pub fn bytes_label(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let n = bytes as f64;
    if n < KB {
        format!("{bytes} B")
    } else if n < KB * KB {
        format!("{:.1} KB", n / KB)
    } else if n < KB * KB * KB {
        format!("{:.1} MB", n / KB / KB)
    } else {
        format!("{:.2} GB", n / KB / KB / KB)
    }
}

/// The rows of the History section, label and value.
pub fn history_rows(status: &HistoryStatus) -> Vec<(&'static str, String)> {
    let syncing = if status.running > 0 {
        "Fetching older messages\u{2026}".to_owned()
    } else if status.queued > 0 {
        format!("{} queued", plural(status.queued as u64, "chat"))
    } else {
        "Up to date".to_owned()
    };
    vec![
        (
            "Stored",
            format!(
                "{} in {}",
                plural(status.stats.messages, "message"),
                plural(status.stats.chats, "chat")
            ),
        ),
        ("Database", bytes_label(status.stats.bytes)),
        (
            "Attachments",
            if status.media_count > 0 {
                format!(
                    "{}, {}",
                    plural(status.media_count, "file"),
                    bytes_label(status.media_bytes)
                )
            } else {
                "None yet".to_owned()
            },
        ),
        ("Status", syncing),
    ]
}

pub fn deleted_count_text(count: usize) -> String {
    if count == 0 {
        "None".to_owned()
    } else {
        format!("{count} hidden on this device")
    }
}

/// What the toast says after the deleted list is cleared.
pub fn restored_text(count: usize) -> String {
    format!("{} shown again", plural(count as u64, "message"))
}

pub fn version_label(version: &str) -> String {
    let version = version.trim();
    if version.is_empty() {
        format!("{} (version unknown)", crate::PRODUCT)
    } else {
        format!("{} {version}", crate::PRODUCT)
    }
}

/// The Connection section's line: where Beeper is, and how the live
/// stream is doing, with its reason when it is not live.
pub fn connection_line(
    base_url: &str,
    beeper_version: Option<&str>,
    status: EventStatus,
    detail: &str,
) -> String {
    let beeper = match beeper_version.filter(|v| !v.is_empty()) {
        Some(version) => format!("Beeper {version} at {base_url}"),
        None => format!("Beeper at {base_url}"),
    };
    let live = live_label(status);
    if detail.is_empty() {
        format!("{beeper} \u{b7} live updates: {live}")
    } else {
        format!("{beeper} \u{b7} live updates: {live} ({detail})")
    }
}

#[cfg(test)]
mod tests {
    use bb_core::history::Stats;

    use super::*;

    #[test]
    fn compact_rows_are_read_and_saved() {
        let settings = Settings {
            compact_density: true,
            ..Settings::default()
        };
        let mut draft = Draft::from_settings(&settings);
        assert!(draft.compact);
        let opened = draft.clone();
        draft.compact = false;
        let patch = draft.patch_since(&opened);
        assert_eq!(patch.len(), 1);
        assert_eq!(patch["compactDensity"], false);
        assert!(!Draft::from_settings(&Settings::default()).compact);
        // The same for the icon in the notification area.
        let settings = Settings {
            minimize_to_tray: true,
            ..Settings::default()
        };
        let mut draft = Draft::from_settings(&settings);
        assert!(draft.tray);
        let opened = draft.clone();
        draft.tray = false;
        assert_eq!(draft.patch_since(&opened)["minimizeToTray"], false);
        assert!(!Draft::from_settings(&Settings::default()).tray);
        // And for starting at sign-in.
        let settings = Settings {
            start_with_windows: true,
            ..Settings::default()
        };
        let mut draft = Draft::from_settings(&settings);
        assert!(draft.autostart);
        let opened = draft.clone();
        draft.autostart = false;
        assert_eq!(draft.patch_since(&opened)["startWithWindows"], false);
        assert!(!Draft::from_settings(&Settings::default()).autostart);
        // And for pictures inside an exported page.
        let settings = Settings {
            export_pictures_inline: true,
            ..Settings::default()
        };
        let mut draft = Draft::from_settings(&settings);
        assert!(draft.export_inline);
        let opened = draft.clone();
        draft.export_inline = false;
        assert_eq!(draft.patch_since(&opened)["exportPicturesInline"], false);
        assert!(!Draft::from_settings(&Settings::default()).export_inline);
        // Quiet hours: turned on and moved.
        let opened = Draft::from_settings(&Settings::default());
        assert_eq!(
            (
                opened.quiet_enabled,
                opened.quiet_from.as_str(),
                opened.quiet_to.as_str()
            ),
            (false, "22:00", "07:00")
        );
        let mut draft = opened.clone();
        draft.quiet_enabled = true;
        draft.quiet_from = crate::model::quiet::stepped(&draft.quiet_from, 30);
        let patch = draft.patch_since(&opened);
        assert_eq!(patch["quietHoursEnabled"], true);
        assert_eq!(patch["quietHoursFrom"], "22:30");
        assert!(!patch.contains_key("quietHoursTo"));
        // The favourite reactions: one taken off and one put on.
        assert_eq!(opened.favourites.len(), 6);
        let mut draft = opened.clone();
        draft.favourites = crate::model::quick_reactions::removed(&draft.favourites, "\u{1F44D}");
        draft.favourites =
            crate::model::quick_reactions::added(&draft.favourites, "\u{1F9E1}").unwrap();
        let patch = draft.patch_since(&opened);
        assert_eq!(patch["favoriteReactions"].as_array().unwrap().len(), 6);
        assert_eq!(patch["favoriteReactions"][5], "\u{1F9E1}");
    }

    #[test]
    fn the_drag_settings_are_read_kept_in_bounds_and_saved() {
        let settings = Settings {
            drag_scroll_reversed: true,
            drag_scroll_speed: 2.0,
            ..Settings::default()
        };
        let mut draft = Draft::from_settings(&settings);
        assert!(draft.drag_reversed);
        assert_eq!(draft.drag_speed, 2.0);
        let opened = draft.clone();
        draft.drag_reversed = false;
        draft.drag_speed = 0.5;
        let patch = draft.patch_since(&opened);
        assert_eq!(patch.len(), 2);
        assert_eq!(patch["dragScrollReversed"], false);
        assert_eq!(patch["dragScrollSpeed"], 0.5);
        // A speed that is no speed gives the usual one; an extreme one is
        // held to what can still be used.
        assert_eq!(drag_speed_from_setting(0.0), 1.0);
        assert_eq!(drag_speed_from_setting(-3.0), 1.0);
        assert_eq!(drag_speed_from_setting(f64::NAN), 1.0);
        assert_eq!(drag_speed_from_setting(0.01), 0.25);
        assert_eq!(drag_speed_from_setting(99.0), 5.0);
        assert_eq!(drag_speed_from_setting(1.5), 1.5);
    }

    #[test]
    fn the_draft_starts_from_the_saved_settings_and_saves_its_twelve_keys() {
        let settings = Settings {
            theme: "light".into(),
            text_scale: 1.15,
            notify_preview: "sender".into(),
            auto_updates: false,
            ..Settings::default()
        };
        let draft = Draft::from_settings(&settings);
        assert_eq!((draft.theme.as_str(), draft.text_scale), ("light", 1.15));
        let patch = draft.patch();
        let mut keys: Vec<&str> = patch.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "autoUpdates",
                "compactDensity",
                "dragScrollReversed",
                "dragScrollSpeed",
                "exportPicturesInline",
                "favoriteReactions",
                "markReadOnOpen",
                "minimizeToTray",
                "notifyEnabled",
                "notifyMutedChats",
                "notifyPreview",
                "notifySound",
                "notifyWhenFocused",
                "quietHoursEnabled",
                "quietHoursFrom",
                "quietHoursTo",
                "sendOnEnter",
                "startWithWindows",
                "textScale",
                "theme",
            ]
        );
        assert_eq!(patch["textScale"], 1.15);
        assert_eq!(patch["theme"], "light");
        assert_eq!(patch["notifyPreview"], "sender");
        assert_eq!(patch["autoUpdates"], false);
        assert_eq!(patch["sendOnEnter"], settings.send_on_enter);
    }

    #[test]
    fn values_the_dialog_does_not_offer_fall_back_to_the_defaults() {
        let settings = Settings {
            theme: "solarized".into(),
            notify_preview: "everything".into(),
            text_scale: f64::NAN,
            ..Settings::default()
        };
        let draft = Draft::from_settings(&settings);
        assert_eq!(draft.theme, "system");
        assert_eq!(draft.notify_preview, "full");
        assert_eq!(draft.text_scale, 1.0);
    }

    #[test]
    fn history_rows_read_as_in_the_electron_app() {
        let status = |messages, chats, running, queued, media_count| HistoryStatus {
            stats: Stats {
                messages,
                chats,
                bytes: 5 * 1024 * 1024,
            },
            running,
            queued,
            media_bytes: 2048,
            media_count,
        };
        assert_eq!(
            history_rows(&status(1, 1, 0, 0, 0)),
            vec![
                ("Stored", "1 message in 1 chat".to_owned()),
                ("Database", "5.0 MB".to_owned()),
                ("Attachments", "None yet".to_owned()),
                ("Status", "Up to date".to_owned()),
            ]
        );
        let busy = history_rows(&status(1200, 14, 2, 3, 1));
        assert_eq!(busy[0].1, "1200 messages in 14 chats");
        assert_eq!(busy[2].1, "1 file, 2.0 KB");
        assert_eq!(busy[3].1, "Fetching older messages\u{2026}");
        assert_eq!(history_rows(&status(0, 0, 0, 1, 2))[3].1, "1 chat queued");
        assert_eq!(history_rows(&status(0, 0, 0, 4, 2))[3].1, "4 chats queued");
    }

    #[test]
    fn sizes_counts_and_versions() {
        assert_eq!(bytes_label(0), "0 B");
        assert_eq!(bytes_label(1023), "1023 B");
        assert_eq!(bytes_label(1536), "1.5 KB");
        assert_eq!(bytes_label(3 * 1024 * 1024 * 1024), "3.00 GB");
        assert_eq!(deleted_count_text(0), "None");
        assert_eq!(deleted_count_text(3), "3 hidden on this device");
        assert_eq!(restored_text(1), "1 message shown again");
        assert_eq!(restored_text(4), "4 messages shown again");
        assert_eq!(version_label("2.0.0-rc.2"), "Better Beeper Rust 2.0.0-rc.2");
        assert_eq!(version_label("  "), "Better Beeper Rust (version unknown)");
    }

    #[test]
    fn the_connection_line_says_where_beeper_is_and_why_live_updates_are_down() {
        assert_eq!(
            connection_line(
                "http://localhost:23373",
                Some("4.2.557"),
                EventStatus::Ready,
                ""
            ),
            "Beeper 4.2.557 at http://localhost:23373 \u{b7} live updates: live"
        );
        assert_eq!(
            connection_line(
                "http://localhost:23373",
                None,
                EventStatus::Reconnecting,
                "HTTP error: 403 Forbidden"
            ),
            "Beeper at http://localhost:23373 \u{b7} live updates: reconnecting\u{2026} (HTTP error: 403 Forbidden)"
        );
    }

    #[test]
    fn save_writes_only_what_the_dialog_changed() {
        let opened = Draft::from_settings(&bb_core::settings::Settings::default());
        assert!(opened.patch_since(&opened).is_empty());
        let mut draft = opened.clone();
        draft.theme = "light".into();
        draft.notify_sound = !draft.notify_sound;
        let patch = draft.patch_since(&opened);
        assert_eq!(patch.len(), 2, "{patch:?}");
        assert_eq!(patch["theme"], "light");
        assert_eq!(patch["notifySound"], draft.notify_sound);
    }
}
