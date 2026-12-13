//! The message box: when a key sends, what is sent, and what is said
//! when a send goes wrong. It follows `sendCurrent` in the Electron app's
//! `thread.js`.

use bb_core::model::Chat;
use serde_json::{Value, json};

pub const PLACEHOLDER: &str = "Write a message\u{2026}";
pub const SEND_LABEL: &str = "Send";
pub const READ_ONLY_TEXT: &str = "This chat is read-only on Beeper";
/// The confirmation landed before the error did: the message went out.
pub const ARRIVED_TEXT: &str = "Beeper did not confirm the send, but the message arrived.";
/// No answer is not a failure: the message may be on its way.
pub const NO_ANSWER_TEXT: &str =
    "Beeper did not answer, so this may not have sent. The text is still in the message.";

/// The text that would be sent: trimmed, and nothing when it is empty.
pub fn sendable(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Whether Enter sends. Ctrl+Enter (Cmd on a Mac) always does. Plain
/// Enter does when the setting says so. With Shift it is a new line.
pub fn enter_sends(send_on_enter: bool, shift: bool, secondary: bool) -> bool {
    !shift && (send_on_enter || secondary)
}

/// Whether a failed send hands its text back to the box. After a
/// timeout or an unreachable Beeper the message may still go out, and
/// sending the same text again would double it.
pub fn should_restore(code: &str) -> bool {
    !matches!(code, "timeout" | "unreachable")
}

/// What is said about a failed send.
pub fn failure_text(code: &str, message: &str) -> String {
    if should_restore(code) {
        format!("Could not send: {message}")
    } else {
        NO_ANSWER_TEXT.to_owned()
    }
}

/// The id of a bubble shown before Beeper has answered.
pub fn txn_id(now_ms: i64, seq: u64) -> String {
    format!("~txn:local:{now_ms}:{seq}")
}

/// The bubble shown at once, before the round trip. Beeper can deliver
/// the real message while the answer is still on its way; a bubble added
/// afterwards would sit beside it on "sending" for good.
pub fn pending_message(
    chat: &Chat,
    self_user_id: Option<&str>,
    text: &str,
    reply_to: Option<&str>,
    id: &str,
    now_ms: i64,
) -> Value {
    let timestamp = chrono::DateTime::from_timestamp_millis(now_ms)
        .map(|at| at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .unwrap_or_default();
    let mut message = json!({
        "id": id,
        "chatID": chat.id,
        "accountID": chat.account_id,
        "senderID": self_user_id.unwrap_or("me"),
        "senderName": "You",
        "timestamp": timestamp,
        "sortKey": now_ms.to_string(),
        "type": "TEXT",
        "text": text,
        "isSender": true,
        "sendStatus": "pending",
        "attachments": [],
    });
    if let Some(reply_to) = reply_to {
        message["linkedMessageID"] = Value::from(reply_to);
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_text_with_something_in_it_is_sent() {
        assert_eq!(sendable("  hello \n"), Some("hello".into()));
        assert_eq!(sendable("two\nlines"), Some("two\nlines".into()));
        assert_eq!(sendable(""), None);
        assert_eq!(sendable(" \n\t "), None);
    }

    #[test]
    fn enter_sends_by_the_setting_and_ctrl_enter_always() {
        assert!(enter_sends(true, false, false));
        assert!(!enter_sends(true, true, false));
        assert!(!enter_sends(false, false, false));
        assert!(!enter_sends(false, true, false));
        assert!(enter_sends(false, false, true));
        // Shift makes a line, whatever else is held.
        assert!(!enter_sends(true, true, true));
        assert!(!enter_sends(false, true, true));
    }

    #[test]
    fn the_text_comes_back_only_when_the_send_surely_failed() {
        assert!(should_restore("http_500"));
        assert!(should_restore("http_403"));
        assert!(should_restore(""));
        assert!(!should_restore("timeout"));
        assert!(!should_restore("unreachable"));
        assert_eq!(
            failure_text("http_500", "Server said no"),
            "Could not send: Server said no"
        );
        assert_eq!(
            failure_text("timeout", "Beeper did not respond in time."),
            NO_ANSWER_TEXT
        );
    }

    #[test]
    fn the_bubble_shown_at_once_is_ours_and_pending() {
        let chat: Chat =
            serde_json::from_value(json!({"id": "c1", "accountID": "whatsapp"})).unwrap();
        let id = txn_id(1_800_000_000_123, 4);
        assert_eq!(id, "~txn:local:1800000000123:4");
        let message = pending_message(
            &chat,
            Some("@me:beeper"),
            "hi",
            None,
            &id,
            1_800_000_000_123,
        );
        assert_eq!(message["id"], id);
        assert_eq!(message["chatID"], "c1");
        assert_eq!(message["accountID"], "whatsapp");
        assert_eq!(message["senderID"], "@me:beeper");
        assert_eq!(message["text"], "hi");
        assert_eq!(message["isSender"], true);
        assert_eq!(message["sendStatus"], "pending");
        assert_eq!(message["timestamp"], "2027-01-15T08:00:00.123Z");
        assert_eq!(message["sortKey"], "1800000000123");
        assert!(message.get("linkedMessageID").is_none());
        let reply = pending_message(&chat, None, "hi", Some("m9"), &id, 0);
        assert_eq!(reply["senderID"], "me");
        assert_eq!(reply["linkedMessageID"], "m9");
        // The core reads it as a pending message of ours.
        let read: bb_core::model::Message = serde_json::from_value(message).unwrap();
        assert_eq!(
            bb_core::send_status::send_state(&read),
            bb_core::send_status::SendState::Pending
        );
    }
}
