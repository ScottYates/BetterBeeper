use super::*;
use serde_json::{Value, json};

fn person(value: Value) -> Participant {
    serde_json::from_value(value).unwrap()
}

fn signal_contact() -> Participant {
    person(json!({"id": "@signal:beeper.com", "fullName": "Jim Kraai"}))
}
fn beeper_account() -> Participant {
    person(json!({"id": "@eric:beeper.com", "username": "eric:beeper.com"}))
}
fn voice_contact() -> Participant {
    person(json!({"id": "@voice:beeper.com", "fullName": "+15154932243"}))
}
fn named_voice_contact() -> Participant {
    person(json!({"id": "@named:beeper.com", "fullName": "Kevin Nabity"}))
}
fn numbers() -> HashMap<String, String> {
    [
        ("@signal:beeper.com", "+15159887152"),
        ("@voice:beeper.com", "+15154932243"),
        ("@named:beeper.com", "+15158659563"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect()
}

#[test]
fn the_friendliest_name_is_used() {
    assert_eq!(participant_name(&signal_contact()), "Jim Kraai");
    assert_eq!(participant_name(&beeper_account()), "eric:beeper.com");
    assert_eq!(participant_name(&voice_contact()), "+15154932243");
    assert_eq!(
        participant_name(&person(json!({"id": "@raw:id"}))),
        "@raw:id"
    );
    assert_eq!(participant_name(&Participant::default()), "");
    assert_eq!(
        participant_name(&person(json!({"fullName": "   ", "id": "@x:y"}))),
        "@x:y"
    );
    assert_eq!(
        participant_name(&person(json!({"fullName": 42, "username": "u:v"}))),
        "u:v"
    );
}

#[test]
fn the_detail_never_repeats_what_is_already_shown() {
    assert_eq!(participant_detail(&signal_contact(), ""), "");
    assert_eq!(participant_detail(&beeper_account(), ""), "");
    let with_number =
        person(json!({"id": "@x:y", "fullName": "Someone", "phoneNumber": "+15159887152"}));
    assert_eq!(participant_detail(&with_number, "+15159887152"), "");
    assert_eq!(participant_detail(&with_number, ""), "+15159887152");
    let with_username =
        person(json!({"id": "@x:y", "fullName": "Someone", "username": "someone:y"}));
    assert_eq!(
        participant_detail(&with_username, "+15159887152"),
        "someone:y"
    );
    assert_eq!(participant_detail(&Participant::default(), ""), "");
}

#[test]
fn a_contact_with_a_number_is_given_it() {
    let n = numbers();
    assert_eq!(
        participant_phone(&signal_contact(), Some(&n)),
        "+15159887152"
    );
    assert_eq!(
        participant_phone(&named_voice_contact(), Some(&n)),
        "+15158659563"
    );
    assert_eq!(
        participant_phone(
            &person(json!({"id": "@nobody:y", "fullName": "Nobody"})),
            Some(&n)
        ),
        ""
    );
    assert_eq!(
        participant_phone(&person(json!({"fullName": "Nobody"})), Some(&n)),
        ""
    );
    assert_eq!(
        participant_phone(
            &person(json!({"id": "@someone-else:y", "fullName": "Someone"})),
            Some(&n)
        ),
        ""
    );
    assert_eq!(participant_phone(&signal_contact(), None), "");
}

#[test]
fn a_contact_whose_name_is_its_own_number_is_given_nothing() {
    assert_eq!(participant_phone(&voice_contact(), Some(&numbers())), "");
    let written_two_ways: HashMap<String, String> =
        [("@x:y".to_owned(), "+15159883633".to_owned())].into();
    assert_eq!(
        participant_phone(
            &person(json!({"id": "@x:y", "fullName": "+1 515-988-3633"})),
            Some(&written_two_ways)
        ),
        ""
    );
}

#[test]
fn a_record_that_carries_its_own_number_still_works() {
    let own = person(json!({"id": "@x:y", "fullName": "Someone", "phoneNumber": "+15551234567"}));
    assert_eq!(
        participant_phone(&own, Some(&HashMap::new())),
        "+15551234567"
    );
    assert_eq!(participant_phone(&own, None), "+15551234567");
}

#[test]
fn tags_are_in_a_fixed_order() {
    assert_eq!(
        participant_tags(&person(json!({"isSelf": true, "isAdmin": true}))),
        ["You", "Admin"]
    );
    assert_eq!(
        participant_tags(&person(json!({"isPending": true, "isNetworkBot": true}))),
        ["Pending", "Bot"]
    );
    assert!(participant_tags(&signal_contact()).is_empty());
}

fn group() -> Chat {
    serde_json::from_value(json!({
        "id": "!group", "type": "group", "title": "Eric, Hallie, Mike & 2 others",
        "participants": {"total": 5, "items": [
            {"id": "@mike:beeper.com", "username": "mike:beeper.com"},
            {"id": "@eric:beeper.com", "username": "eric:beeper.com", "isAdmin": true},
            {"id": "@you:beeper.com", "username": "you:beeper.com", "isSelf": true},
            {"id": "@hallie:beeper.com", "username": "hallie:beeper.com"},
            {"id": "@zoe:beeper.com", "username": "Zoe:beeper.com"}
        ]}
    }))
    .unwrap()
}

#[test]
fn you_first_then_admins_then_the_rest_by_name() {
    let listed = participant_list(&group(), None);
    let ids: Vec<&str> = listed.people.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "@you:beeper.com",
            "@eric:beeper.com",
            "@hallie:beeper.com",
            "@mike:beeper.com",
            "@zoe:beeper.com"
        ]
    );
    assert_eq!(listed.hidden, 0);
    assert_eq!(listed.people[0].name, "you:beeper.com");
    assert!(listed.people.iter().all(|p| p.phone.is_empty()));
    assert_eq!(participant_list(&group(), None), listed);
}

