//! Keeping the sidebar's preview line current when a chat changes.
//!
//! The chat list and search endpoints carry a `preview` message on each
//! chat. `GET /v1/chats/{chatID}` answers with the plain chat, which has no
//! `preview` at all. So a refresh after a `message.upserted` frame merged a
//! preview-less object over the cached chat and left the old preview in
//! place, and the row kept showing the previous message. The merge here puts
//! the frame's newest message in as the preview, explicitly.

use crate::model::{Chat, Message, spread};
use serde_json::Value;

/// What messages are ordered by: `sortKey`, or the timestamp without one.
/// Compared as text, as Beeper intends for sort keys.
pub fn message_order_key(message: &Message) -> String {
    let sort_key = match &message.sort_key {
        Some(Value::String(key)) if !key.is_empty() => Some(key.clone()),
        Some(Value::Number(n)) if n.as_f64() != Some(0.0) => Some(n.to_string()),
        _ => None,
    };
    sort_key
        .or_else(|| message.timestamp.as_ref().map(|t| t.as_js_string()))
        .unwrap_or_default()
}

/// The newest message in an event frame that can be shown as a preview.
///
/// Entries arrive in no particular order, so position says nothing about
/// recency. Deleted and hidden messages are not previewed.
pub fn newest_preview_entry(frame: &Value) -> Option<Message> {
    let mut newest: Option<Message> = None;
    for entry in frame.get("entries").and_then(Value::as_array)? {
        let Ok(entry) = serde_json::from_value::<Message>(entry.clone()) else {
            continue;
        };
        if entry.id.is_empty() || entry.is_deleted || entry.is_hidden {
            continue;
        }
        let newer = newest
            .as_ref()
            .is_none_or(|best| message_order_key(&entry) > message_order_key(best));
        if newer {
            newest = Some(entry);
        }
    }
    newest
}

/// The cached chat with a fresh copy laid over it and the preview replaced.
///
/// `fresh` is the chat as Beeper sent it. With no preview entry the cached
/// preview is left alone.
pub fn merge_chat_summary(
    existing: Option<&Chat>,
    fresh: &Value,
    preview_entry: Option<&Message>,
    chat_id: &str,
) -> Chat {
    let mut merged: Chat = spread(existing, fresh);
    if let Some(entry) = preview_entry {
        let mut preview = entry.clone();
        if preview.chat_id.is_empty() {
            preview.chat_id = chat_id.to_owned();
        }
        merged.preview = Some(Box::new(preview));
    }
    merged
}

#[cfg(test)]
#[path = "rules_tests/chat_preview.rs"]
mod tests;
