//! Filling the local history from Beeper, in the background.
//!
//! Beeper hands out 20 messages a page, so walking a long chat back to its
//! first message is hundreds of round trips. That walk runs here, off the
//! interface's thread, a few chats at a time. A click queues the work and
//! returns at once.
//!
//! A chat that has never been walked to its beginning is backfilled: from
//! the oldest message stored, backwards, until Beeper has nothing older. A
//! chat that has been is only topped up with its newest page. A refresh does
//! both: the newest page, then a walk from the oldest stored message, which
//! costs one request when the chat really is finished and is the only thing
//! that recovers a chat wrongly believed complete.
//!
//! A chat with nothing stored is fetched in two parts. Its newest
//! messages come at once, outside the limit on walks, and the job says
//! when they are stored: a person who opened the chat reads and writes in
//! it from then on. The rest is queued as the same job.
//!
//! A walk never concludes that a message already stored is gone. It starts
//! from the set of stored ids, so that a resumed run cannot mistake its
//! predecessor's messages for deletions.
//!
//! A walk stops, without calling the chat complete, when it reaches its page
//! budget or when Beeper stops making progress: a page with nothing new in
//! it, or the same cursor twice.

use super::store::{Stats, Store};
use crate::Result;
use crate::client::{Client, Paging};
use crate::model::to_millis;
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::runtime::Handle;
use tokio::sync::{Notify, mpsc};

/// The page size asked for. Beeper clamps to this whatever is asked.
pub const PAGE_LIMIT: u32 = 20;
/// The most pages one run walks before it yields the slot.
pub const MAX_PAGES_PER_RUN: u32 = 500;
/// Progress is announced at most this often per chat.
pub const PROGRESS_MIN_INTERVAL: Duration = Duration::from_millis(250);
/// How many chats are walked at once.
pub const MAX_CONCURRENT: usize = 3;
/// How many pages are fetched at once for a chat with nothing stored,
/// before the rest of it takes its turn: the fifty most recent messages,
/// rounded up to whole pages.
pub const RECENT_PAGES: u32 = 50_u32.div_ceil(PAGE_LIMIT);

/// What the sync needs from Beeper.
pub trait SyncIo: Send + Sync + 'static {
    /// One page of a chat's messages, as Beeper sent it.
    fn fetch_page(
        &self,
        chat_id: &str,
        paging: Paging,
    ) -> impl Future<Output = Result<Value>> + Send;

    /// Copies the attachments of these messages into the media store. The
    /// items may be changed to point at the copies.
    fn adopt_media(&self, _items: &mut [Value]) -> impl Future<Output = ()> + Send {
        async {}
    }
}

