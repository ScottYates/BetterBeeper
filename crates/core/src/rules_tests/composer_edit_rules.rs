use super::*;
use serde_json::json;

// 2026-11-08T12:00:00Z
const NOW: i64 = 1_794_139_200_000;

fn chat(caps: Value) -> Chat {
    serde_json::from_value(json!({"id": "c1", "title": "A chat", "capabilities": caps})).unwrap()
}

fn plain_chat() -> Chat {
    serde_json::from_value(json!({"id": "c1", "title": "A chat"})).unwrap()
}

/// One of your messages, sent a second ago, with `over` laid on top.
fn own(over: Value) -> Message {
    let mut base = json!({
        "id": "m1", "chatID": "c1", "isSender": true, "isDeleted": false,
        "type": "TEXT", "text": "hello", "timestamp": NOW - 1000
    });
    for (key, value) in over.as_object().unwrap() {
        base[key] = value.clone();
    }
    serde_json::from_value(base).unwrap()
}

fn receipt() -> Value {
    json!({"status": "SUCCESS", "timestamp": "2026-11-26T03:06:02.362Z", "deliveredToUsers": ["@them:x"]})
}

#[test]
fn now_is_the_moment_the_javascript_check_uses() {
    assert_eq!(crate::model::parse_date("2026-11-08T12:00:00Z"), Some(NOW));
}

#[test]
fn a_chat_says_whether_it_may_be_edited() {
    assert!(chat_allows_edit(&plain_chat()));
    assert!(chat_allows_edit(&chat(json!({"edit": 2}))));
    assert!(chat_allows_edit(&chat(json!({"edit": 1}))));
    assert!(chat_allows_edit(&chat(json!({"edit": "2"}))));
    assert!(!chat_allows_edit(&chat(json!({"edit": 0}))));
    assert!(!chat_allows_edit(&chat(json!({"edit": -2}))));
    assert!(!chat_allows_edit(&chat(json!({"edit": "yes"}))));
    assert!(!chat_allows_edit(&chat(json!({"edit": null}))));
    // No capabilities object is not the same as no edit key.
    assert!(!chat_allows_edit(&chat(json!({"attachments": {}}))));
}

#[test]
fn the_edit_window_is_read_in_seconds() {
    assert_eq!(
        edit_max_age_seconds(&chat(json!({"edit": 2, "editMaxAge": 900}))),
        Some(900.0)
    );
    assert_eq!(edit_max_age_seconds(&chat(json!({"edit": 2}))), None);
    assert_eq!(
        edit_max_age_seconds(&chat(json!({"edit": 2, "editMaxAge": 0}))),
        None
    );
    assert_eq!(
        edit_max_age_seconds(&chat(json!({"edit": 2, "editMaxAge": null}))),
        None
    );
    assert_eq!(edit_max_age_seconds(&plain_chat()), None);
}

#[test]
fn your_own_sent_message_can_be_edited() {
    let c = chat(json!({"edit": 2}));
    assert!(is_editable_message(&c, &own(json!({})), NOW));
    assert!(is_editable_message(
        &c,
        &own(json!({"sendStatus": "sent"})),
        NOW
    ));
    assert!(is_editable_message(
        &c,
        &own(json!({"sendStatus": receipt()})),
        NOW
    ));
}

#[test]
fn each_refusal_has_its_reason() {
    let c = chat(json!({"edit": 2}));
    let reason = |over: Value| message_edit_refusal(&c, &own(over), NOW);
    assert_eq!(reason(json!({"isSender": false})), Some(Refusal::NotMine));
    assert_eq!(reason(json!({"isDeleted": true})), Some(Refusal::Deleted));
    assert_eq!(reason(json!({"isHidden": true})), Some(Refusal::Hidden));
    assert_eq!(
        reason(json!({"attachments": [{}]})),
        Some(Refusal::HasAttachment)
    );
    assert_eq!(
        reason(json!({"sendStatus": "pending"})),
        Some(Refusal::NotConfirmed)
    );
    assert_eq!(
        reason(json!({"sendStatus": "failed"})),
        Some(Refusal::NotConfirmed)
    );
    assert_eq!(
        reason(json!({"sendStatus": {"status": "FAIL_RETRIABLE"}})),
        Some(Refusal::NotConfirmed)
    );
    assert_eq!(
        message_edit_refusal(&chat(json!({"attachments": {}})), &own(json!({})), NOW),
        Some(Refusal::ChatCannotEdit)
    );
    let read_only: Chat = serde_json::from_value(
        json!({"id": "c1", "isReadOnly": true, "capabilities": {"edit": 2}}),
    )
    .unwrap();
    assert_eq!(
        message_edit_refusal(&read_only, &own(json!({})), NOW),
        Some(Refusal::ChatReadOnly)
    );
    assert_eq!(Refusal::TooOld.code(), "too-old");
    assert_eq!(Refusal::NoOwnMessages.code(), "no-own-messages");
}

