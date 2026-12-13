//! The search over chats and messages: the question, the answers and the
//! result the arrows are on. It follows `runSearch` and
//! `stepSearchResults` in the Electron app's `sidebar.js`.

use bb_core::client::{ChatSearch, MessageSearch, Paging};
use bb_core::search_nav::next_index;
use gpui::{Context, Entity};
use serde_json::Value;

use crate::model::search::{
    CHAT_LIMIT, Hit, LOCAL_LIMIT, REMOTE_LIMIT, Scope, count_text, local_hit, merge_hits,
    remote_hit, summary,
};
use crate::store::session::{Phase, Session};

/// One result, in the order they are listed: the chats, then the messages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResultRow {
    Chat(String),
    Message(Hit),
}

pub struct SearchStore {
    session: Entity<Session>,
    /// The search row is on screen.
    open: bool,
    query: String,
    scope: Scope,
    searching: bool,
    /// Counts searches, so the answer to an earlier one is dropped.
    token: u64,
    rows: Vec<ResultRow>,
    chats: usize,
    /// How many messages were found, when messages were searched.
    messages: Option<usize>,
    current: Option<usize>,
}

impl SearchStore {
    pub fn new(session: Entity<Session>, _cx: &mut Context<Self>) -> Self {
        SearchStore {
            session,
            open: false,
            query: String::new(),
            scope: Scope::default(),
            searching: false,
            token: 0,
            rows: Vec::new(),
            chats: 0,
            messages: None,
            current: None,
        }
    }

    /// Whether the search is on screen or has a question.
    pub fn active(&self) -> bool {
        self.open || !self.query.is_empty()
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn scope(&self) -> Scope {
        self.scope
    }

    pub fn searching(&self) -> bool {
        self.searching
    }

    pub fn rows(&self) -> &[ResultRow] {
        &self.rows
    }

    pub fn current(&self) -> Option<usize> {
        self.current
    }

    /// The line over the results.
    pub fn summary(&self) -> String {
        summary(self.chats, self.messages, &self.query)
    }

    /// Beside the box. Empty when nothing is asked.
    pub fn count_text(&self) -> String {
        if self.query.is_empty() {
            String::new()
        } else {
            count_text(self.searching, self.current, self.rows.len())
        }
    }

    /// Shows the search row.
    pub fn open(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            self.open = true;
            cx.notify();
        }
    }

    /// Asks for `text`. A blank text takes the results off and keeps the
    /// row.
    pub fn ask(&mut self, text: &str, cx: &mut Context<Self>) {
        self.query = text.trim().to_owned();
        self.run(cx);
    }

