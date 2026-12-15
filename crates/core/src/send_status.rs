//! Whether a message of ours has been sent.
//!
//! `sendStatus` has two shapes. The app writes a plain flag on its own
//! optimistic bubbles: `pending`, `sent` or `failed`. Beeper writes a receipt
//! object on the real message: `{ status: "SUCCESS", ... }` or a status that
//! starts with `FAIL`. Reading the receipt as if it were the flag made every
//! delivered message look pending, so both shapes are read here and nowhere
//! else. Anything unrecognised is pending, never sent.

use crate::model::Message;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SendState {
    Pending,
    Sent,
    Failed,
}

pub const PENDING: &str = "pending";
pub const SENT: &str = "sent";
pub const FAILED: &str = "failed";
/// A send that got no answer: the bubble is shown as failed, but the
/// message may have gone out all the same.
pub const UNSURE: &str = "failed_unsure";

impl SendState {
    /// The flag the app writes on its own bubbles.
    pub fn as_str(self) -> &'static str {
        match self {
            SendState::Pending => PENDING,
            SendState::Sent => SENT,
            SendState::Failed => FAILED,
        }
    }
}

/// Whether the message is a bubble this app put in for a send that
/// failed. Beeper's own report of a failure is an object, not this flag.
pub fn is_local_failure(message: &Message) -> bool {
    matches!(&message.send_status, Some(Value::String(flag)) if flag == FAILED || flag == UNSURE)
}

/// Whether a failed bubble's message may have gone out all the same.
/// Sending it again could show it twice in the chat.
pub fn may_have_sent(message: &Message) -> bool {
    matches!(&message.send_status, Some(Value::String(flag)) if flag == UNSURE)
}

pub fn send_state(message: &Message) -> SendState {
    match &message.send_status {
        None | Some(Value::Null) => SendState::Sent,
        Some(Value::String(flag)) => match flag.as_str() {
            SENT => SendState::Sent,
            FAILED | UNSURE => SendState::Failed,
            _ => SendState::Pending,
        },
        Some(Value::Object(receipt)) => {
            let code = receipt
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_uppercase();
            if code == "SUCCESS" {
                SendState::Sent
            } else if code.starts_with("FAIL") {
                SendState::Failed
            } else {
                SendState::Pending
            }
        }
        Some(_) => SendState::Pending,
    }
}

/// Beeper has the message. Edit and delete are only offered once it does.
pub fn confirmed_by_beeper(message: &Message) -> bool {
    send_state(message) == SendState::Sent
}

#[cfg(test)]
#[path = "rules_tests/send_status.rs"]
mod tests;
