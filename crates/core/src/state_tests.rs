use super::*;
use serde_json::json;

const NOW: i64 = 1_800_000_000_000;

fn chat(value: Value) -> Chat {
    serde_json::from_value(value).unwrap()
}

fn texts(state: &State, chat_id: &str) -> Vec<String> {
    state
        .messages(chat_id)
        .iter()
        .map(|m| m.text.clone().unwrap_or_default())
        .collect()
}

fn pending(id: &str, text: &str, at: i64) -> Value {
    json!({"id": id, "chatID": "c", "isSender": true, "text": text, "timestamp": at, "sendStatus": "pending"})
}

fn echo(id: &str, text: &str, at: i64) -> Value {
    json!({"id": id, "chatID": "c", "isSender": true, "text": text, "timestamp": at})
}

// ---- messages

#[test]
fn messages_are_kept_oldest_first_whatever_order_they_arrive_in() {
    let mut state = State::new();
    state.upsert_messages(
        "c",
        &[
            json!({"id": "b", "timestamp": 2000, "text": "second"}),
            json!({"id": "a", "timestamp": "1970-01-01T00:00:01.000Z", "text": "first"}),
            json!({"id": "d", "timestamp": 3000, "sortKey": "2", "text": "fourth"}),
            json!({"id": "c", "timestamp": 3000, "sortKey": "1", "text": "third"}),
            json!({"text": "no id"}),
        ],
        NOW,
    );
    assert_eq!(texts(&state, "c"), ["first", "second", "third", "fourth"]);
    assert!(state.messages("other").is_empty());
}

#[test]
fn an_update_lays_the_new_fields_over_the_old() {
    let mut state = State::new();
    state.upsert_message(
        "c",
        &json!({"id": "m", "timestamp": 1, "text": "hello", "senderName": "Ann", "zzz": 1}),
        NOW,
    );
    state.upsert_message(
        "c",
        &json!({"id": "m", "text": "edited", "editedTimestamp": 5}),
        NOW,
    );
    let message = &state.messages("c")[0];
    assert_eq!(message.text.as_deref(), Some("edited"));
    assert_eq!(message.sender_name.as_deref(), Some("Ann"));
    assert_eq!(message.ts(), 1);
    assert_eq!(message.extra["zzz"], 1);
    assert_eq!(state.messages("c").len(), 1);
}

#[test]
fn the_real_message_absorbs_the_optimistic_bubble() {
    let mut state = State::new();
    state.upsert_message("c", &pending("local-1", "see you at 6", NOW), NOW);
    assert_eq!(state.messages("c").len(), 1);
    state.upsert_message("c", &echo("real-1", "see you at 6", NOW + 800), NOW);
    let list = state.messages("c");
    assert_eq!(list.len(), 1, "the message is shown twice");
    assert_eq!(list[0].id, "real-1");
    assert_eq!(list[0].send_status, None);
}

#[test]
fn the_bubble_with_the_same_text_is_the_one_absorbed() {
    let mut state = State::new();
    state.upsert_messages(
        "c",
        &[
            pending("l1", "one", NOW),
            pending("l2", "two", NOW + 10),
            pending("l3", "three", NOW + 20),
        ],
        NOW,
    );
    state.upsert_message("c", &echo("r2", "two", NOW + 500), NOW);
    let ids: Vec<&str> = state.messages("c").iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["l1", "l3", "r2"]);
}

#[test]
fn a_bubble_whose_text_the_bridge_rewrote_is_still_absorbed_oldest_first() {
    let mut state = State::new();
    state.upsert_messages(
        "c",
        &[
            pending("l1", "look at https://x.test", NOW),
            pending("l2", "later", NOW + 10),
        ],
        NOW,
    );
    state.upsert_message("c", &echo("r1", "look at https://x.test ", NOW + 500), NOW);
    let ids: Vec<&str> = state.messages("c").iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["l2", "r1"]);
}

#[test]
fn only_a_message_of_ours_close_in_time_absorbs_a_bubble() {
    let mut state = State::new();
    state.upsert_message("c", &pending("l1", "hello", NOW), NOW);
    // Somebody else's message with the same text.
    state.upsert_message(
        "c",
        &json!({"id": "theirs", "text": "hello", "timestamp": NOW + 100}),
        NOW,
    );
    assert_eq!(state.messages("c").len(), 2);
    // Our own, four minutes later: outside the three-minute window.
    state.upsert_message("c", &echo("late", "hello", NOW + 4 * 60_000), NOW);
    assert_eq!(state.messages("c").len(), 3);
    // Another pending bubble never absorbs one.
    state.upsert_message("c", &pending("l2", "hello", NOW + 50), NOW);
    assert_eq!(state.messages("c").len(), 4);
}

