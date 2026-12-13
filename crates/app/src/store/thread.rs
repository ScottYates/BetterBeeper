//! The open chat: its messages, and the loading around them. Ported from
//! `thread.js` (`openChat`, `refreshActiveChat`, `loadOlder`,
//! `onHistoryProgress`, `applyMessageEvent`, `closeThread`).

use bb_core::client::SendMessage;
use bb_core::history::sync::{Job, JobState};
use bb_core::model::Chat;
use bb_core::service::Opened;
use chrono::{Local, Utc};
use gpui::{Context, Entity};
use serde_json::{Value, json};

use super::session::Session;
use crate::model::composer;
use crate::model::thread::{ThreadItem, items, renderable};

/// How many older messages one scroll to the top asks for.
pub const OLDER_PAGE: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadStatus {
    /// No chat is open.
    Empty,
    /// The chat's messages are being read and there is nothing to show yet.
    Loading,
    Ready,
    /// The messages could not be read and there is nothing to show.
    Failed,
}

pub struct ThreadStore {
    session: Entity<Session>,
    chat_id: Option<String>,
    status: ThreadStatus,
    has_more: bool,
    loading_older: bool,
    items: Vec<ThreadItem>,
    /// The state the items were worked out from.
    drawn_from: Option<(u64, u64, u64)>,
    /// Counts openings, so an answer for an earlier chat is dropped.
    opening: u64,
    /// How many times the items were worked out.
    rebuilds: u64,
    /// The open chat's catch-up with Beeper has reported its end.
    settled: bool,
    notice: Option<Notice>,
    /// The chat and text of a send that surely failed.
    restored: Option<(String, String)>,
    /// Counts sends, so two in the same millisecond get different ids.
    sends: u64,
}

/// Something to tell the user about the thread: a send that failed, a
/// chat that cannot be written to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    pub error: bool,
}

fn values_of(opened: &Opened) -> Vec<Value> {
    opened
        .messages
        .iter()
        .filter_map(|message| serde_json::to_value(message).ok())
        .collect()
}

impl ThreadStore {
    pub fn new(session: Entity<Session>, cx: &mut Context<Self>) -> Self {
        cx.observe(&session, |this, _, cx| this.follow_session(cx))
            .detach();
        ThreadStore {
            session,
            chat_id: None,
            status: ThreadStatus::Empty,
            has_more: false,
            loading_older: false,
            items: Vec::new(),
            drawn_from: None,
            opening: 0,
            rebuilds: 0,
            settled: false,
            notice: None,
            restored: None,
            sends: 0,
        }
    }

    pub fn chat_id(&self) -> Option<&str> {
        self.chat_id.as_deref()
    }

    pub fn status(&self) -> ThreadStatus {
        self.status
    }

    pub fn has_more(&self) -> bool {
        self.has_more
    }

    pub fn loading_older(&self) -> bool {
        self.loading_older
    }

    /// How many times the items have been worked out from the state.
    pub fn rebuilds(&self) -> u64 {
        self.rebuilds
    }

    pub fn items(&self) -> &[ThreadItem] {
        &self.items
    }

    /// The open chat as the session knows it.
    pub fn chat(&self, cx: &gpui::App) -> Option<Chat> {
        let id = self.chat_id.as_deref()?;
        Some(
            self.session
                .read(cx)
                .state()
                .chat(id)
                .cloned()
                .unwrap_or_else(|| {
                    serde_json::from_value(json!({"id": id, "title": "Loading\u{2026}"}))
                        .unwrap_or_default()
                }),
        )
    }

    /// Opens a chat: what is already known is shown at once, then the
    /// stored history is read and a catch-up with Beeper is queued.
    pub fn notice(&self) -> Option<&Notice> {
        self.notice.as_ref()
    }

    pub fn clear_notice(&mut self, cx: &mut Context<Self>) {
        if self.notice.take().is_some() {
            cx.notify();
        }
    }

    fn say(&mut self, text: impl Into<String>, error: bool, cx: &mut Context<Self>) {
        self.notice = Some(Notice {
            text: text.into(),
            error,
        });
        cx.notify();
    }

    /// The text of a send that surely failed, handed back once so the
    /// message box can offer it again.
    pub fn take_restored(&mut self) -> Option<(String, String)> {
        self.restored.take()
    }

