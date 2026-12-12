use super::*;
use serde_json::{Value, json};

fn chats(value: Value) -> Vec<Chat> {
    serde_json::from_value(value).unwrap()
}

fn known() -> HashSet<String> {
    ["a", "b"].into_iter().map(String::from).collect()
}

fn count(items: Value) -> usize {
    new_chats(&known(), &chats(items)).len()
}

#[test]
fn a_chat_already_on_screen_is_not_new() {
    assert_eq!(count(json!([{"id": "a"}])), 0);
    assert_eq!(count(json!([{"id": "a", "title": "Renamed"}])), 0);
    assert_eq!(
        count(json!([{"id": "a", "lastActivity": "2026-10-20T00:00:00.000Z"}])),
        0
    );
}

#[test]
fn only_the_one_that_arrived_is_new() {
    let items = chats(json!([{"id": "a"}, {"id": "z"}, {"id": "b"}]));
    let fresh = new_chats(&known(), &items);
    assert_eq!(fresh.len(), 1);
    assert_eq!(fresh[0].id, "z");
}

#[test]
fn a_chat_with_the_same_title_but_a_different_id_is_new() {
    assert_eq!(count(json!([{"id": "z", "title": "Chat a"}])), 1);
}

#[test]
fn duplicates_and_chats_with_no_id_are_not_counted() {
    assert_eq!(count(json!([{"id": "z"}, {"id": "z"}])), 1);
    assert_eq!(count(json!([{"title": "no id"}])), 0);
    assert_eq!(count(json!([])), 0);
}

#[test]
fn with_nothing_known_everything_is_new() {
    assert_eq!(
        new_chats(&HashSet::new(), &chats(json!([{"id": "z"}]))).len(),
        1
    );
}

#[test]
fn new_chats_are_counted_and_are_a_success() {
    assert_eq!(refresh_outcome(1, true, 5).message, "1 new chat");
    assert_eq!(refresh_outcome(2, true, 5).message, "2 new chats");
    assert_eq!(refresh_outcome(1, true, 5).kind, OutcomeKind::Success);
}

#[test]
fn nothing_new_says_so_and_is_not_dressed_up_as_a_success() {
    let outcome = refresh_outcome(0, true, 5);
    assert_eq!(outcome.message, "No new chats");
    assert_eq!(outcome.kind, OutcomeKind::Info);
}

#[test]
fn a_list_that_had_never_loaded_reports_the_load() {
    assert_eq!(refresh_outcome(2, false, 2).message, "Loaded 2 chats");
    assert_eq!(refresh_outcome(1, false, 1).message, "Loaded 1 chat");
    assert_eq!(refresh_outcome(0, false, 0).message, "No chats found");
    assert_eq!(refresh_outcome(2, false, 2).kind, OutcomeKind::Info);
}