#[test]
fn a_bubble_with_no_text_has_a_shorter_window() {
    let mut state = State::new();
    state.upsert_message("c", &pending("l1", "", NOW), NOW);
    state.upsert_message("c", &echo("r1", "", NOW + 90_000), NOW);
    assert_eq!(
        state.messages("c").len(),
        2,
        "a bare attachment was absorbed after 90 seconds"
    );
    state.upsert_message("c", &echo("r2", "", NOW + 30_000), NOW);
    assert_eq!(state.messages("c").len(), 2);
    assert!(state.messages("c").iter().all(|m| m.id != "l1"));
}

#[test]
fn an_echo_with_no_time_of_its_own_is_taken_as_now() {
    let mut state = State::new();
    state.upsert_message("c", &pending("l1", "hi", NOW - 1000), NOW);
    state.upsert_message(
        "c",
        &json!({"id": "r1", "isSender": true, "text": "hi"}),
        NOW,
    );
    assert_eq!(state.messages("c").len(), 1);
}

#[test]
fn a_confirmed_send_loses_its_pending_flag() {
    let mut state = State::new();
    state.upsert_message("c", &pending("m", "hi", NOW), NOW);
    state.upsert_message(
        "c",
        &json!({"id": "m", "text": "hi", "timestamp": NOW}),
        NOW,
    );
    assert_eq!(state.messages("c")[0].send_status, None);
    // A receipt Beeper sends is kept.
    state.upsert_message(
        "c",
        &json!({"id": "m", "sendStatus": {"status": "SUCCESS"}}),
        NOW,
    );
    assert_eq!(
        state.messages("c")[0].send_status,
        Some(json!({"status": "SUCCESS"}))
    );
}

#[test]
fn a_bubble_can_be_rekeyed_failed_and_removed() {
    let mut state = State::new();
    state.upsert_message("c", &pending("local", "hi", NOW), NOW);
    assert!(state.rekey_message("c", "local", "real"));
    assert!(!state.rekey_message("c", "local", "real"));
    assert!(!state.rekey_message("c", "real", "real"));
    assert!(!state.rekey_message("c", "real", ""));
    assert!(!state.rekey_message("nope", "real", "x"));
    assert!(state.mark_send_failed("c", "real"));
    assert_eq!(state.messages("c")[0].send_status, Some(json!("failed")));
    assert!(!state.mark_send_failed("c", "missing"));
    state.remove_message("c", "real");
    assert!(state.messages("c").is_empty());
    state.remove_message("nope", "real");
}

#[test]
fn a_local_bubble_is_added_like_any_message() {
    let mut state = State::new();
    let bubble: Message = serde_json::from_value(pending("local", "typed here", NOW)).unwrap();
    state.upsert_local("c", &bubble, NOW);
    assert_eq!(state.messages("c"), [bubble]);
}

// ---- the version

#[test]
fn an_update_that_changes_nothing_does_not_move_the_version() {
    let mut state = State::new();
    let message = json!({"id": "m", "timestamp": 1, "text": "hello", "reactions": [{"reactionKey": "+1", "userIDs": ["a"]}]});
    state.upsert_message("c", &message, NOW);
    state.upsert_chat(&json!({"id": "c", "title": "Sam", "unreadCount": 2}));
    let before = state.version();
    for _ in 0..10 {
        state.upsert_message("c", &message, NOW);
        state.upsert_messages("c", std::slice::from_ref(&message), NOW);
        state.upsert_chat(&json!({"id": "c", "title": "Sam", "unreadCount": 2}));
        state.upsert_chat(&json!({"id": "c"}));
        state.remove_message("c", "not-there");
        state.set_accounts(vec![]);
    }
    assert_eq!(
        state.version(),
        before,
        "ten identical updates asked for a redraw"
    );
}

