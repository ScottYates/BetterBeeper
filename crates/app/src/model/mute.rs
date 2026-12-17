//! Muting a chat for a time. Beeper mutes a chat until it is unmuted.
//! The app remembers, per chat, the moment a timed mute ends, and
//! unmutes the chat when that moment has come.

use serde_json::{Map, Value};

/// The setting the ends of timed mutes are kept under: chat id to the
/// moment, in milliseconds since 1970.
pub const KEY: &str = "muteUntil";
/// The lengths the menu offers, in hours, and what it says for each.
pub const TIMED: [(u32, &str); 2] = [(1, "Mute for 1 hour"), (8, "Mute for 8 hours")];
/// How often the ends are looked at, in seconds.
pub const CHECK_SECONDS: u64 = 30;

/// How long the end of a chat that is not in the list is kept after it
/// has come: thirty days. The list may not be read yet, or not hold the
/// chat; a chat that never comes back is forgotten after this.
pub const KEEP_UNKNOWN_MS: i64 = 30 * 24 * 3_600_000;

/// Whether the end of a chat that is not in the list is forgotten now.
/// An end that is no number is.
pub fn forgotten(end: Option<&Value>, now_ms: i64) -> bool {
    end.and_then(Value::as_i64)
        .is_none_or(|end| end.saturating_add(KEEP_UNKNOWN_MS) <= now_ms)
}

/// The moment a mute of this length ends when it starts now.
pub fn end(now_ms: i64, hours: u32) -> i64 {
    now_ms + i64::from(hours) * 3_600_000
}

/// The chats whose timed mute has ended, in the order of their ids.
/// An end that is no number counts as over, so that it is cleared.
pub fn due(ends: &Map<String, Value>, now_ms: i64) -> Vec<String> {
    let mut due: Vec<String> = ends
        .iter()
        .filter(|(_, end)| end.as_i64().is_none_or(|end| end <= now_ms))
        .map(|(chat, _)| chat.clone())
        .collect();
    due.sort();
    due
}

/// The ends with one chat's set, or taken out.
pub fn with(ends: &Map<String, Value>, chat_id: &str, end: Option<i64>) -> Map<String, Value> {
    let mut ends = ends.clone();
    match end {
        Some(end) => ends.insert(chat_id.to_owned(), Value::from(end)),
        None => ends.remove(chat_id),
    };
    ends
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn ends(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn the_end_of_a_chat_that_is_not_listed_is_kept_for_thirty_days() {
        let now = 100 * 24 * 3_600_000;
        assert!(!forgotten(Some(&json!(now - 1)), now));
        assert!(!forgotten(Some(&json!(now - KEEP_UNKNOWN_MS + 1)), now));
        assert!(forgotten(Some(&json!(now - KEEP_UNKNOWN_MS)), now));
        assert!(forgotten(Some(&json!("soon")), now));
        assert!(forgotten(None, now));
        assert!(!forgotten(Some(&json!(i64::MAX)), now));
    }

    #[test]
    fn a_timed_mute_ends_after_its_hours() {
        assert_eq!(end(1_000, 1), 3_601_000);
        assert_eq!(end(0, 8), 28_800_000);
    }

    #[test]
    fn the_mutes_that_have_ended_are_due() {
        let kept = ends(json!({"b": 500, "a": 1_000, "c": 1_001, "d": "soon"}));
        // At its moment and after it, not before. What is no number is
        // due, so that it goes.
        assert_eq!(due(&kept, 1_000), ["a", "b", "d"]);
        assert_eq!(due(&kept, 499), ["d"]);
        assert!(due(&Map::new(), 5).is_empty());
    }

    #[test]
    fn an_end_is_set_and_taken_out() {
        let kept = ends(json!({"a": 5}));
        assert_eq!(with(&kept, "b", Some(9)), ends(json!({"a": 5, "b": 9})));
        assert_eq!(with(&kept, "a", Some(7)), ends(json!({"a": 7})));
        assert_eq!(with(&kept, "a", None), Map::new());
        assert_eq!(with(&kept, "z", None), kept);
    }
}
