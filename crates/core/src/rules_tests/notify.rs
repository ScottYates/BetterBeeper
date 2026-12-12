use super::*;
use serde_json::{Value, json};

fn chat(muted: bool) -> Chat {
    serde_json::from_value(json!({"title": "Mike", "isMuted": muted})).unwrap()
}

/// Whether a notification shows, with the window in the background unless
/// `focused`, and `change` applied to the default preferences.
fn notifies(focused: bool, muted: bool, own: bool, change: impl FnOnce(&mut Settings)) -> bool {
    let mut prefs = Settings::default();
    change(&mut prefs);
    let chat = chat(muted);
    should_notify(NotifyInput {
        prefs: Some(&prefs),
        window_focused: focused,
        window_visible: true,
        chat: Some(&chat),
        message_is_own: own,
    })
}

#[test]
fn notifications_off_means_none() {
    assert!(!notifies(false, false, false, |p| p.notify_enabled = false));
    assert!(!notifies(true, false, false, |p| {
        p.notify_enabled = false;
        p.notify_when_focused = true;
    }));
}

#[test]
fn a_message_in_the_background_notifies() {
    assert!(notifies(false, false, false, |_| {}));
}

#[test]
fn a_focused_window_notifies_only_on_opt_in() {
    assert!(!notifies(true, false, false, |_| {}));
    assert!(notifies(true, false, false, |p| p.notify_when_focused = true));
}

#[test]
fn a_focused_but_hidden_window_is_not_being_looked_at() {
    let prefs = Settings::default();
    assert!(should_notify(NotifyInput {
        prefs: Some(&prefs),
        window_focused: true,
        window_visible: false,
        chat: None,
        message_is_own: false,
    }));
}

#[test]
fn a_muted_chat_notifies_only_on_opt_in() {
    assert!(!notifies(false, true, false, |_| {}));
    assert!(notifies(false, true, false, |p| p.notify_muted_chats = true));
}

#[test]
fn your_own_message_is_suppressed() {
    assert!(!notifies(false, false, true, |_| {}));
    assert!(!notifies(true, false, true, |p| p.notify_when_focused = true));
}

#[test]
fn no_prefs_at_all_means_none() {
    assert!(!should_notify(NotifyInput {
        prefs: None,
        window_focused: false,
        window_visible: true,
        chat: None,
        message_is_own: false,
    }));
}

fn body(entry: Value, mode: &str) -> String {
    notification_body(&serde_json::from_value(entry).unwrap(), mode)
}

#[test]
fn the_body_follows_the_preview_mode() {
    let entry = json!({"senderName": "Mike Fazio", "text": "see you at 6"});
    assert_eq!(body(entry.clone(), "full"), "Mike Fazio: see you at 6");
    assert_eq!(body(entry.clone(), "sender"), "Mike Fazio");
    assert_eq!(body(entry, "none"), "New message");
}

#[test]
fn your_own_message_drops_the_name() {
    assert_eq!(
        body(
            json!({"isSender": true, "text": "ok", "senderName": "Me"}),
            "full"
        ),
        "ok"
    );
}

#[test]
fn attachments_are_counted_and_the_type_is_the_last_resort() {
    assert_eq!(
        body(
            json!({"senderName": "Mike", "attachments": [{}, {}, {}]}),
            "full"
        ),
        "Mike: 3 attachments"
    );
    assert_eq!(
        body(json!({"senderName": "Mike", "attachments": [{}]}), "full"),
        "Mike: 1 attachment"
    );
    assert_eq!(
        body(json!({"senderName": "Mike", "type": "IMAGE"}), "full"),
        "Mike: image"
    );
}

#[test]
fn nothing_to_say_is_a_new_message() {
    assert_eq!(body(json!({}), "full"), "New message");
    assert_eq!(body(json!({}), "sender"), "New message");
    assert_eq!(body(json!({"senderName": "Mike"}), "full"), "Mike");
}
