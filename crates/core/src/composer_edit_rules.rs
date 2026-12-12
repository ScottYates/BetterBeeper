//! Which of your messages can be edited, and why not when they cannot.
//!
//! Pressing Up in an empty composer opens your newest editable message. A
//! chat says whether it supports editing and for how long after sending. A
//! message can be edited when it is yours, confirmed by Beeper, not deleted
//! or hidden, has no attachment, and is inside the chat's edit window. When
//! nothing in the chat can be edited the composer says why, once, with the
//! reason that applies to most of your messages.

use crate::model::{Chat, Message};
pub use crate::send_status::confirmed_by_beeper;
use serde_json::Value;

/// `Number(value)` for the values a capabilities object holds.
fn js_number(value: &Value) -> Option<f64> {
    let number = match value {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) if s.trim().is_empty() => 0.0,
        Value::String(s) => s.trim().parse().ok()?,
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Null => 0.0,
        _ => return None,
    };
    number.is_finite().then_some(number)
}

fn capabilities(chat: &Chat) -> Option<&serde_json::Map<String, Value>> {
    chat.capabilities.as_ref().and_then(Value::as_object)
}

/// Whether the chat supports editing at all.
///
/// A chat with no capabilities object is assumed to: older bridges send
/// none. A chat that sends capabilities and leaves `edit` out does not.
pub fn chat_allows_edit(chat: &Chat) -> bool {
    let Some(caps) = capabilities(chat) else {
        return true;
    };
    match caps.get("edit") {
        None | Some(Value::Null) => false,
        Some(level) => js_number(level).is_some_and(|level| level >= 1.0),
    }
}

/// How long after sending a message can be edited, or nothing for no limit.
pub fn edit_max_age_seconds(chat: &Chat) -> Option<f64> {
    let seconds = js_number(capabilities(chat)?.get("editMaxAge")?)?;
    (seconds > 0.0).then_some(seconds)
}

/// Why a message cannot be edited.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Refusal {
    NoMessage,
    ChatCannotEdit,
    ChatReadOnly,
    NotMine,
    Deleted,
    Hidden,
    NotConfirmed,
    HasAttachment,
    NoTimestamp,
    TooOld,
    NoOwnMessages,
}

impl Refusal {
    /// The code the JavaScript used, which the composer's wording is keyed on.
    pub fn code(self) -> &'static str {
        match self {
            Refusal::NoMessage => "no-message",
            Refusal::ChatCannotEdit => "chat-cannot-edit",
            Refusal::ChatReadOnly => "chat-read-only",
            Refusal::NotMine => "not-mine",
            Refusal::Deleted => "deleted",
            Refusal::Hidden => "hidden",
            Refusal::NotConfirmed => "not-confirmed",
            Refusal::HasAttachment => "has-attachment",
            Refusal::NoTimestamp => "no-timestamp",
            Refusal::TooOld => "too-old",
            Refusal::NoOwnMessages => "no-own-messages",
        }
    }
}

/// Why this message cannot be edited, or nothing when it can.
pub fn message_edit_refusal(chat: &Chat, message: &Message, now_ms: i64) -> Option<Refusal> {
    if !chat_allows_edit(chat) {
        return Some(Refusal::ChatCannotEdit);
    }
    if chat.is_read_only {
        return Some(Refusal::ChatReadOnly);
    }
    if !message.is_sender {
        return Some(Refusal::NotMine);
    }
    if message.is_deleted {
        return Some(Refusal::Deleted);
    }
    if message.is_hidden {
        return Some(Refusal::Hidden);
    }
    if !confirmed_by_beeper(message) {
        return Some(Refusal::NotConfirmed);
    }
    if !message.attachments.is_empty() {
        return Some(Refusal::HasAttachment);
    }
    if let Some(max_age) = edit_max_age_seconds(chat) {
        let sent = message.ts();
        if sent == 0 {
            return Some(Refusal::NoTimestamp);
        }
        if (now_ms - sent) as f64 > max_age * 1000.0 {
            return Some(Refusal::TooOld);
        }
    }
    None
}

pub fn is_editable_message(chat: &Chat, message: &Message, now_ms: i64) -> bool {
    message_edit_refusal(chat, message, now_ms).is_none()
}

/// Your messages that are still there, oldest first. These are the ones the
/// Up arrow walks past.
pub fn own_messages(messages: &[Message]) -> Vec<&Message> {
    let mut own: Vec<&Message> = messages
        .iter()
        .filter(|m| m.is_sender && !m.is_deleted && !m.is_hidden)
        .collect();
    own.sort_by_key(|m| m.ts());
    own
}

/// The messages Up can open, oldest first.
pub fn editable_messages<'a>(
    chat: &Chat,
    messages: &'a [Message],
    now_ms: i64,
) -> Vec<&'a Message> {
    let mut editable: Vec<&Message> = messages
        .iter()
        .filter(|message| is_editable_message(chat, message, now_ms))
        .collect();
    editable.sort_by_key(|m| m.ts());
    editable
}

/// Why nothing in the chat can be edited.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatRefusal {
    pub code: Refusal,
    /// The newest message the reason applies to.
    pub message: Option<Message>,
    pub max_age_seconds: Option<f64>,
    pub newest_own_at: Option<i64>,
}

/// The one explanation for a chat where Up finds nothing, or nothing when
/// something can be edited.
///
/// The reason given is the one that applies to most of your messages. A tie
/// goes to the reason on your newest message.
pub fn chat_edit_refusal(chat: &Chat, messages: &[Message], now_ms: i64) -> Option<ChatRefusal> {
    let bare = |code| {
        Some(ChatRefusal {
            code,
            message: None,
            max_age_seconds: None,
            newest_own_at: None,
        })
    };
    if !chat_allows_edit(chat) {
        return bare(Refusal::ChatCannotEdit);
    }
    if chat.is_read_only {
        return bare(Refusal::ChatReadOnly);
    }
    let own = own_messages(messages);
    if own.is_empty() {
        return bare(Refusal::NoOwnMessages);
    }
    let reasons: Vec<Refusal> = own
        .iter()
        .map(|message| message_edit_refusal(chat, message, now_ms))
        .collect::<Option<_>>()?;

    let count = |reason: Refusal| reasons.iter().filter(|r| **r == reason).count();
    let newest = *reasons.last()?;
    let mut best = newest;
    for &reason in &reasons {
        if count(reason) > count(best) {
            best = reason;
        }
    }
    let shown = own
        .iter()
        .zip(&reasons)
        .rev()
        .find(|(_, reason)| **reason == best)
        .map(|(message, _)| (*message).clone());
    Some(ChatRefusal {
        code: best,
        newest_own_at: shown.as_ref().map(Message::ts),
        message: shown,
        max_age_seconds: edit_max_age_seconds(chat),
    })
}

/// The chat's edit window in words: "24 hours", "15 minutes". Empty when
/// there is no window.
pub fn edit_window_label(chat: &Chat) -> String {
    let Some(seconds) = edit_max_age_seconds(chat) else {
        return String::new();
    };
    let plural = |n: f64, unit: &str| format!("{n} {unit}{}", if n == 1.0 { "" } else { "s" });
    if seconds >= 3600.0 && seconds % 3600.0 == 0.0 {
        plural(seconds / 3600.0, "hour")
    } else {
        plural((seconds / 60.0).round().max(1.0), "minute")
    }
}

#[cfg(test)]
#[path = "rules_tests/composer_edit_rules.rs"]
mod tests;
