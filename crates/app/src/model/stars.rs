//! Starred messages: ones the user marked to find again, from any
//! chat, listed together.

use serde_json::{Value, json};

/// The setting they are kept under.
pub const KEY: &str = "starredMessages";
pub const MOST: usize = 500;

pub const STAR_LABEL: &str = "Star";
pub const UNSTAR_LABEL: &str = "Remove star";
pub const GLYPH: &str = "\u{2605}";
pub const TITLE: &str = "Starred messages";
pub const NONE: &str = "No starred messages. Star one from its menu to find it here.";
pub const NONE_FOUND: &str = "No starred message has those words";
pub const PLACEHOLDER: &str = "Type to find one";
pub const REMOVE: &str = "Remove";
pub const FULL_TEXT: &str = "There are too many starred messages already. Remove some first.";

/// One starred message. The chat's name, the sender and the words are
/// kept with it, so that the list can be shown without the chat being
/// loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Star {
    pub chat_id: String,
    pub message_id: String,
    /// When the message was sent, and when it was starred.
    pub sent: i64,
    pub starred: i64,
    pub chat: String,
    pub who: String,
    pub words: String,
}

pub fn read(value: &[Value]) -> Vec<Star> {
    let text = |entry: &Value, key: &str| {
        entry
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let number = |entry: &Value, key: &str| entry.get(key).and_then(Value::as_i64).unwrap_or(0);
    value
        .iter()
        .map(|entry| Star {
            chat_id: text(entry, "chatId"),
            message_id: text(entry, "messageId"),
            sent: number(entry, "sent"),
            starred: number(entry, "starred"),
            chat: text(entry, "chat"),
            who: text(entry, "who"),
            words: text(entry, "words"),
        })
        .filter(|star| !star.chat_id.is_empty() && !star.message_id.is_empty())
        .take(MOST)
        .collect()
}

pub fn written(all: &[Star]) -> Vec<Value> {
    all.iter()
        .map(|s| {
            json!({"chatId": s.chat_id, "messageId": s.message_id, "sent": s.sent,
                   "starred": s.starred, "chat": s.chat, "who": s.who, "words": s.words})
        })
        .collect()
}

pub fn has(all: &[Star], message_id: &str) -> bool {
    all.iter().any(|star| star.message_id == message_id)
}

/// The list with a message starred. Nothing when it is full. A message
/// that is starred already keeps its place.
pub fn with(all: &[Star], new: Star) -> Option<Vec<Star>> {
    if has(all, &new.message_id) {
        return Some(all.to_vec());
    }
    if all.len() >= MOST {
        return None;
    }
    let mut list = all.to_vec();
    list.push(new);
    Some(list)
}

pub fn without(all: &[Star], message_id: &str) -> Vec<Star> {
    all.iter()
        .filter(|star| star.message_id != message_id)
        .cloned()
        .collect()
}

/// The stars to list for what was typed: the last starred first, held
/// to those whose chat, sender or words have every word typed.
pub fn listed(all: &[Star], query: &str) -> Vec<Star> {
    let wanted: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut list: Vec<Star> = all
        .iter()
        .filter(|star| {
            let text = format!("{} {} {}", star.chat, star.who, star.words).to_lowercase();
            wanted.iter().all(|word| text.contains(word))
        })
        .cloned()
        .collect();
    list.sort_by_key(|star| std::cmp::Reverse(star.starred));
    list
}

/// The line under a star's words: who, where and when.
pub fn caption<Tz: chrono::TimeZone>(star: &Star, zone: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let when = zone
        .timestamp_millis_opt(star.sent)
        .single()
        .filter(|_| star.sent > 0)
        .map(|at| at.format("%b %-d, %Y").to_string());
    [
        Some(star.who.clone()).filter(|who| !who.is_empty() && *who != star.chat),
        Some(star.chat.clone()).filter(|chat| !chat.is_empty()),
        when,
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" \u{00B7} ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn star(message: &str, starred: i64, words: &str) -> Star {
        Star {
            chat_id: "c".into(),
            message_id: message.into(),
            sent: 1_796_116_500_000,
            starred,
            chat: "Family".into(),
            who: "Sam".into(),
            words: words.into(),
        }
    }

    #[test]
    fn a_message_is_starred_once_and_the_star_can_be_removed() {
        let list = with(&[], star("a", 1, "the wifi password")).unwrap();
        let list = with(&list, star("b", 2, "flight lands at 6")).unwrap();
        assert_eq!(with(&list, star("a", 9, "again")).unwrap(), list);
        assert!(has(&list, "a") && !has(&list, "z"));
        assert_eq!(without(&list, "a").len(), 1);
        assert_eq!(read(&written(&list)), list);
        let full: Vec<Star> = (0..MOST)
            .map(|n| star(&format!("m{n}"), n as i64, "x"))
            .collect();
        assert_eq!(with(&full, star("more", 1, "x")), None);
        assert_eq!(
            read(&[json!({"chatId": "", "messageId": "m"}), json!(1)]).len(),
            0
        );
    }

    #[test]
    fn the_list_has_the_last_starred_first_and_is_narrowed_by_typing() {
        let list = vec![
            star("a", 1, "the wifi password"),
            star("b", 3, "flight lands at 6"),
            star("c", 2, "Wifi at the cabin"),
        ];
        let ids = |query: &str| -> Vec<String> {
            listed(&list, query)
                .into_iter()
                .map(|s| s.message_id)
                .collect()
        };
        assert_eq!(ids(""), ["b", "c", "a"]);
        assert_eq!(ids("WIFI"), ["c", "a"]);
        assert_eq!(ids("family sam"), ["b", "c", "a"]);
        assert_eq!(ids("cabin wifi"), ["c"]);
        assert!(ids("nothing").is_empty());
    }

    #[test]
    fn the_caption_says_who_where_and_when() {
        assert_eq!(
            caption(&star("a", 1, "x"), &Utc),
            "Sam \u{00B7} Family \u{00B7} Dec 1, 2026"
        );
        // In a chat with one person the name is said once.
        let single = Star {
            chat: "Sam".into(),
            sent: 0,
            ..star("a", 1, "x")
        };
        assert_eq!(caption(&single, &Utc), "Sam");
    }
}
