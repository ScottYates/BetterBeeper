use super::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

fn chats(value: Value) -> Vec<Chat> {
    serde_json::from_value(value).unwrap()
}

#[test]
fn only_unread_chats_are_targets() {
    assert!(mark_all_targets(&chats(json!([{"id": "a"}]))).is_empty());
    assert!(mark_all_targets(&chats(json!([{"id": "a", "unreadCount": 0}]))).is_empty());
    assert_eq!(
        mark_all_targets(&chats(json!([{"id": "a", "unreadCount": 1}]))).len(),
        1
    );
    assert!(mark_all_targets(&[]).is_empty());
}

#[test]
fn a_merged_away_chat_is_never_a_target() {
    assert!(
        mark_all_targets(&chats(
            json!([{"id": "a", "unreadCount": 5, "mergedIntoChatID": "b"}])
        ))
        .is_empty()
    );
}

#[test]
fn selection_keeps_only_the_unread_among_a_mixed_list() {
    let list = chats(json!([
        {"id": "read", "unreadCount": 0}, {"id": "unread", "unreadCount": 4},
        {"id": "merged", "unreadCount": 9, "mergedIntoChatID": "z"},
        {"id": "read2", "unreadCount": 0}, {"id": "unread2", "unreadCount": 1}
    ]));
    let picked: Vec<&str> = mark_all_targets(&list)
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    assert_eq!(picked, ["unread", "unread2"]);
}

fn ids(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("c{i}")).collect()
}

#[tokio::test]
async fn every_item_comes_back_once_and_in_order() {
    assert_eq!(
        in_batches(ids(1), 4, |item| async move { item })
            .await
            .len(),
        1
    );
    assert!(
        in_batches(Vec::<String>::new(), 4, |item| async move { item })
            .await
            .is_empty()
    );
    let results = in_batches(ids(89), 4, |item| async move { item }).await;
    assert_eq!(results, ids(89));
}

#[tokio::test]
async fn no_more_than_the_batch_size_run_at_once_and_the_batch_is_used() {
    let in_flight = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    in_batches(ids(20), 4, |item| {
        let (in_flight, peak) = (in_flight.clone(), peak.clone());
        async move {
            let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(2)).await;
            in_flight.fetch_sub(1, Ordering::SeqCst);
            item
        }
    })
    .await;
    let peak = peak.load(Ordering::SeqCst);
    assert!(peak <= 4, "peak was {peak}");
    assert!(peak > 1, "peak was {peak}, so it ran one at a time");
}
