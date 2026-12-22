use super::*;
use crate::chat_titles::remember_chat_titles;
use serde_json::json;
use std::cell::RefCell;

fn open() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path(), |_, _| panic!("a fresh store was recovered")).unwrap();
    (dir, store)
}

fn msg(id: &str, ts: i64, text: &str) -> Value {
    json!({"id": id, "timestamp": ts, "text": text, "senderID": "@a:x", "senderName": "Ann"})
}

fn seeded() -> (tempfile::TempDir, Store) {
    let (dir, store) = open();
    let rows = [
        msg("m1", 1000, "first"),
        msg("m2", 2000, "second"),
        msg("m3", 3000, "third"),
    ];
    assert_eq!(store.upsert_messages("c1", &rows, Some(1000)).unwrap(), 3);
    (dir, store)
}

fn ids(messages: &[Message]) -> Vec<&str> {
    messages.iter().map(|m| m.id.as_str()).collect()
}

fn seen(ids: &[&str]) -> HashSet<String> {
    ids.iter().map(|id| id.to_string()).collect()
}

#[test]
fn the_store_opens_where_it_claims_and_keeps_its_data() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = Store::open(dir.path(), |_, _| {}).unwrap();
        assert_eq!(store.file(), dir.path().join("history.db"));
        assert!(store.file().exists());
        store
            .upsert_messages("c1", &[msg("m1", 1000, "kept")], None)
            .unwrap();
    }
    let again = Store::open(dir.path(), |_, _| panic!("recovered a good file")).unwrap();
    assert_eq!(ids(&again.page("c1", None, 10).unwrap()), ["m1"]);
    assert_eq!(again.recovered_from(), None);
}

#[test]
fn messages_come_back_oldest_first_and_the_newest_page_is_the_newest() {
    let (_dir, store) = seeded();
    assert_eq!(
        ids(&store.page("c1", None, 10).unwrap()),
        ["m1", "m2", "m3"]
    );
    assert_eq!(ids(&store.newest("c1", 2).unwrap()), ["m2", "m3"]);
}

#[test]
fn paging_before_a_message_excludes_it_and_everything_newer() {
    let (_dir, store) = seeded();
    assert_eq!(
        ids(&store.page("c1", Some("m3"), 10).unwrap()),
        ["m1", "m2"]
    );
    assert_eq!(ids(&store.page("c1", Some("m2"), 10).unwrap()), ["m1"]);
    assert!(store.page("c1", Some("m1"), 10).unwrap().is_empty());
}

#[test]
fn messages_with_the_same_time_page_by_id() {
    let (_dir, store) = open();
    let rows: Vec<Value> = ["a", "b", "c", "d"]
        .iter()
        .map(|id| msg(id, 5000, id))
        .collect();
    store.upsert_messages("c", &rows, None).unwrap();
    assert_eq!(ids(&store.page("c", Some("c"), 10).unwrap()), ["a", "b"]);
}

#[test]
fn the_payload_survives_the_round_trip() {
    let (_dir, store) = open();
    let rich = json!({
        "id": "r1", "timestamp": "2026-10-05T12:00:00.000Z", "text": "hi", "senderID": "@a:x",
        "attachments": [{"id": "mxc://a", "fileName": "cat.gif", "unknown": 7}],
        "reactions": [{"reactionKey": "+1", "userIDs": ["@b:x"]}],
        "futureField": {"nested": [1, 2, 3]}
    });
    store
        .upsert_messages("c", std::slice::from_ref(&rich), None)
        .unwrap();
    let back = &store.page("c", None, 1).unwrap()[0];
    assert_eq!(back.extra["futureField"], rich["futureField"]);
    assert_eq!(back.attachments[0].extra["unknown"], 7);
    assert_eq!(back.reactions[0].key(), Some("+1"));
    assert_eq!(back.ts(), 1_791_201_600_000);
    assert_eq!(
        store.oldest_message("c").unwrap(),
        Some(("r1".into(), 1_791_201_600_000))
    );
}

#[test]
fn writing_the_same_id_twice_updates_rather_than_duplicating() {
    let (_dir, store) = seeded();
    store
        .upsert_messages("c1", &[msg("m1", 1000, "edited")], Some(1000))
        .unwrap();
    let all = store.page("c1", None, 10).unwrap();
    assert_eq!(all.len(), 3);
    assert_eq!(all[0].text.as_deref(), Some("edited"));
}

