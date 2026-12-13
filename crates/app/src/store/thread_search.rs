//! The search inside the open conversation: the question, the matches and
//! the one the arrows are on. It follows `thread-search.js` in the
//! Electron app.

use bb_core::client::{MessageSearch, Paging};
use bb_core::search_nav::next_index;
use gpui::{Context, Entity};
use serde_json::Value;

use crate::model::message_menu::MATCH_NOT_LOADED;
use bb_core::state::chat_title;
use chrono::{Local, TimeZone as _};

use crate::model::format::full_time;
use crate::model::thread_search::{
    LOCAL_LIMIT, Match, REMOTE_LIMIT, count_text, is_single_word, merge, terms_of,
};
use crate::model::thread_search::{results_heading, results_summary, sender_label};
use crate::store::session::Session;

/// What the results window shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Results {
    pub heading: String,
    pub summary: String,
    pub lines: Vec<ResultLine>,
    /// The id of the match the arrows are on.
    pub current: Option<String>,
    /// The words to mark in the lines.
    pub terms: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultLine {
    pub id: String,
    pub sender: String,
    pub time: String,
    pub text: String,
}

pub struct ThreadSearch {
    session: Entity<Session>,
    open: bool,
    /// The chat that is searched.
    chat: Option<String>,
    query: String,
    searching: bool,
    /// Counts searches, so the answer to an earlier one is dropped.
    token: u64,
    matches: Vec<Match>,
    current: Option<usize>,
    runs: u64,
}

