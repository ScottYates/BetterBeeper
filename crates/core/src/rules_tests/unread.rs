use super::*;
use serde_json::json;

fn chats(value: serde_json::Value) -> Vec<Chat> {
    serde_json::from_value(value).unwrap()
}

#[test]
fn archived_chats_are_not_counted() {
    let list = chats(
        json!([{"id": "a", "unreadCount": 3}, {"id": "b", "unreadCount": 4, "isArchived": true}]),
    );
    assert_eq!(total_unread_default(&list), 3);
}

#[test]
fn muted_chats_are_still_counted() {
    let list = chats(json!([{"id": "a", "unreadCount": 2, "isMuted": true}]));
    assert_eq!(total_unread_default(&list), 2);
}

#[test]
fn a_chat_merged_elsewhere_is_not_counted_twice() {
    let list = chats(
        json!([{"id": "a", "unreadCount": 2, "mergedIntoChatID": "b"}, {"id": "b", "unreadCount": 0}]),
    );
    assert_eq!(total_unread_default(&list), 0);
}

#[test]
fn junk_in_the_list_cannot_make_the_total_nonsense() {
    let list = chats(json!([{}, {"id": "x", "unreadCount": "x"}, {"id": "y", "unreadCount": -2}]));
    assert_eq!(total_unread_default(&list), 0);
}

#[test]
fn a_chat_pulled_back_out_of_the_archive_counts_again() {
    let list = chats(
        json!([{"id": "a", "unreadCount": 1}, {"id": "b", "unreadCount": 4, "isArchived": true}]),
    );
    assert_eq!(
        total_unread(&list, |chat| chat.is_archived && chat.id != "b"),
        5
    );
}

#[test]
fn a_chat_is_unread_when_its_count_is_above_zero() {
    let list = chats(json!([{"id": "a", "unreadCount": 1}, {"id": "b"}]));
    assert!(chat_is_unread(&list[0]));
    assert!(!chat_is_unread(&list[1]));
}
