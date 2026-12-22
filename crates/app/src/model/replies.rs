//! Saved replies: short texts kept to be put in the message box, and
//! beside them the short texts the user sends most often.

use crate::model::sms_reactions;

/// The setting the saved ones are kept under.
pub const KEY: &str = "savedReplies";
/// As many as are kept, and as long as one may be.
pub const MOST: usize = 50;
pub const LONGEST: usize = 2000;
/// How many of the often-sent texts are asked for and shown, and how
/// often one must have been sent.
pub const FREQUENT_ASKED: usize = 40;
pub const FREQUENT_SHOWN: usize = 12;
pub const FREQUENT_LEAST: u64 = 3;

pub const TITLE: &str = "Quick replies";
pub const PLACEHOLDER: &str = "Type to find a reply";
pub const SAVED_HEADING: &str = "Saved";
pub const FREQUENT_HEADING: &str = "Often sent";
pub const NONE_SAVED: &str =
    "Nothing saved yet. Save what is in the message box, or one you send often.";
pub const NONE_FOUND: &str = "No reply has those words";
pub const SAVE_BOX: &str = "Save what is in the message box";
pub const HINT: &str = "Enter puts the first one in the message box. Nothing is sent.";
pub const FULL_TEXT: &str = "There are fifty saved replies already. Remove one first.";
pub const EMPTY_TEXT: &str = "There is nothing in the message box to save";
pub const SAVED_TEXT: &str = "Saved as a quick reply";
pub const REMOVED_TEXT: &str = "The quick reply was removed";

/// The list as it is used: no empty or repeated texts, none too long,
/// and no more than are kept.
pub fn cleaned(list: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for text in list {
        let text = text.trim();
        if !text.is_empty() && text.len() <= LONGEST && !out.iter().any(|kept| kept == text) {
            out.push(text.to_owned());
        }
        if out.len() == MOST {
            break;
        }
    }
    out
}

/// Why a text was not saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    Empty,
    Full,
    /// It is saved already: nothing to do, and nothing to complain of.
    Known,
}

/// The list with a text put at its end.
pub fn added(list: &[String], text: &str) -> Result<Vec<String>, Refused> {
    let mut list = cleaned(list);
    let text = text.trim();
    if text.is_empty() || text.len() > LONGEST {
        return Err(Refused::Empty);
    }
    if list.iter().any(|kept| kept == text) {
        return Err(Refused::Known);
    }
    if list.len() >= MOST {
        return Err(Refused::Full);
    }
    list.push(text.to_owned());
    Ok(list)
}

/// The list without a text.
pub fn removed(list: &[String], text: &str) -> Vec<String> {
    cleaned(list)
        .into_iter()
        .filter(|kept| kept != text.trim())
        .collect()
}

/// The often-sent texts worth offering, from what the history gives:
/// not ones that are saved already, and not texts that only carried a
/// reaction.
pub fn frequent(found: &[(String, u64)], saved: &[String]) -> Vec<(String, u64)> {
    let saved = cleaned(saved);
    found
        .iter()
        .filter(|(text, _)| !saved.iter().any(|kept| kept == text.trim()))
        .filter(|(text, _)| sms_reactions::read(text).is_none())
        .take(FREQUENT_SHOWN)
        .cloned()
        .collect()
}

/// Whether a reply has every word that was typed, in any case.
pub fn matches(text: &str, query: &str) -> bool {
    let text = text.to_lowercase();
    query
        .split_whitespace()
        .all(|word| text.contains(&word.to_lowercase()))
}

/// What the dialog lists for what was typed: the saved replies, then
/// the often-sent ones with how often.
pub fn listed(
    saved: &[String],
    frequent: &[(String, u64)],
    query: &str,
) -> (Vec<String>, Vec<(String, u64)>) {
    (
        cleaned(saved)
            .into_iter()
            .filter(|text| matches(text, query))
            .collect(),
        frequent
            .iter()
            .filter(|(text, _)| matches(text, query))
            .cloned()
            .collect(),
    )
}

/// How often, beside an often-sent text.
pub fn times(count: u64) -> String {
    format!("sent {count} times")
}

/// A reply on one line, for the list.
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(all: &[&str]) -> Vec<String> {
        all.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn a_reply_is_saved_once_and_can_be_removed() {
        let two = list(&["on my way", " ok "]);
        assert_eq!(cleaned(&two), list(&["on my way", "ok"]));
        assert_eq!(
            added(&two, " running late "),
            Ok(list(&["on my way", "ok", "running late"]))
        );
        assert_eq!(added(&two, "ok"), Err(Refused::Known));
        assert_eq!(added(&two, "   "), Err(Refused::Empty));
        let full: Vec<String> = (0..MOST).map(|n| format!("reply {n}")).collect();
        assert_eq!(added(&full, "one more"), Err(Refused::Full));
        assert_eq!(removed(&two, "ok"), list(&["on my way"]));
        assert_eq!(removed(&two, "never there"), cleaned(&two));
        // Several lines are kept as they are.
        assert_eq!(
            added(&[], "line one\nline two").unwrap()[0],
            "line one\nline two"
        );
        assert_eq!(one_line("line one\n  line two"), "line one line two");
    }

    #[test]
    fn the_often_sent_texts_leave_out_the_saved_ones_and_reaction_texts() {
        let found = vec![
            ("on my way".to_owned(), 40),
            ("\u{1F44D} to \"see you at noon\"".to_owned(), 30),
            ("ok".to_owned(), 20),
            ("thanks!".to_owned(), 5),
        ];
        assert_eq!(
            frequent(&found, &list(&["ok"])),
            [("on my way".to_owned(), 40), ("thanks!".to_owned(), 5)]
        );
        let many: Vec<(String, u64)> = (0..30).map(|n| (format!("text {n}"), 9)).collect();
        assert_eq!(frequent(&many, &[]).len(), FREQUENT_SHOWN);
        assert_eq!(times(40), "sent 40 times");
    }

    #[test]
    fn typing_narrows_both_lists() {
        let saved = list(&["On my way", "Running late, sorry"]);
        let often = vec![
            ("be there soon".to_owned(), 7),
            ("late again".to_owned(), 3),
        ];
        let (a, b) = listed(&saved, &often, "LATE");
        assert_eq!(a, list(&["Running late, sorry"]));
        assert_eq!(b, [("late again".to_owned(), 3)]);
        let (a, b) = listed(&saved, &often, "");
        assert_eq!((a.len(), b.len()), (2, 2));
        let (a, b) = listed(&saved, &often, "way my");
        assert_eq!((a.len(), b.len()), (1, 0));
    }
}
