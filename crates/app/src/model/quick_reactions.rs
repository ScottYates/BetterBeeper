//! Favourite reactions, each with a key that gives it to the newest
//! message of the open chat.

use bb_core::model::Message;
use bb_core::send_status::{SendState, send_state};

use crate::model::menu::Mods;

/// The setting the favourites are kept under: a list of emoji, in the
/// order of their keys.
pub const KEY: &str = "favoriteReactions";
/// As many as there are keys: Alt+1 to Alt+9.
pub const MOST: usize = 9;
/// Under the picker.
pub const HINT: &str = "Right-click an emoji to make it a favourite, or to take it off. \
Alt+1 to Alt+9 give a favourite to the newest message.";
/// Said when a tenth is asked for.
pub const FULL: &str = "There are nine favourites already. Take one off first.";
/// Said when a key has no favourite.
pub const NONE_THERE: &str = "No favourite reaction has that number";
/// Said when the chat has no message to react to.
pub const NO_MESSAGE: &str = "There is no message here to react to";

/// The list as it is used: no empty or repeated entries, nothing that
/// is too long to be an emoji, and no more than there are keys.
pub fn cleaned(list: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for emoji in list {
        let emoji = emoji.trim();
        if !emoji.is_empty() && emoji.len() <= 32 && !out.iter().any(|kept| kept == emoji) {
            out.push(emoji.to_owned());
        }
        if out.len() == MOST {
            break;
        }
    }
    out
}

/// The list with an emoji taken off, or put at its end. Nothing when
/// the list is full.
pub fn toggled(list: &[String], emoji: &str) -> Option<Vec<String>> {
    let mut list = cleaned(list);
    match list.iter().position(|kept| kept == emoji) {
        Some(at) => {
            list.remove(at);
        }
        None if list.len() >= MOST || emoji.trim().is_empty() => return None,
        None => list.push(emoji.to_owned()),
    }
    Some(list)
}

/// Whether a text can be made a favourite: something short with no
/// plain letter, digit or space in it.
pub fn emoji_like(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.len() <= 32
        && !text
            .chars()
            .any(|c| c.is_ascii() || c.is_whitespace() || c.is_alphabetic())
}

/// The list with an emoji put at its end, for the editor in Settings.
/// Nothing when it is there already, the list is full, or the text is
/// no emoji.
pub fn added(list: &[String], emoji: &str) -> Option<Vec<String>> {
    let emoji = emoji.trim();
    let mut list = cleaned(list);
    if !emoji_like(emoji) || list.len() >= MOST || list.iter().any(|kept| kept == emoji) {
        return None;
    }
    list.push(emoji.to_owned());
    Some(list)
}

/// The list without an emoji.
pub fn removed(list: &[String], emoji: &str) -> Vec<String> {
    cleaned(list)
        .into_iter()
        .filter(|kept| kept != emoji)
        .collect()
}

pub const EDITOR_HEADING: &str = "Favourite reactions";
pub const EDITOR_HINT: &str = "Alt+1 to Alt+9 give these to the newest message. \
Click one to take it off. Click an emoji below to add it, up to nine.";
pub const PASTE_LABEL: &str = "Add the emoji on the clipboard";

/// The number of an emoji's key, from one, when it is a favourite.
pub fn number_of(list: &[String], emoji: &str) -> Option<usize> {
    cleaned(list)
        .iter()
        .position(|kept| kept == emoji)
        .map(|at| at + 1)
}

/// What is said when a favourite is put on or taken off.
pub fn changed_text(list: &[String], emoji: &str) -> String {
    match number_of(list, emoji) {
        Some(number) => format!("{emoji} is a favourite now: Alt+{number}"),
        None => format!("{emoji} is no longer a favourite"),
    }
}

/// Which favourite a key stroke asks for, from nought: Alt with a
/// digit from 1 to 9, and nothing else held. AltGr arrives as Ctrl
/// with Alt and types a character on many layouts, so it is not one.
pub fn slot_for_keystroke(key: &str, mods: Mods) -> Option<usize> {
    if !mods.alt || mods.control || mods.shift || mods.platform {
        return None;
    }
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        (Some(digit @ '1'..='9'), None) => Some(digit as usize - '1' as usize),
        _ => None,
    }
}

