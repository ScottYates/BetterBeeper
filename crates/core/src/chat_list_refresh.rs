//! What the "refresh chats" button found.

use crate::model::Chat;
use std::collections::HashSet;

/// The chats in a response that were not already known, by id.
///
/// A renamed chat has the same id, so it is the same conversation. The same
/// chat twice in one response counts once.
pub fn new_chats<'a>(known_ids: &HashSet<String>, items: &'a [Chat]) -> Vec<&'a Chat> {
    let mut seen: HashSet<&str> = HashSet::new();
    items
        .iter()
        .filter(|chat| !chat.id.is_empty() && !known_ids.contains(&chat.id))
        .filter(|chat| seen.insert(chat.id.as_str()))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutcomeKind {
    Info,
    Success,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefreshOutcome {
    pub message: String,
    pub kind: OutcomeKind,
}

/// The toast for a refresh that found `new_count` new chats.
///
/// A list that had never loaded reports the load, because chats that were
/// simply not on screen yet are new to nobody.
pub fn refresh_outcome(new_count: usize, had_chats: bool, total: usize) -> RefreshOutcome {
    let (message, kind) = if !had_chats {
        let message = match total {
            0 => "No chats found".to_owned(),
            1 => "Loaded 1 chat".to_owned(),
            n => format!("Loaded {n} chats"),
        };
        (message, OutcomeKind::Info)
    } else {
        match new_count {
            0 => ("No new chats".to_owned(), OutcomeKind::Info),
            1 => ("1 new chat".to_owned(), OutcomeKind::Success),
            n => (format!("{n} new chats"), OutcomeKind::Success),
        }
    };
    RefreshOutcome { message, kind }
}

#[cfg(test)]
#[path = "rules_tests/chat_list_refresh.rs"]
mod tests;
