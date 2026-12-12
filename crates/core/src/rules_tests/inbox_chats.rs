use super::*;
use serde_json::json;

fn chats() -> Vec<Chat> {
    serde_json::from_value(json!([
        {"id": "old", "lastActivity": "2026-10-01T00:00:00.000Z"},
        {"id": "new", "lastActivity": "2026-10-03T00:00:00.000Z"},
        {"id": "pinned", "lastActivity": "2026-09-01T00:00:00.000Z"},
        {"id": "archived", "lastActivity": "2026-10-04T00:00:00.000Z", "isArchived": true},
        {"id": "merged", "lastActivity": "2026-10-05T00:00:00.000Z", "mergedIntoChatID": "new"},
        {"id": "silent"}
    ]))
    .unwrap()
}

fn ids(exclude: &str) -> Vec<String> {
    let list = chats();
    inbox_chats(&list, exclude, |c| c.id == "pinned", |c| c.is_archived)
        .iter()
        .map(|c| c.id.clone())
        .collect()
}

#[test]
fn pinned_first_then_newest_first() {
    assert_eq!(ids(""), ["pinned", "new", "old", "silent"]);
}

#[test]
fn archived_and_merged_chats_are_left_out() {
    assert!(!ids("").contains(&"archived".to_string()));
    assert!(!ids("").contains(&"merged".to_string()));
}

#[test]
fn one_chat_can_be_excluded() {
    assert_eq!(ids("new"), ["pinned", "old", "silent"]);
}

#[test]
fn a_chat_with_no_activity_sorts_as_the_oldest() {
    assert_eq!(last_activity_of(&Chat::default()), 0);
}
