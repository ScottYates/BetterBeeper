//! The search over chats and messages in the sidebar: what is asked for,
//! how the answers are merged and listed, and the wording. It follows
//! `runSearch`, `mergeMessageHits`, `renderSearchResults`, `messageHit`
//! and `highlight` in the Electron app's `sidebar.js`.

use std::collections::HashSet;
use std::ops::Range;

use bb_core::history::store::SearchHit;
use bb_core::jsstr::utf16_prefix;
use bb_core::model::Message;
use serde_json::Value;

pub const PLACEHOLDER: &str = "Search chats and messages";
pub const OPEN_TIP: &str = "Search chats and messages";
pub const SCOPE_TIP: &str = "Search scope";
pub const PREVIOUS_TIP: &str = "Previous result";
pub const NEXT_TIP: &str = "Next result";
pub const SEARCHING: &str = "Searching\u{2026}";
pub const NO_MATCHES: &str = "No matches";
pub const NO_MATCHES_NOTE: &str = "No matches. Beeper only searches history it has indexed, and the local store only knows chats you have opened.";
pub const CHATS_HEADING: &str = "Chats";
pub const MESSAGES_HEADING: &str = "Messages";
/// How long the box waits after the last key before it searches.
pub const DEBOUNCE_MS: u64 = 320;
/// How many chats and local messages are asked for.
pub const CHAT_LIMIT: u32 = 50;
pub const LOCAL_LIMIT: usize = 50;
/// The most Beeper accepts for a message search. More is refused.
pub const REMOTE_LIMIT: u32 = 20;

/// What is searched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    All,
    Chats,
    Messages,
}

impl Scope {
    pub const EVERY: [Scope; 3] = [Scope::All, Scope::Chats, Scope::Messages];

    pub fn label(self) -> &'static str {
        match self {
            Scope::All => "All",
            Scope::Chats => "Chats",
            Scope::Messages => "Messages",
        }
    }

    /// The scope after this one, round the three.
    pub fn next(self) -> Scope {
        match self {
            Scope::All => Scope::Chats,
            Scope::Chats => Scope::Messages,
            Scope::Messages => Scope::All,
        }
    }

    pub fn wants_chats(self) -> bool {
        self != Scope::Messages
    }

    pub fn wants_messages(self) -> bool {
        self != Scope::Chats
    }
}

/// A message the search found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub chat_id: String,
    pub id: String,
    /// When it was sent, in milliseconds. A hit further back than the page
    /// a chat opens with is found by it.
    pub ts: Option<i64>,
    pub text: String,
    pub sender_name: Option<String>,
    /// The chat's name as the local store kept it.
    pub chat_title: Option<String>,
}

/// A hit from the local store.
pub fn local_hit(hit: SearchHit) -> Hit {
    Hit {
        chat_id: hit.chat_id,
        id: hit.id,
        ts: Some(hit.ts),
        text: hit.text,
        sender_name: hit.sender_name,
        chat_title: hit.chat_title,
    }
}

/// A hit from Beeper's answer, or nothing when it has no id.
pub fn remote_hit(message: &Value) -> Option<Hit> {
    let message: Message = serde_json::from_value(message.clone()).ok()?;
    if message.id.is_empty() {
        return None;
    }
    let ts = Some(message.ts()).filter(|ts| *ts != 0);
    let text = [message.text.as_deref(), message.type_.as_deref()]
        .into_iter()
        .flatten()
        .find(|text| !text.is_empty())
        .unwrap_or("message")
        .to_owned();
    Some(Hit {
        chat_id: message.chat_id,
        id: message.id,
        ts,
        text,
        sender_name: message.sender_name.filter(|name| !name.is_empty()),
        chat_title: None,
    })
}

/// Local hits first, because the store reaches further back, then
/// Beeper's for chats the store has never seen. A message both know is
/// listed once.
pub fn merge_hits(local: Vec<Hit>, remote: Vec<Hit>) -> Vec<Hit> {
    let mut seen = HashSet::new();
    local
        .into_iter()
        .chain(remote)
        // A message that names no chat cannot be opened.
        .filter(|hit| !hit.chat_id.is_empty())
        .filter(|hit| !hit.id.is_empty() && seen.insert((hit.chat_id.clone(), hit.id.clone())))
        .collect()
}

