use super::*;
use crate::Error;
use crate::testing::FakeBeeper;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::mpsc::UnboundedReceiver;

fn msg(i: usize) -> Value {
    json!({"id": format!("m{i:04}"), "timestamp": 1_000_000 + i as i64, "text": format!("message {i}")})
}

struct Fixture {
    _dir: tempfile::TempDir,
    fake: FakeBeeper,
    store: Arc<Store>,
    sync: HistorySync<Client>,
    updates: UnboundedReceiver<Job>,
}

async fn fixture(messages: usize, options: SyncOptions) -> Fixture {
    let fake = FakeBeeper::start().await;
    fake.seed_messages("c1", (0..messages).map(msg).collect());
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(dir.path(), |_, _| {}).unwrap());
    let (base, token) = (fake.base_url(), fake.token());
    let client = Arc::new(Client::new(
        move || base.clone(),
        move || Some(token.clone()),
    ));
    let (sync, updates) = HistorySync::new(Handle::current(), store.clone(), client, options);
    Fixture {
        _dir: dir,
        fake,
        store,
        sync,
        updates,
    }
}

impl Fixture {
    fn page_calls(&self) -> Vec<crate::testing::RecordedRequest> {
        self.fake.requests_to("/v1/chats/c1/messages")
    }

    fn job(&self, chat_id: &str) -> Job {
        self.sync
            .status()
            .unwrap()
            .jobs
            .into_iter()
            .find(|j| j.chat_id == chat_id)
            .unwrap()
    }

    fn drain_updates(&mut self) -> Vec<Job> {
        let mut seen = Vec::new();
        while let Ok(job) = self.updates.try_recv() {
            seen.push(job);
        }
        seen
    }
}

#[tokio::test]
async fn a_walk_stores_every_message_twenty_at_a_time_and_marks_the_chat_complete() {
    let mut f = fixture(240, SyncOptions::default()).await;
    assert!(f.sync.request("c1"));
    f.sync.drain().await;

    assert_eq!(f.store.chat_status("c1").unwrap().count, 240);
    assert!(f.store.is_complete("c1").unwrap());
    assert_eq!(
        f.store.oldest_message("c1").unwrap(),
        Some(("m0000".into(), 1_000_000))
    );
    let job = f.job("c1");
    assert_eq!(
        (job.state, job.pages, job.fetched),
        (JobState::Done, 12, 240)
    );
    assert!(job.walked && job.complete && !job.stalled);

    let calls = f.page_calls();
    assert_eq!(calls.len(), 12);
    assert_eq!(calls[0].query_value("limit"), Some("20"));
    assert_eq!(calls[0].query_value("cursor"), None);
    assert_eq!(calls[1].query_value("cursor"), Some("m0220"));
    assert_eq!(calls[1].query_value("direction"), Some("before"));

    let states: Vec<JobState> = f.drain_updates().iter().map(|j| j.state).collect();
    assert_eq!(states[..2], [JobState::Queued, JobState::Started]);
    assert_eq!(states.last(), Some(&JobState::Done));
}

#[tokio::test]
async fn a_complete_chat_is_only_topped_up() {
    let f = fixture(240, SyncOptions::default()).await;
    f.sync.request("c1");
    f.sync.drain().await;
    f.fake.clear_requests();
    f.fake.seed_messages("c1", vec![msg(240)]);

    assert!(f.sync.request("c1"));
    f.sync.drain().await;
    let calls = f.page_calls();
    assert_eq!(calls.len(), 1, "a complete chat was walked again");
    assert_eq!(calls[0].query_value("cursor"), None);
    assert_eq!(f.store.chat_status("c1").unwrap().count, 241);
    let job = f.job("c1");
    assert_eq!(
        (job.state, job.fetched, job.walked),
        (JobState::Done, 20, false)
    );
}

