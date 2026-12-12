use super::*;

#[test]
fn named_references_are_resolved() {
    assert_eq!(decode_entities("&amp;"), "&");
    assert_eq!(decode_entities("&quot;"), "\"");
    assert_eq!(decode_entities("&lt;"), "<");
    assert_eq!(decode_entities("&gt;"), ">");
    assert_eq!(decode_entities("&apos;"), "'");
    assert_eq!(decode_entities("&AMP;"), "&");
}

#[test]
fn numeric_references_are_resolved() {
    assert_eq!(decode_entities("&#39;"), "'");
    assert_eq!(decode_entities("&#x27;"), "'");
    assert_eq!(decode_entities("&#X27;"), "'");
    assert_eq!(decode_entities("&#x26;"), "&");
    assert_eq!(decode_entities("&#128512;"), "\u{1F600}");
}

#[test]
fn a_whole_sentence_comes_out_as_it_was_written() {
    assert_eq!(
        decode_entities("Tom &amp; Jerry said &quot;hi&quot;"),
        "Tom & Jerry said \"hi\""
    );
}

#[test]
fn an_ampersand_that_is_not_a_reference_is_left_alone() {
    assert_eq!(decode_entities("AT&T"), "AT&T");
    assert_eq!(decode_entities("R&D"), "R&D");
    assert_eq!(decode_entities("a & b"), "a & b");
    assert_eq!(decode_entities("&amp"), "&amp");
}

#[test]
fn a_reference_this_app_does_not_resolve_is_left_alone() {
    assert_eq!(decode_entities("&copy; 2026"), "&copy; 2026");
}

#[test]
fn a_reference_out_of_range_is_left_alone() {
    assert_eq!(decode_entities("&#0;"), "&#0;");
    assert_eq!(decode_entities("&#1114112;"), "&#1114112;");
    assert_eq!(decode_entities("&#xD800;"), "&#xD800;");
    assert_eq!(decode_entities("&#12345678;"), "&#12345678;");
}

#[test]
fn a_doubly_encoded_reference_is_resolved_once() {
    assert_eq!(decode_entities("&amp;amp;"), "&amp;");
}

#[test]
fn empty_text_stays_empty() {
    assert_eq!(decode_entities(""), "");
}

#[test]
fn encoding_escapes_the_five_characters() {
    assert_eq!(encode_entities("Tom &amp; Jerry"), "Tom &amp;amp; Jerry");
    assert_eq!(
        encode_entities("<a href=\"x\">it's</a>"),
        "&lt;a href=&quot;x&quot;&gt;it&#39;s&lt;/a&gt;"
    );
}

#[test]
fn text_within_the_limit_is_untouched() {
    assert_eq!(clip_text("short", 20), "short");
    assert_eq!(clip_text("Tom &amp; Jerry", 15), "Tom &amp; Jerry");
    assert_eq!(clip_text("Tom &amp; Jerry", 0), "Tom &amp; Jerry");
}

#[test]
fn a_cut_inside_a_reference_keeps_the_whole_reference() {
    assert_eq!(clip_text("Tom &amp; Jerry", 7), "Tom &amp;");
    assert_eq!(clip_text("a &#39;b", 4), "a &#39;");
}

#[test]
fn a_cut_in_ordinary_text_is_left_alone() {
    assert_eq!(clip_text("Tom and Jerry went to the shop", 8), "Tom and ");
    assert_eq!(clip_text("AT&T", 3), "AT&");
    assert_eq!(clip_text("AT& co", 3), "AT&");
}

#[test]
fn a_cut_never_splits_a_character() {
    // JavaScript's slice would keep half of the emoji at 3. This keeps none of it.
    assert_eq!(clip_text("ab\u{1F600}cd", 3), "ab");
    assert_eq!(clip_text("ab\u{1F600}cd", 4), "ab\u{1F600}");
}
