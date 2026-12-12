//! Refreshing the names of the people in a chat.
//!
//! Beeper calls a contact it has no name for by its number. A number is
//! contact information and not a name, so it never overwrites a name the app
//! already has, and a participant list that is plainly short is merged into
//! the one the app holds instead of replacing it.

use crate::model::{Chat, Message, Participant, ParticipantList, spread};
use serde_json::Value;
use std::collections::HashMap;

/// Whether the text is a phone number: it has a digit and nothing but
/// digits, spaces and `+ ( ) . -`.
pub fn is_phone_number(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed.bytes().any(|b| b.is_ascii_digit())
        && trimmed
            .chars()
            .all(|c| c.is_ascii_digit() || c.is_whitespace() || "+().-".contains(c))
}

/// A name for the participant, or nothing. A number is not a name.
pub fn contact_name(participant: &Participant) -> Option<String> {
    [
        participant.full_name.as_deref(),
        participant.username.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .find(|candidate| !candidate.is_empty() && !is_phone_number(candidate))
    .map(str::to_owned)
}

/// The participant list to keep after a refresh.
///
/// An empty fresh list is no information, so the previous one is kept. A
/// fresh list that is complete replaces it: somebody leaving is real. A fresh
/// list that says there is more than it carries is merged, with the fresh
/// copy of each person winning.
pub fn merge_participants(
    previous: Option<&ParticipantList>,
    fresh: Option<&ParticipantList>,
) -> ParticipantList {
    let prev_items = previous.map_or(&[][..], |p| &p.items);
    let fresh_items = fresh.map_or(&[][..], |p| &p.items);
    let fresh_more = fresh.is_some_and(|p| p.has_more);
    let fresh_total = fresh.and_then(|p| p.total);

    if fresh_items.is_empty() {
        return ParticipantList {
            items: prev_items.to_vec(),
            has_more: previous.is_some_and(|p| p.has_more),
            total: previous.and_then(|p| p.total),
            ..Default::default()
        };
    }

    let complete =
        !fresh_more && fresh_total.is_none_or(|total| total as usize <= fresh_items.len());
    if complete {
        return ParticipantList {
            items: fresh_items.to_vec(),
            has_more: false,
            total: Some(fresh_total.unwrap_or(fresh_items.len() as u32)),
            ..Default::default()
        };
    }

    // People we knew about first, in the order we knew them; a fresh copy
    // replaces the old one in place.
    let mut items: Vec<Participant> = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut without_id = Vec::new();
    for person in prev_items.iter().chain(fresh_items) {
        if person.id.is_empty() {
            without_id.push(person.clone());
        } else if let Some(&at) = index.get(person.id.as_str()) {
            items[at] = person.clone();
        } else {
            index.insert(&person.id, items.len());
            items.push(person.clone());
        }
    }
    items.extend(without_id);
    ParticipantList {
        items,
        has_more: fresh_more,
        total: fresh_total.or(previous.and_then(|p| p.total)),
        ..Default::default()
    }
}

/// Participant id to name, for everyone who has a name.
///
/// `skip_self` leaves you out: your own messages are never renamed, and the
/// map that goes to the store has to agree with that.
pub fn name_map(participants: &[Participant], skip_self: bool) -> HashMap<String, String> {
    participants
        .iter()
        .filter(|person| !person.id.is_empty() && !(skip_self && person.is_self))
        .filter_map(|person| Some((person.id.clone(), contact_name(person)?)))
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Renamed {
    /// Every message, with the new names applied.
    pub messages: Vec<Message>,
    /// Only the messages whose sender name changed.
    pub renamed: Vec<Message>,
}

/// Puts the current names on other people's messages. The input is not
/// changed.
pub fn apply_names(messages: &[Message], names: &HashMap<String, String>) -> Renamed {
    let mut renamed = Vec::new();
    let messages = messages
        .iter()
        .map(|message| {
            let name = (!message.is_sender)
                .then(|| names.get(message.sender_id.as_deref().unwrap_or("")))
                .flatten()
                .filter(|name| {
                    !name.is_empty() && Some(name.as_str()) != message.sender_name.as_deref()
                });
            match name {
                Some(name) => {
                    let next = Message {
                        sender_name: Some(name.clone()),
                        ..message.clone()
                    };
                    renamed.push(next.clone());
                    next
                }
                None => message.clone(),
            }
        })
        .collect();
    Renamed { messages, renamed }
}

/// The chat to keep after its details were fetched again.
///
/// `fresh` is the chat as Beeper sent it. The participants are merged, and
/// an unread count the app already holds is kept: the app may have just
/// cleared it, and the server's copy can be a moment behind.
pub fn merge_chat_info(previous: Option<&Chat>, fresh: Option<&Value>) -> Option<Chat> {
    let Some(fresh) = fresh.filter(|value| value.is_object()) else {
        return previous.cloned();
    };
    let mut merged: Chat = spread(previous, fresh);
    let fresh_people: Option<ParticipantList> = fresh
        .get("participants")
        .and_then(|value| serde_json::from_value(value.clone()).ok());
    merged.participants = Some(merge_participants(
        previous.and_then(|chat| chat.participants.as_ref()),
        fresh_people.as_ref(),
    ));
    if let Some(count) = previous.and_then(|chat| chat.unread_count) {
        merged.unread_count = Some(count);
    }
    Some(merged)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameChange {
    pub id: String,
    pub from: Option<String>,
    pub to: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContactReport {
    /// One entry per person whose name on screen would change.
    pub renamed: Vec<NameChange>,
    /// Numbers of the people Beeper has no name for.
    pub unnamed: Vec<String>,
}

pub fn contact_report(
    participants: &[Participant],
    messages: &[Message],
    names: &HashMap<String, String>,
) -> ContactReport {
    let mut renamed: Vec<NameChange> = Vec::new();
    for message in messages.iter().filter(|message| !message.is_sender) {
        let id = message.sender_id.as_deref().unwrap_or("");
        let Some(to) = names.get(id).filter(|to| !to.is_empty()) else {
            continue;
        };
        if Some(to.as_str()) == message.sender_name.as_deref() || renamed.iter().any(|c| c.id == id)
        {
            continue;
        }
        renamed.push(NameChange {
            id: id.to_owned(),
            from: message.sender_name.clone(),
            to: to.clone(),
        });
    }
    let unnamed = participants
        .iter()
        .filter(|person| {
            !person.id.is_empty() && !person.is_self && !names.contains_key(&person.id)
        })
        .filter_map(|person| person.phone_number.as_deref().map(str::trim))
        .filter(|number| !number.is_empty())
        .map(str::to_owned)
        .collect();
    ContactReport { renamed, unnamed }
}

/// The toast after a contact refresh. `written` is how many names the store
/// changed, which covers the whole conversation and not only the page on
/// screen.
pub fn contact_refresh_message(report: &ContactReport, written: usize) -> String {
    if written > 0 {
        let head = format!(
            "Updated {written} name{}",
            if written == 1 { "" } else { "s" }
        );
        let changed: Vec<&str> = report
            .renamed
            .iter()
            .map(|entry| entry.to.as_str())
            .collect();
        return if changed.is_empty() {
            head
        } else {
            format!("{head}: {}", list(&changed, 3))
        };
    }
    if !report.unnamed.is_empty() {
        let unnamed: Vec<&str> = report.unnamed.iter().map(String::as_str).collect();
        return format!("Beeper has no name yet for {}", list(&unnamed, 2));
    }
    "No contact changes".to_owned()
}

fn list(items: &[&str], max: usize) -> String {
    let shown = items
        .iter()
        .take(max)
        .copied()
        .collect::<Vec<_>>()
        .join(", ");
    if items.len() > max {
        format!("{shown} and {} more", items.len() - max)
    } else {
        shown
    }
}

#[cfg(test)]
#[path = "rules_tests/contact_refresh.rs"]
mod tests;