#[tokio::test]
async fn a_refresh_tops_up_and_re_verifies_from_the_oldest_message_in_one_request() {
    let f = fixture(50, SyncOptions::default()).await;
    f.sync.request("c1");
    f.sync.drain().await;
    f.fake.clear_requests();
    f.fake.seed_messages("c1", vec![msg(50)]);

    assert!(f.sync.refresh("c1"));
    f.sync.drain().await;
    let calls = f.page_calls();
    assert_eq!(calls.len(), 2, "a top-up and one request to re-verify");
    assert_eq!(calls[0].query_value("cursor"), None);
    assert_eq!(calls[1].query_value("cursor"), Some("m0000"));
    let job = f.job("c1");
    assert_eq!(
        (job.state, job.kind, job.complete),
        (JobState::Done, JobKind::Refresh, true)
    );
    assert_eq!(f.store.chat_status("c1").unwrap().count, 51);
}

#[tokio::test]
async fn a_walk_never_mistakes_messages_it_already_holds_for_deletions() {
    // Beeper stops serving a message. Everything stored was seen by an
    // earlier run, so no later run may conclude that it is gone.
    let f = fixture(50, SyncOptions::default()).await;
    f.sync.request("c1");
    f.sync.drain().await;
    f.fake.drop_message("c1", "m0007");
    f.sync.refresh("c1");
    f.sync.drain().await;
    assert_eq!(f.job("c1").tombstoned, 0);
    assert!(
        f.store
            .known_ids("c1")
            .unwrap()
            .contains(&"m0007".to_string())
    );
}

#[tokio::test]
async fn an_interrupted_walk_fails_the_job_and_keeps_what_it_had() {
    let page = |_: &str, _: &Paging, call: usize| {
        if call == 2 {
            return Err(Error::Http {
                status: 502,
                message: "Beeper error 502: bridge offline".into(),
                body: None,
            });
        }
        let items: Vec<Value> = (0..20).map(|i| msg(1000 - call * 20 - i)).collect();
        Ok(
            json!({"items": items, "hasMore": true, "oldestCursor": format!("m{:04}", 1000 - call * 20 - 19)}),
        )
    };
    let (_dir, store, _io, sync) = scripted(page, Duration::ZERO);
    sync.request("c1");
    sync.drain().await;
    let job = sync.status().unwrap().jobs.remove(0);
    assert_eq!(job.state, JobState::Failed);
    assert_eq!(
        job.error.as_deref(),
        Some("Beeper error 502: bridge offline")
    );
    assert_eq!(store.chat_status("c1").unwrap().count, 40);
    assert!(!store.is_complete("c1").unwrap());
}

#[tokio::test]
async fn a_walk_that_reaches_its_page_budget_is_not_complete_and_the_next_one_continues() {
    let f = fixture(
        100,
        SyncOptions {
            max_pages: 2,
            concurrency: 3,
        },
    )
    .await;
    f.sync.request("c1");
    f.sync.drain().await;
    assert_eq!(f.store.chat_status("c1").unwrap().count, 40);
    assert!(!f.store.is_complete("c1").unwrap());
    let job = f.job("c1");
    assert_eq!((job.pages, job.complete, job.stalled), (2, false, false));

    f.fake.clear_requests();
    f.sync.request("c1");
    f.sync.drain().await;
    assert_eq!(f.store.chat_status("c1").unwrap().count, 80);
    let calls = f.page_calls();
    assert_eq!(
        calls[0].query_value("cursor"),
        Some("m0060"),
        "the walk did not continue from the oldest stored"
    );
    assert_eq!(calls[0].query_value("direction"), Some("before"));
}

#[tokio::test]
async fn progress_is_announced_less_often_than_once_a_page() {
    let mut f = fixture(1200, SyncOptions::default()).await;
    f.sync.request("c1");
    f.sync.drain().await;
    let updates = f.drain_updates();
    let backfilling = updates
        .iter()
        .filter(|j| j.state == JobState::Backfilling)
        .count();
    assert_eq!(f.job("c1").pages, 60);
    assert!(
        backfilling < 60,
        "{backfilling} progress events for 60 pages"
    );
    let done = updates.last().unwrap();
    assert_eq!(
        (done.state, done.pages, done.fetched),
        (JobState::Done, 60, 1200)
    );
}

/// A Beeper scripted by a closure, for behaviour the fake server does not
/// have: going round in circles, being slow.
struct Scripted<F> {
    page: F,
    calls: AtomicUsize,
    in_flight: AtomicUsize,
    peak: AtomicUsize,
    delay: Duration,
}

