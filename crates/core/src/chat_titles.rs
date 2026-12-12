//! Remembering chat titles in the history store.
//!
//! A search hit names its chat. The chat may not be loaded in the sidebar
//! when the hit is shown, so the title is recorded in the store whenever a
//! chat passes through: a page of chats, a single chat, a bare list.

use crate::history::Store;
use serde_json::Value;

/// Records the title of every chat in a response and returns how many were
/// written. A chat with no title is skipped, never stored blank.
pub fn remember_chat_titles(store: Option<&Store>, payload: &Value) -> usize {
    let Some(store) = store else {
        return 0;
    };
    let single = std::slice::from_ref(payload);
    let chats: &[Value] = match payload {
        Value::Array(list) => list,
        Value::Object(object) => match object.get("items") {
            Some(Value::Array(items)) => items,
            _ => single,
        },
        _ => &[],
    };
    chats
        .iter()
        .filter(|chat| {
            let id = chat.get("id").and_then(Value::as_str).unwrap_or("");
            let title = chat
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            !id.is_empty() && !title.is_empty() && store.set_title(id, Some(title)).is_ok()
        })
        .count()
}