#[test]
fn every_real_change_moves_the_version() {
    let mut state = State::new();
    let mut last = state.version();
    let mut moved = |state: &State, what: &str| {
        assert!(state.version() > last, "{what} did not move the version");
        last = state.version();
    };
    state.upsert_chat(&json!({"id": "c", "title": "Sam"}));
    moved(&state, "a new chat");
    state.upsert_chat(&json!({"id": "c", "unreadCount": 1}));
    moved(&state, "an unread count");
    state.upsert_message("c", &json!({"id": "m", "timestamp": 1, "text": "hi"}), NOW);
    moved(&state, "a new message");
    state.upsert_message(
        "c",
        &json!({"id": "m", "reactions": [{"reactionKey": "+1"}]}),
        NOW,
    );
    moved(&state, "a reaction");
    state.mark_send_failed("c", "m");
    moved(&state, "a failed send");
    state.set_pinned("c", true);
    moved(&state, "a pin");
    state.set_message_hidden("m", true);
    moved(&state, "hiding a message");
    state.remove_message("c", "m");
    moved(&state, "removing a message");
    state.remove_chat("c");
    moved(&state, "removing a chat");
}

// ---- chats

#[test]
fn a_chat_update_keeps_the_fields_the_update_does_not_carry() {
    let mut state = State::new();
    state.upsert_chat(&json!({"id": "c", "title": "Sam", "unreadCount": 3, "preview": {"id": "m1", "text": "old"}}));
    state.upsert_chat(&json!({"id": "c", "unreadCount": 0, "isMuted": true}));
    let held = state.chat("c").unwrap();
    assert_eq!(held.title.as_deref(), Some("Sam"));
    assert_eq!(held.unread_count, Some(0));
    assert!(held.is_muted);
    assert_eq!(held.preview.as_ref().unwrap().id, "m1");
    state.upsert_chat(&json!({"title": "no id"}));
    assert_eq!(state.chat_list().len(), 1);
}

#[test]
fn chats_keep_the_order_they_were_first_seen_in_and_can_be_removed() {
    let mut state = State::new();
    for id in ["a", "b", "c", "d"] {
        state.upsert_chat(&json!({"id": id}));
    }
    state.upsert_message("b", &json!({"id": "m", "timestamp": 1}), NOW);
    state.remove_chat("b");
    state.remove_chat("not-there");
    let ids: Vec<&str> = state.chat_list().iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["a", "c", "d"]);
    assert_eq!(state.chat("d").unwrap().id, "d");
    assert_eq!(state.chat("c").unwrap().id, "c");
    assert!(state.chat("b").is_none());
    assert!(state.messages("b").is_empty());
    state.upsert_chat(&json!({"id": "b"}));
    assert_eq!(state.chat_list().last().unwrap().id, "b");
}

#[test]
fn the_chat_list_pages_until_beeper_repeats_itself() {
    let mut state = State::new();
    assert_eq!(state.chat_page_state(), ChatPageState::default());
    assert_eq!(
        state.note_chat_page(Some("cur1"), true),
        ChatPageState {
            cursor: "cur1".into(),
            has_more: true
        }
    );
    // The same cursor again changes nothing.
    assert_eq!(state.note_chat_page(Some("cur1"), true).cursor, "cur1");
    assert_eq!(
        state.note_chat_page(Some("cur2"), false),
        ChatPageState::default()
    );
    assert_eq!(
        state.note_chat_page(None, true),
        ChatPageState::default(),
        "more was promised with no cursor to ask with"
    );
    assert_eq!(CHAT_PAGE, 100);
}

// ---- notes to self

fn note(id: &str, title: &str) -> Chat {
    chat(
        json!({"id": id, "type": "single", "title": title, "participants": {"items": [{"id": "@me:x", "isSelf": true}]}}),
    )
}

#[test]
fn a_note_to_self_is_a_chat_where_everyone_is_you() {
    assert!(is_note_to_self(&note("n", "Note to self")));
    assert!(is_note_to_self(&note("n", "Anything at all")));
    let with_someone = chat(
        json!({"type": "single", "participants": {"items": [{"id": "@me:x", "isSelf": true}, {"id": "@them:x"}]}}),
    );
    assert!(!is_note_to_self(&with_someone));
    assert!(
        !is_note_to_self(&chat(json!({"type": "single", "title": "Note to self"}))),
        "matched by title alone"
    );
    assert!(!is_note_to_self(&chat(
        json!({"type": "group", "participants": {"items": [{"isSelf": true}]}})
    )));
}

