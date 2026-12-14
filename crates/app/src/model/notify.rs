//! The desktop notification for a message. Whether one is shown and what
//! it says are the core's rules (`notify.js` in the Electron app); this
//! joins them to a frame from Beeper, as `wireNotifications` in `main.js`
//! does.

use bb_core::model::{Chat, Message};
use bb_core::notify::{NotifyInput, notification_body, should_notify};
use bb_core::settings::Settings;
use serde_json::Value;

/// The most a notification says, in UTF-16 units as the Electron app
/// counts them.
pub const BODY_LIMIT: usize = 160;

/// The title for a chat that has none.
pub const NO_TITLE: &str = "Beeper";

/// A notification to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    /// The chat a click on it opens.
    pub chat_id: String,
    pub title: String,
    pub body: String,
    /// No sound with it.
    pub silent: bool,
}

/// The message a frame is about: the first entry it names as new, or its
/// first entry.
pub fn entry_of(frame: &Value) -> Option<&Value> {
    let entries = frame.get("entries")?.as_array()?;
    // As the Electron app compares them: the entry's id as text against
    // the names as they came, so a name that is a number matches nothing.
    let named = |entry: &&Value| {
        let id = match entry.get("id") {
            Some(Value::String(id)) => id.clone(),
            Some(Value::Number(id)) => id.to_string(),
            _ => return false,
        };
        frame
            .get("ids")
            .and_then(Value::as_array)
            .is_some_and(|ids| ids.iter().any(|named| named.as_str() == Some(id.as_str())))
    };
    entries.iter().find(named).or_else(|| entries.first())
}

/// Whether there is no point in asking Beeper about the chat: the
/// notifications are off, or the user is looking at the window and has not
/// asked to be notified anyway.
pub fn skip_early(settings: &Settings, looking: bool) -> bool {
    !settings.notify_enabled || (looking && !settings.notify_when_focused)
}

