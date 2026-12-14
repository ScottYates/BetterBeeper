//! Sharing a message with other chats: what is picked, the run, and what
//! came of it. The rules are in the core (`share`, `share_queue`); this
//! follows `openSharePicker` in the Electron app's `modals.js`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bb_core::client::SendMessage;
use bb_core::model::{Attachment, Chat, Message};
use bb_core::service::Service;
use bb_core::share::{
    Payload, can_share, chat_display_name, partition_shareable, share_notice, share_queue,
    share_text, shareable_chats,
};
use bb_core::share_queue::{
    Outcome, OutcomeState, PlanEntry, ShareIo, Target, TargetKind, build_plan, chat_target,
    contact_target, deliver_plan, ordered_targets, plan_send_count, retryable_targets, run_summary,
    selection_summary, sent_summary, target_key, toggle_selection, unsent_targets,
};
use gpui::{Context, Entity};
use serde_json::Value;

use crate::model::share::{
    CONTACT_LIMIT, CONTACT_REST_MS, NOTHING_TO_SEND, SOME_DID_NOT_GO, STOPPING_TEXT, contact_sub,
    files_line, from_line, list_summary, merge_outcomes, send_label, state_text,
};
use crate::store::session::Session;

/// A chat that can be picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareRow {
    pub key: String,
    pub title: String,
    /// The network, under the title.
    pub sub: String,
    pub selected: bool,
}

/// A destination of the run and how its send went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunRow {
    pub label: String,
    pub state: OutcomeState,
    pub text: String,
}

struct Io {
    service: Service,
    stop: Arc<AtomicBool>,
    /// The account each contact was found in, by the contact's key. A
    /// chat with a contact is started there.
    accounts: std::collections::HashMap<String, String>,
}