#[test]
fn a_note_is_labelled_briefly() {
    assert_eq!(note_label(&note("n", "Note to self")), "Note");
    assert_eq!(
        note_label(&note("n", "Signal Note to Self")),
        "Note to self"
    );
    assert_eq!(note_label(&note("n", "  ")), "Note");
    assert_eq!(note_label(&note("n", "Shopping")), "Shopping");
    assert_eq!(
        chat_title(&chat(json!({"title": "Tom &amp; Jerry"}))),
        "Tom & Jerry"
    );
    assert_eq!(chat_title(&Chat::default()), "");
}

// ---- pins

#[test]
fn a_note_is_pinned_until_the_user_unpins_it() {
    let mut state = State::new();
    let n = note("n", "Note to self");
    assert!(state.is_pinned(&n));
    assert!(!state.set_pinned("n", false));
    assert!(!state.is_pinned(&n), "a note could not be unpinned");
    assert!(state.set_pinned("n", true));
    assert!(state.is_pinned(&n));
}

#[test]
fn the_users_pin_wins_over_beepers_flag() {
    let mut state = State::new();
    let plain = chat(json!({"id": "c"}));
    let beepers = chat(json!({"id": "b", "isPinned": true}));
    assert!(!state.is_pinned(&plain));
    assert!(state.is_pinned(&beepers));
    state.set_pinned("c", true);
    state.set_pinned("b", false);
    assert!(state.is_pinned(&plain));
    assert!(!state.is_pinned(&beepers));
    assert!(!state.set_pinned("", true));
    assert_eq!(
        Value::Object(state.pin_map()),
        json!({"b": false, "c": true})
    );
}

#[test]
fn pins_round_trip_through_the_settings_file() {
    let mut state = State::new();
    let before = state.local_version();
    state.load_pins(
        json!({"c1": true, "c2": false, "junk": "yes"})
            .as_object()
            .unwrap(),
    );
    assert!(state.local_version() > before);
    assert_eq!(
        Value::Object(state.pin_map()),
        json!({"c1": true, "c2": false})
    );
    state.load_pins(&Map::new());
    assert!(state.pin_map().is_empty());
}

// ---- archive

#[test]
fn an_archive_survives_a_beeper_that_ignores_it() {
    let mut state = State::new();
    let n = note("n", "Note to self");
    assert!(!state.is_archived(&n));
    // Beeper answers the archive request and the chat comes back unarchived.
    state.set_archived_override("n", true);
    state.upsert_chat(&json!({"id": "n", "isArchived": false}));
    assert!(state.is_archived(state.chat("n").unwrap()));
    assert_eq!(state.archived_list(), ["n"]);
    // It is a two-way door.
    assert!(!state.set_archived_override("n", false));
    assert!(!state.is_archived(&n));
    assert!(state.archived_list().is_empty());
}

#[test]
fn beepers_own_archive_flag_still_counts() {
    let mut state = State::new();
    assert!(state.is_archived(&chat(json!({"id": "c", "isArchived": true}))));
    state.load_archived(&json!(["a", "", 7, "a", "b"]));
    assert_eq!(state.archived_list(), ["a", "b"]);
    assert!(state.is_archived(&chat(json!({"id": "b"}))));
    assert!(!state.set_archived_override("", true));
    state.load_archived(&json!("nonsense"));
    assert!(state.archived_list().is_empty());
}

// ---- hidden and deleted on this device

#[test]
fn a_message_can_be_hidden_and_shown_again() {
    let mut state = State::new();
    assert!(state.set_message_hidden("m1", true));
    assert!(state.is_message_hidden("m1"));
    assert!(!state.is_message_hidden("m2"));
    assert!(!state.is_message_hidden(""));
    assert!(!state.set_message_hidden("m1", false));
    assert!(!state.is_message_hidden("m1"));
    assert!(!state.set_message_hidden("", true));
}

#[test]
fn a_deleted_message_is_no_longer_merely_hidden_and_can_be_brought_back() {
    let mut state = State::new();
    state.set_message_hidden("m1", true);
    assert!(state.set_message_deleted("m1", true));
    assert!(state.is_message_deleted("m1"));
    assert!(!state.is_message_hidden("m1"));
    assert_eq!(state.deleted_list(), ["m1"]);
    assert!(!state.set_message_deleted("m1", false));
    assert!(!state.is_message_deleted("m1"));

    state.load_deleted_messages(&json!(["a", "b", "b"]));
    state.load_hidden_messages(&json!(["h"]));
    assert_eq!(state.hidden_list(), ["h"]);
    assert_eq!(state.clear_deleted_messages(), 2);
    assert!(state.deleted_list().is_empty());
}