#[test]
fn the_edit_window_is_enforced() {
    let windowed = chat(json!({"edit": 2, "editMaxAge": 900}));
    assert!(is_editable_message(
        &windowed,
        &own(json!({"timestamp": NOW - 60_000})),
        NOW
    ));
    assert_eq!(
        message_edit_refusal(&windowed, &own(json!({"timestamp": NOW - 1_000_000})), NOW),
        Some(Refusal::TooOld)
    );
    assert_eq!(
        message_edit_refusal(&windowed, &own(json!({"timestamp": null})), NOW),
        Some(Refusal::NoTimestamp)
    );
    // A receipt does not make an old message young again.
    assert!(!is_editable_message(
        &windowed,
        &own(json!({"sendStatus": receipt(), "timestamp": NOW - 1_000_000})),
        NOW
    ));
    // With no window there is no age limit and no need for a timestamp.
    let open = chat(json!({"edit": 2}));
    assert!(is_editable_message(
        &open,
        &own(json!({"timestamp": NOW - 100_000_000_000_i64})),
        NOW
    ));
    assert!(is_editable_message(
        &open,
        &own(json!({"timestamp": null})),
        NOW
    ));
}

#[test]
fn the_editable_list_is_oldest_first_and_skips_what_cannot_be_edited() {
    let c = chat(json!({"edit": 2}));
    let list = [
        own(json!({"id": "newest", "sendStatus": receipt(), "timestamp": NOW - 1000})),
        own(json!({"id": "theirs", "isSender": false, "timestamp": NOW - 5000})),
        own(json!({"id": "older", "timestamp": NOW - 9000})),
        own(json!({"id": "pending", "sendStatus": "pending", "timestamp": NOW - 500})),
    ];
    let ids: Vec<&str> = editable_messages(&c, &list, NOW)
        .iter()
        .map(|m| m.id.as_str())
        .collect();
    assert_eq!(ids, ["older", "newest"]);
    let own_ids: Vec<&str> = own_messages(&list).iter().map(|m| m.id.as_str()).collect();
    assert_eq!(own_ids, ["older", "newest", "pending"]);
}

#[test]
fn a_chat_with_something_editable_has_nothing_to_explain() {
    assert_eq!(
        chat_edit_refusal(&chat(json!({"edit": 2})), &[own(json!({}))], NOW),
        None
    );
}

#[test]
fn a_chat_that_cannot_edit_or_has_none_of_your_messages_is_explained_as_such() {
    let cannot =
        chat_edit_refusal(&chat(json!({"attachments": {}})), &[own(json!({}))], NOW).unwrap();
    assert_eq!(cannot.code, Refusal::ChatCannotEdit);
    assert_eq!(cannot.message, None);
    let never = chat_edit_refusal(
        &chat(json!({"edit": 2})),
        &[own(json!({"isSender": false}))],
        NOW,
    )
    .unwrap();
    assert_eq!(never.code, Refusal::NoOwnMessages);
}

#[test]
fn the_explanation_names_the_message_and_carries_the_window() {
    let old = own(json!({"id": "m1", "timestamp": NOW - 100_000_000}));
    let refusal =
        chat_edit_refusal(&chat(json!({"edit": 2, "editMaxAge": 86400})), &[old], NOW).unwrap();
    assert_eq!(refusal.code, Refusal::TooOld);
    assert_eq!(refusal.message.as_ref().unwrap().id, "m1");
    assert_eq!(refusal.max_age_seconds, Some(86400.0));
    assert_eq!(refusal.newest_own_at, Some(NOW - 100_000_000));
}

#[test]
fn the_reason_is_the_one_that_applies_to_most_of_your_messages() {
    let long_ago = NOW - 94 * 3600 * 1000;
    let mut messages: Vec<Message> = (0..8)
        .map(|i| own(json!({"id": format!("old{i}"), "timestamp": long_ago})))
        .collect();
    messages.extend((0..2).map(|i| {
        own(json!({"id": format!("att{i}"), "attachments": [{"mimeType": "image/png"}], "timestamp": long_ago}))
    }));
    let refusal = chat_edit_refusal(
        &chat(json!({"edit": 2, "editMaxAge": 86400})),
        &messages,
        NOW,
    )
    .unwrap();
    assert_eq!(refusal.code, Refusal::TooOld);
}

#[test]
fn a_tie_in_the_reasons_goes_to_the_newest_message() {
    let messages = [
        own(json!({"id": "old", "timestamp": NOW - 1_000_000})),
        own(json!({"id": "att", "attachments": [{}], "timestamp": NOW - 2000})),
    ];
    let refusal =
        chat_edit_refusal(&chat(json!({"edit": 2, "editMaxAge": 900})), &messages, NOW).unwrap();
    assert_eq!(refusal.code, Refusal::HasAttachment);
    assert_eq!(refusal.message.unwrap().id, "att");
}

#[test]
fn the_window_is_written_in_words() {
    let label = |seconds: u64| edit_window_label(&chat(json!({"edit": 2, "editMaxAge": seconds})));
    assert_eq!(label(86400), "24 hours");
    assert_eq!(label(900), "15 minutes");
    assert_eq!(label(3600), "1 hour");
    assert_eq!(label(60), "1 minute");
    assert_eq!(label(20), "1 minute");
    assert_eq!(label(5400), "90 minutes");
    assert_eq!(edit_window_label(&chat(json!({"edit": 2}))), "");
}
