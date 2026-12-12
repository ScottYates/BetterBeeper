use super::*;
use serde_json::json;

fn msg(id: &str, sort_key: &str) -> Value {
    json!({"id": id, "sortKey": sort_key, "text": format!("text of {id}")})
}

fn newest_id(frame: Value) -> Option<String> {
    newest_preview_entry(&frame).map(|m| m.id)
}

#[test]
fn a_single_entry_frame_yields_that_entry() {
    assert_eq!(
        newest_id(json!({"entries": [msg("m1", "0001")]})).as_deref(),
        Some("m1")
    );
}

#[test]
fn a_frame_with_no_entries_yields_nothing() {
    assert_eq!(newest_id(json!({"entries": []})), None);
    assert_eq!(newest_id(json!({})), None);
    assert_eq!(newest_id(Value::Null), None);
}

#[test]
fn a_batch_picks_the_newest_by_sort_key_not_the_last_entry() {
    let batch = json!({"entries": [msg("m1", "0001"), msg("m3", "0003"), msg("m2", "0002")]});
    assert_eq!(newest_id(batch).as_deref(), Some("m3"));
}

#[test]
fn deleted_and_hidden_messages_are_not_previewed() {
    let mut deleted = msg("m2", "0002");
    deleted["isDeleted"] = json!(true);
    assert_eq!(
        newest_id(json!({"entries": [msg("m1", "0001"), deleted.clone()]})).as_deref(),
        Some("m1")
    );
    let mut hidden = msg("m2", "0002");
    hidden["isHidden"] = json!(true);
    assert_eq!(
        newest_id(json!({"entries": [msg("m1", "0001"), hidden]})).as_deref(),
        Some("m1")
    );
    assert_eq!(newest_id(json!({"entries": [deleted]})), None);
}

#[test]
fn an_entry_with_no_id_is_ignored() {
    assert_eq!(
        newest_id(json!({"entries": [msg("m1", "0001"), {"sortKey": "0009"}]})).as_deref(),
        Some("m1")
    );
}

#[test]
fn timestamp_is_the_fallback_when_sort_key_is_absent() {
    let frame = json!({"entries": [
        {"id": "a", "timestamp": "2026-10-14T10:00:00.000Z"},
        {"id": "b", "timestamp": "2026-10-14T11:00:00.000Z"}
    ]});
    assert_eq!(newest_id(frame).as_deref(), Some("b"));
}

#[test]
fn sort_key_wins_over_timestamp_when_both_are_present() {
    let m: Message = serde_json::from_value(
        json!({"id": "m", "sortKey": "0001", "timestamp": "2099-01-01T00:00:00.000Z"}),
    )
    .unwrap();
    assert_eq!(message_order_key(&m), "0001");
    assert_eq!(message_order_key(&Message::default()), "");
}

fn cached() -> Chat {
    serde_json::from_value(
        json!({"id": "chat-1", "title": "Sam", "unreadCount": 3, "preview": msg("old", "0001")}),
    )
    .unwrap()
}

fn incoming() -> Message {
    serde_json::from_value(
        json!({"id": "new", "sortKey": "0005", "text": "the message you are looking at"}),
    )
    .unwrap()
}

#[test]
fn the_merge_replaces_the_stale_preview_and_keeps_the_incoming_fields() {
    let from_get_chat = json!({"id": "chat-1", "title": "Sam", "unreadCount": 4});
    let merged = merge_chat_summary(Some(&cached()), &from_get_chat, Some(&incoming()), "chat-1");
    let preview = merged.preview.as_ref().unwrap();
    assert_eq!(preview.id, "new");
    assert_eq!(preview.chat_id, "chat-1");
    assert_eq!(merged.unread(), 4);
    assert_eq!(merged.title.as_deref(), Some("Sam"));
}

#[test]
fn an_incoming_zero_overrides_the_cached_count() {
    let merged = merge_chat_summary(
        Some(&cached()),
        &json!({"id": "chat-1", "unreadCount": 0}),
        None,
        "chat-1",
    );
    assert_eq!(merged.unread_count, Some(0));
    assert_eq!(merged.title.as_deref(), Some("Sam"));
}

#[test]
fn a_frame_with_no_message_leaves_the_preview_alone() {
    let merged = merge_chat_summary(
        Some(&cached()),
        &json!({"id": "chat-1", "unreadCount": 4}),
        None,
        "chat-1",
    );
    assert_eq!(merged.preview.as_ref().unwrap().id, "old");
}

#[test]
fn the_merge_works_when_the_chat_was_not_cached_at_all() {
    let merged = merge_chat_summary(
        None,
        &json!({"id": "chat-1", "title": "Sam"}),
        Some(&incoming()),
        "chat-1",
    );
    assert_eq!(merged.preview.as_ref().unwrap().id, "new");
    assert_eq!(merged.id, "chat-1");
}

#[test]
fn a_preview_that_names_its_own_chat_keeps_it() {
    let mut entry = incoming();
    entry.chat_id = "elsewhere".into();
    let merged = merge_chat_summary(None, &json!({"id": "chat-1"}), Some(&entry), "chat-1");
    assert_eq!(merged.preview.as_ref().unwrap().chat_id, "elsewhere");
}