// ---- the preview line

#[test]
fn the_preview_line_is_the_text_as_written() {
    let state = State::new();
    let line =
        |preview: Value| state.chat_preview_text(&chat(json!({"id": "c", "preview": preview})));
    assert_eq!(
        line(json!({"id": "m", "text": "the soup &amp; the sandwich", "type": "TEXT"})),
        "the soup & the sandwich"
    );
    assert_eq!(
        line(json!({"id": "m", "isDeleted": true, "text": "gone"})),
        "Message deleted"
    );
    assert_eq!(
        line(json!({"id": "m", "attachments": [{"fileName": "cat.gif"}]})),
        "\u{1F4CE} cat.gif"
    );
    assert_eq!(
        line(json!({"id": "m", "attachments": [{}]})),
        "\u{1F4CE} Attachment"
    );
    // A text written as HTML is shown as its words, on one line.
    assert_eq!(
        line(json!({"id": "m", "text": "first line<br>second <b>bold</b> &amp; more<br/>"})),
        "first line second bold & more"
    );
    assert_eq!(
        line(json!({"id": "m", "text": "<p>one</p><p>two</p>"})),
        "one two"
    );
    // A less-than sign that starts no tag is left as it is.
    assert_eq!(
        line(json!({"id": "m", "text": "3 < 4 and a<b"})),
        "3 < 4 and a<b"
    );
    assert_eq!(line(json!({"id": "m", "type": "STICKER"})), "sticker");
    assert_eq!(line(json!({"id": "m", "type": "TEXT"})), "");
    assert_eq!(state.chat_preview_text(&chat(json!({"id": "c"}))), "");
}

#[test]
fn a_preview_of_a_message_deleted_here_falls_back_to_the_newest_one_still_visible() {
    let mut state = State::new();
    let c = chat(json!({"id": "c", "preview": {"id": "m3", "text": "deleted by me"}}));
    state.set_message_deleted("m3", true);
    // Nothing loaded yet: the preview is all there is.
    assert_eq!(state.chat_preview_text(&c), "deleted by me");

    state.upsert_messages(
        "c",
        &[
            json!({"id": "m1", "timestamp": 1, "text": "still here"}),
            json!({"id": "m2", "timestamp": 2, "text": "hidden", "isHidden": true}),
            json!({"id": "m3", "timestamp": 3, "text": "deleted by me"}),
        ],
        NOW,
    );
    assert_eq!(state.chat_preview_text(&c), "still here");

    // Everything loaded is gone: the line is empty, not the deleted text.
    state.set_message_deleted("m1", true);
    assert_eq!(state.chat_preview_text(&c), "");
}

// ---- accounts and networks

fn with_accounts() -> State {
    let mut state = State::new();
    state.set_accounts(
        serde_json::from_value(json!([
            {"accountID": "signal-1", "network": "Signal", "user": {"id": "@me:signal"}},
            {"accountID": "odd-1", "network": "Matrix (work)"},
            {"accountID": "bare"}
        ]))
        .unwrap(),
    );
    state
}

#[test]
fn an_account_says_who_you_are_on_it() {
    let state = with_accounts();
    assert_eq!(state.self_user_id_for("signal-1"), Some("@me:signal"));
    assert_eq!(state.self_user_id_for("odd-1"), None);
    assert_eq!(state.self_user_id_for("missing"), None);
    assert_eq!(state.self_user_id_for(""), None);
    assert_eq!(
        state.account("signal-1").unwrap().network.as_deref(),
        Some("Signal")
    );
    assert_eq!(state.accounts().len(), 3);
}

#[test]
fn a_network_is_named_by_itself_then_its_account_then_the_account_id() {
    let state = with_accounts();
    assert_eq!(
        state.network_name_for(Some("WhatsApp"), Some("signal-1")),
        "WhatsApp"
    );
    assert_eq!(state.network_name_for(None, Some("signal-1")), "Signal");
    assert_eq!(state.network_name_for(None, Some("bare")), "bare");
    assert_eq!(
        state.network_name_for(None, Some("unknown-account")),
        "unknown-account"
    );
    assert_eq!(state.network_name_for(None, None), "");
}

