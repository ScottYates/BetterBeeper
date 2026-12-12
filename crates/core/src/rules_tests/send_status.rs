use super::*;
use serde_json::{Value, json};

fn state(send_status: Value) -> SendState {
    let message: Message =
        serde_json::from_value(json!({"id": "m", "sendStatus": send_status})).unwrap();
    send_state(&message)
}

fn receipt() -> Value {
    json!({"status": "SUCCESS", "timestamp": "2026-11-26T03:06:02.362Z",
           "deliveredToUsers": ["@YynP0amA7e3:local-signal.localhost"]})
}

#[test]
fn a_message_with_no_status_of_its_own_has_been_sent() {
    assert_eq!(send_state(&Message::default()), SendState::Sent);
    assert_eq!(state(Value::Null), SendState::Sent);
}

#[test]
fn the_apps_own_flags_read_as_themselves() {
    assert_eq!(state(json!("pending")), SendState::Pending);
    assert_eq!(state(json!("failed")), SendState::Failed);
    assert_eq!(state(json!("sent")), SendState::Sent);
}

#[test]
fn a_flag_nobody_has_seen_is_not_sent() {
    assert_eq!(state(json!("sending")), SendState::Pending);
    assert_eq!(state(json!(7)), SendState::Pending);
}

#[test]
fn the_bridges_delivery_receipt_is_sent() {
    assert_eq!(state(receipt()), SendState::Sent);
    assert_eq!(
        state(json!({"status": "SUCCESS", "timestamp": "2026-11-26T03:06:02.362Z"})),
        SendState::Sent
    );
    assert_eq!(state(json!({"status": "success"})), SendState::Sent);
}

#[test]
fn the_bridges_failed_receipt_is_failed() {
    assert_eq!(
        state(
            json!({"internalError": "x", "message": "y", "reason": "z", "status": "FAIL_RETRIABLE"})
        ),
        SendState::Failed
    );
}

#[test]
fn a_receipt_nobody_has_seen_is_not_sent() {
    assert_eq!(
        state(json!({"status": "SOMETHING_NEW"})),
        SendState::Pending
    );
    assert_eq!(state(json!({})), SendState::Pending);
}

#[test]
fn confirmed_means_sent() {
    let sent: Message = serde_json::from_value(json!({"sendStatus": receipt()})).unwrap();
    let pending: Message = serde_json::from_value(json!({"sendStatus": "pending"})).unwrap();
    assert!(confirmed_by_beeper(&sent));
    assert!(!confirmed_by_beeper(&pending));
}
