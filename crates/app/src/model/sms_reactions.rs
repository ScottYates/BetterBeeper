//! Reactions on a network that has none of its own: text messages.
//!
//! Over SMS a reaction travels as a message that names the emoji and
//! quotes the message it is for. Phones write it in two ways: Android
//! as the emoji, `to`, and the quoted words; iPhones as a verb and the
//! quoted words. Here such a message is sent for a reaction, and one
//! that arrives is shown as a reaction on the message it quotes.

use std::collections::{HashMap, HashSet};

use bb_core::model::{Message, Reaction};
use bb_core::rich_text::readable_line;
use bb_core::send_status::{SendState, send_state};

/// As much of the quoted message as is sent, in characters.
pub const QUOTED_MOST: usize = 80;
/// How far back the quoted message is looked for.
const LOOK_BACK: usize = 300;
/// The fewest characters of a shortened quote that are matched.
const STEM_LEAST: usize = 8;

/// Said when a reaction sent as a text is asked to be taken away.
pub const NO_TAKING_BACK: &str =
    "On this network a reaction is sent as a text message, and cannot be taken back";
/// Said when the message has no words to quote.
pub const NOTHING_TO_QUOTE: &str =
    "On this network a reaction quotes the message, and this one has no text";

/// Whether reactions on a network go as text messages. `network` is
/// the network's name as the chat or its account gives it.
pub fn by_text(network: &str) -> bool {
    let name: String = network
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    name == "googlevoice"
}

/// A message's words as they are quoted and compared: on one line,
/// spaces single.
fn words(message: &Message) -> String {
    readable_line(message.text.as_deref().unwrap_or_default())
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The text that carries a reaction to a message, the way Android
/// phones write it. Nothing when the message has no words to quote.
pub fn sent_text(key: &str, original: &Message) -> Option<String> {
    let quoted = words(original);
    if quoted.is_empty() || key.trim().is_empty() {
        return None;
    }
    let quoted = if quoted.chars().count() > QUOTED_MOST {
        let cut: String = quoted.chars().take(QUOTED_MOST).collect();
        format!("{}\u{2026}", cut.trim_end())
    } else {
        quoted
    };
    Some(format!("{key} to \"{quoted}\""))
}

/// A reaction read from a message's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub key: String,
    /// The words it quotes, without the quote marks.
    pub quoted: String,
    /// It takes the reaction away again.
    pub removed: bool,
}

/// The verbs iPhones write, and what they take away.
const VERBS: [(&str, &str, &str); 6] = [
    ("Loved", "a heart", "\u{2764}\u{FE0F}"),
    ("Liked", "a like", "\u{1F44D}"),
    ("Disliked", "a dislike", "\u{1F44E}"),
    ("Laughed at", "a laugh", "\u{1F602}"),
    ("Emphasized", "an exclamation", "\u{203C}\u{FE0F}"),
    ("Questioned", "a question mark", "\u{2753}"),
];

