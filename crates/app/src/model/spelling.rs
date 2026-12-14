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

/// The most words guesses are fetched for in one text. A draft in a
/// language the checker does not know has every word wrong.
pub const MAX_WORDS_GUESSED: usize = 40;

/// The strings in a list as Windows gives one: each ended by a zero, the
/// list by one more.
pub fn multi_string(units: &[u16]) -> Vec<String> {
    units
        .split(|unit| *unit == 0)
        .take_while(|part| !part.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// The languages to ask a checker for, best first: each language the user
/// has set for Windows, then the language of the regional format, then
/// the fallback.
pub fn languages(preferred: &[String], locale: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for language in preferred.iter().map(String::as_str).chain([locale]) {
        for candidate in language_candidates(language) {
            if candidate != FALLBACK_LANGUAGE && !all.contains(&candidate) {
                all.push(candidate);
            }
        }
    }
    all.push(FALLBACK_LANGUAGE.to_owned());
    all
}

/// The distinct misspelled words of a text, in order, to fetch guesses
/// for.
pub fn words_to_guess<'a>(text: &'a str, ranges: &[Range<usize>]) -> Vec<&'a str> {
    let mut words: Vec<&str> = Vec::new();
    for range in ranges {
        if let Some(word) = text.get(range.clone())
            && !words.contains(&word)
        {
            words.push(word);
            if words.len() == MAX_WORDS_GUESSED {
                break;
            }
        }
    }
    words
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

    #[test]
    fn a_list_from_windows_is_read_up_to_its_end() {
        let units: Vec<u16> = "en-US\0de-DE\0\0junk".encode_utf16().collect();
        assert_eq!(multi_string(&units), ["en-US", "de-DE"]);
        assert!(multi_string(&[0, 0]).is_empty());
        assert!(multi_string(&[]).is_empty());
        let open: Vec<u16> = "fr-FR".encode_utf16().collect();
        assert_eq!(multi_string(&open), ["fr-FR"]);
    }

    #[test]
    fn the_languages_set_for_windows_come_before_the_regional_format() {
        // English Windows with German formats: English is checked.
        let preferred = ["en-GB".to_owned()];
        assert_eq!(
            languages(&preferred, "de-DE"),
            ["en-GB", "en", "de-DE", "de", "en-US"]
        );
        assert_eq!(languages(&[], "en-US\0"), ["en", "en-US"]);
        assert_eq!(languages(&[], ""), ["en-US"]);
        // A padded name is read as the name.
        assert_eq!(language_candidates(" de-DE "), ["de-DE", "de", "en-US"]);
    }

    #[test]
    fn guesses_are_fetched_once_for_a_word_and_not_for_too_many() {
        let text = "teh cat teh dgo";
        let ranges = [0..3, 8..11, 12..15, 2..99];
        assert_eq!(words_to_guess(text, &ranges), ["teh", "dgo"]);
        let many: String = (0..60).map(|i| format!("w{i:02} ")).collect();
        let ranges: Vec<Range<usize>> = (0..60).map(|i| i * 4..i * 4 + 3).collect();
        assert_eq!(words_to_guess(&many, &ranges).len(), MAX_WORDS_GUESSED);
    }
}
