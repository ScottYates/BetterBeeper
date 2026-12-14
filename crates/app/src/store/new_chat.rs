//! The New chat dialog's state: the account, the search, what is picked,
//! and the create. The rules are in `model::new_chat`.

use bb_core::client::Paging;
use gpui::{Context, Entity};
use std::time::Duration;

use crate::model::new_chat::{self, Contact};
use crate::store::session::Session;

/// What the line under the search box says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Prompt,
    NoAccount,
    Searching,
    Failed,
    Found(usize),
}

pub struct NewChat {
    session: Entity<Session>,
    account: Option<String>,
    query: String,
    status: Status,
    found: Vec<Contact>,
    /// In the order they were picked.
    selected: Vec<Contact>,
    creating: bool,
    /// Counts the searches asked for. An answer to an earlier one is not
    /// shown.
    asked: u64,
}

impl NewChat {
    pub fn new(session: Entity<Session>, cx: &mut Context<Self>) -> Self {
        let account = new_chat::first_account(session.read(cx).state().accounts());
        cx.observe(&session, |this, session, cx| {
            let creating = session.read(cx).creating_chat();
            if this.creating != creating {
                this.creating = creating;
                cx.notify();
            }
        })
        .detach();
        Self {
            session,
            account,
            query: String::new(),
            status: Status::Prompt,
            found: Vec::new(),
            selected: Vec::new(),
            creating: false,
            asked: 0,
        }
    }

