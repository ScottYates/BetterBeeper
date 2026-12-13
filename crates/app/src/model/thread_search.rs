//! Searching inside the open conversation: what matches, how the hits of
//! the two sources are merged, and the wording. It follows
//! `thread-search.js` and `search-highlight.js` in the Electron app.

use std::collections::HashSet;
use std::ops::Range;

use bb_core::history::store::SearchHit;
use bb_core::model::Message;
use serde_json::Value;

pub const PLACEHOLDER: &str = "Search this conversation";
pub const OPEN_TIP: &str = "Search this conversation";
pub const PREVIOUS_TIP: &str = "Previous match";
pub const NEXT_TIP: &str = "Next match";
pub const CLOSE_TIP: &str = "Close";
pub const SEARCHING: &str = "Searching...";
pub const NO_MATCHES: &str = "No matches";
/// How long the box waits after the last key before it searches.
pub const DEBOUNCE_MS: u64 = 250;
/// How many matches the local store is asked for.
pub const LOCAL_LIMIT: usize = 500;
/// The most Beeper accepts for a message search.
pub const REMOTE_LIMIT: u32 = 20;

/// The words of a query, in lower case.
pub fn terms_of(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

/// Whether the text holds every word of the query, as a fragment and in
/// any case. An empty query matches nothing.
pub fn matches_query(text: &str, query: &str) -> bool {
    let terms = terms_of(query);
    let haystack = text.to_lowercase();
    !terms.is_empty() && terms.iter().all(|term| haystack.contains(term.as_str()))
}

/// Beeper answers a query of several words like a phrase, so it is asked
/// for one word only.
pub fn is_single_word(query: &str) -> bool {
    terms_of(query).len() == 1
}

/// A match in the conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub id: String,
    pub ts: i64,
    /// Only Beeper knows it: the store has to be given it before the
    /// thread can go to it.
    pub remote: bool,
    /// What the results window lists.
    pub text: String,
    pub sender_id: Option<String>,
    pub sender_name: Option<String>,
}

/// The matches of both sources, oldest first. One the store knows is not
/// listed again from Beeper's answer, and Beeper's are kept only when
/// their text holds every word.
pub fn merge(local: Vec<SearchHit>, remote: &[Value], query: &str) -> Vec<Match> {
    let mut seen = HashSet::new();
    let mut merged: Vec<Match> = Vec::new();
    for hit in local {
        if !hit.id.is_empty() && seen.insert(hit.id.clone()) {
            merged.push(Match {
                id: hit.id,
                ts: hit.ts,
                remote: false,
                text: hit.text,
                sender_id: hit.sender_id,
                sender_name: hit.sender_name,
            });
        }
    }
    for value in remote {
        let Ok(message) = serde_json::from_value::<Message>(value.clone()) else {
            continue;
        };
        if message.id.is_empty()
            || !matches_query(message.text.as_deref().unwrap_or(""), query)
            || !seen.insert(message.id.clone())
        {
            continue;
        }
        merged.push(Match {
            ts: message.ts(),
            id: message.id,
            remote: true,
            text: message.text.unwrap_or_default(),
            sender_id: message.sender_id.filter(|id| !id.is_empty()),
            sender_name: message.sender_name.filter(|name| !name.is_empty()),
        });
    }
    merged.sort_by(|a, b| a.ts.cmp(&b.ts).then_with(|| a.id.cmp(&b.id)));
    merged
}

/// The results window: its title, its first size and its smallest.
pub const RESULTS_TITLE: &str = "Matches";
pub const RESULTS_SIZE: (f32, f32) = (420.0, 560.0);
pub const RESULTS_MIN_SIZE: (f32, f32) = (320.0, 240.0);
/// How far from the corner of the display the window first opens.
pub const RESULTS_MARGIN: f32 = 16.0;

/// The heading of the results window.
pub fn results_heading(chat_title: &str) -> String {
    if chat_title.is_empty() {
        "this conversation".to_owned()
    } else {
        chat_title.to_owned()
    }
}

/// The line under the heading.
pub fn results_summary(query: &str, searching: bool, count: usize) -> String {
    if query.is_empty() || searching {
        SEARCHING.to_owned()
    } else if count == 0 {
        NO_MATCHES.to_owned()
    } else {
        let noun = if count == 1 { "match" } else { "matches" };
        format!("{count} {noun} for \"{query}\"")
    }
}

/// Who a match is from, as the results window says it.
pub fn sender_label(is_self: bool, name: Option<&str>) -> String {
    if is_self {
        "You".to_owned()
    } else {
        name.filter(|name| !name.is_empty())
            .unwrap_or("Unknown")
            .to_owned()
    }
}

/// Where the results window first opens: the top right corner of the work
/// area `(x, y, width, height)` of the display the app is on.
pub fn results_origin(area: (f32, f32, f32, f32)) -> (f32, f32) {
    let (x, y, width, _) = area;
    (
        (x + width - RESULTS_SIZE.0 - RESULTS_MARGIN).round(),
        (y + RESULTS_MARGIN).round(),
    )
}

/// Beside the box.
pub fn count_text(query: &str, searching: bool, current: Option<usize>, total: usize) -> String {
    if query.is_empty() {
        String::new()
    } else if searching {
        SEARCHING.to_owned()
    } else {
        match current {
            Some(current) if total > 0 => format!("{} of {total}", current + 1),
            _ => NO_MATCHES.to_owned(),
        }
    }
}

