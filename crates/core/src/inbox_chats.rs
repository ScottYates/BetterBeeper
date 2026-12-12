//! The chats of the Inbox, in the order the sidebar shows them.
//!
//! The Share picker offers this same list, so the two cannot disagree about
//! which chats exist or what order they come in.

use crate::model::Chat;
use std::cmp::Ordering;

/// When the chat last had activity, in milliseconds, or 0.
pub fn last_activity_of(chat: &Chat) -> i64 {
    chat.last_activity.as_ref().map_or(0, |t| t.millis())
}

/// Pinned first, then newest activity first.
pub fn inbox_order(a: &Chat, b: &Chat, is_pinned: &impl Fn(&Chat) -> bool) -> Ordering {
    is_pinned(b)
        .cmp(&is_pinned(a))
        .then_with(|| last_activity_of(b).cmp(&last_activity_of(a)))
}

/// The Inbox: not archived, not merged into another chat, pinned first.
///
/// Pins and the archive are the caller's to say, because the app keeps its
/// own record of both. `exclude_chat_id` leaves one chat out; empty leaves
/// none out.
pub fn inbox_chats<'a>(
    chats: impl IntoIterator<Item = &'a Chat>,
    exclude_chat_id: &str,
    is_pinned: impl Fn(&Chat) -> bool,
    is_archived: impl Fn(&Chat) -> bool,
) -> Vec<&'a Chat> {
    let mut set: Vec<&Chat> = chats
        .into_iter()
        .filter(|chat| exclude_chat_id.is_empty() || chat.id != exclude_chat_id)
        .filter(|chat| chat.merged_into_chat_id.as_deref().unwrap_or("").is_empty())
        .filter(|chat| !is_archived(chat))
        .collect();
    set.sort_by(|a, b| inbox_order(a, b, &is_pinned));
    set
}

#[cfg(test)]
#[path = "rules_tests/inbox_chats.rs"]
mod tests;