/// The notification for a message, or nothing when the settings, the chat
/// or the message say there is none. `looking` is whether the window is in
/// front.
pub fn toast(
    chat_id: &str,
    chat: Option<&Chat>,
    entry: &Value,
    settings: &Settings,
    looking: bool,
) -> Option<Toast> {
    let message: Message = serde_json::from_value(entry.clone()).ok()?;
    let allowed = should_notify(NotifyInput {
        prefs: Some(settings),
        window_focused: looking,
        window_visible: looking,
        chat,
        message_is_own: message.is_sender,
    });
    if !allowed {
        return None;
    }
    let title = chat
        .and_then(|chat| chat.title.as_deref())
        .filter(|title| !title.is_empty())
        .unwrap_or(NO_TITLE);
    let body = notification_body(&message, &settings.notify_preview);
    Some(Toast {
        chat_id: chat_id.to_owned(),
        title: title.to_owned(),
        body: bb_core::jsstr::utf16_prefix(&body, BODY_LIMIT).to_owned(),
        silent: !settings.notify_sound,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn chat(value: Value) -> Chat {
        serde_json::from_value(value).unwrap()
    }

    fn settings(change: impl FnOnce(&mut Settings)) -> Settings {
        let mut settings = Settings::default();
        change(&mut settings);
        settings
    }

    #[test]
    fn a_frame_is_about_the_entry_it_names_as_new() {
        let frame = json!({"ids": ["m2"], "entries": [{"id": "m1"}, {"id": "m2"}]});
        assert_eq!(entry_of(&frame).unwrap()["id"], "m2");
        // An entry's id that is a number is read as text.
        let frame = json!({"ids": ["2"], "entries": [{"id": 1}, {"id": 2}]});
        assert_eq!(entry_of(&frame).unwrap()["id"], 2);
        // A name that is a number matches nothing, as in the Electron app.
        let frame = json!({"ids": [2], "entries": [{"id": "1"}, {"id": "2"}]});
        assert_eq!(entry_of(&frame).unwrap()["id"], "1");
        // No names, or none that match: the first entry.
        let frame = json!({"ids": ["zz"], "entries": [{"id": "m1"}, {"id": "m2"}]});
        assert_eq!(entry_of(&frame).unwrap()["id"], "m1");
        assert_eq!(
            entry_of(&json!({"entries": [{"id": "m1"}]})).unwrap()["id"],
            "m1"
        );
        assert!(entry_of(&json!({"entries": []})).is_none());
        assert!(entry_of(&json!({})).is_none());
    }

    #[test]
    fn a_message_from_someone_else_gets_a_notification() {
        let sam = chat(json!({"id": "c1", "title": "Sam"}));
        let entry = json!({"id": "m1", "senderName": "Sam", "text": "on my way"});
        let plain = Settings::default();
        assert_eq!(
            toast("c1", Some(&sam), &entry, &plain, false),
            Some(Toast {
                chat_id: "c1".into(),
                title: "Sam".into(),
                body: "Sam: on my way".into(),
                silent: false,
            })
        );
        // The sound setting and the preview setting.
        let quiet = settings(|s| {
            s.notify_sound = false;
            s.notify_preview = "none".into();
        });
        let shown = toast("c1", Some(&sam), &entry, &quiet, false).unwrap();
        assert_eq!((shown.body.as_str(), shown.silent), ("New message", true));
        // A chat without a title, or one Beeper did not give.
        let untitled = chat(json!({"id": "c1", "title": ""}));
        let shown = toast("c1", Some(&untitled), &entry, &plain, false).unwrap();
        assert_eq!(shown.title, "Beeper");
        assert_eq!(
            toast("c1", None, &entry, &plain, false).unwrap().title,
            "Beeper"
        );
    }

    #[test]
    fn the_settings_the_chat_and_the_sender_can_each_say_no() {
        let sam = chat(json!({"id": "c1", "title": "Sam"}));
        let entry = json!({"id": "m1", "senderName": "Sam", "text": "hi"});
        let plain = Settings::default();
        // Looking at the window.
        assert!(toast("c1", Some(&sam), &entry, &plain, true).is_none());
        let anyway = settings(|s| s.notify_when_focused = true);
        assert!(toast("c1", Some(&sam), &entry, &anyway, true).is_some());
        // Turned off.
        let off = settings(|s| s.notify_enabled = false);
        assert!(toast("c1", Some(&sam), &entry, &off, false).is_none());
        // A muted chat.
        let muted = chat(json!({"id": "c1", "title": "Sam", "isMuted": true}));
        assert!(toast("c1", Some(&muted), &entry, &plain, false).is_none());
        let muted_too = settings(|s| s.notify_muted_chats = true);
        assert!(toast("c1", Some(&muted), &entry, &muted_too, false).is_some());
        // The user's own message.
        let own = json!({"id": "m1", "text": "hi", "isSender": true});
        assert!(toast("c1", Some(&sam), &own, &plain, false).is_none());
    }

    #[test]
    fn a_long_message_is_cut_at_160() {
        let sam = chat(json!({"id": "c1", "title": "Sam"}));
        let entry = json!({"id": "m1", "text": "x".repeat(400)});
        let shown = toast("c1", Some(&sam), &entry, &Settings::default(), false).unwrap();
        assert_eq!(shown.body.len(), 160);
        // Counted as the Electron app counts: a character outside the
        // basic plane is two, and one that would be cut in half is left out.
        let wide = format!("{}\u{1F600}!", "x".repeat(159));
        let entry = json!({"id": "m1", "text": wide});
        let shown = toast("c1", Some(&sam), &entry, &Settings::default(), false).unwrap();
        assert_eq!(shown.body, "x".repeat(159));
    }

    #[test]
    fn the_early_check_saves_asking_about_the_chat() {
        let plain = Settings::default();
        assert!(!skip_early(&plain, false));
        assert!(skip_early(&plain, true));
        assert!(!skip_early(
            &settings(|s| s.notify_when_focused = true),
            true
        ));
        assert!(skip_early(&settings(|s| s.notify_enabled = false), false));
    }
}