#[test]
fn an_empty_chat_pages_to_nothing() {
    let (_dir, store) = open();
    assert!(store.page("nope", None, 10).unwrap().is_empty());
    assert_eq!(
        store.page_with_more("nope", None, 10).unwrap(),
        Page::default()
    );
    assert_eq!(store.upsert_messages("c", &[], None).unwrap(), 0);
    assert_eq!(
        store
            .upsert_messages("", &[msg("m", 1, "x")], None)
            .unwrap(),
        0
    );
    assert_eq!(store.oldest_message("nope").unwrap(), None);
}

#[test]
fn the_same_message_id_in_two_chats_is_kept_in_both() {
    let (_dir, store) = open();
    store
        .upsert_messages("dupA", &[msg("same-id", 1000, "in A")], None)
        .unwrap();
    store
        .upsert_messages("dupB", &[msg("same-id", 1000, "in B")], None)
        .unwrap();
    assert_eq!(
        store.page("dupA", None, 5).unwrap()[0].text.as_deref(),
        Some("in A")
    );
    assert_eq!(
        store.page("dupB", None, 5).unwrap()[0].text.as_deref(),
        Some("in B")
    );
    // Tombstoning one chat leaves the other alone.
    store
        .reconcile("dupA", &HashSet::new(), true, Some(1000))
        .unwrap();
    assert!(store.page("dupA", None, 5).unwrap().is_empty());
    assert_eq!(store.page("dupB", None, 5).unwrap().len(), 1);
}

#[test]
fn a_message_with_no_timestamp_or_no_id_is_handled() {
    let (_dir, store) = open();
    let written = store
        .upsert_messages(
            "c",
            &[
                json!({"id": "nots", "text": "x"}),
                json!({"text": "no id"}),
                json!({"id": ""}),
            ],
            None,
        )
        .unwrap();
    assert_eq!(written, 1);
    assert_eq!(ids(&store.page("c", None, 10).unwrap()), ["nots"]);
}

#[test]
fn a_complete_run_tombstones_what_beeper_dropped() {
    let (_dir, store) = seeded();
    let report = store
        .reconcile("c1", &seen(&["m1", "m3"]), true, Some(1000))
        .unwrap();
    assert_eq!(
        report,
        Reconciled {
            tombstoned: 1,
            written: 2
        }
    );
    assert_eq!(ids(&store.page("c1", None, 10).unwrap()), ["m1", "m3"]);
    assert!(store.is_complete("c1").unwrap());
    assert_eq!(store.known_ids("c1").unwrap().len(), 2);
}

#[test]
fn an_interrupted_run_tombstones_nothing_and_leaves_the_chat_incomplete() {
    let (_dir, store) = seeded();
    let report = store
        .reconcile("c1", &seen(&["m1"]), false, Some(1000))
        .unwrap();
    assert_eq!(report.tombstoned, 0);
    assert_eq!(store.page("c1", None, 10).unwrap().len(), 3);
    assert!(!store.is_complete("c1").unwrap());
}

#[test]
fn a_tombstone_is_not_resurrected_by_a_later_write_or_reconcile() {
    let (_dir, store) = seeded();
    store
        .reconcile("c1", &seen(&["m1", "m3"]), true, Some(1000))
        .unwrap();
    store
        .upsert_messages("c1", &[msg("m2", 2000, "back again")], None)
        .unwrap();
    assert_eq!(ids(&store.page("c1", None, 10).unwrap()), ["m1", "m3"]);
    store
        .reconcile("c1", &seen(&["m1", "m2", "m3"]), true, Some(1000))
        .unwrap();
    assert_eq!(ids(&store.page("c1", None, 10).unwrap()), ["m1", "m3"]);
}

fn searchable() -> (tempfile::TempDir, Store) {
    let (dir, store) = open();
    store
        .upsert_messages(
            "c4",
            &[
                msg("s1", 1000, "the quick brown fox"),
                msg("s2", 2000, "lazy dog sleeps"),
            ],
            None,
        )
        .unwrap();
    store
        .upsert_messages("c5", &[msg("s3", 3000, "another fox entirely")], None)
        .unwrap();
    store.set_title("c4", Some("Foxes")).unwrap();
    (dir, store)
}

