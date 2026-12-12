//! The people list of a conversation.
//!
//! A participant arrives with an id and, at best, a full name. The list
//! shows the friendliest name there is, the phone number beside it where one
//! is known, and never the same thing twice: a contact whose name is their
//! own number is not given the number again.

use crate::model::{Chat, Participant};
use std::collections::{HashMap, HashSet};

fn text(value: Option<&str>) -> &str {
    value.map_or("", str::trim)
}

/// Whether two labels would read as the same thing: the same text ignoring
/// case and a leading `@`, or the same phone number written two ways.
fn same_thing(a: &str, b: &str) -> bool {
    let strip = |v: &str| v.strip_prefix('@').unwrap_or(v).to_lowercase();
    if strip(a) == strip(b) {
        return true;
    }
    let digits = |v: &str| v.chars().filter(char::is_ascii_digit).collect::<String>();
    let (da, db) = (digits(a), digits(b));
    da.len() >= 7 && da == db
}

/// The name to show: full name, then username, then number, then the raw id.
pub fn participant_name(participant: &Participant) -> String {
    [
        text(participant.full_name.as_deref()),
        text(participant.username.as_deref()),
        text(participant.phone_number.as_deref()),
        participant.id.trim(),
    ]
    .into_iter()
    .find(|candidate| !candidate.is_empty())
    .unwrap_or("")
    .to_owned()
}

/// A second line under the name: the number or the username, unless it
/// repeats the name or `shown`, which is what is already beside the name.
pub fn participant_detail(participant: &Participant, shown: &str) -> String {
    let name = participant_name(participant);
    [
        text(participant.phone_number.as_deref()),
        text(participant.username.as_deref()),
    ]
    .into_iter()
    .filter(|value| !value.is_empty())
    .find(|value| !same_thing(value, &name) && (shown.is_empty() || !same_thing(value, shown)))
    .unwrap_or("")
    .to_owned()
}

/// The phone number to show beside the name.
///
/// `numbers` maps participant ids to numbers read out of Beeper Desktop's
/// own store, and is matched on the exact id. A participant's own
/// `phoneNumber` is the fallback. A number that is already the name is not
/// shown again.
pub fn participant_phone(
    participant: &Participant,
    numbers: Option<&HashMap<String, String>>,
) -> String {
    let id = participant.id.trim();
    let from_map = numbers
        .filter(|_| !id.is_empty())
        .and_then(|map| map.get(id))
        .map_or("", |number| number.trim());
    let number = if from_map.is_empty() {
        text(participant.phone_number.as_deref())
    } else {
        from_map
    };
    if number.is_empty() || same_thing(number, &participant_name(participant)) {
        String::new()
    } else {
        number.to_owned()
    }
}

/// The labels beside a person, in a fixed order.
pub fn participant_tags(participant: &Participant) -> Vec<&'static str> {
    [
        (participant.is_self, "You"),
        (participant.is_admin, "Admin"),
        (participant.is_pending, "Pending"),
        (participant.is_network_bot, "Bot"),
    ]
    .into_iter()
    .filter_map(|(on, tag)| on.then_some(tag))
    .collect()
}

/// One row of the people list.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub participant: Participant,
    pub id: String,
    pub name: String,
    pub phone: String,
    pub detail: String,
    pub tags: Vec<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct People {
    pub people: Vec<Person>,
    /// How many participants Beeper counted but did not send.
    pub hidden: u32,
}

fn rank(participant: &Participant) -> u8 {
    if participant.is_self {
        0
    } else if participant.is_admin {
        1
    } else {
        2
    }
}

/// Everyone in the chat: you first, then admins, then the rest by name.
pub fn participant_list(chat: &Chat, numbers: Option<&HashMap<String, String>>) -> People {
    let mut seen = HashSet::new();
    let mut people: Vec<Person> = chat
        .people()
        .iter()
        .filter(|participant| {
            let id = participant.id.trim();
            !id.is_empty() && seen.insert(id.to_owned())
        })
        .map(|participant| {
            let phone = participant_phone(participant, numbers);
            Person {
                id: participant.id.trim().to_owned(),
                name: participant_name(participant),
                detail: participant_detail(participant, &phone),
                tags: participant_tags(participant),
                phone,
                participant: participant.clone(),
            }
        })
        .collect();
    people.sort_by(|a, b| {
        rank(&a.participant)
            .cmp(&rank(&b.participant))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    let total = chat
        .participants
        .as_ref()
        .and_then(|p| p.total)
        .unwrap_or(0);
    let hidden = total.saturating_sub(people.len() as u32);
    People { people, hidden }
}

#[cfg(test)]
#[path = "rules_tests/participants.rs"]
mod tests;
