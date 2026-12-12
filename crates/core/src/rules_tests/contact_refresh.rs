use super::*;
use serde_json::json;

fn person(value: Value) -> Participant {
    serde_json::from_value(value).unwrap()
}
fn people(value: Value) -> ParticipantList {
    serde_json::from_value(value).unwrap()
}
fn messages(value: Value) -> Vec<Message> {
    serde_json::from_value(value).unwrap()
}
fn names(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[test]
fn a_number_is_contact_information_not_a_name() {
    assert!(is_phone_number("+1 (515) 988-3633"));
    assert!(is_phone_number("515.988.3633"));
    assert!(!is_phone_number("Jim 2"));
    assert!(!is_phone_number("+-()"));
    assert!(!is_phone_number("   "));
    assert_eq!(
        contact_name(&person(json!({"fullName": "+15154932243"}))),
        None
    );
    assert_eq!(
        contact_name(&person(json!({"fullName": "   ", "username": "jim"}))).as_deref(),
        Some("jim")
    );
    assert_eq!(
        contact_name(&person(json!({"fullName": "+1515", "username": "jim"}))).as_deref(),
        Some("jim")
    );
    assert_eq!(
        contact_name(&person(json!({"fullName": " Jim Kraai "}))).as_deref(),
        Some("Jim Kraai")
    );
    assert_eq!(contact_name(&Participant::default()), None);
}

#[test]
fn a_participant_we_cannot_name_is_left_out_of_the_map() {
    let list = [
        person(json!({"id": "a", "fullName": "Ann"})),
        person(json!({"id": "b", "fullName": "+15154932243"})),
        person(json!({"fullName": "No Id"})),
        person(json!({"id": "me", "fullName": "Me", "isSelf": true})),
    ];
    assert_eq!(name_map(&list, false), names(&[("a", "Ann"), ("me", "Me")]));
    assert_eq!(name_map(&list, true), names(&[("a", "Ann")]));
}

#[test]
fn a_complete_list_replaces_the_one_we_had() {
    let previous = people(json!({"items": [{"id": "a"}, {"id": "b"}, {"id": "c"}], "total": 3}));
    let fresh = people(json!({"items": [{"id": "a"}, {"id": "b"}], "total": 2}));
    let merged = merge_participants(Some(&previous), Some(&fresh));
    assert_eq!(merged.items.len(), 2);
    assert_eq!(merged.total, Some(2));
    assert!(!merged.has_more);
}

#[test]
fn a_list_that_claims_more_than_it_carries_is_merged() {
    let previous = people(
        json!({"items": [{"id": "a", "fullName": "Old Ann"}, {"id": "b"}, {"id": "c"}], "total": 3}),
    );
    let fresh = people(json!({"items": [{"id": "a", "fullName": "Ann"}, {"id": "d"}], "total": 4}));
    let merged = merge_participants(Some(&previous), Some(&fresh));
    let ids: Vec<&str> = merged.items.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["a", "b", "c", "d"]);
    assert_eq!(merged.items[0].full_name.as_deref(), Some("Ann"));
    assert_eq!(merged.total, Some(4));

    let says_more = people(json!({"items": [{"id": "d"}], "hasMore": true}));
    let merged = merge_participants(Some(&previous), Some(&says_more));
    assert_eq!(merged.items.len(), 4);
    assert!(merged.has_more);
    assert_eq!(merged.total, Some(3));
}

#[test]
fn an_empty_list_is_no_information() {
    let previous = people(json!({"items": [{"id": "a"}], "total": 1}));
    let merged = merge_participants(Some(&previous), Some(&people(json!({"items": []}))));
    assert_eq!(merged.items.len(), 1);
    assert_eq!(merged.total, Some(1));
    assert_eq!(merge_participants(Some(&previous), None).items.len(), 1);
}

#[test]
fn with_no_previous_list_the_fresh_one_is_the_list() {
    let fresh = people(json!({"items": [{"id": "a"}, {"id": "b"}]}));
    let merged = merge_participants(None, Some(&fresh));
    assert_eq!(merged.items.len(), 2);
    assert_eq!(merged.total, Some(2));
    assert_eq!(merge_participants(None, None), ParticipantList::default());
}

#[test]
fn names_are_applied_to_other_peoples_messages_only() {
    let original = messages(json!([
        {"id": "1", "senderID": "a", "senderName": "+1515"},
        {"id": "2", "senderID": "me", "senderName": "Old Me", "isSender": true},
        {"id": "3", "senderID": "z", "senderName": "Zed"},
        {"id": "4", "senderID": "a", "senderName": "Ann"},
        {"id": "5", "senderName": "Nobody"}
    ]));
    let before = original.clone();
    let out = apply_names(&original, &names(&[("a", "Ann"), ("me", "New Me")]));
    assert_eq!(out.messages[0].sender_name.as_deref(), Some("Ann"));
    assert_eq!(out.messages[1].sender_name.as_deref(), Some("Old Me"));
    assert_eq!(out.messages[2].sender_name.as_deref(), Some("Zed"));
    assert_eq!(out.messages[4].sender_name.as_deref(), Some("Nobody"));
    let renamed: Vec<&str> = out.renamed.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(renamed, ["1"]);
    assert_eq!(original, before);
    assert!(apply_names(&original, &HashMap::new()).renamed.is_empty());
}

