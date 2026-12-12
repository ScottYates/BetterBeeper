//! String measures that agree with JavaScript.
//!
//! A JavaScript string is a sequence of UTF-16 code units, and every length
//! and clip rule in the Electron app counts those. A rule ported here has to
//! count the same way or it cuts in a different place, so the counting lives
//! in one module. Nothing in it ever splits a `char`.

/// The length JavaScript's `.length` reports.
pub fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// The longest prefix of at most `max_units` UTF-16 code units.
///
/// A character that would straddle the limit is left out whole, where
/// JavaScript's `slice` would keep half of it.
pub fn utf16_prefix(s: &str, max_units: usize) -> &str {
    &s[..byte_floor(s, max_units)]
}

/// `s.slice(start, end)` by UTF-16 code units, moved inward to whole characters.
pub fn utf16_slice(s: &str, start: usize, end: usize) -> &str {
    let from = byte_ceil(s, start);
    let to = byte_floor(s, end);
    if from >= to { "" } else { &s[from..to] }
}

/// The byte offset of the last character boundary at or before `units`.
fn byte_floor(s: &str, units: usize) -> usize {
    let mut seen = 0;
    for (at, ch) in s.char_indices() {
        if seen + ch.len_utf16() > units {
            return at;
        }
        seen += ch.len_utf16();
    }
    s.len()
}

/// The byte offset of the first character boundary at or after `units`.
fn byte_ceil(s: &str, units: usize) -> usize {
    let mut seen = 0;
    for (at, ch) in s.char_indices() {
        if seen >= units {
            return at;
        }
        seen += ch.len_utf16();
    }
    s.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_counts_code_units() {
        assert_eq!(utf16_len(""), 0);
        assert_eq!(utf16_len("abc"), 3);
        assert_eq!(utf16_len("a\u{1F600}"), 3);
        assert_eq!(utf16_len("\u{e9}"), 1);
    }

    #[test]
    fn prefix_never_splits_a_surrogate_pair() {
        assert_eq!(utf16_prefix("a\u{1F600}b", 2), "a");
        assert_eq!(utf16_prefix("a\u{1F600}b", 3), "a\u{1F600}");
        assert_eq!(utf16_prefix("abc", 10), "abc");
        assert_eq!(utf16_prefix("abc", 0), "");
    }

    #[test]
    fn slice_by_code_units() {
        assert_eq!(utf16_slice("hello", 1, 3), "el");
        assert_eq!(utf16_slice("a\u{1F600}b", 3, 4), "b");
        assert_eq!(utf16_slice("a\u{1F600}b", 2, 4), "b");
        assert_eq!(utf16_slice("abc", 2, 99), "c");
        assert_eq!(utf16_slice("abc", 5, 9), "");
        assert_eq!(utf16_slice("abc", 2, 1), "");
    }
}