#[test]
fn a_known_network_gets_its_badge_and_an_unknown_one_a_monogram() {
    let state = with_accounts();
    let meta = |network: &str| state.network_meta(Some(network), None);
    assert_eq!(
        meta("Signal"),
        NetworkMeta {
            name: "Signal".into(),
            abbr: "S".into(),
            color: "#3a76f0".into()
        }
    );
    assert_eq!(meta("Instagram").abbr, "IG");
    assert_eq!(meta("Google Voice").color, "#34a853");
    assert_eq!(meta("X / Twitter").abbr, "X");
    assert_eq!(meta("Signal (work)").name, "Signal");
    assert_eq!(meta("Telegram/Bot").name, "Telegram");
    assert_eq!(
        meta("Matrix"),
        NetworkMeta {
            name: "Matrix".into(),
            abbr: "Ma".into(),
            color: "hsl(220 16% 40%)".into()
        }
    );
    assert_eq!(meta("Matrix (work)").name, "Matrix");
    assert_eq!(meta("(odd)").name, "(odd)");
    assert_eq!(state.network_meta(None, None).name, "Beeper");
    assert_eq!(state.network_meta(None, Some("signal-1")).name, "Signal");
    assert_eq!(meta("\u{1F600}\u{1F600}x").abbr, "\u{1F600}");
}

#[test]
fn each_chat_counts_the_changes_to_its_own_messages() {
    let mut state = State::new();
    state.upsert_chat(&json!({"id": "a"}));
    state.upsert_chat(&json!({"id": "b"}));
    let (a0, b0) = (state.messages_revision("a"), state.messages_revision("b"));
    state.upsert_messages("a", &[json!({"id": "1", "text": "x", "timestamp": 1})], 0);
    let a1 = state.messages_revision("a");
    assert!(a1 > a0);
    assert_eq!(state.messages_revision("b"), b0);
    // Nothing changed: the same message again.
    state.upsert_messages("a", &[json!({"id": "1", "text": "x", "timestamp": 1})], 0);
    assert_eq!(state.messages_revision("a"), a1);
    // A change to the chat record is not a change to its messages.
    state.upsert_chat(&json!({"id": "a", "title": "Renamed"}));
    assert_eq!(state.messages_revision("a"), a1);
    assert!(state.mark_send_failed("a", "1"));
    let a2 = state.messages_revision("a");
    assert!(a2 > a1);
    state.remove_message("a", "1");
    assert!(state.messages_revision("a") > a2);
    assert_eq!(state.messages_revision("b"), b0);
}

#[test]
fn a_send_with_no_answer_gives_way_to_the_message_when_it_arrives() {
    let mut state = State::new();
    let now = 1_797_000_000_000_i64;
    let bubble = |id: &str| {
        json!({"id": id, "chatID": "c", "isSender": true, "text": "hello",
            "sendStatus": "pending", "sortKey": now.to_string(),
            "timestamp": chrono::DateTime::from_timestamp_millis(now).unwrap().to_rfc3339()})
    };
    let real = |id: &str| {
        json!({"id": id, "chatID": "c", "isSender": true, "text": "hello",
            "sortKey": (now + 5).to_string(),
            "timestamp": chrono::DateTime::from_timestamp_millis(now + 2000).unwrap().to_rfc3339()})
    };
    // No answer came: the bubble is failed to look at, and may have sent.
    state.upsert_message("c", &bubble("~txn:1"), now);
    assert!(state.mark_send_unsure("c", "~txn:1"));
    let shown = &state.messages("c")[0];
    assert_eq!(
        crate::send_status::send_state(shown),
        crate::send_status::SendState::Failed
    );
    assert!(crate::send_status::is_local_failure(shown));
    assert!(crate::send_status::may_have_sent(shown));
    // The message did go out: it takes the bubble's place.
    state.upsert_message("c", &real("real-1"), now + 2000);
    let ids: Vec<&str> = state.messages("c").iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["real-1"]);

    // A send that was refused did not go out. Its bubble stays beside a
    // message with the same words that arrives later.
    let mut state = State::new();
    state.upsert_message("c", &bubble("~txn:2"), now);
    assert!(state.mark_send_failed("c", "~txn:2"));
    assert!(!crate::send_status::may_have_sent(&state.messages("c")[0]));
    state.upsert_message("c", &real("real-2"), now + 2000);
    assert_eq!(state.messages("c").len(), 2);
}