#[test]
fn search_finds_a_word_in_stored_history_newest_first() {
    let (_dir, store) = searchable();
    let hits = store.search("fox", 50, None).unwrap();
    assert_eq!(
        hits.iter().map(|h| h.id.as_str()).collect::<Vec<_>>(),
        ["s3", "s1"]
    );
    assert_eq!(hits[1].chat_title.as_deref(), Some("Foxes"));
    assert_eq!(hits[0].chat_title, None);
    assert_eq!(hits[1].sender_name.as_deref(), Some("Ann"));
    assert_eq!(store.search("fox", 1, None).unwrap().len(), 1);
}

#[test]
fn search_returns_more_than_twenty_hits() {
    let (_dir, store) = open();
    let rows: Vec<Value> = (0..60)
        .map(|i| msg(&format!("b{i}"), 1000 + i, "needle in every row"))
        .collect();
    store.upsert_messages("big", &rows, None).unwrap();
    assert_eq!(store.search("needle", 50, None).unwrap().len(), 50);
}

#[test]
fn search_skips_tombstoned_rows_and_follows_edits() {
    let (_dir, store) = searchable();
    store
        .upsert_messages("c4", &[msg("s2", 2000, "an edited giraffe")], None)
        .unwrap();
    assert_eq!(store.search("giraffe", 50, None).unwrap().len(), 1);
    assert!(store.search("lazy", 50, None).unwrap().is_empty());
    store.reconcile("c5", &HashSet::new(), true, None).unwrap();
    assert_eq!(store.search("fox", 50, None).unwrap().len(), 1);
}