impl<F: Fn(&str, &Paging, usize) -> Result<Value> + Send + Sync + 'static> SyncIo for Scripted<F> {
    async fn fetch_page(&self, chat_id: &str, paging: Paging) -> Result<Value> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        let now = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(now, Ordering::SeqCst);
        tokio::time::sleep(self.delay).await;
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
        (self.page)(chat_id, &paging, call)
    }
}

type ScriptedFixture<F> = (
    tempfile::TempDir,
    Arc<Store>,
    Arc<Scripted<F>>,
    HistorySync<Scripted<F>>,
);

fn scripted<F>(page: F, delay: Duration) -> ScriptedFixture<F>
where
    F: Fn(&str, &Paging, usize) -> Result<Value> + Send + Sync + 'static,
{
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(dir.path(), |_, _| {}).unwrap());
    let io = Arc::new(Scripted {
        page,
        calls: AtomicUsize::new(0),
        in_flight: AtomicUsize::new(0),
        peak: AtomicUsize::new(0),
        delay,
    });
    let (sync, _updates) = HistorySync::new(
        Handle::current(),
        store.clone(),
        io.clone(),
        SyncOptions::default(),
    );
    (dir, store, io, sync)
}

#[tokio::test]
async fn a_beeper_that_hands_back_the_same_page_forever_is_stopped() {
    let same_page = |_: &str, _: &Paging, _: usize| {
        Ok(json!({"items": [msg(1), msg(2)], "hasMore": true, "oldestCursor": "m0001"}))
    };
    let (_dir, store, io, sync) = scripted(same_page, Duration::ZERO);
    sync.request("loop");
    sync.drain().await;
    assert_eq!(
        io.calls.load(Ordering::SeqCst),
        2,
        "one page of news, one page of nothing new"
    );
    assert!(!store.is_complete("loop").unwrap());
    let job = sync.status().unwrap().jobs.remove(0);
    assert_eq!(
        (job.state, job.stalled, job.complete),
        (JobState::Done, true, false)
    );
    assert_eq!(store.chat_status("loop").unwrap().count, 2);
}

#[tokio::test]
async fn a_cursor_that_does_not_move_is_a_stall() {
    let stuck = |_: &str, paging: &Paging, call: usize| {
        assert!(call < 5, "the walk kept going on a cursor that never moved");
        let _ = paging;
        Ok(json!({"items": [msg(call)], "hasMore": true}))
    };
    let (_dir, store, io, sync) = scripted(stuck, Duration::ZERO);
    sync.request("stuck");
    sync.drain().await;
    assert_eq!(io.calls.load(Ordering::SeqCst), 1);
    assert!(!store.is_complete("stuck").unwrap());
}

#[tokio::test]
async fn a_failure_is_recorded_and_the_other_chats_still_run() {
    let page = |chat_id: &str, _: &Paging, _: usize| {
        if chat_id == "bad" {
            Err(Error::Timeout)
        } else {
            Ok(json!({"items": [msg(1)], "hasMore": false}))
        }
    };
    let (_dir, store, _io, sync) = scripted(page, Duration::ZERO);
    sync.request("bad");
    sync.request("good");
    sync.drain().await;
    let status = sync.status().unwrap();
    let job = |id: &str| {
        status
            .jobs
            .iter()
            .find(|j| j.chat_id == id)
            .unwrap()
            .clone()
    };
    assert_eq!(job("bad").state, JobState::Failed);
    assert_eq!(
        job("bad").error.as_deref(),
        Some("Beeper did not respond in time.")
    );
    assert_eq!(job("good").state, JobState::Done);
    assert!(store.is_complete("good").unwrap());
    assert!(!store.is_complete("bad").unwrap());
    assert_eq!(status.running, 0);
    assert!(status.queued.is_empty());
    assert_eq!(status.stats.messages, 1);
}