impl SyncIo for Client {
    async fn fetch_page(&self, chat_id: &str, paging: Paging) -> Result<Value> {
        self.list_messages(chat_id, &paging).await
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JobKind {
    /// Catch up: backfill if the chat was never completed, else top up.
    Sync,
    /// Top up and walk the whole chat again.
    Refresh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JobState {
    Queued,
    Started,
    Backfilling,
    Done,
    Failed,
}

/// What is known about one chat's sync.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub chat_id: String,
    pub state: JobState,
    pub kind: JobKind,
    pub pages: u32,
    pub fetched: u64,
    /// The run walked backwards through the chat, as opposed to topping up.
    pub walked: bool,
    pub complete: bool,
    pub stalled: bool,
    pub tombstoned: u64,
    /// The newest messages of a chat that had nothing stored are in the
    /// store now. The rest is still being fetched.
    pub recent: bool,
    pub error: Option<String>,
    pub started_at: u64,
    pub updated_at: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SyncStatus {
    pub running: usize,
    pub running_chats: Vec<String>,
    pub queued: Vec<String>,
    /// Every job seen, most recently updated first.
    pub jobs: Vec<Job>,
    pub stats: Stats,
}

#[derive(Clone, Copy, Debug)]
pub struct SyncOptions {
    pub max_pages: u32,
    pub concurrency: usize,
}

impl Default for SyncOptions {
    fn default() -> Self {
        SyncOptions {
            max_pages: MAX_PAGES_PER_RUN,
            concurrency: MAX_CONCURRENT,
        }
    }
}

#[derive(Default)]
struct Queue {
    waiting: VecDeque<(String, JobKind)>,
    queued: HashSet<String>,
    in_flight: Vec<String>,
    /// Chats whose newest messages are being fetched. This does not take
    /// one of the slots.
    heads: HashSet<String>,
    /// What that fetched, by chat, until the walk for the rest starts:
    /// pages and messages.
    head_done: HashMap<String, (u32, u64)>,
    /// Chats refreshed while running, to be refreshed once more after.
    again: HashSet<String>,
    jobs: HashMap<String, Job>,
    last_emit: HashMap<String, Instant>,
    stopped: bool,
}

struct Inner<Io> {
    store: Arc<Store>,
    io: Arc<Io>,
    options: SyncOptions,
    queue: Mutex<Queue>,
    out: mpsc::UnboundedSender<Job>,
    idle: Notify,
    runtime: Handle,
    /// Off: a chat with nothing stored is walked in one piece, in its
    /// turn. See `HistorySync::set_recent_first`.
    one_piece: std::sync::atomic::AtomicBool,
}

/// The background sync. Cloning gives another handle to the same queue.
pub struct HistorySync<Io> {
    inner: Arc<Inner<Io>>,
}

impl<Io> Clone for HistorySync<Io> {
    fn clone(&self) -> Self {
        HistorySync {
            inner: self.inner.clone(),
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// The oldest timestamp among some messages, with a missing one read as 0.
pub fn oldest_of(items: &[Value]) -> Option<i64> {
    items
        .iter()
        .map(|item| item.get("timestamp").and_then(to_millis).unwrap_or(0))
        .min()
}

fn items_of(page: &Value) -> Vec<Value> {
    page.get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// What one run did.
#[derive(Default)]
struct Outcome {
    pages: u32,
    fetched: u64,
    walked: bool,
    complete: bool,
    stalled: bool,
    tombstoned: u64,
    /// The walk stopped at its page budget with more to fetch, and
    /// another part of the job goes on from there.
    partial: bool,
}

impl<Io: SyncIo> Inner<Io> {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Updates a chat's job and announces it, unless it was announced a
    /// moment ago and this update is not `force`d.
    fn note(&self, chat_id: &str, force: bool, change: impl FnOnce(&mut Job)) {
        let job = {
            let mut queue = self.queue();
            let job = queue.jobs.entry(chat_id.to_owned()).or_insert_with(|| Job {
                chat_id: chat_id.to_owned(),
                state: JobState::Queued,
                kind: JobKind::Sync,
                pages: 0,
                fetched: 0,
                walked: false,
                complete: false,
                stalled: false,
                tombstoned: 0,
                recent: false,
                error: None,
                started_at: now_ms(),
                updated_at: 0,
            });
            change(job);
            job.updated_at = now_ms();
            let job = job.clone();
            let recent = queue
                .last_emit
                .get(chat_id)
                .is_some_and(|last| last.elapsed() < PROGRESS_MIN_INTERVAL);
            if recent && !force {
                return;
            }
            queue.last_emit.insert(chat_id.to_owned(), Instant::now());
            job
        };
        let _ = self.out.send(job);
    }

    /// The newest page, written to the store.
    async fn refresh_tail(&self, chat_id: &str) -> Result<Outcome> {
        let paging = Paging {
            limit: Some(PAGE_LIMIT),
            ..Paging::default()
        };
        let mut items = items_of(&self.io.fetch_page(chat_id, paging).await?);
        if !items.is_empty() {
            self.io.adopt_media(&mut items).await;
            self.store
                .upsert_messages(chat_id, &items, oldest_of(&items))?;
        }
        self.store.set_last_synced(chat_id, None)?;
        Ok(Outcome {
            fetched: items.len() as u64,
            ..Outcome::default()
        })
    }

    /// Walks backwards from the oldest stored message, for `budget` pages
    /// at most. `base` is what an earlier part of the same job fetched:
    /// pages and messages. A part that is not the `last` leaves the
    /// closing of the walk to the one that is.
    async fn backfill(
        &self,
        chat_id: &str,
        budget: u32,
        base: (u32, u64),
        last: bool,
    ) -> Result<Outcome> {
        let mut seen: HashSet<String> = self.store.known_ids(chat_id)?.into_iter().collect();
        let start = self.store.oldest_message(chat_id)?;
        let mut oldest_ts = start.as_ref().map(|(_, ts)| *ts);
        let mut cursor = start.map(|(id, _)| id);
        let mut direction = if cursor.is_some() { "before" } else { "after" };
        let mut has_more = true;
        let mut stalled = false;
        let (mut pages, mut fetched) = (0_u32, 0_u64);

        while has_more && pages < budget {
            if self.queue().stopped {
                stalled = true;
                break;
            }
            let paging = Paging {
                cursor: cursor.clone(),
                direction: Some(direction.to_owned()),
                limit: Some(PAGE_LIMIT),
            };
            let page = self.io.fetch_page(chat_id, paging).await?;
            let mut items = items_of(&page);
            pages += 1;
            let mut fresh = 0;
            if !items.is_empty() {
                self.io.adopt_media(&mut items).await;
                for item in &items {
                    let id = match item.get("id") {
                        Some(Value::String(id)) => id.clone(),
                        Some(Value::Number(id)) => id.to_string(),
                        _ => continue,
                    };
                    if seen.insert(id) {
                        fresh += 1;
                    }
                }
                let ts = oldest_of(&items);
                self.store.upsert_messages(chat_id, &items, ts)?;
                fetched += items.len() as u64;
                oldest_ts = match (oldest_ts, ts) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
            }

            has_more = page
                .get("hasMore")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let next = page
                .get("oldestCursor")
                .and_then(Value::as_str)
                .filter(|c| !c.is_empty())
                .map(str::to_owned);
            if items.is_empty() {
                has_more = false;
            } else if fresh == 0 {
                // A page of messages already held. Beeper is going round in
                // a circle, and another page would be the same one.
                has_more = false;
                stalled = true;
            } else if has_more && (next.is_none() || next == cursor) {
                has_more = false;
                stalled = true;
            }
            cursor = next.or(cursor);
            direction = "before";

            self.note(chat_id, false, |job| {
                job.state = JobState::Backfilling;
                job.pages = base.0 + pages;
                job.fetched = base.1 + fetched;
                job.walked = true;
            });
            // Let other tasks on the runtime have a turn on a long walk.
            tokio::task::yield_now().await;
        }

        // A part that found the chat's end, or a stall, is the last one.
        if !last && has_more {
            return Ok(Outcome {
                pages,
                fetched,
                walked: true,
                partial: true,
                ..Outcome::default()
            });
        }
        let complete = !has_more && !stalled && base.0 + pages < self.options.max_pages;
        let reconciled = self.store.reconcile(chat_id, &seen, complete, oldest_ts)?;
        self.store.set_last_synced(chat_id, None)?;
        Ok(Outcome {
            pages: base.0 + pages,
            fetched: base.1 + fetched,
            walked: true,
            complete,
            stalled,
            tombstoned: reconciled.tombstoned,
            partial: false,
        })
    }

    /// Records how a job ended.
    fn finish(&self, chat_id: &str, outcome: Result<Outcome>, recent: bool) {
        self.note(chat_id, true, |job| {
            job.recent |= recent;
            match outcome {
                Ok(outcome) => {
                    job.state = JobState::Done;
                    job.pages = outcome.pages;
                    job.fetched = outcome.fetched;
                    job.walked = outcome.walked;
                    job.complete = outcome.complete;
                    job.stalled = outcome.stalled;
                    job.tombstoned = outcome.tombstoned;
                    job.error = None;
                }
                Err(err) => {
                    job.state = JobState::Failed;
                    job.error = Some(err.to_string());
                }
            }
        });
    }

    async fn run_one(&self, chat_id: &str, kind: JobKind) {
        // What the fetch of the newest messages did, when this run is the
        // rest of that job.
        let base = self.queue().head_done.remove(chat_id).unwrap_or((0, 0));
        let budget = self.options.max_pages.saturating_sub(base.0);
        let outcome = async {
            match kind {
                JobKind::Refresh => {
                    let tail = self.refresh_tail(chat_id).await?;
                    let walk = self.backfill(chat_id, budget, base, true).await?;
                    Ok(Outcome {
                        fetched: tail.fetched + walk.fetched,
                        ..walk
                    })
                }
                JobKind::Sync if self.store.is_complete(chat_id)? => {
                    self.refresh_tail(chat_id).await
                }
                JobKind::Sync => self.backfill(chat_id, budget, base, true).await,
            }
        }
        .await;
        self.finish(chat_id, outcome, false);
    }

    fn enqueue(&self, queue: &mut Queue, chat_id: &str, kind: JobKind, front: bool) {
        queue.queued.insert(chat_id.to_owned());
        if front {
            queue.waiting.push_front((chat_id.to_owned(), kind));
        } else {
            queue.waiting.push_back((chat_id.to_owned(), kind));
        }
    }

    fn announce(&self, chat_id: &str, state: JobState, kind: JobKind) {
        self.note(chat_id, true, |job| {
            job.state = state;
            job.kind = kind;
            job.pages = 0;
            job.fetched = 0;
            if state == JobState::Queued {
                job.started_at = now_ms();
                // A new run: whether it walks the chat is not known yet.
                job.walked = false;
            }
        });
    }
}

fn pump<Io: SyncIo>(inner: &Arc<Inner<Io>>) {
    loop {
        let next = {
            let mut queue = inner.queue();
            if queue.stopped || queue.in_flight.len() >= inner.options.concurrency.max(1) {
                return;
            }
            let Some((chat_id, kind)) = queue.waiting.pop_front() else {
                return;
            };
            queue.queued.remove(&chat_id);
            queue.in_flight.push(chat_id.clone());
            (chat_id, kind)
        };
        let (chat_id, kind) = next;
        // The rest of a job whose newest messages are in: it started
        // then, and its count goes on.
        if !inner.queue().head_done.contains_key(&chat_id) {
            inner.announce(&chat_id, JobState::Started, kind);
        }
        let task = inner.clone();
        inner.runtime.spawn(async move {
            // The walk runs as a task of its own, so that if it panics the
            // chat still gives its slot back and the queue keeps moving.
            let walk = {
                let (task, chat_id) = (task.clone(), chat_id.clone());
                task.runtime
                    .clone()
                    .spawn(async move { task.run_one(&chat_id, kind).await })
            };
            if walk.await.is_err() {
                task.note(&chat_id, true, |job| {
                    job.state = JobState::Failed;
                    job.error = Some("The sync of this chat stopped unexpectedly.".to_owned());
                });
            }
            let refresh_again = {
                let mut queue = task.queue();
                queue.in_flight.retain(|id| id != &chat_id);
                let again = queue.again.remove(&chat_id) && !queue.stopped;
                if again {
                    task.enqueue(&mut queue, &chat_id, JobKind::Refresh, true);
                }
                again
            };
            if refresh_again {
                task.announce(&chat_id, JobState::Queued, JobKind::Refresh);
            }
            pump(&task);
            task.idle.notify_waiters();
        });
    }
}

/// The fetch of a chat's newest messages is over. With `rest`, what it
/// fetched, the walk for the rest is queued. A refresh asked for in the
/// meantime runs in its place.
fn after_head<Io: SyncIo>(task: &Arc<Inner<Io>>, chat_id: &str, rest: Option<(u32, u64)>) {
    let refresh = {
        let mut queue = task.queue();
        queue.heads.remove(chat_id);
        if queue.stopped {
            return;
        }
        let refresh = queue.again.remove(chat_id);
        if refresh {
            task.enqueue(&mut queue, chat_id, JobKind::Refresh, true);
        } else if let Some(done) = rest {
            queue.head_done.insert(chat_id.to_owned(), done);
            task.enqueue(&mut queue, chat_id, JobKind::Sync, false);
        }
        refresh
    };
    if refresh {
        task.announce(chat_id, JobState::Queued, JobKind::Refresh);
    }
}

/// Fetches the newest messages of a chat with nothing stored, at once and
/// whatever else is running, and then queues the walk for the rest. A
/// person who opens such a chat reads and writes in it while the rest
/// comes in.
fn start_head<Io: SyncIo>(inner: &Arc<Inner<Io>>, chat_id: &str) {
    inner.announce(chat_id, JobState::Started, JobKind::Sync);
    let (task, chat_id) = (inner.clone(), chat_id.to_owned());
    inner.runtime.spawn(async move {
        let budget = RECENT_PAGES.min(task.options.max_pages);
        // A task of its own, so that a panic still gives the chat back.
        let fetch = {
            let (task, chat_id) = (task.clone(), chat_id.clone());
            task.runtime
                .clone()
                .spawn(async move { task.backfill(&chat_id, budget, (0, 0), false).await })
        };
        match fetch.await {
            // The rest takes its turn among the walks.
            Ok(Ok(part)) if part.partial && !task.queue().stopped => {
                task.note(&chat_id, true, |job| {
                    job.state = JobState::Backfilling;
                    job.pages = part.pages;
                    job.fetched = part.fetched;
                    job.walked = true;
                    job.recent = true;
                });
                after_head(&task, &chat_id, Some((part.pages, part.fetched)));
            }
            // That was all of the chat, or the sync was stopped.
            Ok(Ok(part)) => {
                let stalled = part.stalled || part.partial;
                task.finish(&chat_id, Ok(Outcome { stalled, ..part }), true);
                after_head(&task, &chat_id, None);
            }
            Ok(Err(err)) => {
                task.finish(&chat_id, Err(err), false);
                after_head(&task, &chat_id, None);
            }
            Err(_) => {
                task.note(&chat_id, true, |job| {
                    job.state = JobState::Failed;
                    job.error = Some("The sync of this chat stopped unexpectedly.".to_owned());
                });
                after_head(&task, &chat_id, None);
            }
        }
        pump(&task);
        task.idle.notify_waiters();
    });
}

impl<Io: SyncIo> HistorySync<Io> {
    /// A sync over a store. Job updates arrive on the returned receiver.
    pub fn new(
        runtime: Handle,
        store: Arc<Store>,
        io: Arc<Io>,
        options: SyncOptions,
    ) -> (HistorySync<Io>, mpsc::UnboundedReceiver<Job>) {
        let (out, updates) = mpsc::unbounded_channel();
        let inner = Inner {
            store,
            io,
            options,
            queue: Mutex::new(Queue::default()),
            out,
            idle: Notify::new(),
            runtime,
            one_piece: std::sync::atomic::AtomicBool::new(false),
        };
        (
            HistorySync {
                inner: Arc::new(inner),
            },
            updates,
        )
    }

    /// Whether a chat with nothing stored gets its newest messages first,
    /// which is the rule. Tests that wait for a chat to show, and then
    /// count on its whole history being stored, turn this off.
    pub fn set_recent_first(&self, on: bool) {
        self.inner
            .one_piece
            .store(!on, std::sync::atomic::Ordering::Relaxed);
    }

    /// Queues a catch-up for a chat. False when it is already queued or
    /// running, or the sync has been stopped.
    pub fn request(&self, chat_id: &str) -> bool {
        // A chat with nothing stored, and not known to be empty: its
        // newest messages do not wait for a slot.
        let in_parts = !self
            .inner
            .one_piece
            .load(std::sync::atomic::Ordering::Relaxed);
        let nothing_stored = in_parts
            && !chat_id.is_empty()
            && matches!(self.inner.store.oldest_message(chat_id), Ok(None))
            && !self.inner.store.is_complete(chat_id).unwrap_or(false);
        {
            let mut queue = self.inner.queue();
            let busy = queue.queued.contains(chat_id)
                || queue.heads.contains(chat_id)
                || queue.in_flight.iter().any(|id| id == chat_id);
            if chat_id.is_empty() || queue.stopped || busy {
                return false;
            }
            if nothing_stored {
                queue.heads.insert(chat_id.to_owned());
            } else {
                self.inner
                    .enqueue(&mut queue, chat_id, JobKind::Sync, false);
            }
        }
        self.inner
            .announce(chat_id, JobState::Queued, JobKind::Sync);
        if nothing_stored {
            start_head(&self.inner, chat_id);
        } else {
            pump(&self.inner);
        }
        true
    }

    /// Queues a full refresh, ahead of the catch-ups. A chat that is being
    /// walked right now is refreshed once more when that walk ends.
    pub fn refresh(&self, chat_id: &str) -> bool {
        {
            let mut queue = self.inner.queue();
            if chat_id.is_empty() || queue.stopped {
                return false;
            }
            let running =
                queue.heads.contains(chat_id) || queue.in_flight.iter().any(|id| id == chat_id);
            if running {
                queue.again.insert(chat_id.to_owned());
                return true;
            }
            if queue.queued.contains(chat_id) {
                return false;
            }
            self.inner
                .enqueue(&mut queue, chat_id, JobKind::Refresh, true);
        }
        self.inner
            .announce(chat_id, JobState::Queued, JobKind::Refresh);
        pump(&self.inner);
        true
    }

    /// Resolves once nothing is queued or running.
    pub async fn drain(&self) {
        loop {
            let waiting = self.inner.idle.notified();
            {
                let queue = self.inner.queue();
                let idle = queue.waiting.is_empty() && queue.in_flight.is_empty();
                // A fetch of newest messages ends by itself, also after a
                // stop.
                if queue.heads.is_empty() && (queue.stopped || idle) {
                    return;
                }
            }
            pump(&self.inner);
            let _ = tokio::time::timeout(Duration::from_millis(50), waiting).await;
        }
    }

    pub fn status(&self) -> Result<SyncStatus> {
        let stats = self.inner.store.stats()?;
        let queue = self.inner.queue();
        let mut jobs: Vec<Job> = queue.jobs.values().cloned().collect();
        jobs.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.chat_id.cmp(&b.chat_id))
        });
        Ok(SyncStatus {
            running: queue.in_flight.len(),
            running_chats: queue
                .in_flight
                .iter()
                .chain(queue.heads.iter())
                .cloned()
                .collect(),
            queued: queue.waiting.iter().map(|(id, _)| id.clone()).collect(),
            jobs,
            stats,
        })
    }

    /// Empties the queue and refuses new work. A walk in progress stops at
    /// its next page and leaves its chat incomplete.
    pub fn stop(&self) {
        let mut queue = self.inner.queue();
        queue.stopped = true;
        queue.waiting.clear();
        queue.queued.clear();
        queue.again.clear();
        drop(queue);
        self.inner.idle.notify_waiters();
    }
}

#[cfg(test)]
#[path = "sync_tests.rs"]
mod tests;
