//! Read receipts on your own messages.
//!
//! A read receipt is somebody else's read. Beeper's `seen` map names every
//! account that has read a message, and on a message of yours it names you
//! first, with the time your own window marked the conversation read: a
//! second or two after you hit send. That is not a delivery. The receipt on
//! your message is the read time of somebody else, and a message nobody else
//! has read carries no receipt at all.

use crate::model::{Chat, Message, parse_date};
use chrono::{DateTime, Datelike, TimeZone, Utc};
use serde_json::Value;
use std::collections::HashSet;
use std::fmt::Display;

/// The ids that are you in this chat.
///
/// The chat's participant list says so. A chat that arrived without one falls
/// back to the sender of a message you sent.
pub fn self_reader_ids(chat: &Chat, message: &Message) -> HashSet<String> {
    let mut ids: HashSet<String> = chat
        .people()
        .iter()
        .filter(|person| person.is_self && !person.id.is_empty())
        .map(|person| person.id.clone())
        .collect();
    if ids.is_empty()
        && message.is_sender
        && let Some(sender) = message.sender_id.as_deref().filter(|id| !id.is_empty())
    {
        ids.insert(sender.to_owned());
    }
    ids
}

/// When somebody else last read the message, as the string Beeper sent.
pub fn delivery_time(message: &Message, self_ids: &HashSet<String>) -> Option<String> {
    let Some(Value::Object(seen)) = &message.seen else {
        return None;
    };
    let mut best: Option<(i64, &str)> = None;
    for (id, value) in seen {
        let Some(text) = value.as_str().filter(|text| !text.is_empty()) else {
            continue;
        };
        if self_ids.contains(id) {
            continue;
        }
        let Some(at) = parse_date(text) else {
            continue;
        };
        if best.is_none_or(|(best_at, _)| at > best_at) {
            best = Some((at, text));
        }
    }
    best.map(|(_, text)| text.to_owned())
}

/// The receipt line: two ticks and the time, with the date when the read was
/// on a different day from the send. Times are shown in `zone`.
pub fn delivery_text<Tz>(delivery_iso: Option<&str>, sent_iso: Option<&str>, zone: &Tz) -> String
where
    Tz: TimeZone,
    Tz::Offset: Display,
{
    let local = |iso: &str| -> Option<DateTime<Tz>> {
        let ms = parse_date(iso)?;
        Some(Utc.timestamp_millis_opt(ms).single()?.with_timezone(zone))
    };
    let Some(at) = delivery_iso.and_then(local) else {
        return String::new();
    };
    let day = |moment: &DateTime<Tz>| (moment.year(), moment.month(), moment.day());
    let same_day = match sent_iso.filter(|iso| !iso.is_empty()) {
        Some(sent) => local(sent).map(|sent| day(&sent)) == Some(day(&at)),
        None => true,
    };
    let when = if same_day {
        at.format("%-I:%M %p")
    } else {
        at.format("%b %-d, %-I:%M %p")
    };
    format!("\u{2713}\u{2713} {when}")
}

#[cfg(test)]
#[path = "rules_tests/read_receipts.rs"]
mod tests;
