//! Messages written now and sent at a later time. They are kept in the
//! settings and sent by this app, so the app has to be running when
//! the time comes.

use chrono::TimeZone;
use serde_json::{Value, json};

/// The setting they are kept under.
pub const KEY: &str = "scheduledMessages";
pub const MOST: usize = 100;
/// A message whose time passed this long ago, while the app was not
/// running, is not sent any more: it waits to be sent by hand or
/// dropped.
pub const LATE_MS: i64 = 3_600_000;

pub const MENU_TIP: &str = "Send later";
pub const GLYPH: &str = "\u{23F2}";
pub const EMPTY_TEXT: &str = "There is nothing in the message box to send later";
pub const FULL_TEXT: &str = "Too many messages are waiting to be sent already";
pub const SEND_NOW: &str = "Send now";
pub const DISCARD: &str = "Discard";
pub const SENT_TEXT: &str = "A message set for later was sent";
pub const FAILED_TEXT: &str = "A message set for later could not be sent. It waits in its chat.";
pub const DISCARDED_TEXT: &str = "The message was discarded";
pub const PLAIN_ONLY_TEXT: &str =
    "A reply or a message with files cannot be set for later. Send it now, or cancel the reply.";
pub const SENDING_TEXT: &str = "The message is being sent and cannot be discarded";

/// One message that waits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scheduled {
    /// Tells it from the others.
    pub id: String,
    pub chat_id: String,
    pub text: String,
    pub at: i64,
    /// Its time passed without it being sent: it is not sent by itself
    /// any more.
    pub held: bool,
}