#[tokio::test]
async fn at_most_three_chats_are_walked_at_once_and_the_rest_wait_their_turn() {
    let page = |_: &str, _: &Paging, _: usize| Ok(json!({"items": [msg(1)], "hasMore": false}));
    let (_dir, store, io, sync) = scripted(page, Duration::from_millis(40));
    // Chats with something stored: the newest messages of one with
    // nothing stored are fetched at once, outside this limit.
    for i in 0..7 {
        store
            .upsert_messages(&format!("c{i}"), &[msg(2)], None)
            .unwrap();
        assert!(sync.request(&format!("c{i}")));
    }
    let status = sync.status().unwrap();
    assert_eq!(status.running, 3);
    assert_eq!(status.queued, ["c3", "c4", "c5", "c6"]);
    assert!(!sync.request("c0"), "a running chat was queued again");
    assert!(!sync.request("c5"), "a queued chat was queued again");
    assert!(!sync.request(""));

    // A refresh jumps the queue.
    assert!(sync.refresh("urgent"));
    assert_eq!(sync.status().unwrap().queued[0], "urgent");
    assert!(!sync.refresh("urgent"));

    sync.drain().await;
    assert_eq!(io.peak.load(Ordering::SeqCst), 3);
    assert_eq!(
        io.calls.load(Ordering::SeqCst),
        7 + 2,
        "seven catch-ups and one refresh of two calls"
    );
    assert!(
        sync.status()
            .unwrap()
            .jobs
            .iter()
            .all(|j| j.state == JobState::Done)
    );
}

#[tokio::test]
async fn a_refresh_of_a_chat_that_is_running_runs_once_more_afterwards() {
    let page = |_: &str, _: &Paging, _: usize| Ok(json!({"items": [msg(1)], "hasMore": false}));
    let (_dir, _store, io, sync) = scripted(page, Duration::from_millis(40));
    sync.request("c1");
    assert!(sync.refresh("c1"));
    assert!(sync.refresh("c1"));
    sync.drain().await;
    // One catch-up call, then one refresh: a top-up and a walk.
    assert_eq!(io.calls.load(Ordering::SeqCst), 3);
    let job = sync.status().unwrap().jobs.remove(0);
    assert_eq!((job.kind, job.state), (JobKind::Refresh, JobState::Done));
}

#[tokio::test]
async fn stop_empties_the_queue_refuses_new_work_and_leaves_the_store_usable() {
    let page = |_: &str, paging: &Paging, call: usize| {
        let _ = paging;
        Ok(
            json!({"items": [msg(1000 - call)], "hasMore": true, "oldestCursor": format!("m{:04}", 1000 - call)}),
        )
    };
    let (_dir, store, io, sync) = scripted(page, Duration::from_millis(10));
    for i in 0..5 {
        sync.request(&format!("c{i}"));
    }
    tokio::time::sleep(Duration::from_millis(35)).await;
    sync.stop();
    assert!(sync.status().unwrap().queued.is_empty());
    assert!(!sync.request("later"));
    assert!(!sync.refresh("later"));
    sync.drain().await;

    tokio::time::sleep(Duration::from_millis(60)).await;
    let calls = io.calls.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(
        io.calls.load(Ordering::SeqCst),
        calls,
        "a walk kept going after stop"
    );
    for i in 0..3 {
        assert!(!store.is_complete(&format!("c{i}")).unwrap());
    }
    assert!(store.stats().unwrap().messages > 0);
    assert!(store.page("c0", None, 5).is_ok());
}

#[test]
fn the_oldest_of_a_page_reads_every_timestamp_shape() {
    assert_eq!(
        oldest_of(&[
            json!({"timestamp": 5}),
            json!({"timestamp": "1970-01-01T00:00:00.002Z"})
        ]),
        Some(2)
    );
    assert_eq!(oldest_of(&[json!({"timestamp": 5}), json!({})]), Some(0));
    assert_eq!(oldest_of(&[]), None);
    assert_eq!(PAGE_LIMIT, 20);
}

