//! Marking every unread chat read.

use crate::model::Chat;
use std::future::Future;

/// The chats "mark all read" acts on: unread ones that are rows of their own.
/// A chat merged into another is not a row anyone can click.
pub fn mark_all_targets(chats: &[Chat]) -> Vec<&Chat> {
    chats
        .iter()
        .filter(|chat| {
            chat.merged_into_chat_id.as_deref().unwrap_or("").is_empty() && chat.unread() > 0
        })
        .collect()
}

/// Runs `work` over `items`, `size` at a time, and returns the results in
/// the order of the items.
///
/// Ninety chats marked read at once is ninety simultaneous requests to a
/// local server; this keeps it to a few.
pub async fn in_batches<T, R, F, Fut>(items: Vec<T>, size: usize, mut work: F) -> Vec<R>
where
    F: FnMut(T) -> Fut,
    Fut: Future<Output = R>,
{
    let size = size.max(1);
    let mut out = Vec::with_capacity(items.len());
    let mut items = items.into_iter().peekable();
    while items.peek().is_some() {
        let batch: Vec<Fut> = items.by_ref().take(size).map(&mut work).collect();
        out.extend(futures::future::join_all(batch).await);
    }
    out
}

#[cfg(test)]
#[path = "rules_tests/mark_all_read.rs"]
mod tests;