pub fn read(value: &[Value]) -> Vec<Scheduled> {
    let text = |entry: &Value, key: &str| {
        entry
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    value
        .iter()
        .filter_map(|entry| {
            let one = Scheduled {
                id: text(entry, "id"),
                chat_id: text(entry, "chatId"),
                text: text(entry, "text"),
                at: entry.get("at").and_then(Value::as_i64)?,
                held: entry.get("held").and_then(Value::as_bool).unwrap_or(false),
            };
            (!one.id.is_empty() && !one.chat_id.is_empty() && !one.text.trim().is_empty())
                .then_some(one)
        })
        .take(MOST)
        .collect()
}

pub fn written(all: &[Scheduled]) -> Vec<Value> {
    all.iter()
        .map(|s| {
            json!({"id": s.id, "chatId": s.chat_id, "text": s.text, "at": s.at, "held": s.held})
        })
        .collect()
}

/// The list with a message put in. Nothing when it is full or the text
/// is empty.
pub fn with(all: &[Scheduled], new: Scheduled) -> Option<Vec<Scheduled>> {
    if all.len() >= MOST || new.text.trim().is_empty() {
        return None;
    }
    let mut list = all.to_vec();
    list.push(new);
    list.sort_by_key(|s| s.at);
    Some(list)
}

pub fn without(all: &[Scheduled], id: &str) -> Vec<Scheduled> {
    all.iter().filter(|s| s.id != id).cloned().collect()
}

/// Those of one chat, the soonest first.
pub fn of_chat(all: &[Scheduled], chat_id: &str) -> Vec<Scheduled> {
    all.iter()
        .filter(|s| s.chat_id == chat_id)
        .cloned()
        .collect()
}

/// What to do now: the messages to send, and the list as it is kept,
/// in which those whose time passed too long ago are held.
pub fn due(all: &[Scheduled], now_ms: i64) -> (Vec<Scheduled>, Vec<Scheduled>) {
    let mut send = Vec::new();
    let mut keep = Vec::new();
    for one in all {
        if one.held || one.at > now_ms {
            keep.push(one.clone());
        } else if now_ms - one.at > LATE_MS {
            keep.push(Scheduled {
                held: true,
                ..one.clone()
            });
        } else {
            send.push(one.clone());
        }
    }
    (send, keep)
}

/// What is said when one is set.
pub fn set_text<Tz: TimeZone>(at_ms: i64, zone: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    match zone.timestamp_millis_opt(at_ms).single() {
        Some(at) => format!(
            "Will be sent {}, if the app is running then",
            at.format("%a %b %-d at %H:%M")
        ),
        None => "Will be sent later".to_owned(),
    }
}

/// The line above the message box for one that waits.
pub fn waiting_text<Tz: TimeZone>(one: &Scheduled, zone: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let words: String = one.text.split_whitespace().collect::<Vec<_>>().join(" ");
    let words = bb_core::entities::clip_text(&words, 60);
    let when = zone
        .timestamp_millis_opt(one.at)
        .single()
        .map(|at| at.format("%a %b %-d, %H:%M").to_string())
        .unwrap_or_default();
    if one.held {
        format!("Not sent, it was due {when}: {words}")
    } else {
        format!("To be sent {when}: {words}")
    }
}

/// The line for one that Beeper is being given right now.
pub fn sending_text(one: &Scheduled) -> String {
    let words: String = one.text.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("Sending: {}", bb_core::entities::clip_text(&words, 60))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn one(id: &str, at: i64) -> Scheduled {
        Scheduled {
            id: id.into(),
            chat_id: "c".into(),
            text: "happy birthday".into(),
            at,
            held: false,
        }
    }

    #[test]
    fn messages_wait_in_the_order_of_their_times() {
        let list = with(&[], one("a", 300)).unwrap();
        let list = with(&list, one("b", 100)).unwrap();
        assert_eq!(
            list.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            ["b", "a"]
        );
        assert_eq!(read(&written(&list)), list);
        assert_eq!(without(&list, "b").len(), 1);
        assert_eq!(of_chat(&list, "c").len(), 2);
        assert!(of_chat(&list, "other").is_empty());
        let blank = Scheduled {
            text: "  ".into(),
            ..one("x", 1)
        };
        assert_eq!(with(&list, blank), None);
        let full: Vec<Scheduled> = (0..MOST).map(|n| one(&format!("m{n}"), n as i64)).collect();
        assert_eq!(with(&full, one("more", 1)), None);
        // What is no such message is left out.
        assert_eq!(
            read(&[json!({"id": "a", "chatId": "c", "text": "x"}), json!(3)]).len(),
            0
        );
    }

    #[test]
    fn a_message_is_sent_when_its_time_comes_and_held_when_it_passed_long_ago() {
        let now = 10 * LATE_MS;
        let list = vec![
            one("late", now - LATE_MS - 1),
            one("due", now - 5),
            one("exact", now),
            one("soon", now + 5),
        ];
        let (send, keep) = due(&list, now);
        assert_eq!(
            send.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            ["due", "exact"]
        );
        assert_eq!(
            keep.iter()
                .map(|s| (s.id.as_str(), s.held))
                .collect::<Vec<_>>(),
            [("late", true), ("soon", false)]
        );
        // One that is held stays held and is not sent by itself.
        let (send, keep) = due(&keep, now + 10);
        assert_eq!(
            send.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            ["soon"]
        );
        assert_eq!(keep.len(), 1);
        assert!(keep[0].held);
    }

    #[test]
    fn what_waits_is_said_with_its_time() {
        // 2026-12-01 09:15 UTC.
        let at = 1_796_116_500_000;
        assert_eq!(
            set_text(at, &Utc),
            "Will be sent Tue Dec 1 at 09:15, if the app is running then"
        );
        assert_eq!(
            waiting_text(&one("a", at), &Utc),
            "To be sent Tue Dec 1, 09:15: happy birthday"
        );
        assert_eq!(
            sending_text(&Scheduled {
                text: "see  you\nthere".into(),
                ..one("a", 0)
            }),
            "Sending: see you there"
        );
        let held = Scheduled {
            held: true,
            ..one("a", at)
        };
        assert!(waiting_text(&held, &Utc).starts_with("Not sent, it was due Tue Dec 1, 09:15"));
    }
}
