//! Typing to narrow the chat list.
//!
//! With no conversation open, the first key pressed opens a filter over the
//! list on screen. It is a filter on chat names, not a search of messages.

use crate::entities::decode_entities;
use crate::jsstr::utf16_len;
use crate::model::Chat;

/// The name a chat is matched by: its title as drawn, trimmed and lowercased.
pub fn filter_name(chat: &Chat) -> String {
    decode_entities(chat.title.as_deref().unwrap_or(""))
        .trim()
        .to_lowercase()
}

/// Whether the chat's name contains the text. An empty text matches all.
pub fn matches_filter(chat: &Chat, needle: &str) -> bool {
    let want = needle.trim().to_lowercase();
    want.is_empty() || filter_name(chat).contains(&want)
}

/// The chats whose names contain the text, in the order given.
pub fn filter_chats<'a>(chats: &'a [Chat], needle: &str) -> Vec<&'a Chat> {
    chats
        .iter()
        .filter(|chat| matches_filter(chat, needle))
        .collect()
}

/// A key press, as far as the filter cares.
#[derive(Clone, Copy, Debug)]
pub struct KeyPress<'a> {
    /// The key's text: `a`, ` `, `Shift`, `ArrowLeft`.
    pub key: &'a str,
    pub ctrl: bool,
    pub meta: bool,
    pub alt: bool,
    /// The focus is in a text field, which keeps its own keystrokes.
    pub in_text_field: bool,
}

/// Whether a key press should start the filter: one printable character,
/// no shortcut modifier, not typed into a field.
pub fn is_filterable_key(press: &KeyPress<'_>) -> bool {
    !(press.ctrl || press.meta || press.alt) && utf16_len(press.key) == 1 && !press.in_text_field
}

#[cfg(test)]
#[path = "rules_tests/chat_filter.rs"]
mod tests;