    pub fn set_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if scope != self.scope {
            self.scope = scope;
            self.run(cx);
        }
    }

    /// Enter in the box, which holds `typed`: a changed text is searched
    /// for; otherwise the marker steps to the next result, or the previous
    /// one with Shift.
    pub fn enter(&mut self, typed: &str, back: bool, cx: &mut Context<Self>) {
        if typed.trim() != self.query || self.rows.is_empty() {
            self.ask(typed, cx);
        } else {
            self.step(back, cx);
        }
    }

    /// Moves the marker to the next or the previous result, round the ends.
    pub fn step(&mut self, back: bool, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        self.current = next_index(self.current, self.rows.len(), if back { -1 } else { 1 });
        cx.notify();
    }

    /// Takes the search off: no question, no results, no row.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.open = false;
        self.query.clear();
        self.run(cx);
    }

    fn run(&mut self, cx: &mut Context<Self>) {
        self.token += 1;
        let token = self.token;
        // The results on screen belong to the question before, so they go
        // before the new ones arrive.
        self.rows.clear();
        self.chats = 0;
        self.messages = None;
        self.current = None;
        self.searching = !self.query.is_empty();
        cx.notify();
        if !self.searching {
            return;
        }
        let (query, scope) = (self.query.clone(), self.scope);
        let work = self
            .session
            .read(cx)
            .backend()
            .run(move |service| async move {
                // What Beeper refused. The rest is still shown.
                let mut failures: Vec<String> = Vec::new();
                let chats = if scope.wants_chats() {
                    let search = ChatSearch {
                        query: Some(query.clone()),
                        paging: Paging {
                            limit: Some(CHAT_LIMIT),
                            ..Paging::default()
                        },
                        ..ChatSearch::default()
                    };
                    match service.chats_search(&search).await {
                        Ok(answer) => items(Some(answer)),
                        Err(error) => {
                            failures.push(format!("chat search: {error}"));
                            Vec::new()
                        }
                    }
                } else {
                    Vec::new()
                };
                let messages = if scope.wants_messages() {
                    let search = MessageSearch {
                        query: Some(query.clone()),
                        paging: Paging {
                            limit: Some(REMOTE_LIMIT),
                            ..Paging::default()
                        },
                        ..MessageSearch::default()
                    };
                    let remote = match service.messages_search(&search).await {
                        Ok(answer) => items(Some(answer)),
                        Err(error) => {
                            failures.push(format!("message search: {error}"));
                            Vec::new()
                        }
                    };
                    // The local store answers with everything it holds. It only
                    // knows chats that have been opened, so Beeper's answer is
                    // merged in.
                    let local = service
                        .history_search(&query, LOCAL_LIMIT, None)
                        .unwrap_or_default();
                    Some(merge_hits(
                        local.into_iter().map(local_hit).collect(),
                        remote.iter().filter_map(remote_hit).collect(),
                    ))
                } else {
                    None
                };
                (chats, messages, failures)
            });
        cx.spawn(async move |this, cx| {
            let (chats, messages, failures) = work.await.unwrap_or_default();
            this.update(cx, |this, cx| {
                // A newer search took this one's place.
                if this.token != token {
                    return;
                }
                // The account was left while Beeper was asked: its chats do
                // not go into the next account's list.
                if this.session.read(cx).phase() != Phase::Main {
                    this.searching = false;
                    cx.notify();
                    return;
                }
                if let Some(failure) = failures.into_iter().next() {
                    this.session
                        .update(cx, |session, cx| session.say(failure, true, cx));
                }
                this.searching = false;
                let ids: Vec<String> = chats
                    .iter()
                    .filter_map(|chat| chat.get("id").and_then(Value::as_str))
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned)
                    .collect();
                this.session.update(cx, |session, cx| {
                    for chat in &chats {
                        session.state_mut(cx).upsert_chat(chat);
                    }
                });
                this.chats = ids.len();
                this.messages = messages.as_ref().map(Vec::len);
                this.rows = ids
                    .into_iter()
                    .map(ResultRow::Chat)
                    .chain(
                        messages
                            .unwrap_or_default()
                            .into_iter()
                            .map(ResultRow::Message),
                    )
                    .collect();
                this.current = (!this.rows.is_empty()).then_some(0);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// The items of a page Beeper answered with.
fn items(answer: Option<Value>) -> Vec<Value> {
    answer
        .and_then(|answer| answer.get("items").and_then(Value::as_array).cloned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui::{AppContext, TestAppContext};

    use super::*;
    use crate::store::testing::{Fixture, until};

    fn started(cx: &mut TestAppContext) -> (Fixture, Entity<Session>, Entity<SearchStore>) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        let search = cx.new(|cx| SearchStore::new(session.clone(), cx));
        (f, session, search)
    }

    fn kinds(search: &Entity<SearchStore>, cx: &mut TestAppContext) -> (Vec<String>, usize) {
        search.read_with(cx, |s, _| {
            let chats = s
                .rows()
                .iter()
                .filter_map(|row| match row {
                    ResultRow::Chat(id) => Some(id.clone()),
                    ResultRow::Message(_) => None,
                })
                .collect();
            let messages = s
                .rows()
                .iter()
                .filter(|row| matches!(row, ResultRow::Message(_)))
                .count();
            (chats, messages)
        })
    }

    #[gpui::test]
    fn a_search_lists_chats_then_messages_and_the_marker_steps_round(cx: &mut TestAppContext) {
        let (f, _session, search) = started(cx);
        // A chat Beeper knows and this session has not loaded.
        f.fake
            .seed_chat(serde_json::json!({"id": "c9", "title": "Team lunch", "type": "group"}));
        f.fake.seed_messages(
            "c2",
            vec![
                serde_json::json!({"id": "w1", "chatID": "c2", "text": "the team meets at 5",
                    "senderName": "Ana", "timestamp": "2026-12-11T09:00:00Z"}),
            ],
        );
        search.update(cx, |s, cx| {
            s.open(cx);
            assert!(s.active());
            assert_eq!(s.count_text(), "");
            s.ask(" team ", cx);
            assert!(s.searching());
            assert_eq!(s.count_text(), "Searching\u{2026}");
            assert!(s.rows().is_empty());
        });
        until(cx, &search, |s| !s.searching());
        assert_eq!(
            kinds(&search, cx),
            (vec!["c2".to_owned(), "c9".to_owned()], 1)
        );
        search.read_with(cx, |s, _| {
            assert_eq!(s.query(), "team");
            assert_eq!(
                s.summary(),
                "2 chats \u{b7} 1 message for \u{201c}team\u{201d}"
            );
            assert_eq!(s.current(), Some(0));
            assert_eq!(s.count_text(), "1 of 3");
        });
        search.update(cx, |s, cx| {
            // The same text: Enter steps. Shift goes back, round the end.
            s.enter("team", false, cx);
            assert_eq!(s.current(), Some(1));
            s.step(false, cx);
            s.step(false, cx);
            assert_eq!(s.current(), Some(0));
            s.enter("team", true, cx);
            assert_eq!(s.count_text(), "3 of 3");
        });
        // The chat that was found is known to the session now.
        assert!(_session.read_with(cx, |s, _| s.state().chat("c9").is_some()));
        search.update(cx, |s, cx| s.cancel(cx));
        search.read_with(cx, |s, _| {
            assert!(!s.active());
            assert!(s.rows().is_empty());
            assert_eq!(s.query(), "");
        });
    }

    #[gpui::test]
    fn the_scope_decides_what_beeper_is_asked(cx: &mut TestAppContext) {
        let (f, _session, search) = started(cx);
        search.update(cx, |s, cx| {
            s.set_scope(Scope::Chats, cx);
            s.ask("team", cx);
        });
        until(cx, &search, |s| !s.searching());
        assert_eq!(kinds(&search, cx), (vec!["c2".to_owned()], 0));
        assert_eq!(
            search.read_with(cx, |s, _| s.summary()),
            "1 chat for \u{201c}team\u{201d}"
        );
        assert!(f.fake.requests_to("/v1/messages/search").is_empty());
        // Changing the scope asks again.
        let before = f.fake.requests_to("/v1/chats/search").len();
        search.update(cx, |s, cx| s.set_scope(Scope::Messages, cx));
        until(cx, &search, |s| !s.searching());
        assert_eq!(f.fake.requests_to("/v1/chats/search").len(), before);
        assert_eq!(f.fake.requests_to("/v1/messages/search").len(), 1);
        assert_eq!(kinds(&search, cx).0, Vec::<String>::new());
    }

    #[gpui::test]
    fn a_newer_question_drops_the_answer_to_an_older_one(cx: &mut TestAppContext) {
        let (_f, _session, search) = started(cx);
        search.update(cx, |s, cx| {
            s.ask("sam", cx);
            s.ask("team", cx);
        });
        until(cx, &search, |s| !s.searching());
        cx.run_until_parked();
        assert_eq!(kinds(&search, cx).0, ["c2"]);
        // Enter with a changed text searches for it; nothing is stepped.
        search.update(cx, |s, cx| s.enter("sam", false, cx));
        assert!(search.read_with(cx, |s, _| s.searching()));
        until(cx, &search, |s| !s.searching());
        assert_eq!(kinds(&search, cx).0, ["c1"]);
        // A blank text takes the results off and keeps the row open.
        search.update(cx, |s, cx| {
            s.open(cx);
            s.ask("  ", cx);
        });
        search.read_with(cx, |s, _| {
            assert!(s.rows().is_empty());
            assert!(!s.searching());
            assert!(s.active());
        });
    }

    #[gpui::test]
    fn a_search_that_beeper_refuses_is_said_and_the_rest_is_shown(cx: &mut TestAppContext) {
        let (f, session, search) = started(cx);
        f.fake.seed_messages(
            "c2",
            vec![serde_json::json!({"id": "w1", "chatID": "c2", "text": "the team meets at 5"})],
        );
        f.fake.fail_next_on(
            "GET",
            "/v1/chats/search",
            500,
            serde_json::json!({"message": "broken"}),
        );
        search.update(cx, |s, cx| s.ask("team", cx));
        until(cx, &search, |s| !s.searching());
        assert_eq!(kinds(&search, cx), (Vec::<String>::new(), 1));
        let toast = session
            .read_with(cx, |s, _| s.toast().cloned())
            .expect("the failure is said");
        assert!(toast.error);
        assert!(toast.text.starts_with("chat search: "), "{}", toast.text);
    }

    #[gpui::test]
    fn an_answer_that_comes_after_signing_out_is_dropped(cx: &mut TestAppContext) {
        let (_f, session, search) = started(cx);
        search.update(cx, |s, cx| s.ask("team", cx));
        session.update(cx, |s, cx| s.sign_out(cx));
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(50));
        until(cx, &search, |s| !s.searching());
        assert!(search.read_with(cx, |s, _| s.rows().is_empty()));
        assert!(session.read_with(cx, |s, _| s.state().chat("c2").is_none()));
    }
}