#[test]
fn the_same_account_is_not_listed_twice_and_broken_items_are_skipped() {
    let doubled: Chat = serde_json::from_value(json!({"participants": {"total": 2, "items": [
        {"id": "@eric:beeper.com"}, {"id": "@eric:beeper.com"}]}}))
    .unwrap();
    assert_eq!(participant_list(&doubled, None).people.len(), 1);
    let broken: Chat =
        serde_json::from_value(json!({"participants": {"items": [null, {}, {"id": "@a:b"}]}}))
            .unwrap();
    assert_eq!(participant_list(&broken, None).people.len(), 1);
}

#[test]
fn the_ones_that_were_not_sent_are_counted() {
    let partial: Chat = serde_json::from_value(
        json!({"participants": {"total": 40, "items": [{"id": "@a:b", "username": "a:b"}]}}),
    )
    .unwrap();
    let listed = participant_list(&partial, None);
    assert_eq!(listed.hidden, 39);
    assert_eq!(listed.people.len(), 1);
    assert_eq!(participant_list(&Chat::default(), None), People::default());
}

#[test]
fn a_list_given_the_numbers_shows_them() {
    let chat: Chat = serde_json::from_value(json!({"participants": {"items": [
        {"id": "@signal:beeper.com", "fullName": "Jim Kraai"},
        {"id": "@voice:beeper.com", "fullName": "+15154932243"},
        {"id": "@nobody:y", "fullName": "Nobody"}
    ]}}))
    .unwrap();
    let listed = participant_list(&chat, Some(&numbers()));
    let by_id = |id: &str| listed.people.iter().find(|p| p.id == id).unwrap();
    assert_eq!(by_id("@signal:beeper.com").phone, "+15159887152");
    assert_eq!(by_id("@signal:beeper.com").name, "Jim Kraai");
    assert_eq!(by_id("@voice:beeper.com").phone, "");
    assert_eq!(by_id("@nobody:y").phone, "");
}