/// The line over the results. `messages` is nothing when only chats were
/// searched.
pub fn summary(chats: usize, messages: Option<usize>, query: &str) -> String {
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    let messages = match messages {
        Some(n) => format!(" \u{b7} {n} message{}", plural(n)),
        None => String::new(),
    };
    format!(
        "{chats} chat{}{messages} for \u{201c}{query}\u{201d}",
        plural(chats)
    )
}

/// Beside the box: what the arrows are on and how many results there are.
pub fn count_text(searching: bool, current: Option<usize>, total: usize) -> String {
    if searching {
        return SEARCHING.to_owned();
    }
    match current {
        Some(current) if total > 0 => format!("{} of {total}", current + 1),
        _ => NO_MATCHES.to_owned(),
    }
}

/// The chat's name: as this session knows it, or as the store kept it.
fn chat_of<'a>(hit: &'a Hit, chat_name: Option<&'a str>) -> Option<&'a str> {
    chat_name
        .or(hit.chat_title.as_deref())
        .filter(|name| !name.is_empty())
}

/// The two lines of a message result. `chat_name` is the name of the chat
/// as this session knows it, when it does.
pub fn hit_lines(hit: &Hit, chat_name: Option<&str>) -> (String, String) {
    let chat = chat_of(hit, chat_name).unwrap_or("Chat");
    let sender = hit.sender_name.as_deref().unwrap_or("Unknown");
    (
        format!("{chat} \u{b7} {sender}"),
        // One line: the breaks in a message are drawn as spaces.
        utf16_prefix(
            &hit.text.split_whitespace().collect::<Vec<_>>().join(" "),
            140,
        )
        .to_owned(),
    )
}

/// The name a result's avatar is drawn from.
pub fn hit_avatar_name(hit: &Hit, chat_name: Option<&str>) -> String {
    chat_of(hit, chat_name)
        .or(hit.sender_name.as_deref())
        .unwrap_or("?")
        .to_owned()
}