impl ShareIo for Io {
    fn should_stop(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    async fn resolve_chat(&self, entry: &PlanEntry) -> Result<String, String> {
        // No chat to send into: the run says Beeper returned none.
        let Some(account) = self
            .accounts
            .get(&entry.key)
            .filter(|_| entry.kind == TargetKind::Contact)
        else {
            return Ok(String::new());
        };
        // The chat is started empty and the message is sent into it like
        // into any other. Beeper takes an opening message with a new chat,
        // but with an attachment first the text would then go out twice.
        let request = bb_core::client::CreateChat {
            account_id: account.clone(),
            chat_type: "single".to_owned(),
            participant_ids: vec![entry.id.clone()],
            title: None,
            message_text: None,
        };
        let created = self
            .service
            .chats_create(&request)
            .await
            .map_err(|error| error.to_string())?;
        Ok(crate::model::new_chat::created_id(&created).unwrap_or_default())
    }

    async fn reupload(&self, attachment: &Attachment) -> Result<Value, String> {
        self.service
            .assets_reupload(attachment)
            .await
            .map_err(|error| error.to_string())
            .and_then(crate::model::share::checked_upload)
    }

    async fn send(
        &self,
        chat_id: &str,
        text: Option<&str>,
        attachment: Option<Value>,
    ) -> Result<(), String> {
        let message = SendMessage {
            text: text.map(str::to_owned),
            reply_to_message_id: None,
            attachment,
        };
        self.service
            .messages_send(chat_id, &message)
            .await
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

pub struct ShareStore {
    session: Entity<Session>,
    message: Message,
    source: Option<Chat>,
    text: String,
    query: String,
    selected: Vec<String>,
    /// The contacts the search found, each with the line under its name.
    contacts: Vec<(Target, String)>,
    /// Every contact found so far: one that was ticked stays a
    /// destination when the search moves on.
    known_contacts: Vec<Target>,
    /// The account each known contact was found in, by its key.
    contact_accounts: std::collections::HashMap<String, String>,
    contacts_searching: bool,
    /// Counts the contact searches. An answer to an earlier one is not
    /// shown.
    contacts_asked: u64,
    /// The destinations of the run so far, in the order they were shown.
    run: Vec<(String, String)>,
    outcomes: Vec<Outcome>,
    running: bool,
    busy: bool,
    stop: Arc<AtomicBool>,
    complaint: bool,
}

impl ShareStore {
    pub fn new(session: Entity<Session>, message: Message, source: Option<Chat>) -> Self {
        let text = bb_core::entities::decode_entities(&share_text(&message));
        ShareStore {
            session,
            message,
            source,
            text,
            query: String::new(),
            selected: Vec::new(),
            contacts: Vec::new(),
            known_contacts: Vec::new(),
            contact_accounts: Default::default(),
            contacts_searching: false,
            contacts_asked: 0,
            run: Vec::new(),
            outcomes: Vec::new(),
            running: false,
            busy: false,
            stop: Arc::new(AtomicBool::new(false)),
            complaint: false,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if !self.busy && self.text != text {
            self.text = text.to_owned();
            self.complaint = false;
            cx.notify();
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn set_query(&mut self, query: &str, cx: &mut Context<Self>) {
        if self.busy || self.query == query {
            return;
        }
        self.query = query.to_owned();
        cx.notify();
        // Contacts only once there is something to search for: everyone
        // Beeper has synced is a long list nobody asked to scroll.
        self.contacts_asked += 1;
        let asked = self.contacts_asked;
        self.contacts.clear();
        let wanted = self.query.trim().to_owned();
        let account =
            crate::model::new_chat::first_account(self.session.read(cx).state().accounts());
        let Some(account) = account.filter(|_| !wanted.is_empty()) else {
            self.contacts_searching = false;
            return;
        };
        self.contacts_searching = true;
        let rest = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(CONTACT_REST_MS));
        let backend = self.session.read(cx).backend().clone();
        cx.spawn(async move |this, cx| {
            rest.await;
            // Typed on in the meantime: that typing asks for itself.
            if this
                .read_with(cx, |this, _| this.contacts_asked != asked)
                .unwrap_or(true)
            {
                return;
            }
            let searched = account.clone();
            let answer = backend
                .run(move |service| async move {
                    let paging = bb_core::client::Paging {
                        limit: Some(CONTACT_LIMIT),
                        ..Default::default()
                    };
                    service
                        .contacts_list(&account, Some(&wanted), &paging)
                        .await
                })
                .await;
            this.update(cx, |this, cx| {
                if this.contacts_asked != asked {
                    return;
                }
                this.contacts_searching = false;
                cx.notify();
                let items = match &answer {
                    Some(Ok(answer)) => answer
                        .get("items")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default(),
                    // A search that failed is said, not shown as "nothing
                    // matched" alone.
                    Some(Err(error)) => {
                        let text = error.to_string();
                        this.session
                            .update(cx, |session, cx| session.say(text, true, cx));
                        Vec::new()
                    }
                    None => Vec::new(),
                };
                for item in items {
                    let Ok(contact) = serde_json::from_value::<bb_core::model::Participant>(item)
                    else {
                        continue;
                    };
                    let filled =
                        |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
                    let label = filled(&contact.full_name)
                        .or_else(|| filled(&contact.username))
                        .or_else(|| filled(&contact.phone_number))
                        .unwrap_or_else(|| "Contact".to_owned());
                    let target = contact_target(&contact, Some(&label));
                    if target.id.is_empty() {
                        continue;
                    }
                    let detail = filled(&contact.username)
                        .or_else(|| filled(&contact.phone_number))
                        .or_else(|| filled(&contact.email))
                        .unwrap_or_default();
                    let key = target_key(&target);
                    if !this
                        .known_contacts
                        .iter()
                        .any(|known| target_key(known) == key)
                    {
                        this.known_contacts.push(target.clone());
                    }
                    this.contact_accounts.insert(key, searched.clone());
                    this.contacts.push((target, contact_sub(&detail)));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Who the message is from and where.
    pub fn from_line(&self) -> String {
        from_line(
            self.message.sender_name.as_deref().unwrap_or_default(),
            &self
                .source
                .as_ref()
                .map(chat_display_name)
                .unwrap_or_default(),
        )
    }

    pub fn files_line(&self) -> Option<String> {
        let names: Vec<String> = self
            .message
            .attachments
            .iter()
            .map(|attachment| attachment.file_name.clone().unwrap_or_default())
            .collect();
        files_line(&names)
    }

    /// How many messages each person gets, when it is more than one.
    pub fn notice(&self) -> String {
        share_notice(&self.outgoing(), Some(self.text.trim()))
    }

    /// The message as it would go out: the text from the box, the files
    /// of the original.
    fn outgoing(&self) -> Message {
        let mut message = self.message.clone();
        message.text = Some(self.text.trim().to_owned());
        message.is_deleted = false;
        message
    }

    /// What would be sent to each destination, or nothing when there is
    /// neither text nor a file.
    fn queue(&self) -> Option<Vec<Payload>> {
        let outgoing = self.outgoing();
        can_share(&outgoing).then(|| share_queue(&outgoing, Some(self.text.trim())))
    }

    /// The chats that can be picked, and how many read-only ones were
    /// left out.
    fn candidates(&self, cx: &gpui::App) -> (Vec<Chat>, usize) {
        let state = self.session.read(cx).state();
        let source = self
            .source
            .as_ref()
            .map(|chat| chat.id.as_str())
            .unwrap_or_default();
        let list = shareable_chats(
            state.chat_list(),
            source,
            &self.query,
            |chat| state.is_pinned(chat),
            |chat| state.is_archived(chat),
        );
        let (writable, read_only) = partition_shareable(&list);
        (writable.into_iter().cloned().collect(), read_only.len())
    }

    fn targets(&self, cx: &gpui::App) -> Vec<Target> {
        // Every chat, not only those the search shows: a chat ticked
        // before the search was narrowed stays a destination.
        let state = self.session.read(cx).state();
        state
            .chat_list()
            .iter()
            .map(|chat| chat_target(chat, Some(&chat_display_name(chat))))
            .chain(self.known_contacts.iter().cloned())
            .collect()
    }

    fn chosen(&self, cx: &gpui::App) -> Vec<Target> {
        let targets = self.targets(cx);
        ordered_targets(&targets, &self.selected)
            .into_iter()
            .cloned()
            .collect()
    }

    pub fn rows(&self, cx: &gpui::App) -> Vec<ShareRow> {
        self.candidates(cx)
            .0
            .iter()
            .map(|chat| {
                let key = target_key(&chat_target(chat, None));
                ShareRow {
                    selected: self.selected.contains(&key),
                    key,
                    title: chat_display_name(chat),
                    sub: chat.network.clone().unwrap_or_default(),
                }
            })
            .collect()
    }

    /// The contacts the search found. Ticking one starts a chat with it
    /// when the run reaches it.
    pub fn contact_rows(&self) -> Vec<ShareRow> {
        self.contacts
            .iter()
            .map(|(target, sub)| {
                let key = target_key(target);
                ShareRow {
                    selected: self.selected.contains(&key),
                    key,
                    title: target.label.clone(),
                    sub: sub.clone(),
                }
            })
            .collect()
    }

    /// Whether contacts are being searched for.
    pub fn contacts_searching(&self) -> bool {
        self.contacts_searching
    }

    /// The line under the list.
    pub fn list_summary(&self, cx: &gpui::App) -> String {
        let (chats, read_only) = self.candidates(cx);
        list_summary(
            chats.len(),
            self.contact_rows().len(),
            read_only,
            self.query.trim(),
        )
    }

    pub fn toggle(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.selected = toggle_selection(&self.selected, key);
        cx.notify();
    }

    pub fn selected(&self) -> &[String] {
        &self.selected
    }

    /// The line that says how much will be sent, or why nothing can be.
    pub fn selection_line(&self, cx: &gpui::App) -> String {
        match self.queue() {
            None => NOTHING_TO_SEND.to_owned(),
            Some(queue) => {
                let chosen = self.chosen(cx);
                selection_summary(chosen.len(), plan_send_count(&build_plan(&chosen, &queue)))
            }
        }
    }

    pub fn send_label(&self, cx: &gpui::App) -> String {
        let labels: Vec<String> = self.chosen(cx).into_iter().map(|t| t.label).collect();
        send_label(&labels)
    }

    pub fn can_send(&self, cx: &gpui::App) -> bool {
        !self.busy && self.queue().is_some() && !self.chosen(cx).is_empty()
    }

    /// Whether Send was pressed with nothing to send.
    pub fn complaint(&self) -> bool {
        self.complaint
    }

    /// Whether a run has been started: the picker gives way to the list
    /// of destinations.
    pub fn running(&self) -> bool {
        self.running
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    pub fn run_rows(&self) -> Vec<RunRow> {
        self.run
            .iter()
            .map(
                |(key, label)| match self.outcomes.iter().find(|o| &o.key == key) {
                    Some(outcome) if !self.busy || outcome.state == OutcomeState::Sent => RunRow {
                        label: label.clone(),
                        state: outcome.state,
                        text: state_text(outcome),
                    },
                    _ => RunRow {
                        label: label.clone(),
                        state: OutcomeState::Waiting,
                        text: "Waiting".to_owned(),
                    },
                },
            )
            .collect()
    }

    /// The line under the run: what did not go, or that it is stopping.
    pub fn run_line(&self) -> String {
        if self.busy && self.stop.load(Ordering::SeqCst) {
            return STOPPING_TEXT.to_owned();
        }
        if self.busy {
            return String::new();
        }
        run_summary(&self.outcomes)
    }

    pub fn failed(&self) -> usize {
        self.count(OutcomeState::Failed)
    }

    pub fn stopped(&self) -> usize {
        self.count(OutcomeState::Stopped)
    }

    fn count(&self, state: OutcomeState) -> usize {
        if self.busy {
            return 0;
        }
        self.outcomes.iter().filter(|o| o.state == state).count()
    }

    /// Sends to everyone ticked.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(queue) = self.queue() else {
            self.complaint = true;
            cx.notify();
            return;
        };
        let chosen = self.chosen(cx);
        if chosen.is_empty() {
            return;
        }
        self.run.clear();
        self.outcomes.clear();
        self.deliver(build_plan(&chosen, &queue), cx);
    }

    /// Sends again to those that failed, only what did not go.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let left = retryable_targets(&self.outcomes);
        if !left.is_empty() {
            self.deliver(build_plan(&left, &[]), cx);
        }
    }

    /// Sends to those a Stop left out.
    pub fn send_stopped(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let stopped: Vec<&str> = self
            .outcomes
            .iter()
            .filter(|o| o.state == OutcomeState::Stopped)
            .map(|o| o.key.as_str())
            .collect();
        let left: Vec<Target> = unsent_targets(&self.outcomes)
            .into_iter()
            .filter(|target| stopped.contains(&target_key(target).as_str()))
            .collect();
        if !left.is_empty() {
            self.deliver(build_plan(&left, &[]), cx);
        }
    }

    /// Stops after the destination that is being sent to.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            self.stop.store(true, Ordering::SeqCst);
            cx.notify();
        }
    }

    fn deliver(&mut self, plan: Vec<PlanEntry>, cx: &mut Context<Self>) {
        self.busy = true;
        self.running = true;
        self.stop = Arc::new(AtomicBool::new(false));
        for entry in &plan {
            if !self.run.iter().any(|(key, _)| key == &entry.key) {
                self.run.push((entry.key.clone(), entry.label.clone()));
            }
        }
        cx.notify();
        let stop = self.stop.clone();
        let accounts = self.contact_accounts.clone();
        let started_chats = plan.iter().any(|entry| entry.kind == TargetKind::Contact);
        let work = self
            .session
            .read(cx)
            .backend()
            .run(move |service| async move {
                deliver_plan(
                    &plan,
                    &Io {
                        service,
                        stop,
                        accounts,
                    },
                )
                .await
            });
        cx.spawn(async move |this, cx| {
            let outcomes = work.await.unwrap_or_default();
            this.update(cx, |this, cx| {
                this.outcomes = merge_outcomes(&this.outcomes, &outcomes);
                this.busy = false;
                cx.notify();
                let (failed, stopped) = (this.failed(), this.stopped());
                let outcomes = this.outcomes.clone();
                this.session.update(cx, |session, cx| {
                    // Chats that were started are fetched into the list.
                    if started_chats {
                        session.load_chats(cx);
                    }
                    if failed == 0 && stopped == 0 {
                        // All of it went: the dialog closes and a toast
                        // says where to.
                        session.close_share(cx);
                        session.say(sent_summary(&outcomes), false, cx);
                    } else {
                        let line = run_summary(&outcomes);
                        session.say(
                            if line.is_empty() {
                                SOME_DID_NOT_GO.to_owned()
                            } else {
                                line
                            },
                            true,
                            cx,
                        );
                    }
                });
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext, TestAppContext};
    use serde_json::json;

    use super::*;
    use crate::model::share::NOTHING_TO_SEND;
    use crate::store::testing::{Fixture, settle, until, until_true};

    /// Signed in with the two fixture chats and two more, sharing a
    /// message of the group chat.
    fn sharing(cx: &mut TestAppContext) -> (Fixture, Entity<Session>, Entity<ShareStore>) {
        let f = Fixture::signed_in(cx);
        f.fake.seed_chat(
            json!({"id": "c3", "title": "Ana", "type": "single", "network": "Signal",
            "lastActivity": "2026-01-02T00:00:00Z"}),
        );
        f.fake.seed_chat(
            json!({"id": "c4", "title": "Announcements", "type": "group", "isReadOnly": true,
            "lastActivity": "2026-01-01T00:00:00Z"}),
        );
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 4);
        let (message, source) = session.read_with(cx, |s, _| {
            let message: Message = serde_json::from_value(json!({
                "id": "m1", "chatID": "c2", "senderName": "Tom", "text": "Tom &amp; Ana: here is the map"
            }))
            .unwrap();
            (message, s.state().chat("c2").cloned())
        });
        session.update(cx, |s, cx| {
            s.open_share(message.clone(), source.clone(), cx)
        });
        let share = cx.new(|_| ShareStore::new(session.clone(), message, source));
        (f, session, share)
    }

    fn posts(f: &Fixture, chat: &str) -> Vec<Value> {
        f.fake
            .requests_to(&format!("/v1/chats/{chat}/messages"))
            .into_iter()
            .filter(|r| r.method == "POST")
            .map(|r| r.body)
            .collect()
    }

    #[gpui::test]
    fn the_list_leaves_out_the_source_and_read_only_chats_and_follows_the_search(
        cx: &mut TestAppContext,
    ) {
        let (_f, _session, share) = sharing(cx);
        let titles = |cx: &mut TestAppContext| {
            share.read_with(cx, |s, cx| {
                s.rows(cx).into_iter().map(|r| r.title).collect::<Vec<_>>()
            })
        };
        let all = titles(cx);
        assert_eq!(all.len(), 2, "{all:?}");
        assert!(all.contains(&"Ana".to_owned()));
        assert!(!all.contains(&"Announcements".to_owned()));
        assert_eq!(
            share.read_with(cx, |s, cx| s.list_summary(cx)),
            "2 chats. 1 read-only chat left out - they cannot receive messages."
        );
        share.update(cx, |s, cx| s.set_query("an", cx));
        assert_eq!(titles(cx), ["Ana"]);
        share.update(cx, |s, cx| s.set_query("zzz", cx));
        assert!(titles(cx).is_empty());
        assert_eq!(
            share.read_with(cx, |s, cx| s.list_summary(cx)),
            "Nothing matched \"zzz\"."
        );
        // The text starts as the message reads, and the lines say whose it is.
        assert_eq!(
            share.read_with(cx, |s, _| s.text().to_owned()),
            "Tom & Ana: here is the map"
        );
        assert!(
            share
                .read_with(cx, |s, _| s.from_line())
                .starts_with("From Tom in ")
        );
        assert_eq!(share.read_with(cx, |s, _| s.files_line()), None);
    }

    #[gpui::test]
    fn ticking_says_who_and_how_much_and_a_tick_survives_a_narrower_search(
        cx: &mut TestAppContext,
    ) {
        let (_f, _session, share) = sharing(cx);
        assert!(!share.read_with(cx, |s, cx| s.can_send(cx)));
        assert_eq!(share.read_with(cx, |s, cx| s.send_label(cx)), "Send");
        share.update(cx, |s, cx| s.toggle("chat:c3", cx));
        assert_eq!(share.read_with(cx, |s, cx| s.send_label(cx)), "Send to Ana");
        assert_eq!(
            share.read_with(cx, |s, cx| s.selection_line(cx)),
            "1 selected - 1 message will be sent."
        );
        share.update(cx, |s, cx| {
            s.set_query("sam", cx);
            s.toggle("chat:c1", cx);
        });
        assert_eq!(
            share.read_with(cx, |s, cx| s.send_label(cx)),
            "Send to 2 people"
        );
        assert!(share.read_with(cx, |s, cx| s.can_send(cx)));
        assert!(share.read_with(cx, |s, cx| s.rows(cx).iter().all(|r| r.selected)));
        share.update(cx, |s, cx| s.toggle("chat:c3", cx));
        assert_eq!(
            share.read_with(cx, |s, _| s.selected().to_vec()),
            ["chat:c1"]
        );
    }

    #[gpui::test]
    fn sending_goes_to_each_ticked_chat_closes_the_dialog_and_says_so(cx: &mut TestAppContext) {
        let (f, session, share) = sharing(cx);
        share.update(cx, |s, cx| {
            s.set_text("Tom & Ana: here is the map, edited", cx);
            s.toggle("chat:c3", cx);
            s.toggle("chat:c1", cx);
            s.start(cx);
            assert!(s.busy() && s.running());
            assert_eq!(s.run_rows().len(), 2);
            assert!(s.run_rows().iter().all(|r| r.text == "Waiting"));
        });
        until(cx, &session, |s| s.share().is_none());
        assert_eq!(posts(&f, "c3").len(), 1);
        assert_eq!(
            posts(&f, "c3")[0]["text"],
            "Tom & Ana: here is the map, edited"
        );
        assert_eq!(posts(&f, "c1").len(), 1);
        assert!(posts(&f, "c2").is_empty());
        assert_eq!(
            session.read_with(cx, |s, _| s.toast().map(|t| (t.text.clone(), t.error))),
            Some(("Shared to 2 people as 2 messages".into(), false))
        );
    }

    #[gpui::test]
    fn nothing_to_send_is_said_and_sends_nothing(cx: &mut TestAppContext) {
        let (f, session, share) = sharing(cx);
        share.update(cx, |s, cx| {
            s.toggle("chat:c3", cx);
            s.set_text("   ", cx);
            assert!(!s.can_send(cx));
            assert_eq!(s.selection_line(cx), NOTHING_TO_SEND);
            s.start(cx);
            assert!(s.complaint());
            assert!(!s.busy() && !s.running());
        });
        settle(cx, std::time::Duration::from_millis(150));
        assert!(posts(&f, "c3").is_empty());
        assert!(session.read_with(cx, |s, _| s.share().is_some()));
    }

    #[gpui::test]
    fn a_failure_keeps_the_dialog_open_and_a_retry_sends_only_what_did_not_go(
        cx: &mut TestAppContext,
    ) {
        let (f, session, share) = sharing(cx);
        f.fake.fail_next_on(
            "POST",
            "/v1/chats/c1/messages",
            500,
            json!({"message": "no bridge"}),
        );
        share.update(cx, |s, cx| {
            s.toggle("chat:c3", cx);
            s.toggle("chat:c1", cx);
            s.start(cx);
        });
        until(cx, &share, |s| !s.busy());
        assert_eq!(
            share.read_with(cx, |s, _| (s.failed(), s.stopped())),
            (1, 0)
        );
        assert!(session.read_with(cx, |s, _| s.share().is_some()));
        assert_eq!(
            share.read_with(cx, |s, _| s.run_line()),
            "1 could not be sent."
        );
        let rows = share.read_with(cx, |s, _| s.run_rows());
        assert_eq!(rows[0].text, "Sent");
        assert!(rows[1].text.starts_with("Failed - "), "{}", rows[1].text);
        assert_eq!(
            session.read_with(cx, |s, _| s.toast().map(|t| t.error)),
            Some(true)
        );
        share.update(cx, |s, cx| s.retry(cx));
        until(cx, &session, |s| s.share().is_none());
        // Ana got it once, in the first run. Sam was asked twice: the
        // refused send and the retry.
        assert_eq!(posts(&f, "c3").len(), 1);
        assert_eq!(posts(&f, "c1").len(), 2);
    }

    #[gpui::test]
    fn stop_leaves_the_rest_unsent_and_they_can_be_sent_after(cx: &mut TestAppContext) {
        let (f, session, share) = sharing(cx);
        share.update(cx, |s, cx| {
            s.toggle("chat:c3", cx);
            s.toggle("chat:c1", cx);
            s.start(cx);
            s.stop(cx);
            assert_eq!(s.run_line(), "Stopping after this one...");
        });
        until(cx, &share, |s| !s.busy());
        let stopped = share.read_with(cx, |s, _| s.stopped());
        assert!(stopped >= 1, "at least the second was left out");
        assert!(session.read_with(cx, |s, _| s.share().is_some()));
        assert!(posts(&f, "c1").is_empty());
        share.update(cx, |s, cx| s.send_stopped(cx));
        until(cx, &session, |s| s.share().is_none());
        until_true(cx, "both arrived", || {
            posts(&f, "c3").len() == 1 && posts(&f, "c1").len() == 1
        });
    }

    /// The chats Beeper was asked to create.
    fn creates(f: &Fixture) -> Vec<Value> {
        f.fake
            .requests_to("/v1/chats")
            .into_iter()
            .filter(|r| r.method == "POST")
            .map(|r| r.body)
            .collect()
    }

    /// Lets the rest after typing pass, on the test's clock.
    fn rest(cx: &mut TestAppContext) {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(300));
        cx.run_until_parked();
    }

    fn with_contacts(cx: &mut TestAppContext) -> (Fixture, Entity<Session>, Entity<ShareStore>) {
        let (f, session, share) = sharing(cx);
        f.fake
            .seed_contact(json!({"id": "@ana:x", "fullName": "Ana Keller", "username": "ana.k"}));
        f.fake
            .seed_contact(json!({"userID": "@andre:x", "fullName": "Andre Silva"}));
        f.fake.seed_contact(json!({"fullName": "Anonymous, no id"}));
        (f, session, share)
    }

    #[gpui::test]
    fn a_search_also_finds_contacts_once_the_typing_has_rested(cx: &mut TestAppContext) {
        let (f, _session, share) = with_contacts(cx);
        let searches = |f: &Fixture| {
            f.fake
                .requests()
                .into_iter()
                .filter(|r| r.path.ends_with("/contacts/list"))
                .collect::<Vec<_>>()
        };
        // With nothing typed no contacts are asked for.
        assert!(share.read_with(cx, |s, _| s.contact_rows().is_empty()));
        share.update(cx, |s, cx| s.set_query("an", cx));
        rest(cx);
        until(cx, &share, |s| !s.contact_rows().is_empty());
        let rows = share.read_with(cx, |s, _| s.contact_rows());
        let shown: Vec<(&str, &str, &str)> = rows
            .iter()
            .map(|r| (r.key.as_str(), r.title.as_str(), r.sub.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("contact:@ana:x", "Ana Keller", "Start a new chat - ana.k"),
                (
                    "contact:@andre:x",
                    "Andre Silva",
                    "Start a new chat - contact"
                ),
            ]
        );
        assert!(!share.read_with(cx, |s, _| s.contacts_searching()));
        assert_eq!(
            share.read_with(cx, |s, cx| s.list_summary(cx)),
            "1 chat, 2 contacts. 1 read-only chat left out - they cannot receive messages."
        );
        let asked = searches(&f);
        assert_eq!(asked.len(), 1);
        assert!(
            asked[0]
                .query
                .contains(&("limit".to_owned(), "20".to_owned()))
        );
        assert!(
            asked[0]
                .query
                .contains(&("query".to_owned(), "an".to_owned()))
        );
        // An emptied box drops the contacts and asks nothing.
        share.update(cx, |s, cx| s.set_query("", cx));
        assert!(share.read_with(cx, |s, _| s.contact_rows().is_empty()));
        rest(cx);
        assert_eq!(searches(&f).len(), 1);
    }

    #[gpui::test]
    fn sharing_with_a_contact_starts_a_chat_and_sends_into_it(cx: &mut TestAppContext) {
        let (f, session, share) = with_contacts(cx);
        share.update(cx, |s, cx| s.set_query("an", cx));
        rest(cx);
        until(cx, &share, |s| !s.contact_rows().is_empty());
        share.update(cx, |s, cx| {
            s.toggle("contact:@ana:x", cx);
            // The tick stays when the search moves on.
            s.set_query("zzz", cx);
        });
        rest(cx);
        until(cx, &share, |s| !s.contacts_searching());
        share.update(cx, |s, cx| {
            assert!(s.contact_rows().is_empty());
            assert!(s.can_send(cx));
            assert!(
                s.selection_line(cx).starts_with("1 selected"),
                "{}",
                s.selection_line(cx)
            );
            s.start(cx);
        });
        until(cx, &session, |s| s.share().is_none());
        let made = creates(&f);
        assert_eq!(made.len(), 1, "{made:?}");
        assert_eq!(made[0]["type"], "single");
        assert_eq!(made[0]["participantIDs"], json!(["@ana:x"]));
        // The chat is made empty: the text goes as a message of its own.
        assert!(made[0].get("messageText").is_none(), "{}", made[0]);
        let id = f
            .fake
            .requests()
            .into_iter()
            .find(|r| r.method == "POST" && r.path.starts_with("/v1/chats/!created-"))
            .expect("a message into the new chat");
        assert_eq!(id.body["text"], "Tom & Ana: here is the map");
        // The new chat is in the list afterwards.
        until(cx, &session, |s| {
            s.state()
                .chat_list()
                .iter()
                .any(|chat| chat.id.starts_with("!created-"))
        });
    }

    #[gpui::test]
    fn a_chat_that_could_not_be_started_is_a_failure_and_a_retry_starts_it(
        cx: &mut TestAppContext,
    ) {
        let (f, session, share) = with_contacts(cx);
        share.update(cx, |s, cx| s.set_query("an", cx));
        rest(cx);
        until(cx, &share, |s| !s.contact_rows().is_empty());
        f.fake
            .fail_next_on("POST", "/v1/chats", 500, json!({"message": "no bridge"}));
        share.update(cx, |s, cx| {
            s.toggle("contact:@ana:x", cx);
            s.start(cx);
        });
        until(cx, &share, |s| !s.busy());
        assert_eq!(share.read_with(cx, |s, _| s.failed()), 1);
        assert!(session.read_with(cx, |s, _| s.share().is_some()));
        let rows = share.read_with(cx, |s, _| s.run_rows());
        assert_eq!(rows[0].text, "Failed - Beeper error 500: no bridge");
        share.update(cx, |s, cx| s.retry(cx));
        until(cx, &session, |s| s.share().is_none());
        assert_eq!(creates(&f).len(), 2);
        assert_eq!(into_new_chats(&f).len(), 1);
    }

    /// The messages sent into chats that were started.
    fn into_new_chats(f: &Fixture) -> Vec<Value> {
        f.fake
            .requests()
            .into_iter()
            .filter(|r| r.method == "POST" && r.path.starts_with("/v1/chats/!created-"))
            .map(|r| r.body)
            .collect()
    }

    #[gpui::test]
    fn a_retry_after_a_failed_send_uses_the_chat_that_was_started(cx: &mut TestAppContext) {
        let (f, session, share) = with_contacts(cx);
        share.update(cx, |s, cx| s.set_query("an", cx));
        rest(cx);
        until(cx, &share, |s| !s.contact_rows().is_empty());
        f.fake.fail_next_on(
            "POST",
            "/v1/chats/!created-",
            500,
            json!({"message": "no bridge"}),
        );
        share.update(cx, |s, cx| {
            s.toggle("contact:@ana:x", cx);
            s.start(cx);
        });
        until(cx, &share, |s| !s.busy());
        assert_eq!(share.read_with(cx, |s, _| s.failed()), 1);
        share.update(cx, |s, cx| s.retry(cx));
        until(cx, &session, |s| s.share().is_none());
        // One chat with Ana, asked twice to take the message.
        assert_eq!(creates(&f).len(), 1);
        assert_eq!(into_new_chats(&f).len(), 2);
    }

    #[gpui::test]
    fn a_chat_with_a_contact_is_started_in_the_account_the_contact_was_found_in(
        cx: &mut TestAppContext,
    ) {
        let (f, session, _first) = with_contacts(cx);
        // The message is from a chat of another account than the one
        // contacts are searched in.
        let (message, source) = session.update(cx, |s, cx| {
            s.state_mut(cx)
                .upsert_chat(&json!({"id": "c2", "accountID": "wa-1"}));
            let message: Message =
                serde_json::from_value(json!({"id": "m1", "chatID": "c2", "text": "hello"}))
                    .unwrap();
            (message, s.state().chat("c2").cloned())
        });
        assert_eq!(
            source.as_ref().and_then(|chat| chat.account_id.as_deref()),
            Some("wa-1")
        );
        let share = cx.new(|_| ShareStore::new(session.clone(), message, source));
        share.update(cx, |s, cx| s.set_query("an", cx));
        rest(cx);
        until(cx, &share, |s| !s.contact_rows().is_empty());
        let searched = f
            .fake
            .requests()
            .into_iter()
            .rfind(|r| r.path.ends_with("/contacts/list"))
            .unwrap()
            .path;
        assert!(searched.contains("/accounts/signal-1/"), "{searched}");
        share.update(cx, |s, cx| {
            s.toggle("contact:@ana:x", cx);
            s.start(cx);
        });
        until(cx, &share, |s| !s.busy());
        let made = creates(&f);
        assert_eq!(made.len(), 1);
        assert_eq!(made[0]["accountID"], "signal-1", "{}", made[0]);
    }

    #[gpui::test]
    fn a_contact_search_that_fails_says_so(cx: &mut TestAppContext) {
        let (f, session, share) = with_contacts(cx);
        f.fake
            .fail_next_on("GET", "/contacts/list", 500, json!({"message": "down"}));
        share.update(cx, |s, cx| s.set_query("an", cx));
        rest(cx);
        until(cx, &share, |s| !s.contacts_searching());
        assert!(share.read_with(cx, |s, _| s.contact_rows().is_empty()));
        until(cx, &session, |s| s.toast().is_some_and(|toast| toast.error));
    }
}
