//! A selection in the text of a chat's messages.
//!
//! Only the messages near the visible part of a chat are drawn. A
//! selection is therefore kept as two places in the chat's text, not as
//! places on the screen: which message, which of its lines, and where in
//! the line. It stays what it is when the text at either end is scrolled
//! out of view, and what is copied is read from the messages, drawn or not.

use std::collections::HashMap;
use std::ops::Range;

/// A place in a chat's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// The message's number from `Ordinals`.
    pub message: u32,
    /// Which of the message's lines.
    pub line: u32,
    /// The byte in the line the place is before.
    pub at: u32,
}

const LINE_BITS: u32 = 14;
const AT_BITS: u32 = 26;
const MESSAGE_BITS: u32 = 64 - LINE_BITS - AT_BITS;

impl Place {
    /// The place as one number, for the selection library to carry.
    pub fn key(self) -> u64 {
        let fit = |value: u32, bits: u32| u64::from(value).min((1 << bits) - 1);
        (fit(self.message, MESSAGE_BITS) << (LINE_BITS + AT_BITS))
            | (fit(self.line, LINE_BITS) << AT_BITS)
            | fit(self.at, AT_BITS)
    }

    pub fn from_key(key: u64) -> Place {
        Place {
            message: (key >> (LINE_BITS + AT_BITS)) as u32,
            line: ((key >> AT_BITS) & ((1 << LINE_BITS) - 1)) as u32,
            at: (key & ((1 << AT_BITS) - 1)) as u32,
        }
    }
}

/// Gives every message a number that stays its own for as long as the
/// view lives. A message's place in the chat changes when older messages
/// are loaded above it; its number does not.
#[derive(Default)]
pub struct Ordinals {
    by_id: HashMap<String, u32>,
}

impl Ordinals {
    pub fn of(&mut self, id: &str) -> u32 {
        if let Some(found) = self.by_id.get(id) {
            return *found;
        }
        let next = self.by_id.len() as u32;
        self.by_id.insert(id.to_owned(), next);
        next
    }
}