    pub fn account(&self) -> Option<&str> {
        self.account.as_deref()
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    pub fn status_text(&self) -> String {
        match &self.status {
            Status::Prompt => new_chat::PROMPT.to_owned(),
            Status::NoAccount => new_chat::NO_ACCOUNT.to_owned(),
            Status::Searching => new_chat::SEARCHING.to_owned(),
            Status::Failed => new_chat::FAILED.to_owned(),
            Status::Found(0) => new_chat::NONE.to_owned(),
            Status::Found(count) => new_chat::count_text(*count),
        }
    }

    pub fn found(&self) -> &[Contact] {
        &self.found
    }

    pub fn selected(&self) -> &[Contact] {
        &self.selected
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selected.iter().any(|contact| contact.id == id)
    }

    pub fn creating(&self) -> bool {
        self.creating
    }

    /// Whether the Start chat button does anything.
    pub fn can_create(&self) -> bool {
        !self.creating && !self.selected.is_empty()
    }

    /// Picks the account contacts are searched in, and searches it.
    pub fn set_account(&mut self, account_id: &str, cx: &mut Context<Self>) {
        if self.account.as_deref() == Some(account_id) {
            return;
        }
        self.account = Some(account_id.to_owned());
        // What was found and picked belongs to the account that was left.
        // The Electron app keeps both, and would then ask one account for
        // a chat with another account's contacts.
        self.asked += 1;
        self.found.clear();
        self.selected.clear();
        self.status = Status::Prompt;
        cx.notify();
        if !self.query.is_empty() {
            self.search(cx);
        }
    }

    /// What is typed in the search box. The search runs when the typing
    /// has rested.
    pub fn set_query(&mut self, text: &str, cx: &mut Context<Self>) {
        self.query = text.trim().to_owned();
        self.asked += 1;
        let asked = self.asked;
        cx.notify();
        if self.query.is_empty() {
            self.status = Status::Prompt;
            self.found.clear();
            return;
        }
        let rest = cx
            .background_executor()
            .timer(Duration::from_millis(new_chat::REST_MS));
        cx.spawn(async move |this, cx| {
            rest.await;
            this.update(cx, |this, cx| {
                if this.asked == asked {
                    this.search(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let Some(account) = self.account.clone().filter(|id| !id.is_empty()) else {
            self.status = Status::NoAccount;
            cx.notify();
            return;
        };
        self.status = Status::Searching;
        cx.notify();
        let (asked, query) = (self.asked, self.query.clone());
        let work = self
            .session
            .read(cx)
            .backend()
            .run(move |service| async move {
                let paging = Paging {
                    limit: Some(new_chat::LIMIT),
                    ..Paging::default()
                };
                service.contacts_list(&account, Some(&query), &paging).await
            });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| {
                if this.asked != asked {
                    return;
                }
                match answer {
                    Some(Ok(answer)) => {
                        this.found = new_chat::contacts(&answer);
                        this.status = Status::Found(this.found.len());
                    }
                    _ => this.status = Status::Failed,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Picks a found contact, or lets it go.
    pub fn toggle(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(at) = self.selected.iter().position(|contact| contact.id == id) {
            self.selected.remove(at);
        } else if let Some(contact) = self.found.iter().find(|contact| contact.id == id) {
            self.selected.push(contact.clone());
        } else {
            return;
        }
        cx.notify();
    }

    /// Start chat: has Beeper create the chat and opens it.
    pub fn create(&mut self, cx: &mut Context<Self>) {
        if !self.can_create() {
            return;
        }
        let Some(request) =
            new_chat::request(self.account.as_deref().unwrap_or(""), &self.selected)
        else {
            return;
        };
        self.creating = true;
        cx.notify();
        // The session does the asking, so the answer is told even when
        // this dialog has been closed by then.
        self.session
            .update(cx, |session, cx| session.create_chat(request, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::testing::{Fixture, until, until_true};
    use gpui::{AppContext as _, TestAppContext};
    use serde_json::json;

    fn opened(cx: &mut TestAppContext) -> (Fixture, Entity<Session>, Entity<NewChat>) {
        let f = Fixture::signed_in(cx);
        f.fake.seed_account(
            json!({"accountID": "wa-1", "network": "WhatsApp", "status": "connected"}),
        );
        f.fake.seed_account(
            json!({"accountID": "sig-1", "network": "Signal", "status": "connected"}),
        );
        for (id, name) in [("@ana:x", "Ana"), ("@anton:x", "Anton"), ("@bo:x", "Bo")] {
            f.fake.seed_contact(json!({"id": id, "fullName": name}));
        }
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.state().chat_list().len() == 2
                && s.state().accounts().iter().any(|a| a.account_id == "wa-1")
        });
        let dialog = cx.new(|cx| NewChat::new(session.clone(), cx));
        (f, session, dialog)
    }

    /// The creates Beeper was asked for.
    fn creates(f: &Fixture) -> Vec<bb_core::testing::fake_beeper::RecordedRequest> {
        f.fake
            .requests_to("/v1/chats")
            .into_iter()
            .filter(|request| request.method == "POST")
            .collect()
    }

    /// Lets the rest after typing pass, on the test's clock.
    fn rest(cx: &mut TestAppContext) {
        cx.executor()
            .advance_clock(Duration::from_millis(new_chat::REST_MS + 50));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn typing_searches_the_account_once_the_typing_has_rested(cx: &mut TestAppContext) {
        let (f, _session, dialog) = opened(cx);
        let searches = || {
            f.fake
                .requests()
                .iter()
                .filter(|request| request.path.ends_with("/contacts/list"))
                .count()
        };
        let before = searches();
        dialog.update(cx, |d, cx| {
            assert_eq!(d.status_text(), new_chat::PROMPT);
            d.set_query("a", cx);
            d.set_query("an", cx);
        });
        cx.run_until_parked();
        assert_eq!(searches(), before, "not before the typing has rested");
        rest(cx);
        until(cx, &dialog, |d| matches!(d.status(), Status::Found(_)));
        assert_eq!(searches(), before + 1, "one search for the two letters");
        dialog.read_with(cx, |d, _| {
            let names: Vec<&str> = d.found().iter().map(|c| c.title.as_str()).collect();
            assert_eq!(names, ["Ana", "Anton"]);
            assert_eq!(d.status_text(), "2 contacts");
        });
        let asked = f
            .fake
            .requests()
            .into_iter()
            .rfind(|request| request.path.ends_with("/contacts/list"))
            .unwrap();
        // The account the dialog started on: the first connected one.
        assert_eq!(
            dialog
                .read_with(cx, |d, _| d.account().map(str::to_owned))
                .as_deref(),
            Some("signal-1")
        );
        assert!(asked.path.contains("/accounts/signal-1/"), "{}", asked.path);
        assert_eq!(
            asked
                .query
                .iter()
                .find(|(key, _)| key == "limit")
                .map(|(_, value)| value.as_str()),
            Some("40")
        );

        // Nothing matched.
        dialog.update(cx, |d, cx| d.set_query("zzz", cx));
        rest(cx);
        until(cx, &dialog, |d| d.status() == &Status::Found(0));
        assert_eq!(dialog.read_with(cx, |d, _| d.status_text()), new_chat::NONE);
        // An emptied box goes back to the prompt at once and asks nothing.
        let count = searches();
        dialog.update(cx, |d, cx| {
            d.set_query("  ", cx);
            assert_eq!(d.status(), &Status::Prompt);
            assert!(d.found().is_empty());
        });
        rest(cx);
        assert_eq!(searches(), count);
    }

    #[gpui::test]
    fn a_search_that_fails_says_so(cx: &mut TestAppContext) {
        let (f, _session, dialog) = opened(cx);
        f.fake
            .fail_next_on("GET", "/contacts/list", 500, json!({"error": "no"}));
        dialog.update(cx, |d, cx| d.set_query("an", cx));
        rest(cx);
        until(cx, &dialog, |d| d.status() == &Status::Failed);
        assert_eq!(
            dialog.read_with(cx, |d, _| d.status_text()),
            new_chat::FAILED
        );
    }

    #[gpui::test]
    fn picked_contacts_stay_picked_across_searches(cx: &mut TestAppContext) {
        let (_f, _session, dialog) = opened(cx);
        dialog.update(cx, |d, cx| d.set_query("an", cx));
        rest(cx);
        until(cx, &dialog, |d| matches!(d.status(), Status::Found(2)));
        dialog.update(cx, |d, cx| {
            assert!(!d.can_create());
            d.toggle("@ana:x", cx);
            d.toggle("@anton:x", cx);
            d.toggle("@ana:x", cx);
            d.toggle("nobody", cx);
            assert!(d.is_selected("@anton:x") && !d.is_selected("@ana:x"));
            assert!(d.can_create());
            d.set_query("bo", cx);
        });
        rest(cx);
        until(cx, &dialog, |d| matches!(d.status(), Status::Found(1)));
        dialog.update(cx, |d, cx| {
            d.toggle("@bo:x", cx);
            let picked: Vec<&str> = d.selected().iter().map(|c| c.id.as_str()).collect();
            assert_eq!(picked, ["@anton:x", "@bo:x"]);
        });
    }

    #[gpui::test]
    fn start_chat_creates_the_chat_closes_the_dialog_and_opens_it(cx: &mut TestAppContext) {
        let (f, session, dialog) = opened(cx);
        session.update(cx, |s, cx| s.open_new_chat(cx));
        dialog.update(cx, |d, cx| {
            d.set_account("sig-1", cx);
            d.set_query("an", cx);
        });
        rest(cx);
        until(cx, &dialog, |d| matches!(d.status(), Status::Found(2)));
        dialog.update(cx, |d, cx| {
            d.toggle("@ana:x", cx);
            d.toggle("@anton:x", cx);
            d.create(cx);
            assert!(d.creating() && !d.can_create());
            // A second press while it runs asks nothing more.
            d.create(cx);
        });
        until_true(cx, "the chat was asked for", || !creates(&f).is_empty());
        until(cx, &session, |s| !s.new_chat_open());
        let asked = creates(&f);
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].body["accountID"], "sig-1");
        assert_eq!(asked[0].body["type"], "group");
        assert_eq!(
            asked[0].body["participantIDs"],
            json!(["@ana:x", "@anton:x"])
        );
        assert_eq!(asked[0].body["title"], "Ana, Anton");
        session.read_with(cx, |s, _| {
            let id = s.active_chat().expect("the new chat is open").to_owned();
            assert!(id.starts_with("!created-"), "{id}");
            assert!(s.state().chat(&id).is_some());
            let toast = s.toast().expect("a toast");
            assert_eq!(
                (toast.text.as_str(), toast.error),
                (new_chat::CREATED, false)
            );
        });
    }

    #[gpui::test]
    fn a_create_that_fails_says_why_and_can_be_tried_again(cx: &mut TestAppContext) {
        let (f, session, dialog) = opened(cx);
        session.update(cx, |s, cx| s.open_new_chat(cx));
        dialog.update(cx, |d, cx| d.set_query("bo", cx));
        rest(cx);
        until(cx, &dialog, |d| matches!(d.status(), Status::Found(1)));
        f.fake
            .fail_next_on("POST", "/v1/chats", 500, json!({"error": "no"}));
        dialog.update(cx, |d, cx| {
            d.toggle("@bo:x", cx);
            d.create(cx);
        });
        until(cx, &dialog, |d| !d.creating());
        session.read_with(cx, |s, _| {
            assert!(s.new_chat_open(), "the dialog stays");
            assert!(s.toast().is_some_and(|toast| toast.error));
        });
        assert!(dialog.read_with(cx, |d, _| d.can_create()));
        assert_eq!(creates(&f).len(), 1);
    }

    #[gpui::test]
    fn another_account_drops_what_was_found_and_picked_and_searches_again(cx: &mut TestAppContext) {
        let (f, _session, dialog) = opened(cx);
        dialog.update(cx, |d, cx| d.set_query("an", cx));
        rest(cx);
        until(cx, &dialog, |d| matches!(d.status(), Status::Found(2)));
        dialog.update(cx, |d, cx| {
            d.toggle("@ana:x", cx);
            // The contacts found and picked belong to the account they
            // were searched in.
            d.set_account("wa-1", cx);
            assert!(d.found().is_empty() && d.selected().is_empty());
            assert!(!d.can_create());
            assert_eq!(d.status(), &Status::Searching);
        });
        until(cx, &dialog, |d| matches!(d.status(), Status::Found(2)));
        let last = f
            .fake
            .requests()
            .into_iter()
            .rfind(|request| request.path.ends_with("/contacts/list"))
            .unwrap();
        assert!(last.path.contains("/accounts/wa-1/"), "{}", last.path);
        // The same account again changes nothing.
        dialog.update(cx, |d, cx| {
            d.toggle("@ana:x", cx);
            d.set_account("wa-1", cx);
            assert!(d.is_selected("@ana:x"));
        });
    }

    #[gpui::test]
    fn a_chat_asked_for_is_reported_even_when_the_dialog_was_closed(cx: &mut TestAppContext) {
        let (f, session, dialog) = opened(cx);
        session.update(cx, |s, cx| {
            s.set_active_chat(Some("c1".to_owned()), cx);
            s.open_new_chat(cx);
        });
        dialog.update(cx, |d, cx| d.set_query("bo", cx));
        rest(cx);
        until(cx, &dialog, |d| matches!(d.status(), Status::Found(1)));
        dialog.update(cx, |d, cx| {
            d.toggle("@bo:x", cx);
            d.create(cx);
        });
        // Closed before the answer, and the dialog's state is let go, as
        // the window does.
        session.update(cx, |s, cx| s.close_new_chat(cx));
        drop(dialog);
        until_true(cx, "the chat was asked for", || !creates(&f).is_empty());
        until(cx, &session, |s| s.toast().is_some());
        session.read_with(cx, |s, _| {
            assert_eq!(s.toast().unwrap().text, new_chat::CREATED);
            assert!(
                s.state()
                    .chat_list()
                    .iter()
                    .any(|chat| chat.id.starts_with("!created-"))
            );
            // The reader has moved on: the chat on show stays.
            assert_eq!(s.active_chat(), Some("c1"));
            assert!(!s.creating_chat());
        });
    }
}
