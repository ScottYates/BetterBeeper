use super::*;
use chrono::FixedOffset;
use serde_json::{Value, json};

const SENT: &str = "2026-11-09T12:00:00.000Z";

fn chat() -> Chat {
    serde_json::from_value(json!({"id": "c1", "participants": {"items": [
        {"id": "@me:x", "isSelf": true}, {"id": "@them:x", "isSelf": false}]}}))
    .unwrap()
}

fn group_chat() -> Chat {
    serde_json::from_value(json!({"id": "c2", "participants": {"items": [
        {"id": "@me:x", "isSelf": true}, {"id": "@them:x"}, {"id": "@other:x"}]}}))
    .unwrap()
}

fn message(seen: Value) -> Message {
    serde_json::from_value(json!({
        "id": "m1", "chatID": "c1", "isSender": true, "senderID": "@me:x",
        "text": "hello", "timestamp": SENT, "seen": seen
    }))
    .unwrap()
}

fn delivered(chat: &Chat, seen: Value) -> Option<String> {
    let m = message(seen);
    delivery_time(&m, &self_reader_ids(chat, &m))
}

#[test]
fn the_chat_says_which_participant_is_me() {
    let ids = self_reader_ids(&chat(), &message(Value::Null));
    assert!(ids.contains("@me:x"));
    assert!(!ids.contains("@them:x"));
}

#[test]
fn a_chat_with_no_participant_list_falls_back_to_the_sender() {
    let ids = self_reader_ids(&Chat::default(), &message(Value::Null));
    assert_eq!(ids.len(), 1);
    assert!(ids.contains("@me:x"));
}

#[test]
fn your_own_read_of_your_own_message_is_not_a_delivery() {
    assert_eq!(
        delivered(&chat(), json!({"@me:x": "2026-11-09T12:00:03.000Z"})),
        None
    );
}

#[test]
fn when_somebody_else_has_read_it_that_is_the_delivery() {
    let seen = json!({"@me:x": "2026-11-09T12:00:03.000Z", "@them:x": "2026-11-09T12:17:36.000Z"});
    assert_eq!(
        delivered(&chat(), seen).as_deref(),
        Some("2026-11-09T12:17:36.000Z")
    );
}

#[test]
fn the_newest_read_wins_when_several_people_have_read_it() {
    let seen = json!({
        "@me:x": "2026-11-09T12:00:03.000Z", "@other:x": "2026-11-09T13:02:11.000Z",
        "@them:x": "2026-11-09T12:17:36.000Z"
    });
    assert_eq!(
        delivered(&group_chat(), seen).as_deref(),
        Some("2026-11-09T13:02:11.000Z")
    );
}

#[test]
fn a_message_nobody_else_has_read_has_no_delivery() {
    assert_eq!(delivered(&chat(), Value::Null), None);
    assert_eq!(delivered(&chat(), json!(true)), None);
    assert_eq!(delivered(&chat(), json!(["@them:x"])), None);
    assert_eq!(delivered(&chat(), json!({"@them:x": "not a time"})), None);
    assert_eq!(delivered(&chat(), json!({"@them:x": true})), None);
}

fn utc() -> FixedOffset {
    FixedOffset::east_opt(0).unwrap()
}

#[test]
fn a_read_on_the_same_day_carries_only_the_time() {
    assert_eq!(
        delivery_text(Some("2026-11-09T12:17:36.000Z"), Some(SENT), &utc()),
        "\u{2713}\u{2713} 12:17 PM"
    );
    assert_eq!(
        delivery_text(Some("2026-11-09T08:03:00.000Z"), None, &utc()),
        "\u{2713}\u{2713} 8:03 AM"
    );
}

#[test]
fn a_read_on_another_day_carries_the_date_as_well() {
    assert_eq!(
        delivery_text(
            Some("2026-11-10T08:03:00.000Z"),
            Some("2026-11-09T23:00:00.000Z"),
            &utc()
        ),
        "\u{2713}\u{2713} Nov 10, 8:03 AM"
    );
}

#[test]
fn the_day_is_the_day_in_the_readers_time_zone() {
    // 23:00 and 01:00 UTC straddle midnight in UTC but are the same evening
    // six hours west.
    let chicago = FixedOffset::west_opt(6 * 3600).unwrap();
    assert_eq!(
        delivery_text(
            Some("2026-11-10T01:00:00.000Z"),
            Some("2026-11-09T23:00:00.000Z"),
            &chicago
        ),
        "\u{2713}\u{2713} 7:00 PM"
    );
}

#[test]
fn no_delivery_time_means_no_receipt_text() {
    assert_eq!(delivery_text(None, Some(SENT), &utc()), "");
    assert_eq!(delivery_text(Some("nonsense"), Some(SENT), &utc()), "");
}