/// Selected text as it is copied with names: a line for each message that
/// says when it was written and by whom, then its text.
pub fn with_names<'a>(said: impl Iterator<Item = (&'a str, &'a str, &'a str)>) -> String {
    said.map(|(who, when, text)| format!("[{when}] {who}: {text}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A selection with its ends in reading order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: Place,
    pub end: Place,
    /// Where the two messages stand in the chat.
    pub start_at: usize,
    pub end_at: usize,
}

impl Span {
    /// Puts the two ends of a selection in reading order. `index_of` says
    /// where a message stands in the chat now. Nothing when a message is
    /// gone from the chat, or when the two ends are the same place.
    pub fn between(
        anchor: Place,
        cursor: Place,
        index_of: impl Fn(u32) -> Option<usize>,
    ) -> Option<Span> {
        let (a, b) = (index_of(anchor.message)?, index_of(cursor.message)?);
        let rank = |place: &Place, index: usize| (index, place.line, place.at);
        match rank(&anchor, a).cmp(&rank(&cursor, b)) {
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Less => Some(Span {
                start: anchor,
                end: cursor,
                start_at: a,
                end_at: b,
            }),
            std::cmp::Ordering::Greater => Some(Span {
                start: cursor,
                end: anchor,
                start_at: b,
                end_at: a,
            }),
        }
    }

    /// The part of one line that is selected: the line `line` of the
    /// message standing at `index`, whose text is `len` bytes long.
    pub fn part_of(&self, index: usize, line: u32, len: usize) -> Option<Range<usize>> {
        let here = (index, line);
        let first = (self.start_at, self.start.line);
        let last = (self.end_at, self.end.line);
        if here < first || here > last {
            return None;
        }
        let from = if here == first {
            (self.start.at as usize).min(len)
        } else {
            0
        };
        let to = if here == last {
            (self.end.at as usize).min(len)
        } else {
            len
        };
        (from < to || (here != first && here != last)).then_some(from..to.max(from))
    }

    /// The selected text of each message, with where the message stands.
    /// A message none of whose text is selected is left out.
    pub fn parts(&self, lines_at: impl Fn(usize) -> Option<Vec<String>>) -> Vec<(usize, String)> {
        let mut out = Vec::new();
        for index in self.start_at..=self.end_at {
            let Some(lines) = lines_at(index) else {
                continue;
            };
            let mut chosen: Vec<&str> = Vec::new();
            for (line, text) in lines.iter().enumerate() {
                let Some(part) = self.part_of(index, line as u32, text.len()) else {
                    continue;
                };
                // The ends were found on the drawn text and are between
                // characters there. Kept so when a text changed since.
                let floor = |mut at: usize| {
                    while !text.is_char_boundary(at) {
                        at -= 1;
                    }
                    at
                };
                chosen.push(&text[floor(part.start)..floor(part.end)]);
            }
            if !chosen.is_empty() {
                out.push((index, chosen.join("\n")));
            }
        }
        out
    }

    /// The selected text. `lines_at` gives the lines of the message
    /// standing at an index, or nothing for a row that has no text of its
    /// own, such as a day's heading.
    pub fn text(&self, lines_at: impl Fn(usize) -> Option<Vec<String>>) -> String {
        self.parts(lines_at)
            .into_iter()
            .map(|(_, text)| text)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(message: u32, line: u32, at: u32) -> Place {
        Place { message, line, at }
    }

    #[test]
    fn a_place_survives_being_carried_as_one_number() {
        for p in [
            place(0, 0, 0),
            place(7, 3, 120),
            place(16_000_000, 16_000, 60_000_000),
        ] {
            assert_eq!(Place::from_key(p.key()), p);
        }
        // What does not fit is held at the largest that does.
        let far = Place::from_key(place(u32::MAX, u32::MAX, u32::MAX).key());
        assert_eq!(far, place((1 << 24) - 1, (1 << 14) - 1, (1 << 26) - 1));
    }

    #[test]
    fn a_message_keeps_its_number_when_others_are_put_before_it() {
        let mut numbers = Ordinals::default();
        let (a, b) = (numbers.of("a"), numbers.of("b"));
        assert_ne!(a, b);
        let older = numbers.of("older");
        assert_eq!(numbers.of("a"), a);
        assert_eq!(numbers.of("b"), b);
        assert!(older != a && older != b);
    }

    #[test]
    fn the_ends_are_put_in_reading_order_whichever_way_it_was_dragged() {
        // Messages 5, 9, 2 stand in that order in the chat.
        let index = |message: u32| [5, 9, 2].iter().position(|m| *m == message);
        let (a, b) = (place(9, 1, 4), place(5, 0, 2));
        let span = Span::between(a, b, index).unwrap();
        assert_eq!((span.start, span.end), (b, a));
        assert_eq!((span.start_at, span.end_at), (0, 1));
        assert_eq!(Span::between(b, a, index), Some(span));
        // Within one line, by the place in the line.
        let span = Span::between(place(2, 0, 9), place(2, 0, 3), index).unwrap();
        assert_eq!((span.start.at, span.end.at), (3, 9));
        // Nothing between a place and itself, or to a message that is gone.
        assert_eq!(Span::between(a, a, index), None);
        assert_eq!(Span::between(a, place(77, 0, 0), index), None);
    }

    #[test]
    fn each_line_knows_its_selected_part() {
        let index = |message: u32| Some(message as usize);
        // From the fourth byte of message 1's second line to the second
        // byte of message 3's first line.
        let span = Span::between(place(1, 1, 3), place(3, 0, 2), index).unwrap();
        assert_eq!(span.part_of(0, 0, 10), None);
        assert_eq!(span.part_of(1, 0, 10), None);
        assert_eq!(span.part_of(1, 1, 10), Some(3..10));
        assert_eq!(span.part_of(1, 2, 10), Some(0..10));
        assert_eq!(span.part_of(2, 0, 6), Some(0..6));
        // A line with nothing in it between the ends is still selected.
        assert_eq!(span.part_of(2, 1, 0), Some(0..0));
        assert_eq!(span.part_of(3, 0, 10), Some(0..2));
        assert_eq!(span.part_of(3, 1, 10), None);
        assert_eq!(span.part_of(4, 0, 10), None);
        // An end that lies past a line that got shorter.
        assert_eq!(span.part_of(1, 1, 2), None);
        // Inside one line.
        let one = Span::between(place(1, 0, 2), place(1, 0, 5), index).unwrap();
        assert_eq!(one.part_of(1, 0, 10), Some(2..5));
    }

    #[test]
    fn what_is_copied_is_read_from_the_messages_drawn_or_not() {
        let chat: Vec<Option<Vec<String>>> = vec![
            Some(vec!["first message".into()]),
            // A day's heading.
            None,
            Some(vec![
                "second, line one".into(),
                "".into(),
                "line three".into(),
            ]),
            Some(vec!["third h\u{e9}llo".into()]),
        ];
        let index = |message: u32| Some(message as usize);
        let lines = |at: usize| chat[at].clone();
        let span = Span::between(place(0, 0, 6), place(3, 0, 5), index).unwrap();
        assert_eq!(
            span.text(lines),
            "message\nsecond, line one\n\nline three\nthird"
        );
        // An end that falls inside a character is moved before it.
        let cut = Span::between(place(3, 0, 6), place(3, 0, 8), index).unwrap();
        assert_eq!(cut.text(lines), "h");
    }

    #[test]
    fn the_selected_text_is_given_message_by_message() {
        let span = Span {
            start: Place {
                message: 1,
                line: 0,
                at: 2,
            },
            end: Place {
                message: 3,
                line: 1,
                at: 3,
            },
            start_at: 4,
            end_at: 7,
        };
        let lines_at = |index: usize| match index {
            4 => Some(vec!["alpha".to_owned()]),
            // A day's heading, and a message that is a picture only.
            5 => None,
            6 => Some(vec![]),
            7 => Some(vec!["one".to_owned(), "two two".to_owned()]),
            _ => Some(vec!["beyond".to_owned()]),
        };
        assert_eq!(
            span.parts(lines_at),
            [(4, "pha".to_owned()), (7, "one\ntwo".to_owned())]
        );
        assert_eq!(span.text(lines_at), "pha\none\ntwo");
    }

    #[test]
    fn text_copied_with_names_says_who_and_when_for_each_message() {
        let said = [
            ("Ana", "Dec 15, 10:02", "hello"),
            ("Me", "Dec 15, 10:03", "two\nlines"),
        ];
        assert_eq!(
            with_names(said.iter().map(|(who, when, text)| (*who, *when, *text))),
            "[Dec 15, 10:02] Ana: hello\n[Dec 15, 10:03] Me: two\nlines"
        );
    }
}