    /// Sends text to the open chat. True when the text was taken, so the
    /// message box can be emptied.
    pub fn send_text(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let Some(text) = composer::sendable(text) else {
            return false;
        };
        let Some(chat) = self.chat(cx) else {
            return false;
        };
        if chat.is_read_only {
            self.say(composer::READ_ONLY_TEXT, true, cx);
            return false;
        }
        self.notice = None;
        self.sends += 1;
        let now = Utc::now().timestamp_millis();
        let txn = composer::txn_id(now, self.sends);
        let chat_id = chat.id.clone();
        // The bubble goes in before the round trip: Beeper can deliver the
        // real message while the answer is still on its way.
        self.session.update(cx, |session, cx| {
            let me = session
                .state()
                .self_user_id_for(chat.account_id.as_deref().unwrap_or_default())
                .map(str::to_owned);
            let bubble = composer::pending_message(&chat, me.as_deref(), &text, None, &txn, now);
            session.state_mut(cx).upsert_message(&chat_id, &bubble, now);
        });
        let work = self.session.read(cx).backend().run({
            let chat_id = chat_id.clone();
            let message = SendMessage {
                text: Some(text.clone()),
                reply_to_message_id: None,
                attachment: None,
            };
            move |service| async move { service.messages_send(&chat_id, &message).await }
        });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| match answer {
                Some(Ok(sent)) => {
                    // The bubble takes the id Beeper will use, so the real
                    // message merges into it. Nothing to do when the real
                    // one already took its place.
                    if let Some(id) = sent.get("pendingMessageID").and_then(Value::as_str) {
                        this.session.update(cx, |session, cx| {
                            session.state_mut(cx).rekey_message(&chat_id, &txn, id);
                        });
                    }
                }
                failed => {
                    let (code, message) = match failed {
                        Some(Err(error)) => (error.code(), error.to_string()),
                        _ => ("error".to_owned(), "The app is shutting down.".to_owned()),
                    };
                    // Only the bubble put in here can be failed. If it is
                    // gone, the real message arrived and did go out.
                    let still_ours = this.session.update(cx, |session, cx| {
                        session.state_mut(cx).mark_send_failed(&chat_id, &txn)
                    });
                    // What is said goes under the chat it is about. If
                    // that chat is no longer the open one, the failed
                    // bubble in it says enough.
                    let here = this.chat_id.as_deref() == Some(chat_id.as_str());
                    if !still_ours {
                        if here {
                            this.say(composer::ARRIVED_TEXT, false, cx);
                        }
                        return;
                    }
                    if composer::should_restore(&code) {
                        this.restored = Some((chat_id.clone(), text.clone()));
                        cx.notify();
                    }
                    if here {
                        this.say(composer::failure_text(&code, &message), true, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
        true
    }

    pub fn open(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| {
            session.set_active_chat(Some(chat_id.to_owned()), cx)
        });
        self.follow_session(cx);
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.session
            .update(cx, |session, cx| session.set_active_chat(None, cx));
        self.follow_session(cx);
    }

    /// Brings the thread in line with the session: opens the chat the
    /// session says is open, and works the items out again when the
    /// messages changed.
    fn follow_session(&mut self, cx: &mut Context<Self>) {
        let active = self.session.read(cx).active_chat().map(str::to_owned);
        if active != self.chat_id {
            // A notice is about the chat that was open.
            self.notice = None;
            match active {
                Some(chat_id) => self.begin_open(chat_id, cx),
                None => {
                    self.opening += 1;
                    self.chat_id = None;
                    self.status = ThreadStatus::Empty;
                    self.has_more = false;
                    self.loading_older = false;
                    self.items.clear();
                    self.drawn_from = None;
                    cx.notify();
                }
            }
            return;
        }
        self.rebuild(cx);
    }

    fn begin_open(&mut self, chat_id: String, cx: &mut Context<Self>) {
        self.opening += 1;
        let opening = self.opening;
        self.chat_id = Some(chat_id.clone());
        self.settled = false;
        self.has_more = false;
        self.loading_older = false;
        self.drawn_from = None;
        self.rebuild(cx);
        self.status = if self.items.is_empty() {
            ThreadStatus::Loading
        } else {
            ThreadStatus::Ready
        };
        cx.notify();

        let backend = self.session.read(cx).backend().clone();
        let work = backend.run({
            let chat_id = chat_id.clone();
            |s| async move { s.history_open(&chat_id) }
        });
        cx.spawn(async move |this, cx| {
            let opened = work.await;
            let proceed = this
                .update(cx, |this, cx| {
                    this.apply_opened_for(opening, &chat_id, opened.and_then(Result::ok), cx)
                })
                .unwrap_or(false);
            if !proceed {
                return;
            }
            this.update(cx, |this, cx| {
                this.session
                    .update(cx, |session, cx| session.after_open(cx));
            })
            .ok();
        })
        .detach();
    }

    /// Takes the answer to the opening numbered `opening`. An answer to an
    /// earlier opening is for a chat that is no longer the open one, and is
    /// dropped.
    fn apply_opened_for(
        &mut self,
        opening: u64,
        chat_id: &str,
        opened: Option<Opened>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.opening == opening && self.apply_opened(chat_id, opened, cx)
    }

    /// Takes the answer to opening a chat. Returns whether the chat opened.
    fn apply_opened(
        &mut self,
        chat_id: &str,
        opened: Option<Opened>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(opened) = opened else {
            if self.items.is_empty() {
                self.status = ThreadStatus::Failed;
            }
            cx.notify();
            return false;
        };
        let waiting = opened.messages.is_empty() && (opened.syncing || opened.queued);
        let before = self.status;
        // After a catch-up has reported, this answer is the older of the two.
        self.take_page(chat_id, &opened, self.settled, cx);
        if waiting && self.items.is_empty() {
            self.status = match (self.settled, before) {
                // Nothing is stored yet and Beeper is being asked: keep
                // saying so until the catch-up reports.
                (false, _) => ThreadStatus::Loading,
                // The catch-up reported before this answer was applied, so
                // no report is coming. What it found stands.
                (true, ThreadStatus::Failed) => ThreadStatus::Failed,
                (true, _) => ThreadStatus::Ready,
            };
        }
        true
    }

    /// Takes a page of stored history into the state.
    fn take_page(&mut self, chat_id: &str, page: &Opened, keep_more: bool, cx: &mut Context<Self>) {
        self.has_more = (keep_more && self.has_more) || page.has_more;
        let values = values_of(page);
        let now = Utc::now().timestamp_millis();
        self.session.update(cx, |session, cx| {
            session.state_mut(cx).upsert_messages(chat_id, &values, now);
        });
        self.status = ThreadStatus::Ready;
        self.drawn_from = None;
        self.rebuild(cx);
    }

    /// Reads the open chat again in place. Used after the live stream comes
    /// back, when messages may have been missed. The chat is not reopened:
    /// that would throw a reader back to the newest message.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(chat_id) = self.chat_id.clone() else {
            return;
        };
        let opening = self.opening;
        let backend = self.session.read(cx).backend().clone();
        let work = backend.run({
            let chat_id = chat_id.clone();
            |s| async move { s.history_open(&chat_id) }
        });
        cx.spawn(async move |this, cx| {
            if let Some(Ok(page)) = work.await {
                this.update(cx, |this, cx| {
                    if this.opening == opening {
                        this.take_page(&chat_id, &page, true, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// Reads the page of history before the oldest message shown.
    pub fn load_older(&mut self, cx: &mut Context<Self>) {
        if !self.has_more || self.loading_older {
            return;
        }
        let Some(chat_id) = self.chat_id.clone() else {
            return;
        };
        let oldest = {
            let state = self.session.read(cx).state();
            renderable(state.messages(&chat_id), state)
                .first()
                .map(|m| m.id.clone())
        };
        let Some(oldest) = oldest else {
            return;
        };
        self.loading_older = true;
        cx.notify();
        let opening = self.opening;
        let backend = self.session.read(cx).backend().clone();
        let work = backend.run({
            let chat_id = chat_id.clone();
            move |s| async move { s.history_page(&chat_id, Some(&oldest), Some(OLDER_PAGE)) }
        });
        cx.spawn(async move |this, cx| {
            let page = work.await;
            this.update(cx, |this, cx| {
                if this.opening != opening {
                    return;
                }
                this.loading_older = false;
                match page {
                    Some(Ok(page)) => this.take_page(&chat_id, &page, false, cx),
                    _ => cx.notify(),
                }
            })
            .ok();
        })
        .detach();
    }

    /// A catch-up with Beeper changed state. When the open chat's catch-up
    /// is done, the newest page is read again.
    pub fn on_sync(&mut self, job: &Job, cx: &mut Context<Self>) {
        if self.chat_id.as_deref() != Some(job.chat_id.as_str()) {
            return;
        }
        if matches!(job.state, JobState::Done | JobState::Failed) {
            self.settled = true;
        }
        match job.state {
            JobState::Done => {
                let chat_id = job.chat_id.clone();
                let opening = self.opening;
                let backend = self.session.read(cx).backend().clone();
                let work = backend.run({
                    let chat_id = chat_id.clone();
                    |s| async move { s.history_page(&chat_id, None, None) }
                });
                cx.spawn(async move |this, cx| {
                    let page = work.await;
                    this.update(cx, |this, cx| {
                        if this.opening != opening {
                            return;
                        }
                        match page {
                            Some(Ok(page)) => this.take_page(&chat_id, &page, false, cx),
                            _ => {
                                if this.status == ThreadStatus::Loading {
                                    this.status = ThreadStatus::Failed;
                                    cx.notify();
                                }
                            }
                        }
                    })
                    .ok();
                })
                .detach();
            }
            JobState::Failed if self.status == ThreadStatus::Loading => {
                self.status = if self.items.is_empty() {
                    ThreadStatus::Failed
                } else {
                    ThreadStatus::Ready
                };
                cx.notify();
            }
            _ => {}
        }
    }

    /// Takes the messages of a `message.upserted` frame, when they are for
    /// the open chat. Returns whether they were.
    pub fn apply_message_frame(&mut self, frame: &Value, cx: &mut Context<Self>) -> bool {
        let Some(chat_id) = frame.get("chatID").and_then(Value::as_str) else {
            return false;
        };
        if self.chat_id.as_deref() != Some(chat_id) {
            return false;
        }
        let entries: Vec<Value> = frame
            .get("entries")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .filter(|entry| {
                entry
                    .get("id")
                    .is_some_and(|id| id.as_str().is_some_and(|s| !s.is_empty()) || id.is_number())
            })
            .filter_map(|entry| {
                let mut message = entry.as_object()?.clone();
                message.insert("chatID".to_owned(), Value::from(chat_id));
                Some(Value::Object(message))
            })
            .collect();
        if entries.is_empty() {
            return true;
        }
        // Kept in the stored history as well, so it is there at next launch.
        let backend = self.session.read(cx).backend().clone();
        let stored = backend.run({
            let (chat_id, entries) = (chat_id.to_owned(), entries.clone());
            move |s| async move {
                for entry in &entries {
                    let _ = s.history_upsert(&chat_id, entry);
                }
            }
        });
        cx.background_executor().spawn(stored).detach();
        let now = Utc::now().timestamp_millis();
        self.session.update(cx, |session, cx| {
            session
                .state_mut(cx)
                .upsert_messages(chat_id, &entries, now);
            session.mark_active_read(cx);
        });
        self.drawn_from = None;
        self.rebuild(cx);
        true
    }

    /// Works the items out from the state, when the state has changed.
    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let Some(chat_id) = self.chat_id.clone() else {
            return;
        };
        let session = self.session.read(cx);
        let state = session.state();
        let chat = self.chat(cx).unwrap_or_default();
        // The rows come from this chat's messages, its own record, and the
        // choices made on this device. A change to any other chat leaves
        // them as they are, and working them out again is not free.
        let record = {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            std::hash::Hash::hash(&format!("{chat:?}"), &mut hasher);
            std::hash::Hasher::finish(&hasher)
        };
        let version = (
            state.messages_revision(&chat_id),
            state.local_version(),
            record,
        );
        if self.drawn_from == Some(version) {
            return;
        }
        self.rebuilds += 1;
        let fresh = items(
            &chat,
            state.messages(&chat_id),
            state,
            Local::now().fixed_offset(),
        );
        self.drawn_from = Some(version);
        if fresh != self.items {
            self.items = fresh;
            cx.notify();
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::time::Duration;

    use gpui::{AppContext, TestAppContext};

    use super::*;
    use crate::store::live;
    use crate::store::testing::{Fixture, settle, until, until_true};

    /// Signed in, chats loaded, live events flowing.
    pub fn opened_app(cx: &mut TestAppContext) -> (Fixture, Entity<Session>, Entity<ThreadStore>) {
        let mut f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let events = f.events.take().unwrap();
        cx.update(|cx| live::pump(events, session.clone(), thread.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        (f, session, thread)
    }

    fn message_ids(thread: &Entity<ThreadStore>, cx: &mut TestAppContext) -> Vec<String> {
        thread.read_with(cx, |t, _| {
            t.items()
                .iter()
                .filter_map(|i| match i {
                    ThreadItem::Message(m) => Some(m.id.clone()),
                    _ => None,
                })
                .collect()
        })
    }

    #[gpui::test]
    fn opening_a_chat_loads_its_newest_messages_and_marks_it_read(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        assert_eq!(thread.read_with(cx, |t, _| t.status()), ThreadStatus::Empty);
        thread.update(cx, |t, cx| t.open("c1", cx));
        assert_eq!(
            thread.read_with(cx, |t, _| t.status()),
            ThreadStatus::Loading
        );
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        let ids = message_ids(&thread, cx);
        assert_eq!(ids.last().map(String::as_str), Some("m0239"));
        assert!(thread.read_with(cx, |t, _| t.has_more()));
        assert_eq!(
            session.read_with(cx, |s, _| s.active_chat().map(str::to_owned)),
            Some("c1".into())
        );
        until_true(cx, "Beeper told the chat was read", || f.marked_read("c1"));
        until(cx, &session, |s| {
            s.state().chat("c1").is_some_and(|c| c.unread() == 0)
        });
    }

    #[gpui::test]
    fn the_chat_is_read_again_only_after_beeper_was_told_it_was_read(cx: &mut TestAppContext) {
        // Asked the other way round, Beeper can answer with the old unread
        // count after the app has already cleared it.
        let (f, session, thread) = opened_app(cx);
        f.fake.clear_requests();
        thread.update(cx, |t, cx| t.open("c1", cx));
        until_true(cx, "the chat read again", || {
            !f.fake.requests_to("/v1/chats/c1").is_empty()
        });
        let paths: Vec<String> = f
            .fake
            .requests()
            .into_iter()
            .map(|r| format!("{} {}", r.method, r.path))
            .filter(|line| line == "POST /v1/chats/c1/read" || line == "GET /v1/chats/c1")
            .collect();
        assert_eq!(paths, ["POST /v1/chats/c1/read", "GET /v1/chats/c1"]);
        until(cx, &session, |s| {
            s.state().chat("c1").is_some_and(|c| c.unread() == 0)
        });
    }

    #[gpui::test]
    fn older_messages_are_added_above_without_losing_the_loaded_ones(cx: &mut TestAppContext) {
        let (f, _session, thread) = opened_app(cx);
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        // The whole history has to be stored before paging back through it.
        let service = f.backend.service().clone();
        f.block_on(service.history_drain());
        until(cx, &thread, |t| t.has_more());
        let mut rounds = 0;
        while thread.read_with(cx, |t, _| t.has_more()) {
            let before = message_ids(&thread, cx);
            thread.update(cx, |t, cx| t.load_older(cx));
            assert!(thread.read_with(cx, |t, _| t.loading_older()));
            until(cx, &thread, |t| !t.loading_older());
            let after = message_ids(&thread, cx);
            assert!(
                after.len() > before.len(),
                "nothing was added: {} then {}",
                before.len(),
                after.len()
            );
            assert_eq!(
                &after[after.len() - before.len()..],
                &before[..],
                "the loaded messages moved"
            );
            rounds += 1;
            assert!(rounds < 20, "paging never ended");
        }
        let all = message_ids(&thread, cx);
        assert_eq!(all.len(), 240);
        assert_eq!(all.first().map(String::as_str), Some("m0000"));
    }

    #[gpui::test]
    fn opening_another_chat_at_once_shows_only_that_chat(cx: &mut TestAppContext) {
        let (_f, _session, thread) = opened_app(cx);
        thread.update(cx, |t, cx| {
            t.open("c1", cx);
            t.open("c2", cx);
        });
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        settle(cx, Duration::from_millis(400));
        assert_eq!(
            thread.read_with(cx, |t, _| t.chat_id().map(str::to_owned)),
            Some("c2".into())
        );
        assert_eq!(message_ids(&thread, cx), ["t0000", "t0001", "t0002"]);
    }

    #[gpui::test]
    fn a_chat_with_nothing_readable_stops_saying_it_is_loading(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        session.update(cx, |s, cx| {
            s.state_mut(cx)
                .upsert_chat(&json!({"id": "ghost", "title": "Ghost"}));
        });
        // Beeper answers every request about this chat with an error.
        for _ in 0..8 {
            f.fake.fail_next(500, json!({"error": "indexing"}));
        }
        thread.update(cx, |t, cx| t.open("ghost", cx));
        until(cx, &thread, |t| {
            matches!(t.status(), ThreadStatus::Failed | ThreadStatus::Ready)
        });
        assert!(thread.read_with(cx, |t, _| t.items().is_empty()));
    }

    fn job(chat_id: &str, state: JobState) -> Job {
        Job {
            chat_id: chat_id.to_owned(),
            state,
            kind: bb_core::history::JobKind::Sync,
            pages: 0,
            fetched: 0,
            walked: false,
            complete: false,
            stalled: false,
            tombstoned: 0,
            error: None,
            started_at: 0,
            updated_at: 0,
        }
    }

    #[gpui::test]
    fn a_catch_up_that_ends_before_the_chat_has_opened_is_not_waited_for_again(
        cx: &mut TestAppContext,
    ) {
        // The catch-up runs on other threads and can report before the
        // answer to opening the chat has been applied.
        let (_f, _session, thread) = opened_app(cx);
        let queued = Opened {
            queued: true,
            ..Opened::default()
        };
        thread.update(cx, |t, cx| {
            t.open("nowhere", cx);
            assert_eq!(t.status(), ThreadStatus::Loading);
            t.on_sync(&job("nowhere", JobState::Failed), cx);
            assert_eq!(t.status(), ThreadStatus::Failed);
            assert!(t.apply_opened("nowhere", Some(queued.clone()), cx));
            assert_eq!(
                t.status(),
                ThreadStatus::Failed,
                "went back to waiting for a catch-up that is over"
            );
        });
        // A catch-up that ended first has already brought the newest page.
        // The older answer must not take away what that page said.
        thread.update(cx, |t, cx| {
            t.open("c1", cx);
            t.on_sync(&job("c1", JobState::Done), cx);
            t.has_more = true;
            assert!(t.apply_opened("c1", Some(Opened::default()), cx));
            assert!(
                t.has_more(),
                "an older, empty answer said there is no more history"
            );
        });
        // The usual order still waits.
        thread.update(cx, |t, cx| {
            t.open("elsewhere", cx);
            assert!(t.apply_opened("elsewhere", Some(queued), cx));
            assert_eq!(t.status(), ThreadStatus::Loading);
            t.on_sync(&job("elsewhere", JobState::Failed), cx);
            assert_eq!(t.status(), ThreadStatus::Failed);
        });
    }

    #[gpui::test]
    fn the_answer_for_an_earlier_chat_is_dropped(cx: &mut TestAppContext) {
        let (_f, _session, thread) = opened_app(cx);
        thread.update(cx, |t, cx| {
            t.open("c1", cx);
            let earlier = t.opening;
            t.open("c2", cx);
            let late = Opened {
                has_more: true,
                ..Opened::default()
            };
            assert!(
                !t.apply_opened_for(earlier, "c1", Some(late), cx),
                "a late answer was taken"
            );
            assert!(
                !t.has_more(),
                "the earlier chat's answer changed the open chat"
            );
            assert_eq!(t.status(), ThreadStatus::Loading);
            // A failed answer for the earlier chat does not fail this one.
            assert!(!t.apply_opened_for(earlier, "c1", None, cx));
            assert_eq!(t.status(), ThreadStatus::Loading);
        });
    }

    #[gpui::test]
    fn a_change_to_another_chat_does_not_work_the_open_thread_out_again(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_app(cx);
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        settle(cx, Duration::from_millis(300));
        let before = thread.read_with(cx, |t, _| t.rebuilds());
        for i in 0..20 {
            session.update(cx, |s, cx| {
                s.state_mut(cx)
                    .upsert_chat(&json!({"id": "c1", "title": format!("Sam {i}")}));
            });
            cx.run_until_parked();
        }
        assert_eq!(thread.read_with(cx, |t, _| t.rebuilds()), before);
        // A change to the open chat's own messages still does.
        session.update(cx, |s, cx| {
            s.state_mut(cx)
                .upsert_messages("c2", &[json!({"id": "t0002", "text": "edited"})], 0);
        });
        cx.run_until_parked();
        assert_eq!(thread.read_with(cx, |t, _| t.rebuilds()), before + 1);
        // And so does a change to its own record, which the header and the
        // receipts are drawn from.
        session.update(cx, |s, cx| {
            s.state_mut(cx)
                .upsert_chat(&json!({"id": "c2", "title": "Team chat", "type": "single"}));
        });
        cx.run_until_parked();
        assert_eq!(thread.read_with(cx, |t, _| t.rebuilds()), before + 2);
    }

    #[gpui::test]
    fn closing_the_thread_returns_to_the_empty_state(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_app(cx);
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        thread.update(cx, |t, cx| t.close(cx));
        thread.read_with(cx, |t, _| {
            assert_eq!(t.status(), ThreadStatus::Empty);
            assert!(t.items().is_empty());
            assert_eq!(t.chat_id(), None);
        });
        assert_eq!(
            session.read_with(cx, |s, _| s.active_chat().map(str::to_owned)),
            None
        );
    }

    #[gpui::test]
    fn choosing_a_chat_in_the_session_opens_it_in_the_thread(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_app(cx);
        session.update(cx, |s, cx| s.set_active_chat(Some("c2".into()), cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        assert_eq!(message_ids(&thread, cx).len(), 3);
        session.update(cx, |s, cx| s.set_active_chat(None, cx));
        cx.run_until_parked();
        assert_eq!(thread.read_with(cx, |t, _| t.status()), ThreadStatus::Empty);
    }

    #[gpui::test]
    fn a_chat_is_not_marked_read_while_the_window_is_in_the_background(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        session.update(cx, |s, cx| s.set_window_active(false, cx));
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        settle(cx, Duration::from_millis(300));
        assert!(
            !f.marked_read("c1"),
            "marked read with the window in the background"
        );
        session.update(cx, |s, cx| s.set_window_active(true, cx));
        until_true(cx, "marked read on return", || f.marked_read("c1"));
    }

    #[gpui::test]
    fn the_setting_can_turn_marking_read_off(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let mut patch = serde_json::Map::new();
        patch.insert("markReadOnOpen".into(), Value::Bool(false));
        f.backend.service().settings_set(patch).unwrap();
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| t.status() != ThreadStatus::Empty);
        settle(cx, Duration::from_millis(300));
        assert!(!f.marked_read("c1"));
    }

    use crate::model::composer::{ARRIVED_TEXT, NO_ANSWER_TEXT, READ_ONLY_TEXT};
    use bb_core::send_status::{SendState, send_state};

    fn opened_chat(cx: &mut TestAppContext) -> (Fixture, Entity<Session>, Entity<ThreadStore>) {
        let (f, session, thread) = opened_app(cx);
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        (f, session, thread)
    }

    /// Our own messages in c1 that are not from the seed: (id, text, state).
    fn sent(
        session: &Entity<Session>,
        cx: &mut TestAppContext,
    ) -> Vec<(String, String, SendState)> {
        session.read_with(cx, |s, _| {
            s.state()
                .messages("c1")
                .iter()
                .filter(|m| m.id.starts_with("~txn:") || m.id.starts_with("sent-"))
                .map(|m| {
                    (
                        m.id.clone(),
                        m.text.clone().unwrap_or_default(),
                        send_state(m),
                    )
                })
                .collect()
        })
    }

    #[gpui::test]
    fn a_sent_message_shows_at_once_and_then_takes_beepers_id(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_chat(cx);
        assert!(thread.update(cx, |t, cx| t.send_text("  hello there \n", cx)));
        // Before any answer: a pending bubble of ours, with the trimmed text.
        let now = sent(&session, cx);
        assert_eq!(now.len(), 1, "{now:?}");
        assert!(now[0].0.starts_with("~txn:local:"));
        assert_eq!(
            (now[0].1.as_str(), now[0].2),
            ("hello there", SendState::Pending)
        );
        until_true(cx, "the send reached Beeper", || {
            !f.fake
                .requests_to("/v1/chats/c1/messages")
                .iter()
                .all(|r| r.method != "POST")
        });
        let posted = f
            .fake
            .requests_to("/v1/chats/c1/messages")
            .into_iter()
            .find(|r| r.method == "POST")
            .unwrap();
        assert_eq!(posted.body["text"], "hello there");
        assert!(posted.body.get("replyToMessageID").is_none());
        // The bubble takes the id Beeper gave, and there is still one.
        until(cx, &session, |s| {
            s.state().messages("c1").iter().any(|m| m.id == "sent-1")
        });
        let after = sent(&session, cx);
        assert_eq!(after.len(), 1, "{after:?}");
        assert_eq!(thread.read_with(cx, |t, _| t.notice().cloned()), None);
        assert_eq!(thread.update(cx, |t, _| t.take_restored()), None);
        // The thread shows it.
        until(cx, &thread, |t| {
            t.items()
                .iter()
                .any(|i| matches!(i, ThreadItem::Message(m) if m.id == "sent-1"))
        });
    }

    #[gpui::test]
    fn empty_text_and_a_closed_thread_send_nothing(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        assert!(!thread.update(cx, |t, cx| t.send_text("hello", cx)));
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        assert!(!thread.update(cx, |t, cx| t.send_text(" \n ", cx)));
        settle(cx, Duration::from_millis(150));
        assert!(sent(&session, cx).is_empty());
        assert!(
            f.fake
                .requests_to("/v1/chats/c1/messages")
                .iter()
                .all(|r| r.method != "POST")
        );
    }

    #[gpui::test]
    fn a_read_only_chat_refuses_with_the_reason(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_chat(cx);
        session.update(cx, |s, cx| {
            let mut chat = serde_json::to_value(s.state().chat("c1").unwrap()).unwrap();
            chat["isReadOnly"] = json!(true);
            s.state_mut(cx).upsert_chat(&chat);
        });
        assert!(!thread.update(cx, |t, cx| t.send_text("hello", cx)));
        assert_eq!(
            thread.read_with(cx, |t, _| t.notice().cloned()),
            Some(Notice {
                text: READ_ONLY_TEXT.into(),
                error: true
            })
        );
        settle(cx, Duration::from_millis(150));
        assert!(sent(&session, cx).is_empty());
        assert!(
            f.fake
                .requests_to("/v1/chats/c1/messages")
                .iter()
                .all(|r| r.method != "POST")
        );
        thread.update(cx, |t, cx| t.clear_notice(cx));
        assert_eq!(thread.read_with(cx, |t, _| t.notice().cloned()), None);
    }

    #[gpui::test]
    fn a_refused_send_fails_the_bubble_and_hands_the_text_back(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_chat(cx);
        f.fake
            .fail_next_send(500, json!({"message": "The bridge is down"}));
        assert!(thread.update(cx, |t, cx| t.send_text("hello", cx)));
        until(cx, &thread, |t| t.notice().is_some());
        let notice = thread.read_with(cx, |t, _| t.notice().cloned()).unwrap();
        assert!(notice.error);
        assert!(
            notice.text.starts_with("Could not send: "),
            "{}",
            notice.text
        );
        let now = sent(&session, cx);
        assert_eq!(now.len(), 1);
        assert_eq!(now[0].2, SendState::Failed);
        assert_eq!(
            thread.update(cx, |t, _| t.take_restored()),
            Some(("c1".into(), "hello".into()))
        );
        // Handed back once.
        assert_eq!(thread.update(cx, |t, _| t.take_restored()), None);
    }

    #[gpui::test]
    fn a_send_with_no_answer_keeps_its_text_in_the_bubble_only(cx: &mut TestAppContext) {
        let (mut f, session, thread) = opened_chat(cx);
        f.fake.shut();
        assert!(thread.update(cx, |t, cx| t.send_text("hello", cx)));
        until(cx, &thread, |t| t.notice().is_some());
        assert_eq!(
            thread.read_with(cx, |t, _| t.notice().cloned()),
            Some(Notice {
                text: NO_ANSWER_TEXT.into(),
                error: true
            })
        );
        assert_eq!(sent(&session, cx)[0].2, SendState::Failed);
        assert_eq!(thread.update(cx, |t, _| t.take_restored()), None);
    }

    #[gpui::test]
    fn an_error_after_the_message_arrived_fails_nothing(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_chat(cx);
        f.fake.fail_next_send(500, json!({"message": "late"}));
        assert!(thread.update(cx, |t, cx| t.send_text("hello", cx)));
        // The real message lands first, as the Signal bridge does it, and
        // takes the bubble's place.
        session.update(cx, |s, cx| {
            let now = chrono::Utc::now().timestamp_millis();
            s.state_mut(cx).upsert_messages(
                "c1",
                &[
                    json!({"id": "sent-real", "chatID": "c1", "isSender": true, "text": "hello",
                    "timestamp": chrono::Utc::now().to_rfc3339(), "sortKey": now.to_string()}),
                ],
                now,
            );
        });
        let left = sent(&session, cx);
        assert_eq!(left.len(), 1, "the bubble was absorbed: {left:?}");
        assert_eq!(left[0].0, "sent-real");
        until(cx, &thread, |t| t.notice().is_some());
        assert_eq!(
            thread.read_with(cx, |t, _| t.notice().cloned()),
            Some(Notice {
                text: ARRIVED_TEXT.into(),
                error: false
            })
        );
        assert_eq!(thread.update(cx, |t, _| t.take_restored()), None);
        let failed = session.read_with(cx, |s, _| {
            s.state()
                .messages("c1")
                .iter()
                .filter(|m| send_state(m) == SendState::Failed)
                .count()
        });
        assert_eq!(failed, 0);
    }

    #[gpui::test]
    fn a_notice_belongs_to_the_chat_it_is_about(cx: &mut TestAppContext) {
        let (f, _session, thread) = opened_chat(cx);
        f.fake.fail_next_send(500, json!({"message": "no"}));
        assert!(thread.update(cx, |t, cx| t.send_text("hello", cx)));
        until(cx, &thread, |t| t.notice().is_some());
        // Opening another chat takes the line away.
        thread.update(cx, |t, cx| t.open("c2", cx));
        assert_eq!(thread.read_with(cx, |t, _| t.notice().cloned()), None);
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        // And so does closing.
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        thread.update(cx, |t, cx| t.clear_notice(cx));
        f.fake.fail_next_send(500, json!({"message": "no"}));
        assert!(thread.update(cx, |t, cx| t.send_text("again", cx)));
        until(cx, &thread, |t| t.notice().is_some());
        thread.update(cx, |t, cx| t.close(cx));
        assert_eq!(thread.read_with(cx, |t, _| t.notice().cloned()), None);
    }

    #[gpui::test]
    fn a_failure_that_comes_after_the_chat_was_left_is_not_shown_under_another(
        cx: &mut TestAppContext,
    ) {
        let (f, session, thread) = opened_chat(cx);
        f.fake.fail_next_send(500, json!({"message": "no"}));
        thread.update(cx, |t, cx| {
            assert!(t.send_text("meant for c1", cx));
            t.open("c2", cx);
        });
        // The bubble in c1 fails; nothing is said under c2.
        until(cx, &session, |s| {
            s.state()
                .messages("c1")
                .iter()
                .any(|m| send_state(m) == SendState::Failed)
        });
        assert_eq!(thread.read_with(cx, |t, _| t.notice().cloned()), None);
        // The text is handed back for the chat it was written in.
        assert_eq!(
            thread.update(cx, |t, _| t.take_restored()),
            Some(("c1".into(), "meant for c1".into()))
        );
    }
}