#[tokio::test]
async fn a_walk_that_panics_fails_its_job_and_frees_its_slot() {
    let page = |chat_id: &str, _: &Paging, _: usize| {
        assert!(!chat_id.starts_with("bad"), "a page that cannot be handled");
        Ok(json!({"items": [msg(1)], "hasMore": false}))
    };
    let (_dir, store, _io, sync) = scripted(page, Duration::ZERO);
    for chat in ["bad1", "bad2", "bad3", "good1", "good2"] {
        sync.request(chat);
    }
    tokio::time::timeout(Duration::from_secs(5), sync.drain())
        .await
        .expect("the queue never emptied");
    let status = sync.status().unwrap();
    assert_eq!(
        status.running, 0,
        "a panicked walk kept its slot: {:?}",
        status.running_chats
    );
    let state = |id: &str| status.jobs.iter().find(|j| j.chat_id == id).unwrap().state;
    assert_eq!(state("bad1"), JobState::Failed);
    assert_eq!(state("good2"), JobState::Done);
    assert!(store.is_complete("good1").unwrap());
    // The chat can be asked for again.
    assert!(sync.request("bad1"));
}

#[tokio::test]
async fn the_newest_messages_of_a_chat_with_nothing_stored_come_first_and_are_announced() {
    let mut f = fixture(240, SyncOptions::default()).await;
    assert!(f.sync.request("c1"));
    f.sync.drain().await;
    let updates = f.drain_updates();
    let first = updates
        .iter()
        .position(|job| job.recent)
        .expect("the newest messages were not announced");
    let done = updates
        .iter()
        .position(|job| job.state == JobState::Done)
        .unwrap();
    assert!(first < done);
    // Three pages of twenty: the fifty most recent and a few more.
    assert_eq!(
        (
            updates[first].state,
            updates[first].pages,
            updates[first].fetched
        ),
        (JobState::Backfilling, RECENT_PAGES, 60)
    );
    // The rest follows in the same job, and the count goes on from there.
    let job = f.job("c1");
    assert_eq!(
        (job.state, job.pages, job.fetched),
        (JobState::Done, 12, 240)
    );
    assert!(f.store.is_complete("c1").unwrap());
    assert_eq!(f.page_calls().len(), 12);
}

#[tokio::test]
async fn the_newest_messages_do_not_wait_for_a_walk_to_end() {
    let mut f = fixture(
        600,
        SyncOptions {
            max_pages: MAX_PAGES_PER_RUN,
            concurrency: 1,
        },
    )
    .await;
    f.fake.seed_messages("c2", (0..100).map(msg).collect());
    assert!(f.sync.request("c1"));
    assert!(f.sync.request("c2"));
    // Both are being fetched, though one walk runs at a time.
    let status = f.sync.status().unwrap();
    assert!(status.running_chats.contains(&"c1".to_owned()));
    assert!(status.running_chats.contains(&"c2".to_owned()));
    assert!(!f.sync.request("c2"), "it was queued twice");
    f.sync.drain().await;
    let updates = f.drain_updates();
    let at = |chat: &str, wanted: &dyn Fn(&Job) -> bool| {
        updates
            .iter()
            .position(|job| job.chat_id == chat && wanted(job))
            .unwrap()
    };
    assert!(
        at("c2", &|job| job.recent) < at("c1", &|job| job.state == JobState::Done),
        "the second chat's newest messages waited for the first chat's walk"
    );
    assert_eq!(f.store.chat_status("c1").unwrap().count, 600);
    assert_eq!(f.store.chat_status("c2").unwrap().count, 100);
    assert!(f.store.is_complete("c2").unwrap());
}

#[tokio::test]
async fn a_chat_with_messages_stored_is_walked_as_before() {
    let mut f = fixture(100, SyncOptions::default()).await;
    f.store.upsert_messages("c1", &[msg(99)], None).unwrap();
    assert!(f.sync.request("c1"));
    f.sync.drain().await;
    assert!(f.drain_updates().iter().all(|job| !job.recent));
    assert_eq!(f.store.chat_status("c1").unwrap().count, 100);
}

#[tokio::test]
async fn a_failure_while_fetching_the_newest_messages_fails_the_job() {
    let page = |_: &str, _: &Paging, _: usize| Err(Error::other("no"));
    let (_dir, _store, _io, sync) = scripted(page, Duration::ZERO);
    assert!(sync.request("c1"));
    sync.drain().await;
    let status = sync.status().unwrap();
    assert_eq!(status.jobs[0].state, JobState::Failed);
    assert!(status.running_chats.is_empty() && status.queued.is_empty());
    // It can be asked for again.
    assert!(sync.request("c1"));
    sync.drain().await;
}