impl ThreadSearch {
    pub fn new(session: Entity<Session>, cx: &mut Context<Self>) -> Self {
        // The search is about one conversation. It goes when another one
        // is opened or this one is closed.
        cx.observe(&session, |this, session, cx| {
            let active = session.read(cx).active_chat().map(str::to_owned);
            if this.open && active != this.chat {
                this.close(cx);
            }
        })
        .detach();
        ThreadSearch {
            session,
            open: false,
            chat: None,
            query: String::new(),
            searching: false,
            token: 0,
            matches: Vec::new(),
            current: None,
            runs: 0,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// The words to mark in the thread. None when nothing is asked.
    pub fn terms(&self) -> Vec<String> {
        terms_of(&self.query)
    }

    pub fn searching(&self) -> bool {
        self.searching
    }

    pub fn matches(&self) -> &[Match] {
        &self.matches
    }

    pub fn current(&self) -> Option<usize> {
        self.current
    }

    pub fn count_text(&self) -> String {
        count_text(
            &self.query,
            self.searching,
            self.current,
            self.matches.len(),
        )
    }

    /// How many answers have come. The results window opens with one.
    pub fn runs(&self) -> u64 {
        self.runs
    }

    /// Whether there is a question, so that the results window has
    /// something to show.
    pub fn asked(&self) -> bool {
        self.open && self.chat.is_some() && !self.query.is_empty()
    }

    /// What the results window shows. Nothing when nothing is asked.
    pub fn results(&self, cx: &gpui::App) -> Option<Results> {
        let chat_id = self
            .chat
            .as_deref()
            .filter(|_| self.open && !self.query.is_empty())?;
        let state = self.session.read(cx).state();
        let chat = state.chat(chat_id);
        let self_id = chat
            .and_then(|chat| chat.account_id.as_deref())
            .and_then(|account| state.self_user_id_for(account));
        // Each time in the offset that held on its own day.
        let zone_at = |ts: i64| {
            Local
                .timestamp_millis_opt(ts)
                .single()
                .map_or_else(|| *Local::now().fixed_offset().offset(), |at| *at.offset())
        };
        let lines = self
            .matches
            .iter()
            .map(|found| {
                let is_self = self_id.is_some() && found.sender_id.as_deref() == self_id;
                ResultLine {
                    id: found.id.clone(),
                    sender: sender_label(is_self, found.sender_name.as_deref()),
                    time: full_time(Some(found.ts), zone_at(found.ts)),
                    text: found.text.clone(),
                }
            })
            .collect();
        Some(Results {
            heading: results_heading(&chat.map(chat_title).unwrap_or_default()),
            summary: results_summary(&self.query, self.searching, self.matches.len()),
            lines,
            current: self
                .current
                .and_then(|index| self.matches.get(index))
                .map(|found| found.id.clone()),
            terms: self.terms(),
        })
    }

    /// Goes to the match with this id, as a click in the results window
    /// does. False when it is not a match.
    pub fn reveal(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        match self.matches.iter().position(|found| found.id == id) {
            Some(index) => {
                self.go_to(index, cx);
                true
            }
            None => false,
        }
    }

    /// Shows the search row for the open chat.
    pub fn open(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.session.read(cx).active_chat().map(str::to_owned) else {
            return;
        };
        self.chat = Some(chat);
        if !self.open {
            self.open = true;
            cx.notify();
        }
    }

    /// Takes the search off: no row, no question, no marks.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.open = false;
        self.chat = None;
        self.query.clear();
        self.matches.clear();
        self.current = None;
        self.searching = false;
        self.token += 1;
        // A match that was being gone to is not gone to any more.
        self.session
            .update(cx, |session, _| session.clear_focus_message());
        cx.notify();
    }

    /// Searches the open chat for `text` and goes to the oldest match.
    pub fn ask(&mut self, text: &str, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.query = text.trim().to_owned();
        self.token += 1;
        let token = self.token;
        self.matches.clear();
        self.current = None;
        let chat = self.chat.clone().filter(|_| !self.query.is_empty());
        self.searching = chat.is_some();
        cx.notify();
        let Some(chat_id) = chat else {
            return;
        };
        let query = self.query.clone();
        let work = self
            .session
            .read(cx)
            .backend()
            .run(move |service| async move {
                // The store finds a fragment of a word, which its index cannot.
                let local = service
                    .history_search_in_chat(&chat_id, &query, LOCAL_LIMIT)
                    .unwrap_or_default();
                let remote = if is_single_word(&query) {
                    let search = MessageSearch {
                        query: Some(query.clone()),
                        chat_ids: vec![chat_id.clone()],
                        paging: Paging {
                            limit: Some(REMOTE_LIMIT),
                            ..Paging::default()
                        },
                        ..MessageSearch::default()
                    };
                    service
                        .messages_search(&search)
                        .await
                        .ok()
                        .and_then(|answer| answer.get("items").and_then(Value::as_array).cloned())
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                let matches = merge(local, &remote, &query);
                // What only Beeper knew is fetched into the store, so the next
                // search finds it there and the thread has what is round it.
                if matches.iter().any(|found| found.remote) {
                    service.history_refresh(&chat_id);
                }
                matches
            });
        cx.spawn(async move |this, cx| {
            let matches = work.await.unwrap_or_default();
            this.update(cx, |this, cx| {
                // A newer search, or another chat, took this one's place.
                if this.token != token {
                    return;
                }
                this.searching = false;
                this.runs += 1;
                // A message deleted on this device has no row to go to.
                let state = this.session.read(cx).state();
                this.matches = matches
                    .into_iter()
                    .filter(|found| !state.is_message_deleted(&found.id))
                    .collect();
                cx.notify();
                if !this.matches.is_empty() {
                    this.go_to(0, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Goes to the next match, or the previous one, round the ends.
    pub fn step(&mut self, back: bool, cx: &mut Context<Self>) {
        if let Some(next) = next_index(self.current, self.matches.len(), if back { -1 } else { 1 })
        {
            self.go_to(next, cx);
        }
    }

    fn go_to(&mut self, index: usize, cx: &mut Context<Self>) {
        let (Some(found), Some(chat_id)) = (self.matches.get(index).cloned(), self.chat.clone())
        else {
            return;
        };
        self.current = Some(index);
        cx.notify();
        let known = self
            .session
            .read(cx)
            .state()
            .messages(&chat_id)
            .iter()
            .any(|message| message.id == found.id);
        if !found.remote || known {
            self.session.update(cx, |session, cx| {
                session.open_chat_at(&chat_id, &found.id, cx)
            });
            return;
        }
        // Only Beeper knows it. The store is given it, and the thread then
        // pages back to it like to any other message.
        let token = self.token;
        let work = self.session.read(cx).backend().run({
            let (chat_id, id) = (chat_id.clone(), found.id.clone());
            move |service| async move {
                let message = service.messages_get(&chat_id, &id).await.ok()?;
                service.history_upsert(&chat_id, &message).ok();
                Some(message)
            }
        });
        cx.spawn(async move |this, cx| {
            let message = work.await.flatten();
            this.update(cx, |this, cx| {
                if this.token != token || this.current != Some(index) {
                    return;
                }
                this.session.update(cx, |session, cx| match message {
                    Some(message) => session.open_chat_at_with(&chat_id, message, cx),
                    None => session.say(MATCH_NOT_LOADED, true, cx),
                });
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui::{AppContext, TestAppContext};

    use super::*;
    use crate::model::message_menu::MATCH_NOT_LOADED;
    use crate::store::live;
    use crate::store::testing::{Fixture, settle, until};
    use crate::store::thread::{ThreadStatus, ThreadStore};

    fn opened(
        cx: &mut TestAppContext,
    ) -> (
        Fixture,
        Entity<Session>,
        Entity<ThreadStore>,
        Entity<ThreadSearch>,
    ) {
        let mut f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let events = f.events.take().unwrap();
        cx.update(|cx| live::pump(events, session.clone(), thread.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        settle(cx, Duration::from_millis(400));
        let search = cx.new(|cx| ThreadSearch::new(session.clone(), cx));
        (f, session, thread, search)
    }

    #[gpui::test]
    fn the_open_chat_is_searched_and_the_thread_goes_to_each_match(cx: &mut TestAppContext) {
        let (f, _session, thread, search) = opened(cx);
        search.update(cx, |s, cx| {
            s.open(cx);
            assert!(s.is_open());
            assert_eq!(s.count_text(), "");
            s.ask(" message 23 ", cx);
            assert_eq!(s.count_text(), "Searching...");
        });
        until(cx, &search, |s| !s.searching());
        let ids: Vec<String> = search.read_with(cx, |s, _| {
            s.matches().iter().map(|m| m.id.clone()).collect()
        });
        // Both words as fragments, oldest first.
        assert_eq!(ids.first().map(String::as_str), Some("m0023"), "{ids:?}");
        assert!(
            ids.contains(&"m0123".to_owned()) && ids.contains(&"m0235".to_owned()),
            "{ids:?}"
        );
        assert!(!ids.contains(&"m0024".to_owned()));
        search.read_with(cx, |s, _| {
            assert_eq!(s.query(), "message 23");
            assert_eq!(s.terms(), ["message", "23"]);
            assert_eq!(s.current(), Some(0));
            assert_eq!(s.count_text(), format!("1 of {}", ids.len()));
        });
        // Several words: Beeper is not asked.
        assert!(f.fake.requests_to("/v1/messages/search").is_empty());
        // The thread pages back to the oldest match and lights it.
        until(cx, &thread, |t| t.lit() == Some("m0023"));
        // Back from the first goes round to the last.
        search.update(cx, |s, cx| s.step(true, cx));
        let last = ids.last().unwrap().clone();
        assert_eq!(
            search.read_with(cx, |s, _| s.current()),
            Some(ids.len() - 1)
        );
        until(cx, &thread, |t| t.lit() == Some(last.as_str()));
        search.update(cx, |s, cx| s.step(false, cx));
        assert_eq!(search.read_with(cx, |s, _| s.current()), Some(0));
        search.update(cx, |s, cx| s.close(cx));
        search.read_with(cx, |s, _| {
            assert!(!s.is_open());
            assert!(s.matches().is_empty());
            assert!(s.terms().is_empty());
            assert_eq!(s.count_text(), "");
        });
    }

    #[gpui::test]
    fn one_word_is_also_asked_of_beeper_for_this_chat_only(cx: &mut TestAppContext) {
        let (f, _session, _thread, search) = opened(cx);
        search.update(cx, |s, cx| {
            s.open(cx);
            s.ask("message", cx);
        });
        until(cx, &search, |s| !s.searching());
        let asked = f.fake.requests_to("/v1/messages/search");
        assert_eq!(asked.len(), 1);
        assert!(
            asked[0]
                .query
                .iter()
                .any(|(name, value)| name == "chatIDs" && value == "c1"),
            "{:?}",
            asked[0].query
        );
        assert!(search.read_with(cx, |s, _| s.matches().len()) >= 20);
        // A blank text takes the matches off and keeps the row.
        search.update(cx, |s, cx| s.ask("  ", cx));
        search.read_with(cx, |s, _| {
            assert!(s.is_open() && s.matches().is_empty() && !s.searching());
        });
    }

    #[gpui::test]
    fn the_search_goes_with_its_chat(cx: &mut TestAppContext) {
        let (_f, _session, thread, search) = opened(cx);
        search.update(cx, |s, cx| {
            s.open(cx);
            s.ask("message 23", cx);
        });
        thread.update(cx, |t, cx| t.open("c2", cx));
        cx.run_until_parked();
        assert!(!search.read_with(cx, |s, _| s.is_open()));
        // The answer for the chat that was left is dropped.
        settle(cx, Duration::from_millis(300));
        assert!(search.read_with(cx, |s, _| s.matches().is_empty()));
        // With no chat open there is nothing to search.
        thread.update(cx, |t, cx| t.close(cx));
        search.update(cx, |s, cx| s.open(cx));
        assert!(!search.read_with(cx, |s, _| s.is_open()));
    }

    #[gpui::test]
    fn a_match_only_beeper_knows_is_fetched_and_shown(cx: &mut TestAppContext) {
        let (f, session, thread, search) = opened(cx);
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        settle(cx, Duration::from_millis(300));
        let ghost = serde_json::json!({"id": "ghost", "chatID": "c2", "text": "a zebra crossed",
            "senderName": "Ana", "timestamp": "2020-01-01T00:00:00Z", "sortKey": "0"});
        f.fake.serve_json(
            "/v1/messages/search",
            serde_json::json!({"items": [ghost.clone()]}),
        );
        // Beeper finds it and then does not give it: said, and nothing moves.
        search.update(cx, |s, cx| {
            s.open(cx);
            s.ask("zebra", cx);
        });
        until(cx, &search, |s| !s.searching());
        assert_eq!(search.read_with(cx, |s, _| s.matches().len()), 1);
        until(cx, &session, |s| {
            s.toast().is_some_and(|t| t.text == MATCH_NOT_LOADED)
        });
        assert_eq!(
            session.read_with(cx, |s, _| s.focus_message("c2").map(str::to_owned)),
            None
        );
        // Now Beeper gives it: the thread shows it, though the store had
        // nothing older to page through.
        f.fake.serve_json("/v1/chats/c2/messages/ghost", ghost);
        search.update(cx, |s, cx| s.ask("zebra ", cx));
        until(cx, &thread, |t| t.lit() == Some("ghost"));
        // Closing the search stops a jump that is still wanted.
        session.update(cx, |s, cx| s.open_chat_at("c2", "never", cx));
        search.update(cx, |s, cx| s.close(cx));
        assert_eq!(
            session.read_with(cx, |s, _| s.focus_message("c2").map(str::to_owned)),
            None
        );
        // A search that is not open asks nothing.
        search.update(cx, |s, cx| s.ask("zebra", cx));
        assert!(search.read_with(cx, |s, _| s.query().is_empty() && s.terms().is_empty()));
    }

    #[gpui::test]
    fn a_message_deleted_on_this_device_is_not_a_match(cx: &mut TestAppContext) {
        let (_f, session, _thread, search) = opened(cx);
        session.update(cx, |s, cx| s.delete_message_here("m0235", cx));
        search.update(cx, |s, cx| {
            s.open(cx);
            s.ask("message 235", cx);
        });
        until(cx, &search, |s| !s.searching());
        assert!(search.read_with(cx, |s, _| s.matches().is_empty()));
        assert_eq!(search.read_with(cx, |s, _| s.count_text()), "No matches");
    }

    #[gpui::test]
    fn the_results_window_lists_the_matches_and_a_click_goes_to_one(cx: &mut TestAppContext) {
        let (_f, _session, thread, search) = opened(cx);
        assert_eq!(search.read_with(cx, |s, cx| s.results(cx)), None);
        search.update(cx, |s, cx| {
            s.open(cx);
            s.ask("message 23", cx);
        });
        let shown = search.read_with(cx, |s, cx| s.results(cx)).unwrap();
        assert_eq!(
            (shown.summary.as_str(), shown.lines.len()),
            ("Searching...", 0)
        );
        assert_eq!(search.read_with(cx, |s, _| s.runs()), 0);
        until(cx, &search, |s| !s.searching());
        assert_eq!(search.read_with(cx, |s, _| s.runs()), 1);
        let shown = search.read_with(cx, |s, cx| s.results(cx)).unwrap();
        assert_eq!(shown.heading, "Sam");
        assert_eq!(
            shown.summary,
            format!("{} matches for \"message 23\"", shown.lines.len())
        );
        assert_eq!(shown.terms, ["message", "23"]);
        assert_eq!(shown.current.as_deref(), Some("m0023"));
        let first = &shown.lines[0];
        assert_eq!(
            (
                first.id.as_str(),
                first.sender.as_str(),
                first.text.as_str()
            ),
            ("m0023", "Sam", "message 23")
        );
        assert!(!first.time.is_empty());
        // A click on a line goes to that match.
        assert!(search.update(cx, |s, cx| s.reveal("m0123", cx)));
        let shown = search.read_with(cx, |s, cx| s.results(cx)).unwrap();
        assert_eq!(shown.current.as_deref(), Some("m0123"));
        until(cx, &thread, |t| t.lit() == Some("m0123"));
        assert!(!search.update(cx, |s, cx| s.reveal("nowhere", cx)));
        // A blank question, or closing, leaves nothing to show.
        search.update(cx, |s, cx| s.ask(" ", cx));
        assert_eq!(search.read_with(cx, |s, cx| s.results(cx)), None);
    }
}