/// The parts of `text` to mark: every place one of the query's words of
/// two letters or more is found, whatever its case. In order and without
/// overlap.
pub fn marks(text: &str, query: &str) -> Vec<Range<usize>> {
    let terms: Vec<Vec<char>> = query
        .split_whitespace()
        .map(|term| term.chars().collect::<Vec<_>>())
        .filter(|term| term.len() > 1)
        .collect();
    let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
    let places: Vec<(usize, char)> = text.char_indices().collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at < places.len() {
        let matched = terms.iter().find(|term| {
            term.len() <= places.len() - at
                && term
                    .iter()
                    .zip(&places[at..])
                    .all(|(want, (_, have))| same(*want, *have))
        });
        match matched {
            Some(term) => {
                let end = places
                    .get(at + term.len())
                    .map_or(text.len(), |(index, _)| *index);
                found.push(places[at].0..end);
                at += term.len();
            }
            None => at += 1,
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn hit(chat: &str, id: &str) -> Hit {
        Hit {
            chat_id: chat.into(),
            id: id.into(),
            ts: None,
            text: String::new(),
            sender_name: None,
            chat_title: None,
        }
    }

    #[test]
    fn the_scope_says_what_is_asked_for() {
        assert!(Scope::All.wants_chats() && Scope::All.wants_messages());
        assert!(Scope::Chats.wants_chats() && !Scope::Chats.wants_messages());
        assert!(!Scope::Messages.wants_chats() && Scope::Messages.wants_messages());
        assert_eq!(Scope::default(), Scope::All);
        assert_eq!(
            Scope::EVERY.map(Scope::next),
            [Scope::Chats, Scope::Messages, Scope::All]
        );
    }

    #[test]
    fn hits_are_read_from_both_sources() {
        let local = local_hit(SearchHit {
            chat_id: "c1".into(),
            id: "m1".into(),
            text: "hello".into(),
            ts: 1700,
            sender_id: Some("@a".into()),
            sender_name: Some("Ana".into()),
            chat_title: Some("Family".into()),
        });
        assert_eq!(
            local,
            Hit {
                chat_id: "c1".into(),
                id: "m1".into(),
                ts: Some(1700),
                text: "hello".into(),
                sender_name: Some("Ana".into()),
                chat_title: Some("Family".into()),
            }
        );
        let remote = remote_hit(&json!({"id": "m2", "chatID": "c2", "text": "hi",
            "senderName": "Tom", "timestamp": "2026-12-11T09:00:00Z"}))
        .unwrap();
        assert_eq!(remote.chat_id, "c2");
        assert_eq!(remote.ts, Some(1_796_979_600_000));
        assert_eq!(remote.sender_name.as_deref(), Some("Tom"));
        // With no text the kind stands for it, then the word "message".
        assert_eq!(
            remote_hit(&json!({"id": "m3", "type": "IMAGE"}))
                .unwrap()
                .text,
            "IMAGE"
        );
        assert_eq!(remote_hit(&json!({"id": "m4"})).unwrap().text, "message");
        assert_eq!(remote_hit(&json!({"chatID": "c2", "text": "no id"})), None);
        // A message that names no chat cannot be opened.
        let lost = Hit {
            chat_id: String::new(),
            ..hit("", "m7")
        };
        assert!(merge_hits(vec![lost.clone()], vec![lost]).is_empty());
    }

    #[test]
    fn local_hits_come_first_and_a_message_is_listed_once() {
        let merged = merge_hits(
            vec![hit("c1", "m1"), hit("c1", "m2"), hit("c1", "")],
            vec![hit("c1", "m2"), hit("c2", "m2"), hit("c2", "m9")],
        );
        let keys: Vec<(&str, &str)> = merged
            .iter()
            .map(|h| (h.chat_id.as_str(), h.id.as_str()))
            .collect();
        assert_eq!(
            keys,
            [("c1", "m1"), ("c1", "m2"), ("c2", "m2"), ("c2", "m9")]
        );
    }

    #[test]
    fn the_summary_and_the_count() {
        assert_eq!(
            summary(1, Some(2), "tea"),
            "1 chat \u{b7} 2 messages for \u{201c}tea\u{201d}"
        );
        assert_eq!(
            summary(2, Some(1), "tea"),
            "2 chats \u{b7} 1 message for \u{201c}tea\u{201d}"
        );
        assert_eq!(summary(0, None, "x"), "0 chats for \u{201c}x\u{201d}");
        assert_eq!(count_text(true, Some(0), 3), SEARCHING);
        assert_eq!(count_text(false, Some(1), 3), "2 of 3");
        assert_eq!(count_text(false, None, 0), NO_MATCHES);
    }

    #[test]
    fn a_message_result_names_its_chat_and_sender() {
        let mut found = hit("c1", "m1");
        found.text = "x".repeat(200);
        assert_eq!(
            hit_lines(&found, None),
            ("Chat \u{b7} Unknown".to_owned(), "x".repeat(140))
        );
        assert_eq!(hit_avatar_name(&found, None), "?");
        found.text = "one\n\ntwo  three".into();
        assert_eq!(hit_lines(&found, None).1, "one two three");
        found.text = "x".repeat(200);
        found.sender_name = Some("Ana".into());
        found.chat_title = Some("Stored name".into());
        assert_eq!(hit_lines(&found, None).0, "Stored name \u{b7} Ana");
        assert_eq!(hit_lines(&found, Some("Family")).0, "Family \u{b7} Ana");
        assert_eq!(hit_avatar_name(&found, Some("Family")), "Family");
        found.chat_title = None;
        assert_eq!(hit_avatar_name(&found, None), "Ana");
    }

    #[test]
    fn the_words_of_the_query_are_marked() {
        let text = "Tea at ten? TEA is at 5.";
        let found =
            |query| -> Vec<&str> { marks(text, query).into_iter().map(|r| &text[r]).collect() };
        assert_eq!(found("tea"), ["Tea", "TEA"]);
        // A word of one letter is not marked; the others are, in order.
        assert_eq!(found("a at  tea"), ["Tea", "at", "TEA", "at"]);
        assert!(found("").is_empty());
        assert!(found("zzz").is_empty());
        // Characters that mean something in a pattern are plain text here.
        assert_eq!(found("5."), ["5."]);
        // Letters that change length with their case do not shift a mark.
        let odd = "\u{130}stanbul tea";
        assert_eq!(
            marks(odd, "tea")
                .into_iter()
                .map(|r| &odd[r])
                .collect::<Vec<_>>(),
            ["tea"]
        );
    }
}