/// The message a quick reaction goes to: the newest one that Beeper
/// has and that is shown here. `gone` says whether a message was
/// deleted on this device.
pub fn target(messages: &[Message], gone: impl Fn(&str) -> bool) -> Option<&str> {
    messages
        .iter()
        .rev()
        .find(|message| {
            !message.id.is_empty()
                && !message.is_deleted
                && !gone(&message.id)
                && send_state(message) == SendState::Sent
        })
        .map(|message| message.id.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn list(all: &[&str]) -> Vec<String> {
        all.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn the_list_is_held_to_nine_different_emoji() {
        assert_eq!(
            cleaned(&list(&["a", " b ", "", "a", "  "])),
            list(&["a", "b"])
        );
        let many: Vec<String> = (0..20).map(|n| format!("e{n}")).collect();
        assert_eq!(cleaned(&many).len(), 9);
        assert_eq!(
            cleaned(&[String::from_utf8(vec![b'x'; 33]).unwrap()]).len(),
            0
        );
    }

    #[test]
    fn an_emoji_is_put_on_the_list_or_taken_off() {
        let two = list(&["a", "b"]);
        assert_eq!(toggled(&two, "c"), Some(list(&["a", "b", "c"])));
        assert_eq!(toggled(&two, "a"), Some(list(&["b"])));
        assert_eq!(toggled(&two, " "), None);
        let full: Vec<String> = (0..9).map(|n| format!("e{n}")).collect();
        assert_eq!(toggled(&full, "new"), None);
        assert_eq!(toggled(&full, "e0").map(|l| l.len()), Some(8));
        assert_eq!(number_of(&two, "b"), Some(2));
        assert_eq!(number_of(&two, "c"), None);
        assert_eq!(changed_text(&two, "b"), "b is a favourite now: Alt+2");
        assert_eq!(changed_text(&two, "c"), "c is no longer a favourite");
    }

    #[test]
    fn the_editor_adds_any_emoji_and_nothing_else() {
        let two = list(&["\u{1F44D}", "\u{2764}\u{FE0F}"]);
        assert_eq!(
            added(&two, " \u{1F9E1} "),
            Some(list(&["\u{1F44D}", "\u{2764}\u{FE0F}", "\u{1F9E1}"]))
        );
        // Already there, words, and a full list.
        assert_eq!(added(&two, "\u{1F44D}"), None);
        for no in ["", "ok", "a\u{1F44D}", "1", "\u{1F44D} \u{1F44D}", "\u{e9}"] {
            assert_eq!(added(&two, no), None, "{no}");
        }
        let full: Vec<String> = (0..9)
            .map(|n| char::from_u32(0x1F600 + n).unwrap().to_string())
            .collect();
        assert_eq!(added(&full, "\u{1F9E1}"), None);
        assert_eq!(removed(&two, "\u{1F44D}"), list(&["\u{2764}\u{FE0F}"]));
        assert_eq!(removed(&two, "never"), two);
    }

    #[test]
    fn alt_with_a_digit_asks_for_a_favourite() {
        let alt = Mods {
            alt: true,
            ..Mods::default()
        };
        assert_eq!(slot_for_keystroke("1", alt), Some(0));
        assert_eq!(slot_for_keystroke("9", alt), Some(8));
        assert_eq!(slot_for_keystroke("0", alt), None);
        assert_eq!(slot_for_keystroke("a", alt), None);
        assert_eq!(slot_for_keystroke("10", alt), None);
        assert_eq!(slot_for_keystroke("1", Mods::default()), None);
        // AltGr, and other keys held with it.
        for mods in [
            Mods {
                alt: true,
                control: true,
                ..Mods::default()
            },
            Mods {
                alt: true,
                shift: true,
                ..Mods::default()
            },
            Mods {
                alt: true,
                platform: true,
                ..Mods::default()
            },
        ] {
            assert_eq!(slot_for_keystroke("1", mods), None);
        }
    }

    #[test]
    fn the_reaction_goes_to_the_newest_message_that_is_really_there() {
        let messages: Vec<Message> = serde_json::from_value(json!([
            {"id": "1", "text": "old"},
            {"id": "2", "text": "the one"},
            {"id": "3", "text": "deleted here"},
            {"id": "4", "text": "deleted at Beeper", "isDeleted": true},
            {"id": "", "text": "no id"},
        ]))
        .unwrap();
        assert_eq!(target(&messages, |id| id == "3"), Some("2"));
        assert_eq!(target(&messages, |_| false), Some("3"));
        assert_eq!(target(&[], |_| false), None);
        assert_eq!(target(&messages, |_| true), None);
    }
}
