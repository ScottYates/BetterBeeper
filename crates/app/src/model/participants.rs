//! The people in a chat, for the list the members button opens. It
//! follows `participants.js` in the Electron app.

use bb_core::model::{Chat, Participant};
use std::collections::{HashMap, HashSet};

pub const NOBODY: &str = "Nobody else is in this conversation.";
pub const CLOSE: &str = "Close";
pub const MEMBERS_TIP: &str = "Show everyone in this conversation";
pub const MEMBERS_GLYPH: &str = "\u{1F465}";

/// One row of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub id: String,
    pub name: String,
    /// Shown beside the name. Empty when there is none, or when the name
    /// is the number.
    pub phone: String,
    /// The line under the name: a number or user name not shown already.
    pub detail: String,
    pub tags: Vec<&'static str>,
    pub img_url: Option<String>,
}

/// The first of full name, user name, phone number and id that is there.
pub fn name(participant: &Participant) -> String {
    [
        participant.full_name.as_deref(),
        participant.username.as_deref(),
        participant.phone_number.as_deref(),
        Some(participant.id.as_str()),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .find(|text| !text.is_empty())
    .unwrap_or_default()
    .to_owned()
}

/// Whether two texts say the same thing: equal without a leading @ and
/// without regard to case, or the same seven or more digits.
fn same_thing(a: &str, b: &str) -> bool {
    let strip = |text: &str| text.strip_prefix('@').unwrap_or(text).to_lowercase();
    if strip(a) == strip(b) {
        return true;
    }
    let digits = |text: &str| -> String { text.chars().filter(char::is_ascii_digit).collect() };
    let (a, b) = (digits(a), digits(b));
    a.len() >= 7 && a == b
}

/// The phone number to show beside the name: from `numbers` (Beeper's own
/// store, by participant id), else the participant's own. Nothing when it
/// is what the name already says.
pub fn phone(participant: &Participant, numbers: &HashMap<String, String>) -> String {
    let stored = numbers
        .get(participant.id.trim())
        .map(|number| number.trim())
        .filter(|number| !number.is_empty());
    let own = participant
        .phone_number
        .as_deref()
        .map(str::trim)
        .filter(|number| !number.is_empty());
    match stored.or(own) {
        Some(number) if !same_thing(number, &name(participant)) => number.to_owned(),
        _ => String::new(),
    }
}

/// The line under the name: the phone number or user name, whichever
/// comes first and says something the name and `shown` do not.
pub fn detail(participant: &Participant, shown: &str) -> String {
    let name = name(participant);
    [
        participant.phone_number.as_deref(),
        participant.username.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .find(|value| {
        !value.is_empty()
            && !same_thing(value, &name)
            && (shown.is_empty() || !same_thing(value, shown))
    })
    .unwrap_or_default()
    .to_owned()
}

pub fn tags(participant: &Participant) -> Vec<&'static str> {
    [
        (participant.is_self, "You"),
        (participant.is_admin, "Admin"),
        (participant.is_pending, "Pending"),
        (participant.is_network_bot, "Bot"),
    ]
    .into_iter()
    .filter_map(|(is, tag)| is.then_some(tag))
    .collect()
}

/// The people of a chat, each once: the user first, then admins, then
/// the rest, by name within each. Also how many more the chat has than
/// were sent.
pub fn list(chat: &Chat, numbers: &HashMap<String, String>) -> (Vec<Person>, u32) {
    let Some(participants) = chat.participants.as_ref() else {
        return (Vec::new(), 0);
    };
    let mut seen = HashSet::new();
    let mut people: Vec<(u8, Person)> = Vec::new();
    for participant in &participants.items {
        let id = participant.id.trim();
        if id.is_empty() || !seen.insert(id.to_owned()) {
            continue;
        }
        let phone = phone(participant, numbers);
        let rank = match (participant.is_self, participant.is_admin) {
            (true, _) => 0,
            (false, true) => 1,
            _ => 2,
        };
        people.push((
            rank,
            Person {
                id: id.to_owned(),
                name: name(participant),
                detail: detail(participant, &phone),
                phone,
                tags: tags(participant),
                img_url: participant.img_url.clone().filter(|url| !url.is_empty()),
            },
        ));
    }
    people.sort_by(|(rank_a, a), (rank_b, b)| {
        rank_a
            .cmp(rank_b)
            .then_with(|| sort_key(&a.name).cmp(&sort_key(&b.name)))
            .then_with(|| a.name.cmp(&b.name))
    });
    let shown = people.len() as u32;
    let hidden = participants
        .total
        .map_or(0, |total| total.saturating_sub(shown));
    (
        people.into_iter().map(|(_, person)| person).collect(),
        hidden,
    )
}

/// What a name is sorted by: its letters without case and without
/// accents, so that an accented name stands among its plain letters. It
/// covers the Latin letters of western and central Europe.
fn sort_key(name: &str) -> String {
    name.to_lowercase()
        .chars()
        // Accents written as marks of their own.
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            '\u{e0}'..='\u{e5}' | '\u{101}' | '\u{103}' | '\u{105}' => 'a',
            '\u{e7}' | '\u{107}' | '\u{109}' | '\u{10b}' | '\u{10d}' => 'c',
            '\u{10f}' | '\u{111}' => 'd',
            '\u{e8}'..='\u{eb}' | '\u{113}' | '\u{115}' | '\u{117}' | '\u{119}' | '\u{11b}' => 'e',
            '\u{11d}' | '\u{11f}' | '\u{121}' | '\u{123}' => 'g',
            '\u{125}' | '\u{127}' => 'h',
            '\u{ec}'..='\u{ef}' | '\u{129}' | '\u{12b}' | '\u{12d}' | '\u{12f}' | '\u{131}' => 'i',
            '\u{135}' => 'j',
            '\u{137}' => 'k',
            '\u{13a}' | '\u{13c}' | '\u{13e}' | '\u{140}' | '\u{142}' => 'l',
            '\u{f1}' | '\u{144}' | '\u{146}' | '\u{148}' => 'n',
            '\u{f2}'..='\u{f6}' | '\u{f8}' | '\u{14d}' | '\u{14f}' | '\u{151}' => 'o',
            '\u{155}' | '\u{157}' | '\u{159}' => 'r',
            '\u{15b}' | '\u{15d}' | '\u{15f}' | '\u{161}' => 's',
            '\u{163}' | '\u{165}' | '\u{167}' => 't',
            '\u{f9}'..='\u{fc}'
            | '\u{169}'
            | '\u{16b}'
            | '\u{16d}'
            | '\u{16f}'
            | '\u{171}'
            | '\u{173}' => 'u',
            '\u{175}' => 'w',
            '\u{fd}' | '\u{ff}' | '\u{177}' => 'y',
            '\u{17a}' | '\u{17c}' | '\u{17e}' => 'z',
            other => other,
        })
        .collect()
}