/// The places in `text` where a word of the query is found, in order and
/// without overlap: at each point the word that is found soonest.
pub fn mark_ranges(text: &str, terms: &[String]) -> Vec<Range<usize>> {
    let terms: Vec<Vec<char>> = terms
        .iter()
        .map(|term| term.chars().collect::<Vec<_>>())
        .filter(|term| !term.is_empty())
        .collect();
    let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
    let places: Vec<(usize, char)> = text.char_indices().collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at < places.len() {
        let matched = terms.iter().find(|term| {
            term.len() <= places.len() - at
                && term
                    .iter()
                    .zip(&places[at..])
                    .all(|(want, (_, have))| same(*want, *have))
        });
        match matched {
            Some(term) => {
                let end = places
                    .get(at + term.len())
                    .map_or(text.len(), |(index, _)| *index);
                found.push(places[at].0..end);
                at += term.len();
            }
            None => at += 1,
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn local(id: &str, ts: i64) -> SearchHit {
        SearchHit {
            chat_id: "c".into(),
            id: id.into(),
            text: String::new(),
            ts,
            sender_id: None,
            sender_name: None,
            chat_title: None,
        }
    }

    #[test]
    fn a_query_matches_as_fragments_in_any_case() {
        assert_eq!(terms_of("  Flat  BATTery "), ["flat", "battery"]);
        assert!(matches_query("The battery is FLAT again", "flat batt"));
        assert!(!matches_query("The battery is fine", "flat batt"));
        assert!(!matches_query("anything", "  "));
        assert!(is_single_word(" batt "));
        assert!(!is_single_word("flat batt"));
        assert!(!is_single_word(""));
    }

    #[test]
    fn matches_are_merged_oldest_first() {
        let remote = [
            json!({"id": "b", "text": "flat battery", "timestamp": "1970-01-01T00:00:02Z"}),
            // The store has this one already.
            json!({"id": "a", "text": "flat", "timestamp": 1000}),
            // Beeper matched it loosely: the word is not in it.
            json!({"id": "x", "text": "flatter not", "timestamp": 500}),
            json!({"id": "y", "text": "nothing here", "timestamp": 600}),
            json!({"text": "flat, no id"}),
        ];
        let merged = merge(vec![local("d", 3000), local("a", 1000)], &remote, "flat");
        let seen: Vec<(&str, i64, bool)> = merged
            .iter()
            .map(|m| (m.id.as_str(), m.ts, m.remote))
            .collect();
        assert_eq!(
            seen,
            [
                ("x", 500, true),
                ("a", 1000, false),
                ("b", 2000, true),
                ("d", 3000, false)
            ]
        );
        // The same time: by id.
        let tie = merge(vec![local("z", 5), local("m", 5)], &[], "q");
        assert_eq!(
            tie.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["m", "z"]
        );
    }

    #[test]
    fn the_count_beside_the_box() {
        assert_eq!(count_text("", false, None, 0), "");
        assert_eq!(count_text("q", true, None, 0), SEARCHING);
        assert_eq!(count_text("q", false, Some(1), 4), "2 of 4");
        assert_eq!(count_text("q", false, None, 0), NO_MATCHES);
    }

    #[test]
    fn every_word_of_the_query_is_marked_where_it_is_found() {
        let text = "Flat battery, FLAT tyre. Batt?";
        let terms = terms_of("batt flat");
        let found: Vec<&str> = mark_ranges(text, &terms)
            .into_iter()
            .map(|r| &text[r])
            .collect();
        assert_eq!(found, ["Flat", "batt", "FLAT", "Batt"]);
        // A word of one letter is a word here too.
        let one = "a banana";
        assert_eq!(mark_ranges(one, &terms_of("a")).len(), 4);
        assert!(mark_ranges(text, &[]).is_empty());
        // Letters that change length with their case do not shift a mark.
        let odd = "\u{130}stanbul tea";
        assert_eq!(
            mark_ranges(odd, &terms_of("tea"))
                .into_iter()
                .map(|r| &odd[r])
                .collect::<Vec<_>>(),
            ["tea"]
        );
    }

    #[test]
    fn a_match_carries_what_the_results_window_lists() {
        let mut stored = local("a", 1000);
        stored.text = "flat tyre".into();
        stored.sender_id = Some("@ana".into());
        stored.sender_name = Some("Ana".into());
        let remote = [json!({"id": "b", "text": "flat battery", "timestamp": 2000,
            "senderID": "@tom", "senderName": "Tom"})];
        let merged = merge(vec![stored], &remote, "flat");
        assert_eq!(
            (
                merged[0].text.as_str(),
                merged[0].sender_id.as_deref(),
                merged[0].sender_name.as_deref()
            ),
            ("flat tyre", Some("@ana"), Some("Ana"))
        );
        assert_eq!(
            (
                merged[1].text.as_str(),
                merged[1].sender_id.as_deref(),
                merged[1].sender_name.as_deref()
            ),
            ("flat battery", Some("@tom"), Some("Tom"))
        );
    }

    #[test]
    fn the_wording_of_the_results_window() {
        assert_eq!(results_heading("Family"), "Family");
        assert_eq!(results_heading(""), "this conversation");
        assert_eq!(results_summary("", false, 0), "Searching...");
        assert_eq!(results_summary("q", true, 3), "Searching...");
        assert_eq!(results_summary("q", false, 0), "No matches");
        assert_eq!(results_summary("q", false, 1), "1 match for \"q\"");
        assert_eq!(
            results_summary("two words", false, 12),
            "12 matches for \"two words\""
        );
        assert_eq!(sender_label(true, Some("Scott")), "You");
        assert_eq!(sender_label(false, Some("Ana")), "Ana");
        assert_eq!(sender_label(false, None), "Unknown");
        assert_eq!(sender_label(false, Some("")), "Unknown");
        // 16 from the top right corner of the work area.
        assert_eq!(
            results_origin((100.0, 40.0, 1920.0, 1040.0)),
            (1584.0, 56.0)
        );
    }
}