/// What stands between quote marks, when the rest of the text is
/// nothing but them: straight, or curled as phones write them.
fn quoted(rest: &str) -> Option<String> {
    let rest = rest.trim();
    let mut chars = rest.chars();
    let (open, close) = (chars.next()?, chars.next_back()?);
    let pair = matches!(
        (open, close),
        ('"', '"') | ('\u{201C}', '\u{201D}') | ('\u{201C}', '"') | ('"', '\u{201D}')
    );
    let inside = chars.as_str().trim();
    (pair && !inside.is_empty()).then(|| inside.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Whether a piece of text can be an emoji: short, with no letter,
/// digit or space of the plain alphabet in it, and not all plain signs.
fn emoji_like(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 40
        && !key.chars().any(|c| c.is_ascii() || c.is_whitespace())
        && !key.chars().any(char::is_alphabetic)
}

/// The reaction a text message carries, if it is one.
pub fn read(text: &str) -> Option<Read> {
    let text = readable_line(text);
    let text = text.trim();
    // Android: the emoji, "to", the quote. Newer iPhones put
    // "Reacted" before it.
    let plain = text.strip_prefix("Reacted ").unwrap_or(text);
    if let Some((key, rest)) = plain.split_once(" to ")
        && emoji_like(key.trim())
        && let Some(quoted) = quoted(rest)
    {
        return Some(Read {
            key: key.trim().to_owned(),
            quoted,
            removed: false,
        });
    }
    // iPhones: a verb and the quote, or "Removed" what it was "from".
    for (verb, thing, key) in VERBS {
        let found = text
            .strip_prefix(verb)
            .filter(|rest| rest.starts_with(' '))
            .map(|rest| (rest, false))
            .or_else(|| {
                text.strip_prefix("Removed ")
                    .and_then(|rest| rest.strip_prefix(thing))
                    .and_then(|rest| rest.strip_prefix(" from "))
                    .map(|rest| (rest, true))
            });
        if let Some((rest, removed)) = found
            && let Some(quoted) = quoted(rest)
        {
            return Some(Read {
                key: key.to_owned(),
                quoted,
                removed,
            });
        }
    }
    None
}

/// The reactions that arrived as text messages, by the message each is
/// for, and those text messages themselves, which are not shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folded {
    pub added: HashMap<String, Vec<Reaction>>,
    pub hidden: HashSet<String>,
}

impl Folded {
    /// A message's reactions with the ones that came as text.
    pub fn reactions_of(&self, message: &Message) -> Vec<Reaction> {
        let mut all = message.reactions.clone();
        all.extend(self.added.get(&message.id).into_iter().flatten().cloned());
        all
    }

    /// Whether we have given this reaction to the message as a text.
    pub fn is_mine(&self, message_id: &str, key: &str) -> bool {
        self.added.get(message_id).is_some_and(|list| {
            list.iter()
                .any(|r| r.is_self == Some(true) && r.key() == Some(key))
        })
    }
}

/// Reads the messages of a chat, oldest first, for reactions sent as
/// text. One is taken as a reaction only when the message it quotes is
/// found before it; otherwise it stays a message like any other. A
/// quote that was shortened matches a message that starts with it. A
/// send of ours that failed stays a message, so that it can be seen
/// and sent again.
pub fn folded(messages: &[Message]) -> Folded {
    let mut out = Folded::default();
    let all: Vec<String> = messages.iter().map(words).collect();
    for (at, message) in messages.iter().enumerate() {
        if message.is_deleted || send_state(message) == SendState::Failed {
            continue;
        }
        let Some(read) = read(message.text.as_deref().unwrap_or_default()) else {
            continue;
        };
        if !message.attachments.is_empty() {
            continue;
        }
        let stem = read
            .quoted
            .strip_suffix('\u{2026}')
            .or_else(|| read.quoted.strip_suffix("..."))
            .map(str::trim_end)
            .filter(|stem| stem.chars().count() >= STEM_LEAST);
        let target = (at.saturating_sub(LOOK_BACK)..at).rev().find(|&earlier| {
            let candidate = &messages[earlier];
            !out.hidden.contains(&candidate.id)
                && !candidate.is_deleted
                && !candidate.id.is_empty()
                && (all[earlier] == read.quoted
                    || stem.is_some_and(|stem| all[earlier].starts_with(stem)))
        });
        let Some(target) = target else {
            continue;
        };
        let who = message
            .sender_id
            .clone()
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| if message.is_sender { "me" } else { "them" }.to_owned());
        let list = out.added.entry(messages[target].id.clone()).or_default();
        let same = |r: &Reaction| {
            r.key() == Some(read.key.as_str()) && r.participant_id.as_deref() == Some(who.as_str())
        };
        if read.removed {
            list.retain(|r| !same(r));
        } else if !list.iter().any(same) {
            list.push(Reaction {
                id: Some(message.id.clone()),
                reaction_key: Some(read.key.clone()),
                participant_id: Some(who),
                is_self: Some(message.is_sender),
                ..Reaction::default()
            });
        }
        out.hidden.insert(message.id.clone());
    }
    out.added.retain(|_, list| !list.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn messages(value: serde_json::Value) -> Vec<Message> {
        serde_json::from_value(value).unwrap()
    }

    const HEART: &str = "\u{2764}\u{FE0F}";

    #[test]
    fn only_google_voice_sends_reactions_as_text() {
        for name in [
            "Google Voice",
            "googlevoice",
            "google-voice",
            "GOOGLE VOICE",
        ] {
            assert!(by_text(name), "{name}");
        }
        for name in [
            "",
            "Signal",
            "WhatsApp",
            "Google Messages",
            "Google Chat",
            "SMS",
        ] {
            assert!(!by_text(name), "{name}");
        }
    }

    #[test]
    fn a_reaction_is_written_as_the_emoji_and_the_quoted_words() {
        let one = &messages(json!([{"id": "1", "text": "see you  at\nnoon"}]))[0];
        assert_eq!(
            sent_text(HEART, one),
            Some(format!("{HEART} to \"see you at noon\""))
        );
        // Written as HTML: its words.
        let rich = &messages(json!([{"id": "1", "text": "one<br>two <b>three</b>"}]))[0];
        assert_eq!(
            sent_text("+", rich),
            Some("+ to \"one two three\"".to_owned())
        );
        // A long one is cut, and says so.
        let long = &messages(json!([{"id": "1", "text": "word ".repeat(40)}]))[0];
        let sent = sent_text(HEART, long).unwrap();
        assert!(sent.ends_with("\u{2026}\""), "{sent}");
        assert_eq!(sent.chars().count(), HEART.chars().count() + 5 + 79 + 2);
        // No words, no reaction.
        let bare = &messages(json!([{"id": "1", "attachments": [{"type": "img"}]}]))[0];
        assert_eq!(sent_text(HEART, bare), None);
        assert_eq!(sent_text(" ", one), None);
    }

    #[test]
    fn reactions_are_read_the_way_phones_write_them() {
        let got = |text: &str| read(text).map(|r| (r.key, r.quoted, r.removed));
        let some = |key: &str, quoted: &str, removed: bool| {
            Some((key.to_owned(), quoted.to_owned(), removed))
        };
        assert_eq!(
            got(&format!("{HEART} to \"hi there\"")),
            some(HEART, "hi there", false)
        );
        assert_eq!(
            got("\u{1F602} to \u{201C}she said \"no\" twice\u{201D}"),
            some("\u{1F602}", "she said \"no\" twice", false)
        );
        assert_eq!(
            got("Reacted \u{1F389} to \u{201C}we won\u{201D}"),
            some("\u{1F389}", "we won", false)
        );
        assert_eq!(got("Loved \u{201C}hi\u{201D}"), some(HEART, "hi", false));
        assert_eq!(got("Laughed at \"hi\""), some("\u{1F602}", "hi", false));
        assert_eq!(
            got("Removed a heart from \u{201C}hi\u{201D}"),
            some(HEART, "hi", true)
        );
        assert_eq!(
            got("Removed a question mark from \"hi\""),
            some("\u{2753}", "hi", true)
        );
        // Ordinary messages are no reactions.
        for text in [
            "",
            "Loved it",
            "Lovedx \"hi\"",
            "Liked \"hi\" a lot",
            "going to \"the place\"",
            "I went to \"the place\"",
            "2 to \"4\"",
            ":) to \"hi\"",
            &format!("{HEART} to hi"),
            &format!("{HEART} to \"\""),
            &format!("{HEART} to \"hi\" and more"),
            "Removed a hat from \"hi\"",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn a_reaction_that_came_as_text_is_put_on_the_message_it_quotes() {
        let all = messages(json!([
            {"id": "1", "text": "lunch at noon?", "isSender": true},
            {"id": "2", "text": "lunch at noon?", "isSender": true},
            {"id": "3", "text": format!("{HEART} to \"lunch at noon?\""), "senderID": "@sam"},
            {"id": "4", "text": "Liked \u{201C}lunch at noon?\u{201D}", "senderID": "@sam"},
            {"id": "5", "text": format!("{HEART} to \"lunch at noon?\""), "senderID": "@sam"},
            {"id": "6", "text": "\u{1F602} to \"never said\"", "senderID": "@sam"},
            {"id": "7", "text": "a very long message that goes on and on about nothing at all"},
            {"id": "8", "text": "\u{1F44D} to \"a very long message that\u{2026}\"", "isSender": true},
            {"id": "9", "text": "\u{1F44D} to \"a ver\u{2026}\"", "isSender": true},
        ]));
        let folded = folded(&all);
        // The newest message with those words gets them; the same
        // reaction twice from one person is one.
        let on_two: Vec<(Option<&str>, Option<bool>)> = folded.added["2"]
            .iter()
            .map(|r| (r.key(), r.is_self))
            .collect();
        assert_eq!(
            on_two,
            [(Some(HEART), Some(false)), (Some("\u{1F44D}"), Some(false))]
        );
        assert!(!folded.added.contains_key("1"));
        // A shortened quote finds the message that starts with it, and
        // ours is known as ours.
        assert!(folded.is_mine("7", "\u{1F44D}"));
        assert!(!folded.is_mine("7", HEART));
        assert!(!folded.is_mine("2", HEART));
        // The texts that were taken as reactions are not shown. One
        // that quotes nothing here, or too little, stays a message.
        let mut hidden: Vec<&str> = folded.hidden.iter().map(String::as_str).collect();
        hidden.sort();
        assert_eq!(hidden, ["3", "4", "5", "8"]);
        assert_eq!(folded.reactions_of(&all[1]).len(), 2);
        assert_eq!(folded.reactions_of(&all[0]).len(), 0);
    }

    #[test]
    fn a_reaction_is_taken_away_again_by_the_text_that_says_so() {
        let all = messages(json!([
            {"id": "1", "text": "hi"},
            {"id": "2", "text": "Loved \u{201C}hi\u{201D}", "senderID": "@sam"},
            {"id": "3", "text": "Liked \u{201C}hi\u{201D}", "senderID": "@ann"},
            {"id": "4", "text": "Removed a heart from \u{201C}hi\u{201D}", "senderID": "@sam"},
            {"id": "5", "text": "Removed a like from \u{201C}hi\u{201D}", "senderID": "@sam"},
        ]));
        let folded = folded(&all);
        let left: Vec<Option<&str>> = folded.added["1"].iter().map(|r| r.key()).collect();
        assert_eq!(left, [Some("\u{1F44D}")]);
        assert_eq!(folded.hidden.len(), 4);
    }

    #[test]
    fn what_is_no_settled_text_message_is_left_alone() {
        let all = messages(json!([
            {"id": "1", "text": "hi"},
            // A send of ours that failed stays to be seen.
            {"id": "2", "text": format!("{HEART} to \"hi\""), "isSender": true,
             "_sendState": "failed", "sendStatus": "failed"},
            // Deleted, and one with a file.
            {"id": "3", "text": format!("{HEART} to \"hi\""), "isDeleted": true},
            {"id": "4", "text": format!("{HEART} to \"hi\""), "attachments": [{"type": "img"}]},
            // A reaction to a reaction text is not chained.
            {"id": "5", "text": "\u{1F44D} to \"hi\"", "senderID": "@sam"},
            {"id": "6", "text": "\u{1F602} to \"\u{1F44D} to \"hi\"\"", "senderID": "@ann"},
        ]));
        let folded = folded(&all);
        let mut hidden: Vec<&str> = folded.hidden.iter().map(String::as_str).collect();
        hidden.sort();
        assert!(hidden.contains(&"5"));
        assert!(!hidden.contains(&"3") && !hidden.contains(&"4") && !hidden.contains(&"6"));
        assert_eq!(folded.added["1"].len(), 1);
    }
}
