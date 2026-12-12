use super::*;

fn split(raw: &str) -> (bool, String) {
    let out = split_bridge_placeholder(raw);
    (out.missing, out.text)
}

#[test]
fn the_measured_message_is_recognised_as_a_missing_attachment() {
    assert_eq!(
        split("Failed to download attachment\n\nhere's another deer I passed."),
        (true, "here's another deer I passed.".into())
    );
}

#[test]
fn the_words_of_the_sender_are_not_thrown_away() {
    assert_eq!(
        split("Failed to download attachment\n\nfirst line\nsecond line").1,
        "first line\nsecond line"
    );
}

#[test]
fn nothing_after_the_placeholder_leaves_no_text() {
    assert_eq!(
        split("Failed to download attachment\n\n"),
        (true, String::new())
    );
}

#[test]
fn a_message_that_is_exactly_the_placeholder_is_the_senders_words() {
    assert_eq!(
        split("Failed to download attachment"),
        (false, "Failed to download attachment".into())
    );
}

#[test]
fn a_message_that_starts_the_same_way_is_the_senders_words() {
    let raw = "Failed to download attachment because the deer was too far away";
    assert_eq!(split(raw), (false, raw.into()));
}

#[test]
fn the_phrase_in_the_middle_of_a_message_is_the_senders_words() {
    let raw = "the bridge said Failed to download attachment and then stopped";
    assert_eq!(split(raw), (false, raw.into()));
}

#[test]
fn an_ordinary_or_empty_message_is_untouched() {
    assert_eq!(split("hello there"), (false, "hello there".into()));
    assert_eq!(split(""), (false, String::new()));
}

#[test]
fn the_placeholder_is_the_one_the_bridge_writes() {
    assert_eq!(PLACEHOLDER, "Failed to download attachment");
}

#[test]
fn a_single_newline_after_the_placeholder_is_enough() {
    assert_eq!(
        split("Failed to download attachment\nthe words"),
        (true, "the words".into())
    );
}