#[test]
fn search_can_be_scoped_to_chats() {
    let (_dir, store) = searchable();
    assert_eq!(
        store
            .search("fox", 50, Some(&["c5".to_string()]))
            .unwrap()
            .len(),
        1
    );
    assert!(store.search("fox", 50, Some(&[])).unwrap().is_empty());
    assert!(
        store
            .search("fox", 50, Some(&[String::new()]))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn an_odd_query_is_searched_for_literally_and_an_empty_one_finds_nothing() {
    let (_dir, store) = searchable();
    store
        .upsert_messages("c4", &[msg("q", 4000, "she said \"hello there")], None)
        .unwrap();
    assert_eq!(store.search("\"hello", 50, None).unwrap().len(), 1);
    assert!(store.search("", 50, None).unwrap().is_empty());
    assert!(store.search("   ", 50, None).unwrap().is_empty());
    assert_eq!(fts_query(" a \"b\" "), Some("\"a \"\"b\"\"\"".to_string()));
}

fn fragments() -> (tempfile::TempDir, Store) {
    let (dir, store) = open();
    store
        .upsert_messages(
            "c-frag",
            &[
                msg("f1", 6000, "the battery is flat"),
                msg("f2", 6001, "batt low"),
                msg("f3", 6002, "nothing relevant"),
                msg("f4", 6003, "plain text"),
                msg("f5", 6004, "100% sure_thing"),
            ],
            None,
        )
        .unwrap();
    store
        .upsert_messages("c-other", &[msg("o1", 7000, "battery elsewhere")], None)
        .unwrap();
    (dir, store)
}

fn hit_ids(hits: &[SearchHit]) -> Vec<&str> {
    hits.iter().map(|h| h.id.as_str()).collect()
}

#[test]
fn a_chat_search_finds_a_fragment_of_a_word_oldest_first() {
    let (_dir, store) = fragments();
    assert_eq!(
        hit_ids(&store.search_in_chat("c-frag", "batt", 10).unwrap()),
        ["f1", "f2"]
    );
    assert_eq!(
        hit_ids(&store.search_in_chat("c-frag", "battery", 10).unwrap()),
        ["f1"]
    );
    assert_eq!(
        hit_ids(&store.search_in_chat("c-frag", "BATT", 10).unwrap()),
        ["f1", "f2"]
    );
}

#[test]
fn a_chat_search_matches_every_term_and_stays_in_its_chat() {
    let (_dir, store) = fragments();
    assert_eq!(
        hit_ids(&store.search_in_chat("c-frag", "flat batt", 10).unwrap()),
        ["f1"]
    );
    assert!(
        store
            .search_in_chat("c-frag", "flat missing", 10)
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .search_in_chat("c-frag", "elsewhere", 10)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_chat_search_does_not_treat_a_wildcard_as_a_wildcard() {
    let (_dir, store) = fragments();
    assert_eq!(
        hit_ids(&store.search_in_chat("c-frag", "%", 10).unwrap()),
        ["f5"]
    );
    assert_eq!(
        hit_ids(&store.search_in_chat("c-frag", "_", 10).unwrap()),
        ["f5"]
    );
    assert!(store.search_in_chat("c-frag", "\\", 10).unwrap().is_empty());
}

#[test]
fn a_chat_search_skips_tombstones_and_empty_queries() {
    let (_dir, store) = fragments();
    assert!(store.search_in_chat("c-frag", "", 10).unwrap().is_empty());
    assert!(
        store
            .search_in_chat("c-frag", "   ", 10)
            .unwrap()
            .is_empty()
    );
    assert!(store.search_in_chat("", "batt", 10).unwrap().is_empty());
    store
        .reconcile("c-frag", &HashSet::new(), true, None)
        .unwrap();
    assert!(
        store
            .search_in_chat("c-frag", "batt", 10)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_chat_search_keeps_the_newest_matches_when_there_are_too_many() {
    let (_dir, store) = fragments();
    assert_eq!(
        hit_ids(&store.search_in_chat("c-frag", "batt", 1).unwrap()),
        ["f2"]
    );
}

#[test]
fn a_chat_title_is_recorded_without_disturbing_the_rest_of_the_row() {
    let (_dir, store) = seeded();
    assert_eq!(store.chat_title("c1").unwrap(), None);
    store.set_complete("c1", Some(1000)).unwrap();
    store.set_last_synced("c1", Some(42)).unwrap();
    store.set_title("c1", Some("Sam")).unwrap();
    assert_eq!(store.chat_title("c1").unwrap().as_deref(), Some("Sam"));
    let status = store.chat_status("c1").unwrap();
    assert_eq!(
        status,
        ChatStatus {
            complete: true,
            oldest_synced_ts: Some(1000),
            last_synced_at: Some(42),
            count: 3
        }
    );
    store
        .set_title("empty-chat", Some("No messages yet"))
        .unwrap();
    assert_eq!(
        store.chat_title("empty-chat").unwrap().as_deref(),
        Some("No messages yet")
    );
    assert_eq!(store.chat_title("").unwrap(), None);
    assert_eq!(
        store.chat_status("never-seen").unwrap(),
        ChatStatus::default()
    );
}

#[test]
fn the_oldest_synced_time_only_moves_back() {
    let (_dir, store) = open();
    store
        .upsert_messages("c", &[msg("a", 5000, "a")], Some(5000))
        .unwrap();
    store
        .upsert_messages("c", &[msg("b", 9000, "b")], Some(9000))
        .unwrap();
    assert_eq!(store.chat_status("c").unwrap().oldest_synced_ts, Some(5000));
    store
        .upsert_messages("c", &[msg("z", 100, "z")], Some(100))
        .unwrap();
    assert_eq!(store.chat_status("c").unwrap().oldest_synced_ts, Some(100));
}

fn pageable() -> (tempfile::TempDir, Store) {
    let (dir, store) = open();
    let rows: Vec<Value> = (0..30)
        .map(|i| msg(&format!("pm{i:02}"), 1000 + i, "pageable"))
        .collect();
    store.upsert_messages("c-page", &rows, None).unwrap();
    (dir, store)
}

#[test]
fn a_page_says_whether_anything_older_sits_behind_it() {
    let (_dir, store) = pageable();
    let first = store.page_with_more("c-page", None, 10).unwrap();
    assert_eq!((first.messages.len(), first.has_more), (10, true));
    assert_eq!(first.messages[9].id, "pm29");
    let all = store.page_with_more("c-page", None, 100).unwrap();
    assert_eq!((all.messages.len(), all.has_more), (30, false));
    let exact = store.page_with_more("c-page", None, 30).unwrap();
    assert!(!exact.has_more);
}

#[test]
fn paging_backwards_walks_the_whole_stored_chat() {
    let (_dir, store) = pageable();
    let mut walked = Vec::new();
    let mut before: Option<String> = None;
    for _ in 0..20 {
        let page = store
            .page_with_more("c-page", before.as_deref(), 7)
            .unwrap();
        walked.extend(page.messages.iter().map(|m| m.id.clone()));
        if !page.has_more {
            break;
        }
        before = Some(page.messages[0].id.clone());
    }
    walked.sort();
    walked.dedup();
    assert_eq!(walked.len(), 30);
}

#[test]
fn a_finished_backfill_still_has_older_messages_to_offer() {
    let (_dir, store) = pageable();
    store.set_complete("c-page", Some(1000)).unwrap();
    assert!(store.is_complete("c-page").unwrap());
    assert!(store.page_with_more("c-page", None, 5).unwrap().has_more);
}

#[test]
fn the_messages_around_a_moment_are_read_with_both_edges_known() {
    let (_dir, store) = pageable();
    let around = store.around("c-page", 1015, 3, 2).unwrap();
    assert_eq!(
        ids(&around.messages),
        ["pm13", "pm14", "pm15", "pm16", "pm17"]
    );
    assert!(around.has_before && around.has_after);
    let start = store.around("c-page", 1001, 5, 100).unwrap();
    assert_eq!(start.messages.len(), 30);
    assert!(!start.has_before && !start.has_after);
    assert_eq!(store.around("", 1015, 3, 2).unwrap(), Around::default());
}

#[test]
fn titles_are_recorded_from_every_shape_of_response() {
    let (_dir, store) = open();
    let page = json!({"items": [{"id": "a", "title": "Ann"}, {"id": "b", "title": "  "}, {"title": "no id"}]});
    assert_eq!(remember_chat_titles(Some(&store), &page), 1);
    assert_eq!(
        remember_chat_titles(Some(&store), &json!({"id": "c", "title": " Cy "})),
        1
    );
    assert_eq!(
        remember_chat_titles(
            Some(&store),
            &json!([{"id": "d", "title": "Di"}, {"id": "a", "title": "Ann Renamed"}])
        ),
        2
    );
    assert_eq!(
        store.chat_title("a").unwrap().as_deref(),
        Some("Ann Renamed")
    );
    assert_eq!(store.chat_title("c").unwrap().as_deref(), Some("Cy"));
    assert_eq!(store.chat_title("b").unwrap(), None);
    assert_eq!(remember_chat_titles(Some(&store), &json!(null)), 0);
    assert_eq!(remember_chat_titles(Some(&store), &json!({"items": []})), 0);
    assert_eq!(remember_chat_titles(None, &page), 0);
}

#[test]
fn status_and_stats_count_only_live_messages() {
    let (_dir, store) = seeded();
    store.reconcile("c1", &seen(&["m1"]), true, None).unwrap();
    assert_eq!(store.chat_status("c1").unwrap().count, 1);
    let stats = store.stats().unwrap();
    assert_eq!((stats.messages, stats.chats), (1, 1));
    assert!(stats.bytes > 0);
}

#[test]
fn a_sweep_walks_the_whole_store_in_insertion_order() {
    let (_dir, store) = seeded();
    store
        .upsert_messages("c2", &[msg("x", 1, "other chat")], None)
        .unwrap();
    store.reconcile("c1", &seen(&["m1"]), true, None).unwrap();
    let mut seen_rows = Vec::new();
    let mut at = 0;
    loop {
        let batch = store.after_rowid(at, 2).unwrap();
        let Some(last) = batch.last() else { break };
        at = last.rowid;
        seen_rows.extend(
            batch
                .into_iter()
                .map(|row| (row.chat_id, row.message.id, row.message.text)),
        );
    }
    assert_eq!(seen_rows.len(), 4);
    assert_eq!(
        seen_rows[0],
        ("c1".into(), "m1".into(), Some("first".into()))
    );
    assert_eq!(seen_rows[3].0, "c2");
    assert!(store.after_rowid(at, 2).unwrap().is_empty());
}

#[test]
fn renaming_changes_the_column_and_the_payload_together() {
    let (_dir, store) = open();
    store
        .upsert_messages(
            "c",
            &[
                json!({"id": "1", "timestamp": 1, "senderID": "a", "senderName": "+1515", "text": "x"}),
                json!({"id": "2", "timestamp": 2, "senderID": "a", "senderName": "Ann", "text": "y"}),
                json!({"id": "3", "timestamp": 3, "senderID": "z", "senderName": "Zed", "text": "z"}),
            ],
            None,
        )
        .unwrap();
    store
        .upsert_messages(
            "other",
            &[json!({"id": "1", "timestamp": 1, "senderID": "a", "senderName": "+1515"})],
            None,
        )
        .unwrap();
    let names: HashMap<String, String> = [
        ("a".to_string(), "Ann".to_string()),
        ("nobody".to_string(), "X".to_string()),
    ]
    .into();
    assert_eq!(store.rename_senders("c", &names).unwrap(), 1);
    let page = store.page("c", None, 10).unwrap();
    assert_eq!(page[0].sender_name.as_deref(), Some("Ann"));
    assert_eq!(page[2].sender_name.as_deref(), Some("Zed"));
    assert_eq!(
        store.search_in_chat("c", "x", 10).unwrap()[0]
            .sender_name
            .as_deref(),
        Some("Ann")
    );
    assert_eq!(
        store.page("other", None, 10).unwrap()[0]
            .sender_name
            .as_deref(),
        Some("+1515")
    );
    assert_eq!(store.rename_senders("c", &names).unwrap(), 0);
    assert_eq!(store.rename_senders("c", &HashMap::new()).unwrap(), 0);
    assert_eq!(store.rename_senders("", &names).unwrap(), 0);
}

#[test]
fn a_file_that_is_not_a_database_is_set_aside_and_a_fresh_store_opens() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("history.db");
    std::fs::write(&file, vec![0x5a; 8192]).unwrap();
    let calls = RefCell::new(Vec::new());
    let store = Store::open(dir.path(), |aside, reason| {
        calls
            .borrow_mut()
            .push((aside.to_path_buf(), reason.to_owned()))
    })
    .unwrap();
    let calls = calls.into_inner();
    assert_eq!(calls.len(), 1);
    let (aside, reason) = &calls[0];
    assert!(
        aside
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("history.db.corrupt-")
    );
    assert_eq!(std::fs::read(aside).unwrap(), vec![0x5a; 8192]);
    assert!(!reason.is_empty());
    assert_eq!(store.recovered_from(), Some(aside.as_path()));
    store
        .upsert_messages("c", &[msg("m", 1, "works")], None)
        .unwrap();
    assert_eq!(store.page("c", None, 1).unwrap().len(), 1);
}

#[test]
fn a_database_from_a_newer_schema_is_refused_and_left_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("history.db");
    {
        let db = Connection::open(&file).unwrap();
        db.execute_batch("CREATE TABLE future (x); PRAGMA user_version = 2;")
            .unwrap();
    }
    let before = std::fs::read(&file).unwrap();
    let err = Store::open(dir.path(), |_, _| {
        panic!("a newer database was treated as corrupt")
    })
    .unwrap_err();
    assert!(err.to_string().contains("newer version"), "{err}");
    assert_eq!(std::fs::read(&file).unwrap(), before);
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["history.db"]);
}

#[test]
fn a_database_another_process_holds_locked_is_an_error_not_a_recovery() {
    let dir = tempfile::tempdir().unwrap();
    drop(Store::open(dir.path(), |_, _| {}).unwrap());
    let holder = Connection::open(dir.path().join("history.db")).unwrap();
    holder
        .execute_batch("PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE;")
        .unwrap();
    let result = Store::open(dir.path(), |_, _| panic!("a locked database was set aside"));
    assert!(matches!(result, Err(Error::Sqlite(_))), "{result:?}");
    assert!(dir.path().join("history.db").exists());
}

#[test]
fn a_database_written_by_the_electron_app_reads_and_searches() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/history-js.db");
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(fixture, dir.path().join("history.db")).unwrap();
    let store = Store::open(dir.path(), |_, _| {
        panic!("the fixture was treated as corrupt")
    })
    .unwrap();

    let page = store.page("js-chat", None, 10).unwrap();
    assert_eq!(
        ids(&page),
        ["j1", "j2"],
        "j3 was tombstoned by the Electron app"
    );
    assert_eq!(page[0].ts(), 1_700_000_000_000);
    assert_eq!(page[1].attachments[0].file_name.as_deref(), Some("cat.gif"));
    assert_eq!(page[1].attachments[0].extra["unknownField"], 7);
    assert_eq!(page[1].extra["futureField"]["nested"], true);
    assert_eq!(
        store.chat_status("js-chat").unwrap(),
        ChatStatus {
            complete: true,
            oldest_synced_ts: Some(1_700_000_000_000),
            last_synced_at: Some(1_700_000_009_000),
            count: 2
        }
    );
    assert_eq!(
        store.chat_title("js-chat").unwrap().as_deref(),
        Some("Written by the Electron app")
    );
    let hits = store.search("battery", 10, None).unwrap();
    assert_eq!(hit_ids(&hits), ["j1"]);
    assert_eq!(
        hit_ids(&store.search_in_chat("js-chat", "batt", 10).unwrap()),
        ["j1"]
    );

    // And a write from here lands in the same index.
    store
        .upsert_messages(
            "js-chat",
            &[msg("r1", 1_700_000_005_000, "written by the rust app")],
            None,
        )
        .unwrap();
    assert_eq!(store.search("rust", 10, None).unwrap().len(), 1);
}

#[test]
fn the_first_message_at_or_after_a_moment_is_found() {
    let (_dir, store) = open();
    let rows: Vec<Value> = (0..10)
        .map(|n| msg(&format!("m{n:02}"), 1000 + n * 10, "x"))
        .collect();
    store.upsert_messages("c", &rows, None).unwrap();
    // On the moment, between two, and before the first.
    assert_eq!(
        store.first_at_or_after("c", 1030).unwrap(),
        Some("m03".to_owned())
    );
    assert_eq!(
        store.first_at_or_after("c", 1031).unwrap(),
        Some("m04".to_owned())
    );
    assert_eq!(
        store.first_at_or_after("c", 0).unwrap(),
        Some("m00".to_owned())
    );
    // After the last, and in another chat: nothing.
    assert_eq!(store.first_at_or_after("c", 1091).unwrap(), None);
    assert_eq!(store.first_at_or_after("other", 0).unwrap(), None);
}

#[test]
fn the_messages_with_files_are_found_newest_first_in_one_chat_or_all() {
    let (_dir, store) = open();
    let with_file = |id: &str, ts: i64| {
        let mut m = msg(id, ts, "");
        m["attachments"] = json!([{"id": format!("f-{id}"), "type": "img", "fileName": "p.jpg"}]);
        m
    };
    store
        .upsert_messages(
            "a",
            &[
                with_file("a1", 100),
                msg("a2", 200, "words only"),
                with_file("a3", 300),
            ],
            None,
        )
        .unwrap();
    store
        .upsert_messages("b", &[with_file("b1", 250), with_file("b2", 50)], None)
        .unwrap();
    let ids =
        |chat: Option<&str>, before: Option<(i64, &str, &str)>, limit: usize| -> Vec<String> {
            let before = before.map(|(ts, id, chat_id)| FilesBefore {
                ts,
                id: id.into(),
                chat_id: chat_id.into(),
            });
            store
                .with_files(chat, before.as_ref(), limit)
                .unwrap()
                .into_iter()
                .map(|(chat, message)| format!("{chat}/{}", message.id))
                .collect()
        };
    assert_eq!(ids(None, None, 10), ["a/a3", "b/b1", "a/a1", "b/b2"]);
    assert_eq!(ids(Some("a"), None, 10), ["a/a3", "a/a1"]);
    assert_eq!(ids(None, None, 2), ["a/a3", "b/b1"]);
    // The next page: those older than the last one seen.
    assert_eq!(ids(None, Some((250, "b1", "b")), 10), ["a/a1", "b/b2"]);
    assert!(ids(Some("nobody"), None, 10).is_empty());
}

#[test]
fn the_pages_of_messages_with_files_lose_none_that_share_a_time() {
    let (_dir, store) = open();
    let with_file = |id: &str, ts: i64| {
        let mut m = msg(id, ts, "");
        m["attachments"] = json!([{"id": format!("f-{id}"), "type": "img", "fileName": "p.jpg"}]);
        m
    };
    // An album: five messages at one moment, in two chats, and the same
    // id in both.
    store
        .upsert_messages(
            "a",
            &[
                with_file("m1", 100),
                with_file("m2", 100),
                with_file("m3", 100),
            ],
            None,
        )
        .unwrap();
    store
        .upsert_messages("b", &[with_file("m2", 100), with_file("m0", 100)], None)
        .unwrap();
    let mut seen = Vec::new();
    let mut before: Option<FilesBefore> = None;
    loop {
        let page = store.with_files(None, before.as_ref(), 2).unwrap();
        let Some((chat_id, last)) = page.last() else {
            break;
        };
        before = Some(FilesBefore {
            ts: last.ts(),
            id: last.id.clone(),
            chat_id: chat_id.clone(),
        });
        seen.extend(page.iter().map(|(chat, m)| format!("{chat}/{}", m.id)));
        assert!(seen.len() <= 5, "a message came twice: {seen:?}");
    }
    assert_eq!(seen, ["a/m3", "b/m2", "a/m2", "a/m1", "b/m0"]);
}

#[test]
fn the_short_texts_we_send_most_often_are_found() {
    let (_dir, store) = open();
    let mine = |id: &str, ts: i64, text: &str| {
        let mut m = msg(id, ts, text);
        m["isSender"] = json!(true);
        m
    };
    let mut rows = Vec::new();
    for n in 0..5 {
        rows.push(mine(&format!("a{n}"), 100 + n, "on my way"));
    }
    for n in 0..3 {
        rows.push(mine(&format!("b{n}"), 200 + n, " ok "));
    }
    // Twice is not often. Theirs do not count, nor long or many-lined ones.
    rows.push(mine("c0", 300, "see you"));
    rows.push(mine("c1", 301, "see you"));
    for n in 0..4 {
        rows.push(msg(&format!("d{n}"), 400 + n, "thanks"));
        rows.push(mine(&format!("e{n}"), 500 + n, "two\nlines"));
        rows.push(mine(&format!("f{n}"), 600 + n, &"long ".repeat(30)));
        rows.push(mine(&format!("g{n}"), 700 + n, "k"));
    }
    store.upsert_messages("c", &rows[..10], None).unwrap();
    store.upsert_messages("other", &rows[10..], None).unwrap();
    assert_eq!(
        store.frequent_own_texts(10, 3).unwrap(),
        [("on my way".to_owned(), 5), ("ok".to_owned(), 3)]
    );
    assert_eq!(store.frequent_own_texts(1, 3).unwrap().len(), 1);
    assert_eq!(store.frequent_own_texts(10, 2).unwrap().len(), 3);
}

#[test]
fn a_chat_knows_how_many_messages_it_holds_and_from_when_to_when() {
    let (_dir, store) = open();
    assert_eq!(store.span("c").unwrap(), (0, 0, 0));
    let rows: Vec<Value> = (0..7)
        .map(|n| msg(&format!("m{n}"), 1000 + n * 10, "x"))
        .collect();
    store.upsert_messages("c", &rows, None).unwrap();
    store
        .upsert_messages("other", &[msg("o1", 5, "y")], None)
        .unwrap();
    assert_eq!(store.span("c").unwrap(), (7, 1000, 1060));
    assert_eq!(store.span("other").unwrap(), (1, 5, 5));
}

#[test]
fn every_stored_message_of_a_chat_can_be_read_oldest_first() {
    let (_dir, store) = open();
    let rows: Vec<Value> = (0..120)
        .rev()
        .map(|n| msg(&format!("m{n:03}"), 1000 + n, "x"))
        .collect();
    store.upsert_messages("c", &rows, None).unwrap();
    store
        .upsert_messages("other", &[msg("o1", 5, "y")], None)
        .unwrap();
    let all = store.all("c").unwrap();
    assert_eq!(all.len(), 120);
    assert_eq!(all[0].id, "m000");
    assert_eq!(all[119].id, "m119");
    assert!(all.windows(2).all(|pair| pair[0].ts() <= pair[1].ts()));
    assert!(store.all("nobody").unwrap().is_empty());
}

#[test]
fn a_stored_message_knows_how_many_are_newer() {
    let (_dir, store) = open();
    let rows: Vec<Value> = (0..30)
        .map(|n| msg(&format!("m{n:02}"), 1000 + n, "x"))
        .collect();
    store.upsert_messages("c", &rows, None).unwrap();
    assert_eq!(store.newer_than("c", "m29").unwrap(), Some(0));
    assert_eq!(store.newer_than("c", "m00").unwrap(), Some(29));
    assert_eq!(store.newer_than("c", "m10").unwrap(), Some(19));
    // Not stored, or of another chat: nothing.
    assert_eq!(store.newer_than("c", "nope").unwrap(), None);
    assert_eq!(store.newer_than("other", "m10").unwrap(), None);
}