/// "Family - 5 people".
pub fn heading(chat_title: &str, people: usize) -> String {
    let title = if chat_title.trim().is_empty() {
        "Conversation"
    } else {
        chat_title.trim()
    };
    let who = if people == 1 {
        "1 person".to_owned()
    } else {
        format!("{people} people")
    };
    format!("{title} - {who}")
}

/// "and 12 more not shown".
pub fn hidden_note(hidden: u32) -> String {
    format!("and {hidden} more not shown")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn person(value: serde_json::Value) -> Participant {
        serde_json::from_value(value).unwrap()
    }

    fn none() -> HashMap<String, String> {
        HashMap::new()
    }

    #[test]
    fn the_name_is_the_first_thing_there_is() {
        let all = person(
            json!({"id": "@a:x", "fullName": " Ana ", "username": "ana", "phoneNumber": "+1 555"}),
        );
        assert_eq!(name(&all), "Ana");
        assert_eq!(
            name(&person(
                json!({"id": "@a:x", "fullName": "  ", "username": "ana"})
            )),
            "ana"
        );
        assert_eq!(
            name(&person(json!({"id": "@a:x", "phoneNumber": "+15550100"}))),
            "+15550100"
        );
        assert_eq!(name(&person(json!({"id": "@a:x"}))), "@a:x");
    }

    #[test]
    fn the_number_comes_from_the_store_first_and_does_not_repeat_the_name() {
        let ana = person(json!({"id": "@a:x", "fullName": "Ana", "phoneNumber": "+1 555 0100"}));
        assert_eq!(phone(&ana, &none()), "+1 555 0100");
        let stored = HashMap::from([("@a:x".to_owned(), "+15550199".to_owned())]);
        assert_eq!(phone(&ana, &stored), "+15550199");
        // The name is the number, written another way.
        let unnamed = person(json!({"id": "@n:x", "phoneNumber": "+1 (555) 010-0123"}));
        let same = HashMap::from([("@n:x".to_owned(), "+15550100123".to_owned())]);
        assert_eq!(phone(&unnamed, &same), "");
        assert_eq!(
            phone(&person(json!({"id": "@b:x", "fullName": "Bo"})), &none()),
            ""
        );
    }

    #[test]
    fn the_line_under_the_name_says_only_what_is_new() {
        let ana = person(
            json!({"id": "@a:x", "fullName": "Ana", "username": "@ana_k", "phoneNumber": "+15550100"}),
        );
        // The number first; once it is shown beside the name, the user name.
        assert_eq!(detail(&ana, ""), "+15550100");
        assert_eq!(detail(&ana, "+1 (555) 0100"), "@ana_k");
        // A user name that is the name, with or without the @ and in any
        // case, is not repeated.
        let same = person(json!({"id": "@a:x", "fullName": "Ana", "username": "@ANA"}));
        assert_eq!(detail(&same, ""), "");
        // Short digit runs are not taken for the same number.
        let short = person(json!({"id": "@a:x", "fullName": "12345", "username": "1-2-3-4-5x"}));
        assert_eq!(detail(&short, ""), "1-2-3-4-5x");
    }

    #[test]
    fn the_tags_in_their_order() {
        let all = person(
            json!({"id": "a", "isSelf": true, "isAdmin": true, "isPending": true, "isNetworkBot": true}),
        );
        assert_eq!(tags(&all), ["You", "Admin", "Pending", "Bot"]);
        assert!(tags(&person(json!({"id": "a"}))).is_empty());
    }

    #[test]
    fn the_list_is_the_user_then_admins_then_the_rest_by_name() {
        let chat: Chat = serde_json::from_value(json!({
            "id": "c", "title": "Family",
            "participants": {"total": 9, "items": [
                {"id": "@z:x", "fullName": "zed"},
                {"id": "@b:x", "fullName": "Bo", "isAdmin": true},
                {"id": "@me:x", "fullName": "Scott", "isSelf": true},
                {"id": "@a:x", "fullName": "Ana", "imgURL": "mxc://a"},
                {"id": "@z:x", "fullName": "Zed again"},
                {"id": " ", "fullName": "No id"},
                {"id": "@e:x", "fullName": "eve", "isAdmin": true},
            ]}
        }))
        .unwrap();
        let (people, hidden) = list(&chat, &none());
        let names: Vec<&str> = people.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Scott", "Bo", "eve", "Ana", "zed"]);
        assert_eq!(hidden, 4);
        assert_eq!(people[0].tags, ["You"]);
        assert_eq!(people[3].img_url.as_deref(), Some("mxc://a"));
        // A chat that sent everyone, or says nothing of a total.
        let small: Chat = serde_json::from_value(json!({"id": "c",
            "participants": {"items": [{"id": "@a:x"}]}}))
        .unwrap();
        assert_eq!(list(&small, &none()).1, 0);
        let empty: Chat = serde_json::from_value(json!({"id": "c"})).unwrap();
        assert_eq!(list(&empty, &none()), (Vec::new(), 0));
    }

    #[test]
    fn names_with_accents_sort_among_their_plain_letters() {
        let names = [
            "Zed",
            "\u{c9}lodie",
            "eve",
            "\u{c5}sa",
            "Emile B",
            "\u{c9}mile",
            "E\u{301}va",
        ];
        let items: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(n, name)| json!({"id": format!("@{n}:x"), "fullName": name}))
            .collect();
        let chat: Chat =
            serde_json::from_value(json!({"id": "c", "participants": {"items": items}})).unwrap();
        let sorted: Vec<String> = list(&chat, &none()).0.into_iter().map(|p| p.name).collect();
        assert_eq!(
            sorted,
            [
                "\u{c5}sa",
                "\u{c9}lodie",
                "\u{c9}mile",
                "Emile B",
                "E\u{301}va",
                "eve",
                "Zed"
            ]
        );
    }

    #[test]
    fn the_wording_of_the_heading_and_the_note() {
        assert_eq!(heading("Family", 5), "Family - 5 people");
        assert_eq!(heading("Sam", 1), "Sam - 1 person");
        assert_eq!(heading("", 0), "Conversation - 0 people");
        assert_eq!(hidden_note(12), "and 12 more not shown");
    }
}
