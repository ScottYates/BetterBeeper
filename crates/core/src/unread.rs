//! What counts as unread.
//!
//! The row styling, the count badge and the taskbar badge all read these two
//! functions, so they cannot disagree.

use crate::model::Chat;

/// The number for the taskbar badge.
///
/// Archived chats are filed away and do not count; which chats are archived
/// is the caller's to say, because the app keeps local archive overrides. A
/// chat merged into another is counted on the chat it merged into. Muted
/// chats count.
pub fn total_unread<'a>(
    chats: impl IntoIterator<Item = &'a Chat>,
    is_archived: impl Fn(&Chat) -> bool,
) -> u32 {
    chats
        .into_iter()
        .filter(|chat| !is_archived(chat))
        .filter(|chat| chat.merged_into_chat_id.as_deref().unwrap_or("").is_empty())
        .map(|chat| chat.unread_count)
        .sum()
}

/// `total_unread` with Beeper's own archive flag.
pub fn total_unread_default<'a>(chats: impl IntoIterator<Item = &'a Chat>) -> u32 {
    total_unread(chats, |chat| chat.is_archived)
}

pub fn chat_is_unread(chat: &Chat) -> bool {
    chat.unread_count > 0
}

#[cfg(test)]
#[path = "rules_tests/unread.rs"]
mod tests;
