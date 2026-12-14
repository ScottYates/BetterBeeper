//! Spell checking in the message box: the parts that do not need the
//! window system's checker. The Electron app leaves all of it to Chromium;
//! `spell-context.js` only says how many guesses the menu shows.

use std::ops::Range;

/// The most guesses offered for a word, as in the Electron app's menu.
pub const MAX_GUESSES: usize = 8;

/// The language used when the user's own has no checker.
pub const FALLBACK_LANGUAGE: &str = "en-US";

/// Turns the checker's findings into ranges of the text. The checker
/// counts in UTF-16 units from the start; the box wants UTF-8 bytes. A
/// finding that does not lie on characters of the text is left out.
pub fn byte_ranges(text: &str, found: &[(u32, u32)]) -> Vec<Range<usize>> {
    // The byte offset of every UTF-16 offset that starts a character, and
    // of the end of the text.
    let mut at_unit = Vec::with_capacity(text.len() + 1);
    for (byte, character) in text.char_indices() {
        at_unit.push(Some(byte));
        if character.len_utf16() == 2 {
            at_unit.push(None);
        }
    }
    at_unit.push(Some(text.len()));
    let byte_at = |unit: u64| at_unit.get(usize::try_from(unit).ok()?).copied().flatten();
    found
        .iter()
        .filter(|(_, length)| *length > 0)
        .filter_map(|(start, length)| {
            let end = u64::from(*start) + u64::from(*length);
            Some(byte_at(u64::from(*start))?..byte_at(end)?)
        })
        .collect()
}

/// The languages to ask a checker for, best first: the user's own, its
/// language without the region, then the fallback.
pub fn language_candidates(locale: &str) -> Vec<String> {
    let locale = locale.trim().trim_end_matches('\0');
    let mut candidates = Vec::new();
    let mut add = |tag: &str| {
        if !tag.is_empty() && !candidates.iter().any(|known: &String| known == tag) {
            candidates.push(tag.to_owned());
        }
    };
    add(locale);
    add(locale.split(['-', '_']).next().unwrap_or(""));
    add(FALLBACK_LANGUAGE);
    candidates
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn findings_become_ranges_of_the_text() {
        let text = "teh cat";
        assert_eq!(
            byte_ranges(text, &[(0, 3)]),
            vec![Range { start: 0, end: 3 }]
        );
        assert_eq!(&text[byte_ranges(text, &[(4, 3)])[0].clone()], "cat");
        assert!(byte_ranges(text, &[]).is_empty());
    }

    #[test]
    fn characters_that_are_not_one_byte_and_one_unit_are_counted_right() {
        // An accented letter is two bytes and one unit; the face is four
        // bytes and two units.
        let text = "caf\u{e9} \u{1F600} wrold ok";
        let ranges = byte_ranges(text, &[(8, 5)]);
        assert_eq!(ranges.len(), 1);
        assert_eq!(&text[ranges[0].clone()], "wrold");
        let ranges = byte_ranges(text, &[(0, 4), (8, 5)]);
        assert_eq!(&text[ranges[0].clone()], "caf\u{e9}");
        assert_eq!(&text[ranges[1].clone()], "wrold");
    }

    #[test]
    fn a_finding_that_does_not_fit_the_text_is_left_out() {
        let text = "a\u{1F600}b";
        // Past the end, empty, in the middle of the face, and too large to
        // add up.
        assert!(byte_ranges(text, &[(2, 9)]).is_empty());
        assert!(byte_ranges(text, &[(1, 0)]).is_empty());
        assert!(byte_ranges(text, &[(2, 1)]).is_empty());
        assert!(byte_ranges(text, &[(0, 2)]).is_empty());
        assert!(byte_ranges(text, &[(u32::MAX, u32::MAX)]).is_empty());
        // Up to the very end is fine.
        assert_eq!(
            byte_ranges(text, &[(3, 1)]),
            vec![Range { start: 5, end: 6 }]
        );
        assert_eq!(
            byte_ranges(text, &[(0, 4)]),
            vec![Range { start: 0, end: 6 }]
        );
    }

    #[test]
    fn the_users_language_is_asked_for_first() {
        assert_eq!(language_candidates("de-DE"), ["de-DE", "de", "en-US"]);
        assert_eq!(language_candidates("en-US"), ["en-US", "en"]);
        assert_eq!(language_candidates("fr"), ["fr", "en-US"]);
        assert_eq!(language_candidates(""), ["en-US"]);
        assert_eq!(language_candidates("pt_BR\0"), ["pt_BR", "pt", "en-US"]);
    }
}