#[test]
fn the_report_names_who_changed_and_who_has_no_name() {
    let participants = [
        person(json!({"id": "a", "fullName": "Ann"})),
        person(json!({"id": "b", "fullName": "+15154932243", "phoneNumber": "+15154932243"})),
        person(json!({"id": "me", "isSelf": true, "phoneNumber": "+1999"})),
    ];
    let msgs = messages(json!([
        {"id": "1", "senderID": "a", "senderName": "+1515"},
        {"id": "2", "senderID": "a", "senderName": "+1515"},
        {"id": "3", "senderID": "me", "senderName": "x", "isSender": true}
    ]));
    let map = name_map(&participants, true);
    let report = contact_report(&participants, &msgs, &map);
    assert_eq!(
        report.renamed,
        [NameChange {
            id: "a".into(),
            from: Some("+1515".into()),
            to: "Ann".into()
        }]
    );
    assert_eq!(report.unnamed, ["+15154932243"]);
    assert_eq!(
        contact_report(&[], &[], &HashMap::new()),
        ContactReport::default()
    );
}

#[test]
fn the_message_says_what_happened() {
    let change = |to: &str| NameChange {
        id: to.into(),
        from: None,
        to: to.into(),
    };
    let one = ContactReport {
        renamed: vec![change("Ann")],
        unnamed: vec![],
    };
    assert_eq!(contact_refresh_message(&one, 1), "Updated 1 name: Ann");
    let many = ContactReport {
        renamed: vec![
            change("Ann"),
            change("Bo"),
            change("Cy"),
            change("Di"),
            change("Ed"),
        ],
        unnamed: vec![],
    };
    assert_eq!(
        contact_refresh_message(&many, 12),
        "Updated 12 names: Ann, Bo, Cy and 2 more"
    );
    assert_eq!(
        contact_refresh_message(&ContactReport::default(), 3),
        "Updated 3 names"
    );
    assert_eq!(
        contact_refresh_message(&ContactReport::default(), 0),
        "No contact changes"
    );
    let unnamed = ContactReport {
        renamed: vec![],
        unnamed: vec!["+1".into(), "+2".into(), "+3".into()],
    };
    assert_eq!(
        contact_refresh_message(&unnamed, 0),
        "Beeper has no name yet for +1, +2 and 1 more"
    );
    // A change on screen with nothing written to the store is not an update.
    assert_eq!(contact_refresh_message(&one, 0), "No contact changes");
}

#[test]
fn the_unread_count_the_app_holds_is_not_written_back_by_the_server() {
    let previous: Chat =
        serde_json::from_value(json!({"id": "c", "title": "Old", "unreadCount": 0})).unwrap();
    let merged = merge_chat_info(
        Some(&previous),
        Some(&json!({"id": "c", "title": "New", "unreadCount": 7})),
    )
    .unwrap();
    assert_eq!(merged.unread_count, Some(0));
    assert_eq!(merged.title.as_deref(), Some("New"));
    let kept = merge_chat_info(Some(&previous), Some(&json!({"id": "c"}))).unwrap();
    assert_eq!(kept.unread_count, Some(0));
    assert_eq!(kept.title.as_deref(), Some("Old"));
}

#[test]
fn a_chat_with_no_count_of_its_own_takes_the_one_it_is_given() {
    let previous: Chat = serde_json::from_value(json!({"id": "c"})).unwrap();
    let merged =
        merge_chat_info(Some(&previous), Some(&json!({"id": "c", "unreadCount": 2}))).unwrap();
    assert_eq!(merged.unread_count, Some(2));
    let cold = merge_chat_info(None, Some(&json!({"id": "c", "unreadCount": 2}))).unwrap();
    assert_eq!(cold.unread_count, Some(2));
}

#[test]
fn the_participants_are_merged_not_replaced() {
    let previous: Chat = serde_json::from_value(
        json!({"id": "c", "participants": {"items": [{"id": "a"}, {"id": "b"}], "total": 2}}),
    )
    .unwrap();
    let fresh =
        json!({"id": "c", "participants": {"items": [{"id": "a", "fullName": "Ann"}], "total": 2}});
    let merged = merge_chat_info(Some(&previous), Some(&fresh)).unwrap();
    assert_eq!(merged.people().len(), 2);
    assert_eq!(merged.people()[0].full_name.as_deref(), Some("Ann"));
}

#[test]
fn with_no_fresh_copy_the_previous_chat_is_kept() {
    let previous: Chat = serde_json::from_value(json!({"id": "c"})).unwrap();
    assert_eq!(merge_chat_info(Some(&previous), None), Some(previous));
    assert_eq!(merge_chat_info(None, None), None);
}
