use super::*;
use serde_json::json;

fn chats() -> Vec<Chat> {
    serde_json::from_value(json!([
        {"id": "!benji", "title": "Benji"},
        {"id": "!ben", "title": "Ben & Co"},
        {"id": "!alex", "title": "Alex Smith"},
        {"id": "!team", "title": "Team chat"},
        {"id": "!untitled", "title": ""}
    ]))
    .unwrap()
}

fn ids(needle: &str) -> Vec<String> {
    let list = chats();
    filter_chats(&list, needle)
        .iter()
        .map(|c| c.id.clone())
        .collect()
}

fn titled(title: &str) -> Chat {
    serde_json::from_value(json!({"id": "c", "title": title})).unwrap()
}

#[test]
fn a_name_that_contains_the_text_matches() {
    assert_eq!(ids("ben"), ["!benji", "!ben"]);
    assert_eq!(ids("enj"), ["!benji"]);
}

#[test]
fn the_comparison_ignores_case_and_surrounding_spaces() {
    assert_eq!(ids("BEN"), ["!benji", "!ben"]);
    assert_eq!(ids("  ben  "), ["!benji", "!ben"]);
}

#[test]
fn a_text_that_matches_nothing_matches_nothing() {
    assert!(ids("zzz").is_empty());
    assert!(ids("untitled").is_empty());
}

#[test]
fn an_empty_or_blank_text_keeps_every_chat() {
    assert_eq!(ids("").len(), 5);
    assert_eq!(ids("   ").len(), 5);
}

#[test]
fn the_order_is_not_touched() {
    assert_eq!(ids("e"), ["!benji", "!ben", "!alex", "!team"]);
}

#[test]
fn a_name_is_matched_as_it_is_drawn() {
    assert!(matches_filter(&titled("Ben &amp; Co"), "ben &"));
    assert_eq!(filter_name(&titled("  Ben &amp; Co ")), "ben & co");
}

#[test]
fn a_chat_with_no_title_matches_only_an_empty_text() {
    assert!(!matches_filter(&Chat::default(), "ben"));
    assert!(matches_filter(&Chat::default(), ""));
}

#[test]
fn accents_are_compared_as_written() {
    // The same answers the JavaScript gives: a composed letter and a letter
    // with a combining mark are different text.
    assert!(!matches_filter(&titled("Caf\u{e9}"), "e\u{301}"));
    assert!(matches_filter(&titled("Cafe\u{301}"), "e\u{301}"));
}

fn press(key: &str) -> KeyPress<'_> {
    KeyPress {
        key,
        ctrl: false,
        meta: false,
        alt: false,
        in_text_field: false,
    }
}

#[test]
fn a_printable_key_starts_a_filter() {
    assert!(is_filterable_key(&press("a")));
    assert!(is_filterable_key(&press(" ")));
    assert!(is_filterable_key(&press("7")));
    assert!(is_filterable_key(&press("\u{e9}")));
}

#[test]
fn a_key_with_a_modifier_does_not_start_a_filter() {
    assert!(!is_filterable_key(&KeyPress {
        ctrl: true,
        ..press("a")
    }));
    assert!(!is_filterable_key(&KeyPress {
        meta: true,
        ..press("a")
    }));
    assert!(!is_filterable_key(&KeyPress {
        alt: true,
        ..press("a")
    }));
}

#[test]
fn a_named_key_does_not_start_a_filter() {
    assert!(!is_filterable_key(&press("Shift")));
    assert!(!is_filterable_key(&press("ArrowLeft")));
    assert!(!is_filterable_key(&press("F5")));
    assert!(!is_filterable_key(&press("")));
}

#[test]
fn a_keystroke_in_a_field_does_not_start_a_filter() {
    assert!(!is_filterable_key(&KeyPress {
        in_text_field: true,
        ..press("a")
    }));
}
