//! The open chat: its messages, and the loading around them. Ported from
//! `thread.js` (`openChat`, `refreshActiveChat`, `loadOlder`,
//! `onHistoryProgress`, `applyMessageEvent`, `closeThread`).

use std::collections::{HashMap, HashSet};

use bb_core::client::SendMessage;
use bb_core::composer_edit_rules::{
    chat_allows_edit, chat_edit_refusal, edit_window_label, editable_messages, is_editable_message,
};
use bb_core::entities::encode_entities;
use bb_core::history::sync::{Job, JobState};
use bb_core::model::{Chat, Message};
use bb_core::service::Opened;
use chrono::{Local, Utc};
use gpui::{Context, Entity};
use serde_json::{Value, json};

use super::session::Session;
use crate::model::composer::{self, PendingAttachment};
use crate::model::message_menu::{self, Arrow, EditStep};
use crate::model::thread::{ThreadItem, first_unread, items, renderable};

/// How many older messages one scroll to the top asks for.
pub const OLDER_PAGE: usize = 50;
/// How many are read at a time on the way to a message that was asked
/// for: many, so that a message far back is reached in few steps.
pub const SEEK_PAGE: usize = 1000;
/// How many more than the way to a quoted message are read, so that it
/// does not land at the very top.
const SEEK_MARGIN: usize = 20;
/// The furthest back a click on a quote reads to. Every message on the
/// way is loaded into the chat, and each one makes it slower to draw and
/// to change.
pub const SEEK_LIMIT: u64 = 20_000;
/// The most older pages read to reach a message that was asked for. With
/// `SEEK_PAGE` messages in each, that is twenty thousand messages.
pub const SEEK_PAGES: u32 = 20;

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

/// How long a message that was jumped to stays lit.
pub const LIT_MS: u64 = 1200;

/// What a picture that waits in the message box looks like: the picture
/// made small.
pub type Preview = std::sync::Arc<gpui::RenderImage>;

/// The side of that small picture, in pixels. Twice what the chip shows,
/// for a display that draws two pixels for one.
pub const PREVIEW_SIDE: u32 = 64;
/// The largest file a small picture is made from.
const PREVIEW_FROM: u64 = 64 * 1024 * 1024;

/// A reaction of ours Beeper has taken, kept until its own list for the
/// message is seen.
struct Reacted {
    chat_id: String,
    message_id: String,
    key: String,
    /// The message's reactions when Beeper was asked.
    before: Vec<Value>,
    at: std::time::Instant,
}

/// How long Beeper's list is waited for.
const REACTED_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

pub struct ThreadStore {
    session: Entity<Session>,
    chat_id: Option<String>,
    /// The names Beeper last gave for the people of a chat, with the
    /// chat. A page of stored history that was read before those names
    /// were written to the store gets them when it is taken.
    names: Option<(String, HashMap<String, String>)>,
    status: ThreadStatus,
    has_more: bool,
    loading_older: bool,
    items: Vec<ThreadItem>,
    /// The state the items were worked out from.
    drawn_from: Option<(u64, u64, u64)>,
    /// The chats a refresh was asked for and not yet answered.
    refreshing: HashSet<String>,
    /// Counts openings, so an answer for an earlier chat is dropped.
    opening: u64,
    /// How many times the items were worked out.
    rebuilds: u64,
    /// The open chat's catch-up with Beeper has reported its end.
    settled: bool,
    /// The newest messages of a chat that had nothing stored were taken
    /// from the store while the rest of it was still being fetched.
    recent_taken: bool,
    /// Those messages are on screen: the newest of the chat are known.
    recent_shown: bool,
    /// The open chat was read from the store with no catch-up running or
    /// waiting.
    caught_up: bool,
    /// The newest page was read again after the open chat's catch-up, or
    /// the catch-up failed.
    reread: bool,
    /// The message that is being paged back to, and the pages read for it.
    seeking: Option<(String, u32)>,
    /// The reactions (message, key) a call to Beeper is on its way for.
    reacting: HashSet<(String, String)>,
    /// Reactions of ours that Beeper has taken, until its own list for
    /// the message is seen: the id it lists us under is learned from it.
    reacted: Vec<Reacted>,
    reply: Option<ReplyTo>,
    editing: Option<Editing>,
    attachments: Vec<PendingAttachment>,
    /// How many uploads of this round have not been answered.
    uploading: usize,
    /// Goes up when the box is sent or its chat left, so an upload that
    /// finishes afterwards is not added to the next message.
    uploads: u64,
    notice: Option<Notice>,
    /// The chat and text of a send that surely failed.
    restored: Option<(String, String)>,
    /// Counts sends, so two in the same millisecond get different ids.
    sends: u64,
    /// The message an arrow could not edit.
    not_editable: Option<String>,
    /// A message the view is asked to scroll to.
    jump: Option<String>,
    /// Counts clicks on quotes, so that only the last one is followed.
    asked: u64,
    /// Older messages are being read towards a quoted message.
    looking: bool,
    /// How many messages are read at a time on the way to a message.
    seek_step: usize,
    /// The furthest back a click on a quote reads to.
    seek_limit: u64,
    /// What each send that is not answered yet, or failed, went out as,
    /// by its bubble's id.
    outgoing: HashMap<String, composer::Outgoing>,
    /// Words sent again from a failed bubble, and the chat they are for.
    withdrawn: Option<(String, String)>,
    /// What the waiting pictures look like, by upload id.
    previews: HashMap<String, Preview>,
    /// How many messages the chat had unread when it was opened.
    unread_at_open: u32,
    /// The newest message of others when the chat's newest page came.
    unread_newest: Option<String>,
    unread_from: Option<String>,
    lit: Option<String>,
    /// Counts jumps, so an earlier one does not put out a later light.
    jumps: u64,
}

/// Something to tell the user about the thread: a send that failed, a
/// chat that cannot be written to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    pub error: bool,
}

/// Why a file was not uploaded.
enum Refused {
    TooBig(u64),
    Folder,
    Failed(String),
}

/// The message a reply will answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyTo {
    pub message_id: String,
    pub preview: String,
}

/// The message being edited in the message box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editing {
    pub message_id: String,
    pub original: String,
    pub banner: String,
    /// Which edit this is, so the answer to an earlier save of the same
    /// message does not end a later one.
    pub serial: u64,
    /// A save is on its way to Beeper.
    pub saving: bool,
}

/// Said when a refresh finds the chat syncing already.
pub const ALREADY_SYNCING: &str = "Already syncing this chat";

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
            names: None,
            refreshing: HashSet::new(),
            opening: 0,
            rebuilds: 0,
            settled: false,
            recent_taken: false,
            recent_shown: false,
            caught_up: false,
            reread: false,
            seeking: None,
            reacting: HashSet::new(),
            reacted: Vec::new(),
            reply: None,
            editing: None,
            attachments: Vec::new(),
            uploading: 0,
            uploads: 0,
            notice: None,
            restored: None,
            sends: 0,
            not_editable: None,
            jump: None,
            asked: 0,
            looking: false,
            seek_step: SEEK_PAGE,
            seek_limit: SEEK_LIMIT,
            outgoing: HashMap::new(),
            withdrawn: None,
            previews: HashMap::new(),
            unread_at_open: 0,
            unread_newest: None,
            unread_from: None,
            lit: None,
            jumps: 0,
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

    /// A message of the open chat.
    pub fn message(&self, message_id: &str, cx: &gpui::App) -> Option<Message> {
        let chat_id = self.chat_id.as_deref()?;
        self.session
            .read(cx)
            .state()
            .messages(chat_id)
            .iter()
            .find(|message| message.id == message_id)
            .cloned()
    }

    pub fn reply_to(&self) -> Option<&ReplyTo> {
        self.reply.as_ref()
    }

    /// The next send answers this message. An edit in progress is dropped:
    /// a reply and an edit cannot both be pending.
    pub fn start_reply(&mut self, message_id: &str, cx: &mut Context<Self>) {
        let Some(message) = self.message(message_id, cx) else {
            return;
        };
        self.editing = None;
        self.reply = Some(ReplyTo {
            message_id: message.id.clone(),
            preview: message_menu::reply_preview(&message),
        });
        cx.notify();
    }

    pub fn cancel_reply(&mut self, cx: &mut Context<Self>) {
        if self.reply.take().is_some() {
            cx.notify();
        }
    }

    pub fn editing(&self) -> Option<&Editing> {
        self.editing.as_ref()
    }

    /// Starts editing a message of ours. Gives its text, for the message
    /// box, or nothing when the message cannot be edited.
    pub fn start_edit(&mut self, message_id: &str, cx: &mut Context<Self>) -> Option<String> {
        let chat = self.chat(cx)?;
        let message = self.message(message_id, cx)?;
        if !is_editable_message(&chat, &message, Utc::now().timestamp_millis()) {
            return None;
        }
        let original = message_menu::plain_text(&message);
        self.reply = None;
        self.not_editable = None;
        self.sends += 1;
        self.editing = Some(Editing {
            message_id: message.id.clone(),
            banner: message_menu::edit_banner(&original),
            original: original.clone(),
            serial: self.sends,
            saving: false,
        });
        cx.notify();
        Some(original)
    }

    /// An Up or Down arrow in the message box, which holds `typed`. Gives
    /// the text of the message the box now edits, or nothing when the key
    /// is left to the caret.
    pub fn arrow_edit(&mut self, up: bool, typed: &str, cx: &mut Context<Self>) -> Option<String> {
        // A save that is on its way keeps its message.
        if self.editing.as_ref().is_some_and(|e| e.saving) {
            return None;
        }
        let original = self.editing.as_ref().map(|e| e.original.as_str());
        let step = match message_menu::arrow(original, typed, up) {
            Arrow::Leave => return None,
            Arrow::Start => None,
            Arrow::Step(delta) => Some(delta),
        };
        let chat = self.chat(cx)?;
        let now = Utc::now().timestamp_millis();
        // Messages deleted or folded away on this device are not on
        // screen, so they are not walked through.
        let state = self.session.read(cx).state();
        let messages: Vec<Message> = state
            .messages(&chat.id)
            .iter()
            .filter(|m| !state.is_message_hidden(&m.id) && !state.is_message_deleted(&m.id))
            .cloned()
            .collect();
        let ids: Vec<String> = editable_messages(&chat, &messages, now)
            .into_iter()
            .map(|message| message.id.clone())
            .collect();
        let target = match step {
            Some(delta) => {
                let current = self
                    .editing
                    .as_ref()
                    .and_then(|e| ids.iter().position(|id| *id == e.message_id));
                message_menu::step_index(ids.len(), current, delta)?
            }
            None => {
                // A file that waits has been uploaded already. It is not
                // dropped for an edit.
                if chat_allows_edit(&chat) && (!self.attachments.is_empty() || self.uploading > 0) {
                    self.toast(message_menu::ATTACHMENT_BEFORE_EDIT, true, cx);
                    return None;
                }
                let Some(newest) = ids.len().checked_sub(1) else {
                    self.explain_no_edit(&chat, &messages, now, cx);
                    return None;
                };
                newest
            }
        };
        self.start_edit(&ids[target], cx)
    }

    /// Says why nothing can be edited, and points at the message the
    /// reason is about.
    fn explain_no_edit(
        &mut self,
        chat: &Chat,
        messages: &[Message],
        now: i64,
        cx: &mut Context<Self>,
    ) {
        let Some(refusal) = chat_edit_refusal(chat, messages, now) else {
            return;
        };
        if let Some(message) = &refusal.message {
            self.not_editable = Some(message.id.clone());
            self.jump = Some(message.id.clone());
        }
        let text = message_menu::refusal_text(&edit_window_label(chat), &refusal, now);
        self.toast(text, false, cx);
        cx.notify();
    }

    fn toast(&mut self, text: impl Into<String>, error: bool, cx: &mut Context<Self>) {
        let text = text.into();
        self.session
            .update(cx, |session, cx| session.say(text, error, cx));
    }

    /// The message an arrow pointed at because it cannot be edited.
    pub fn not_editable(&self) -> Option<&str> {
        self.not_editable.as_deref()
    }

    /// Asks the view to show a message of this chat, as a click on a reply
    /// quote does. The message is lit for a moment.
    pub fn jump_to(&mut self, message_id: &str, cx: &mut Context<Self>) {
        // Only a message that has a row can be shown.
        let key = format!("msg:{message_id}");
        if !self.items.iter().any(|item| item.key() == key) {
            self.toast(message_menu::TOO_FAR_BACK, false, cx);
            return;
        }
        self.jump = Some(message_id.to_owned());
        self.lit = Some(message_id.to_owned());
        self.jumps += 1;
        let mine = self.jumps;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(LIT_MS))
                .await;
            this.update(cx, |this, cx| {
                if this.jumps == mine && this.lit.take().is_some() {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The message the "New messages" line goes above: the first one that
    /// was not read when the chat was opened.
    pub fn unread_from(&self) -> Option<&str> {
        self.unread_from.as_deref()
    }

    /// Goes to the first stored message of a day, or the first one after
    /// it. `start_ms` is the day's first moment. Says so when the chat
    /// has nothing that late.
    pub fn go_to_date(&mut self, day: chrono::NaiveDate, start_ms: i64, cx: &mut Context<Self>) {
        let Some(chat_id) = self.chat_id.clone() else {
            return;
        };
        let found = self
            .session
            .read(cx)
            .backend()
            .service()
            .history_first_at_or_after(&chat_id, start_ms);
        match found {
            Ok(Some(message_id)) => self.go_to(&message_id, cx),
            Ok(None) => self.toast(crate::model::go_to_date::none_text(day), false, cx),
            Err(error) => self.toast(error.to_string(), true, cx),
        }
    }

    /// Goes to a message of this chat, as a click on a reply quote does.
    /// One that is not loaded is looked up in the stored history first:
    /// older messages are read up to it when it is there and not too far
    /// back, and otherwise it is said why not.
    pub fn go_to(&mut self, message_id: &str, cx: &mut Context<Self>) {
        // A click takes the place of the one before it.
        self.asked += 1;
        let asked = self.asked;
        self.stop_looking(cx);
        let key = format!("msg:{message_id}");
        if self.items.iter().any(|item| item.key() == key) {
            self.jump_to(message_id, cx);
            return;
        }
        let Some(chat_id) = self.chat_id.clone() else {
            return;
        };
        if self.session.read(cx).state().is_message_deleted(message_id) {
            self.toast(message_menu::NOT_SHOWN, false, cx);
            return;
        }
        let loaded = self.session.read(cx).state().messages(&chat_id).len() as u64;
        let work = self.session.read(cx).backend().run({
            let (chat_id, message_id) = (chat_id.clone(), message_id.to_owned());
            move |s| async move { s.history_newer_than(&chat_id, &message_id) }
        });
        let message_id = message_id.to_owned();
        cx.spawn(async move |this, cx| {
            let newer = work.await.and_then(Result::ok).flatten();
            this.update(cx, |this, cx| {
                if this.asked != asked || this.chat_id.as_deref() != Some(chat_id.as_str()) {
                    return;
                }
                let Some(newer) = newer else {
                    this.toast(message_menu::NOT_STORED, false, cx);
                    return;
                };
                // Every message between is loaded on the way, and the
                // chat is slower for each one that is.
                let back = (newer + 1).saturating_sub(loaded);
                if back > this.seek_limit {
                    this.toast(message_menu::too_far_text(back), false, cx);
                    return;
                }
                // Read in steps no larger than the way there.
                this.seek_step = (back as usize + SEEK_MARGIN).clamp(OLDER_PAGE, SEEK_PAGE);
                this.looking = true;
                this.say(message_menu::LOOKING, false, cx);
                this.session.update(cx, |session, cx| {
                    session.open_chat_at(&chat_id, &message_id, cx)
                });
                this.seek(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Gives up the way to a quoted message that is being read towards.
    fn stop_looking(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.looking) {
            return;
        }
        self.seeking = None;
        self.seek_step = SEEK_PAGE;
        self.session
            .update(cx, |session, _| session.clear_focus_message());
        if self
            .notice
            .as_ref()
            .is_some_and(|notice| notice.text == message_menu::LOOKING)
        {
            self.notice = None;
        }
        cx.notify();
    }

    /// The message the view was asked to show, once.
    pub fn take_jump(&mut self) -> Option<String> {
        self.jump.take()
    }

    /// The message that was just jumped to, while it is lit.
    pub fn lit(&self) -> Option<&str> {
        self.lit.as_deref()
    }

    pub fn cancel_edit(&mut self, cx: &mut Context<Self>) {
        if self.editing.take().is_some() {
            cx.notify();
        }
    }

    /// Saves the edit with the text from the message box.
    pub fn save_edit(&mut self, typed: &str, cx: &mut Context<Self>) -> EditStep {
        let (Some(editing), Some(chat_id)) = (self.editing.clone(), self.chat_id.clone()) else {
            return EditStep::Unchanged;
        };
        let step = message_menu::edit_step(&editing.original, typed);
        if editing.saving {
            // The first save has not been answered yet.
            return step;
        }
        match &step {
            EditStep::Empty => self.say(message_menu::EMPTY_EDIT_TEXT, true, cx),
            EditStep::Unchanged => self.cancel_edit(cx),
            EditStep::Save(text) => {
                self.notice = None;
                if let Some(editing) = self.editing.as_mut() {
                    editing.saving = true;
                }
                let work = self.session.read(cx).backend().run({
                    let (chat_id, message_id, text) =
                        (chat_id.clone(), editing.message_id.clone(), text.clone());
                    move |service| async move {
                        service.messages_edit(&chat_id, &message_id, &text).await
                    }
                });
                let text = text.clone();
                cx.spawn(async move |this, cx| {
                    let answer = work.await;
                    this.update(cx, |this, cx| {
                        // The answer is about the chat the edit was made in.
                        let here = this.chat_id.as_deref() == Some(chat_id.as_str());
                        match answer {
                            Some(Ok(_)) => {
                                let stored = this.session.update(cx, |session, cx| {
                                    let found = session
                                        .state()
                                        .messages(&chat_id)
                                        .iter()
                                        .find(|m| m.id == editing.message_id)
                                        .and_then(|m| serde_json::to_value(m).ok());
                                    let mut stored = found?;
                                    stored["text"] = Value::from(encode_entities(&text));
                                    stored["editedTimestamp"] = Value::from(
                                        Utc::now()
                                            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                                    );
                                    let now = Utc::now().timestamp_millis();
                                    session.state_mut(cx).upsert_message(&chat_id, &stored, now);
                                    Some(stored)
                                });
                                // The local history keeps the edit too.
                                if let Some(stored) = stored {
                                    let chat_id = chat_id.clone();
                                    let work = this.session.read(cx).backend().run(
                                        move |service| async move {
                                            service.history_upsert(&chat_id, &stored).ok()
                                        },
                                    );
                                    cx.spawn(async move |_, _| {
                                        work.await;
                                    })
                                    .detach();
                                }
                                if here
                                    && this.editing.as_ref().map(|e| e.serial)
                                        == Some(editing.serial)
                                {
                                    this.editing = None;
                                    this.say(message_menu::EDITED_NOTE, false, cx);
                                }
                            }
                            failed => {
                                let message = match failed {
                                    Some(Err(error)) => error.to_string(),
                                    _ => "The app is shutting down.".to_owned(),
                                };
                                match this.editing.as_mut() {
                                    Some(current) if here && current.serial == editing.serial => {
                                        current.saving = false;
                                    }
                                    // The edit was left behind before the
                                    // answer came. Its text is kept as that
                                    // chat's unsent text.
                                    _ => {
                                        this.restored = Some((chat_id.clone(), text.clone()));
                                    }
                                }
                                // Said wherever the user is now: the edit
                                // did not happen.
                                this.say(message_menu::edit_failed_text(&message), true, cx);
                            }
                        }
                    })
                    .ok();
                })
                .detach();
            }
        }
        step
    }

    /// Gives the favourite reaction of this number, from nought, to the
    /// newest message of the open chat, or takes it away again.
    pub fn react_quick(&mut self, slot: usize, cx: &mut Context<Self>) {
        use crate::model::quick_reactions as quick;
        let Some(chat_id) = self.chat_id.clone() else {
            return;
        };
        let by_text = self
            .chat(cx)
            .is_some_and(|chat| self.reacts_by_text(&chat, cx));
        let (emoji, target) = {
            let session = self.session.read(cx);
            let state = session.state();
            // A text that carried a reaction is no message to react to.
            let carried = if by_text {
                crate::model::sms_reactions::folded(state.messages(&chat_id)).hidden
            } else {
                Default::default()
            };
            (
                session.favorite_reactions().get(slot).cloned(),
                quick::target(state.messages(&chat_id), |id| {
                    state.is_message_deleted(id) || carried.contains(id)
                })
                .map(str::to_owned),
            )
        };
        match (emoji, target) {
            (None, _) => self.say(quick::NONE_THERE, true, cx),
            (_, None) => self.say(quick::NO_MESSAGE, true, cx),
            (Some(emoji), Some(target)) => self.toggle_reaction(&target, &emoji, cx),
        }
    }

    /// Whether reactions in this chat go out as text messages.
    fn reacts_by_text(&self, chat: &Chat, cx: &Context<Self>) -> bool {
        let state = self.session.read(cx).state();
        crate::model::sms_reactions::by_text(
            &state.network_name_for(chat.network.as_deref(), chat.account_id.as_deref()),
        )
    }

    /// Sends our reaction to a message as a text that quotes it. One
    /// that was sent cannot be taken back, and a message without words
    /// cannot be quoted: both are said.
    fn react_by_text(&mut self, chat: Chat, message: &Message, key: &str, cx: &mut Context<Self>) {
        use crate::model::sms_reactions as sms;
        let given = {
            let state = self.session.read(cx).state();
            sms::folded(state.messages(&chat.id)).is_mine(&message.id, key)
        };
        if given {
            self.say(sms::NO_TAKING_BACK, true, cx);
            return;
        }
        if chat.is_read_only {
            self.say(composer::READ_ONLY_TEXT, true, cx);
            return;
        }
        let Some(text) = sms::sent_text(key, message) else {
            self.say(sms::NOTHING_TO_QUOTE, true, cx);
            return;
        };
        self.run_sends(
            chat,
            vec![composer::Outgoing {
                text: Some(text),
                attachment: None,
            }],
            None,
            cx,
        );
    }

    /// Adds our reaction to a message, or takes it away.
    pub fn toggle_reaction(&mut self, message_id: &str, key: &str, cx: &mut Context<Self>) {
        let (Some(chat_id), Some(message)) = (self.chat_id.clone(), self.message(message_id, cx))
        else {
            return;
        };
        if key.is_empty() {
            return;
        }
        // On a network without reactions of its own, a text message
        // carries it.
        if let Some(chat) = self.chat(cx)
            && self.reacts_by_text(&chat, cx)
        {
            self.react_by_text(chat, &message, key, cx);
            return;
        }
        let account = message.account_id.clone();
        let own_now = move |session: &Session, chat_id: &str| -> Vec<String> {
            let state = session.state();
            state
                .chat(chat_id)
                .map(|chat| crate::model::thread::own_ids(state, chat, account.as_deref()))
                .unwrap_or_default()
        };
        let own = own_now(self.session.read(cx), &chat_id);
        let reactions_of = |message: &Message| -> Vec<Value> {
            serde_json::to_value(&message.reactions)
                .ok()
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default()
        };
        // The list as it is when Beeper is asked.
        let before = reactions_of(&message);
        let mine = message_menu::reaction_is_mine_of(&before, key, &own);
        // A second click while the first is on its way would ask Beeper
        // for the same thing again.
        let flight = (message.id.clone(), key.to_owned());
        if !self.reacting.insert(flight.clone()) {
            return;
        }
        let work = self.session.read(cx).backend().run({
            let (chat_id, message_id, key) = (chat_id.clone(), message.id.clone(), key.to_owned());
            move |service| async move {
                if mine {
                    service.messages_unreact(&chat_id, &message_id, &key).await
                } else {
                    service.messages_react(&chat_id, &message_id, &key).await
                }
            }
        });
        let (message_id, key) = (message.id.clone(), key.to_owned());
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, _| {
                this.reacting.remove(&flight);
            })
            .ok();
            this.update(cx, |this, cx| match answer {
                Some(Ok(_)) => {
                    // The message as it is now, with our reaction changed.
                    let learned = this.session.update(cx, |session, cx| {
                        let Some(current) = session
                            .state()
                            .messages(&chat_id)
                            .iter()
                            .find(|m| m.id == message_id)
                            .cloned()
                        else {
                            return true;
                        };
                        let Ok(mut stored) = serde_json::to_value(&current) else {
                            return true;
                        };
                        // Set to what was asked for, not toggled: a live
                        // event may already have made the change, and may
                        // list us under an id not known as ours.
                        let own = own_now(session, &chat_id);
                        let (list, learned) = message_menu::settled(
                            &before,
                            &reactions_of(&current),
                            &key,
                            &own,
                            !mine,
                        );
                        stored["reactions"] = Value::Array(list);
                        let now = Utc::now().timestamp_millis();
                        let state = session.state_mut(cx);
                        if let Some(id) = &learned {
                            state.learn_own_id(id);
                        }
                        state.upsert_message(&chat_id, &stored, now);
                        learned.is_some()
                    });
                    // Beeper's own list has not been seen yet: the id is
                    // learned when it comes.
                    if !mine && !learned {
                        this.reacted.push(Reacted {
                            chat_id: chat_id.clone(),
                            message_id: message_id.clone(),
                            key: key.clone(),
                            before: before.clone(),
                            at: std::time::Instant::now(),
                        });
                    }
                }
                failed => {
                    if this.chat_id.as_deref() == Some(chat_id.as_str()) {
                        let message = match failed {
                            Some(Err(error)) => error.to_string(),
                            _ => "The app is shutting down.".to_owned(),
                        };
                        this.say(
                            format!("Could not change the reaction: {message}"),
                            true,
                            cx,
                        );
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Deletes a message of ours on Beeper, for everyone.
    pub fn delete_message(&mut self, message_id: &str, cx: &mut Context<Self>) {
        let (Some(chat_id), Some(message)) = (self.chat_id.clone(), self.message(message_id, cx))
        else {
            return;
        };
        if !message.is_sender || message.is_deleted {
            return;
        }
        let work = self.session.read(cx).backend().run({
            let (chat_id, message_id) = (chat_id.clone(), message.id.clone());
            move |service| async move { service.messages_delete(&chat_id, &message_id).await }
        });
        let message_id = message.id.clone();
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| {
                let here = this.chat_id.as_deref() == Some(chat_id.as_str());
                match answer {
                    Some(Ok(_)) => {
                        let gone = this.session.update(cx, |session, cx| {
                            let gone = session
                                .state()
                                .messages(&chat_id)
                                .iter()
                                .find(|m| m.id == message_id)
                                .and_then(|m| serde_json::to_value(m).ok());
                            session.state_mut(cx).remove_message(&chat_id, &message_id);
                            gone
                        });
                        // The local history is told too, or the message
                        // would be back the next time the chat is opened.
                        if let Some(mut gone) = gone {
                            gone["isDeleted"] = Value::Bool(true);
                            gone["text"] = Value::Null;
                            let chat_id = chat_id.clone();
                            let work =
                                this.session
                                    .read(cx)
                                    .backend()
                                    .run(move |service| async move {
                                        service.history_upsert(&chat_id, &gone).ok()
                                    });
                            cx.spawn(async move |_, _| {
                                work.await;
                            })
                            .detach();
                        }
                        if this.editing.as_ref().map(|e| &e.message_id) == Some(&message_id) {
                            this.editing = None;
                        }
                        if this.reply.as_ref().map(|r| &r.message_id) == Some(&message_id) {
                            this.reply = None;
                        }
                        if here {
                            this.say(message_menu::DELETED_NOTE, false, cx);
                        }
                    }
                    failed => {
                        if here {
                            let message = match failed {
                                Some(Err(error)) => error.to_string(),
                                _ => "The app is shutting down.".to_owned(),
                            };
                            this.say(format!("Could not delete the message: {message}"), true, cx);
                        }
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// The files that are uploaded and wait to be sent with the next
    /// message.
    pub fn attachments(&self) -> &[PendingAttachment] {
        &self.attachments
    }

    /// How many files are on their way to Beeper for the message box.
    pub fn uploading(&self) -> usize {
        self.uploading
    }

    /// One upload of this round was answered.
    fn upload_done(&mut self) {
        self.uploading = self.uploading.saturating_sub(1);
    }

    pub fn remove_attachment(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.attachments.len() {
            let gone = self.attachments.remove(index);
            if let Some(picture) = self.previews.remove(&gone.upload_id) {
                cx.drop_image(picture, None);
            }
            cx.notify();
        }
    }

    /// Lets go of the small pictures, and of what the window keeps of them.
    fn forget_previews(&mut self, cx: &mut Context<Self>) {
        for (_, picture) in self.previews.drain() {
            cx.drop_image(picture, None);
        }
    }

    /// Makes the small picture of a file that waits, away from the main
    /// thread. `source` gives the file's bytes, or nothing when there is
    /// no picture to make.
    fn make_preview(
        &mut self,
        upload_id: String,
        source: impl FnOnce() -> Option<Vec<u8>> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let made = gpui::AppContext::background_spawn(cx, async move {
            crate::ui::gif::small(&source()?, PREVIEW_SIDE)
        });
        cx.spawn(async move |this, cx| {
            let Some(picture) = made.await else {
                return;
            };
            this.update(cx, |this, cx| {
                // Only for a file that still waits.
                if this.attachments.iter().any(|a| a.upload_id == upload_id) {
                    this.previews.insert(upload_id, picture);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// What a waiting picture looks like, for its chip in the message box.
    pub fn preview(&self, upload_id: &str) -> Option<&Preview> {
        // Only of a file that still waits.
        self.attachments
            .iter()
            .any(|waiting| waiting.upload_id == upload_id)
            .then(|| self.previews.get(upload_id))
            .flatten()
    }

    /// Uploads files and adds them to the message box. A file over
    /// `limit` bytes is refused by name. `announce` says how many were
    /// attached, as after a paste or a drop.
    pub fn attach_paths(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        limit: Option<u64>,
        announce: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(chat_id) = self.chat_id.clone() else {
            return;
        };
        let name_of = |path: &std::path::Path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        // Sizes are read off the main thread, with the uploads.
        let backend = self.session.read(cx).backend().clone();
        let round = self.uploads;
        self.uploading += paths.len();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut done = 0;
            for path in paths {
                let name = name_of(&path);
                let answer = backend
                    .run({
                        let path = path.clone();
                        move |service| async move {
                            let about = match tokio::fs::metadata(&path).await {
                                Ok(about) => about,
                                Err(error) => return Err(Refused::Failed(error.to_string())),
                            };
                            if !about.is_file() {
                                return Err(Refused::Folder);
                            }
                            if limit.is_some_and(|limit| about.len() > limit) {
                                return Err(Refused::TooBig(about.len()));
                            }
                            service
                                .assets_upload(&path)
                                .await
                                .map_err(|error| Refused::Failed(error.to_string()))
                        }
                    })
                    .await;
                let kept = this
                    .update(cx, |this, cx| {
                        // The chat was left, or the box was sent, while
                        // this was uploading: it is not added to another.
                        if this.chat_id.as_deref() != Some(chat_id.as_str())
                            || this.uploads != round
                        {
                            return false;
                        }
                        this.upload_done();
                        cx.notify();
                        match answer {
                            Some(Ok(upload)) => {
                                match PendingAttachment::from_upload(&upload, &name, "") {
                                    Some(pending) => {
                                        if composer::is_picture(&pending.mime_type, &name) {
                                            let path = path.clone();
                                            this.make_preview(
                                                pending.upload_id.clone(),
                                                move || {
                                                    let size = std::fs::metadata(&path).ok()?.len();
                                                    (size <= PREVIEW_FROM)
                                                        .then(|| std::fs::read(&path).ok())
                                                        .flatten()
                                                },
                                                cx,
                                            );
                                        }
                                        this.attachments.push(pending);
                                        cx.notify();
                                        true
                                    }
                                    None => {
                                        this.say(
                                            composer::upload_failed_text(
                                                "Beeper gave no upload id.",
                                            ),
                                            true,
                                            cx,
                                        );
                                        false
                                    }
                                }
                            }
                            Some(Err(Refused::TooBig(size))) => {
                                let limit = limit.unwrap_or_default();
                                this.say(composer::too_big_text(&name, size, limit), true, cx);
                                false
                            }
                            Some(Err(Refused::Folder)) => {
                                this.say(composer::folder_text(&name), true, cx);
                                false
                            }
                            Some(Err(Refused::Failed(message))) => {
                                this.say(composer::upload_failed_text(&message), true, cx);
                                false
                            }
                            None => false,
                        }
                    })
                    .unwrap_or(false);
                if kept {
                    done += 1;
                }
            }
            if done > 0 && announce {
                this.update(cx, |this, cx| {
                    // A refusal said meanwhile stays; it matters more.
                    if !this.notice.as_ref().is_some_and(|notice| notice.error) {
                        this.say(composer::attached_text(done), false, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// Uploads bytes that are not a file, such as a pasted picture.
    pub fn attach_bytes(
        &mut self,
        data: Vec<u8>,
        file_name: &str,
        mime_type: &str,
        limit: u64,
        cx: &mut Context<Self>,
    ) {
        let Some(chat_id) = self.chat_id.clone() else {
            return;
        };
        if data.len() as u64 > limit {
            self.say(
                composer::too_big_text(file_name, data.len() as u64, limit),
                true,
                cx,
            );
            return;
        }
        let (name, mime) = (file_name.to_owned(), mime_type.to_owned());
        // A picture is kept until it has been made small for the message
        // box.
        let picture = composer::is_picture(mime_type, file_name).then(|| data.clone());
        let work = self.session.read(cx).backend().run({
            let (name, mime) = (name.clone(), mime.clone());
            move |service| async move {
                service
                    .assets_upload_bytes(data, Some(&name), Some(&mime))
                    .await
            }
        });
        let round = self.uploads;
        self.uploading += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| {
                if this.chat_id.as_deref() != Some(chat_id.as_str()) || this.uploads != round {
                    return;
                }
                this.upload_done();
                cx.notify();
                match answer {
                    Some(Ok(upload)) => match PendingAttachment::from_upload(&upload, &name, &mime)
                    {
                        Some(pending) => {
                            if let Some(picture) = picture {
                                this.make_preview(
                                    pending.upload_id.clone(),
                                    move || Some(picture),
                                    cx,
                                );
                            }
                            this.attachments.push(pending);
                            cx.notify();
                            // A refusal said meanwhile stays; it matters more.
                            if !this.notice.as_ref().is_some_and(|notice| notice.error) {
                                this.say(composer::attached_text(1), false, cx);
                            }
                        }
                        None => this.say(
                            composer::upload_failed_text("Beeper gave no upload id."),
                            true,
                            cx,
                        ),
                    },
                    Some(Err(error)) => {
                        this.say(composer::upload_failed_text(&error.to_string()), true, cx)
                    }
                    None => {}
                }
            })
            .ok();
        })
        .detach();
    }

    /// Puts the bubble for one outgoing message into the chat and starts
    /// its send. Gives the bubble's id and the answer to wait for.
    fn begin_send(
        &mut self,
        chat: &Chat,
        outgoing: &composer::Outgoing,
        reply_to: Option<&str>,
        cx: &mut Context<Self>,
    ) -> (
        String,
        impl Future<Output = Option<bb_core::Result<Value>>> + use<>,
    ) {
        self.sends += 1;
        let now = Utc::now().timestamp_millis();
        let txn = composer::txn_id(now, self.sends);
        // Kept until the send is answered, so that a failed one can be
        // sent again as it was, with its file.
        self.outgoing.insert(txn.clone(), outgoing.clone());
        let text = outgoing.text.clone().unwrap_or_default();
        // The bubble goes in before the round trip: Beeper can deliver the
        // real message while the answer is still on its way.
        self.session.update(cx, |session, cx| {
            let me = session
                .state()
                .self_user_id_for(chat.account_id.as_deref().unwrap_or_default())
                .map(str::to_owned);
            let bubble = composer::pending_message(chat, me.as_deref(), &text, reply_to, &txn, now);
            session.state_mut(cx).upsert_message(&chat.id, &bubble, now);
        });
        let work = self.session.read(cx).backend().run({
            let chat_id = chat.id.clone();
            let message = SendMessage {
                text: outgoing.text.clone(),
                reply_to_message_id: reply_to.map(str::to_owned),
                attachment: outgoing.attachment.as_ref().map(|a| a.payload()),
            };
            move |service| async move { service.messages_send(&chat_id, &message).await }
        });
        (txn, work)
    }

    /// Sends text to the open chat. True when the text was taken, so the
    /// message box can be emptied.
    pub fn send_text(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        // A file on its way would miss this message. The text stays in the
        // box until the file is there.
        if self.uploading > 0 {
            self.say(composer::UPLOADING_TEXT, true, cx);
            return false;
        }
        let queue = composer::send_queue(text, &self.attachments);
        if queue.is_empty() {
            return false;
        }
        let Some(chat) = self.chat(cx) else {
            return false;
        };
        if chat.is_read_only {
            self.say(composer::READ_ONLY_TEXT, true, cx);
            return false;
        }
        self.notice = None;
        // A bubble with these words whose send was refused is replaced by
        // this send: the words came back to the box from it.
        if let Some(words) = composer::sendable(text) {
            let stale: Vec<String> = self
                .session
                .read(cx)
                .state()
                .messages(&chat.id)
                .iter()
                .filter(|message| {
                    bb_core::send_status::is_local_failure(message)
                        && !bb_core::send_status::may_have_sent(message)
                        && message.text.as_deref().map(str::trim) == Some(words.as_str())
                })
                .map(|message| message.id.clone())
                .collect();
            for id in stale {
                self.take_failed(&id, cx);
            }
        }
        self.attachments.clear();
        self.forget_previews(cx);
        self.uploads += 1;
        let reply_to = self.reply.take().map(|reply| reply.message_id);
        cx.notify();
        self.run_sends(chat, queue, reply_to, cx)
    }

    /// Sends a queue of messages to a chat, one after another, each
    /// waiting for the one before, and none after a failure. False when
    /// the queue is empty.
    fn run_sends(
        &mut self,
        chat: Chat,
        queue: Vec<composer::Outgoing>,
        reply_to: Option<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let chat_id = chat.id.clone();
        // One message after another, each waiting for the one before, and
        // none after a failure.
        // The first bubble is in before this returns. The rest follow,
        // each when the one before has been answered.
        let mut queue = queue.into_iter();
        let Some(first) = queue.next() else {
            return false;
        };
        let mut started = Some(self.begin_send(&chat, &first, reply_to.as_deref(), cx));
        let mut text = first.text.unwrap_or_default();
        cx.spawn(async move |this, cx| {
            loop {
                let (txn, work) = match started.take() {
                    Some(started) => started,
                    None => {
                        let Some(next) = queue.next() else {
                            return;
                        };
                        let Ok(started) =
                            this.update(cx, |this, cx| this.begin_send(&chat, &next, None, cx))
                        else {
                            return;
                        };
                        text = next.text.unwrap_or_default();
                        started
                    }
                };
                let answer = work.await;
                let go_on = this
                    .update(cx, |this, cx| match answer {
                        Some(Ok(sent)) => {
                            this.outgoing.remove(&txn);
                            // The bubble takes the id Beeper will use, so the
                            // real message merges into it. Nothing to do when
                            // the real one already took its place.
                            if let Some(id) = sent.get("pendingMessageID").and_then(Value::as_str) {
                                this.session.update(cx, |session, cx| {
                                    session.state_mut(cx).rekey_message(&chat_id, &txn, id);
                                });
                            }
                            true
                        }
                        failed => {
                            let (code, message) = match failed {
                                Some(Err(error)) => (error.code(), error.to_string()),
                                _ => ("error".to_owned(), "The app is shutting down.".to_owned()),
                            };
                            // Only the bubble put in here can be failed. If
                            // it is gone, the real message arrived and did go
                            // out.
                            // With no answer the message may have gone out:
                            // the bubble then gives way if it arrives.
                            let refused = composer::should_restore(&code);
                            let still_ours = this.session.update(cx, |session, cx| {
                                let state = session.state_mut(cx);
                                if refused {
                                    state.mark_send_failed(&chat_id, &txn)
                                } else {
                                    state.mark_send_unsure(&chat_id, &txn)
                                }
                            });
                            // What is said goes under the chat it is about.
                            // If that chat is no longer the open one, the
                            // failed bubble in it says enough.
                            let here = this.chat_id.as_deref() == Some(chat_id.as_str());
                            if !still_ours {
                                if here {
                                    this.say(composer::ARRIVED_TEXT, false, cx);
                                }
                                return false;
                            }
                            if !text.is_empty() && composer::should_restore(&code) {
                                this.restored = Some((chat_id.clone(), text.clone()));
                                cx.notify();
                            }
                            if here {
                                this.say(composer::failure_text(&code, &message), true, cx);
                            }
                            false
                        }
                    })
                    .unwrap_or(false);
                if !go_on {
                    return;
                }
            }
        })
        .detach();
        true
    }

    /// Takes away a bubble of this app's whose send failed.
    pub fn discard_failed(&mut self, message_id: &str, cx: &mut Context<Self>) {
        self.take_failed(message_id, cx);
    }

    /// Sends the words of a failed bubble again, in its place.
    pub fn retry_send(&mut self, message_id: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.chat(cx) else {
            return;
        };
        if chat.is_read_only {
            self.say(composer::READ_ONLY_TEXT, true, cx);
            return;
        }
        // Looked at before the bubble goes: one with no words is left
        // where it is, since nothing could take its place.
        let words = self
            .message(message_id, cx)
            .and_then(|message| message.text)
            .and_then(|text| composer::sendable(&text));
        let Some(text) = words else {
            return;
        };
        let again = self.outgoing.get(message_id).cloned();
        let Some(failed) = self.take_failed(message_id, cx) else {
            return;
        };
        self.notice = None;
        // As it went out the first time, with its file. Without a record
        // of that, the words alone.
        let queue = match again {
            Some(outgoing) => vec![outgoing],
            None => composer::send_queue(&text, &[]),
        };
        // The same words may be back in the message box. They are on
        // their way now.
        self.withdrawn = Some((chat.id.clone(), text));
        self.run_sends(chat, queue, failed.linked_message_id, cx);
    }

    /// Words that were handed back to the message box after a failed
    /// send and have gone out since: the box lets go of them, once.
    pub fn take_withdrawn(&mut self) -> Option<(String, String)> {
        self.withdrawn.take()
    }

    /// Takes a failed bubble of this app's out of the open chat and hands
    /// it over. Nothing for any other message.
    fn take_failed(&mut self, message_id: &str, cx: &mut Context<Self>) -> Option<Message> {
        let chat_id = self.chat_id.clone()?;
        let failed = self
            .message(message_id, cx)
            .filter(bb_core::send_status::is_local_failure)?;
        self.session.update(cx, |session, cx| {
            session.state_mut(cx).remove_message(&chat_id, message_id);
        });
        self.outgoing.remove(message_id);
        cx.notify();
        Some(failed)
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
    /// Looks at the messages we lately reacted to for Beeper's own entry
    /// of our reaction, and notes the id it stands under as ours.
    fn learn_own_ids(&mut self, cx: &mut Context<Self>) {
        if self.reacted.is_empty() {
            return;
        }
        // Beeper's list comes within moments or not at all.
        self.reacted.retain(|r| r.at.elapsed() < REACTED_WAIT);
        let mut learned = Vec::new();
        {
            let state = self.session.read(cx).state();
            self.reacted.retain(|r| {
                let Some(message) = state
                    .messages(&r.chat_id)
                    .iter()
                    .find(|m| m.id == r.message_id)
                else {
                    return false;
                };
                let Some(chat) = state.chat(&r.chat_id) else {
                    return false;
                };
                let own = crate::model::thread::own_ids(state, chat, message.account_id.as_deref());
                let now = serde_json::to_value(&message.reactions)
                    .ok()
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default();
                if let Some(id) = message_menu::our_new_entry(&r.before, &now, &r.key, &own) {
                    learned.push(id);
                    return false;
                }
                // Only the entry the app put there itself so far: wait
                // on. Otherwise Beeper's list has come and told nothing.
                now.iter().any(|entry| {
                    entry.get("isSelf").and_then(Value::as_bool) == Some(true)
                        && entry.get("reactionKey").and_then(Value::as_str) == Some(r.key.as_str())
                })
            });
        }
        if !learned.is_empty() {
            self.session.update(cx, |session, cx| {
                let state = session.state_mut(cx);
                for id in &learned {
                    state.learn_own_id(id);
                }
            });
        }
    }

    fn follow_session(&mut self, cx: &mut Context<Self>) {
        // Beeper's answer about the chat that was just opened: its people
        // are checked against it, and the names on its messages brought up
        // to date, without a word.
        if let Some((chat_id, fresh)) = self
            .session
            .update(cx, |session, _| session.take_opened_chat())
        {
            let epoch = self.session.read(cx).epoch();
            self.apply_contact_info(&chat_id, &fresh, None, epoch, cx);
        }
        self.learn_own_ids(cx);
        let active = self.session.read(cx).active_chat().map(str::to_owned);
        // A message deleted on this device is not shown, so nothing is left
        // open on it: an edit would change it for everyone unseen.
        {
            let state = self.session.read(cx).state();
            if self
                .editing
                .as_ref()
                .is_some_and(|e| state.is_message_deleted(&e.message_id))
            {
                self.editing = None;
            }
            if self
                .reply
                .as_ref()
                .is_some_and(|r| state.is_message_deleted(&r.message_id))
            {
                self.reply = None;
            }
        }
        if active != self.chat_id {
            // A notice, a reply and an edit are about the chat that was open.
            self.notice = None;
            self.asked += 1;
            self.looking = false;
            self.seek_step = SEEK_PAGE;
            self.reply = None;
            self.editing = None;
            self.not_editable = None;
            self.jump = None;
            self.lit = None;
            self.attachments.clear();
            self.forget_previews(cx);
            self.uploads += 1;
            self.uploading = 0;
            match active {
                Some(chat_id) => self.begin_open(chat_id, cx),
                None => {
                    self.opening += 1;
                    self.unread_from = None;
                    self.unread_newest = None;
                    self.unread_at_open = 0;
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
        self.seek(cx);
    }

    /// Goes to the message the chat was opened at, once the chat has it.
    /// When the chat is loaded and does not have it, that is said.
    fn seek(&mut self, cx: &mut Context<Self>) {
        let Some(chat_id) = self.chat_id.clone() else {
            return;
        };
        let Some(want) = self
            .session
            .read(cx)
            .focus_message(&chat_id)
            .map(str::to_owned)
        else {
            // Nothing is asked for, so nothing is paged for either.
            self.seeking = None;
            return;
        };
        if self.status != ThreadStatus::Ready {
            return;
        }
        // Deleted on this device: it has no row, however far back the
        // pages go.
        if self.session.read(cx).state().is_message_deleted(&want) {
            self.seeking = None;
            self.session.update(cx, |session, cx| {
                session.clear_focus_message();
                session.say(message_menu::NOT_SHOWN, false, cx);
            });
            return;
        }
        let key = format!("msg:{want}");
        let present = self.items.iter().any(|item| item.key() == key);
        if !(present || self.caught_up || self.reread) {
            // The newest page is still on its way.
            return;
        }
        if !present {
            // Further back than what is loaded: older pages are read, one
            // after the other, until it is there. Nothing in between is
            // skipped, so the thread has no gap.
            if self.loading_older {
                return;
            }
            let pages = match &self.seeking {
                Some((id, pages)) if *id == want => *pages,
                _ => 0,
            };
            if self.has_more && pages < SEEK_PAGES {
                self.seeking = Some((want, pages + 1));
                self.load_older_by(self.seek_step, cx);
                return;
            }
            // The stored history does not lead to it. A copy that was
            // fetched from Beeper is shown in its place in time.
            let extra = self
                .session
                .update(cx, |session, _| session.take_focus_extra());
            if let Some(message) = extra {
                let now = Utc::now().timestamp_millis();
                self.session.update(cx, |session, cx| {
                    session
                        .state_mut(cx)
                        .upsert_messages(&chat_id, &[message], now);
                });
                self.drawn_from = None;
                self.rebuild(cx);
            }
        }
        self.seeking = None;
        self.session
            .update(cx, |session, _| session.clear_focus_message());
        // The way there is over: what said so is taken away.
        self.stop_looking(cx);
        self.jump_to(&want, cx);
    }

    fn begin_open(&mut self, chat_id: String, cx: &mut Context<Self>) {
        self.opening += 1;
        let opening = self.opening;
        self.chat_id = Some(chat_id.clone());
        self.settled = false;
        self.recent_taken = false;
        self.recent_shown = false;
        self.caught_up = false;
        self.reread = false;
        self.seeking = None;
        self.has_more = false;
        self.loading_older = false;
        self.drawn_from = None;
        self.unread_from = None;
        self.unread_newest = None;
        self.unread_at_open = self
            .session
            .read(cx)
            .state()
            .chat(&chat_id)
            .map_or(0, |chat| chat.unread());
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
        if self.opening != opening {
            return false;
        }
        let applied = self.apply_opened(chat_id, opened, cx);
        self.seek(cx);
        applied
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
        // With no catch-up running or waiting, what the store gave is all
        // there is for now.
        if !(opened.syncing || opened.queued) {
            self.caught_up = true;
        }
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
        // The page may have been read before a change of names reached
        // the store. The names Beeper last gave go on it.
        let names = self
            .names
            .as_ref()
            .filter(|(of, _)| of == chat_id)
            .map(|(_, names)| names);
        self.session.update(cx, |session, cx| {
            let state = session.state_mut(cx);
            state.upsert_messages(chat_id, &values, now);
            if let Some(names) = names {
                let renamed: Vec<Value> =
                    bb_core::contact_refresh::apply_names(state.messages(chat_id), names)
                        .renamed
                        .iter()
                        .filter_map(|message| serde_json::to_value(message).ok())
                        .collect();
                if !renamed.is_empty() {
                    state.upsert_messages(chat_id, &renamed, now);
                }
            }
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
        self.load_older_by(OLDER_PAGE, cx);
    }

    /// Reads up to `limit` older messages from the stored history.
    fn load_older_by(&mut self, limit: usize, cx: &mut Context<Self>) {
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
            move |s| async move { s.history_page(&chat_id, Some(&oldest), Some(limit)) }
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
                    _ => {
                        // No page came: a message that is looked for is
                        // not looked for any further.
                        if let Some((_, pages)) = this.seeking.as_mut() {
                            *pages = SEEK_PAGES;
                        }
                        cx.notify();
                    }
                }
                this.seek(cx);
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
        if job.state == JobState::Failed {
            // Nothing more is coming for this chat.
            self.reread = true;
            self.seek(cx);
        }
        // A walk that is under way stores older messages all the time.
        // A reader at the top of what is loaded can ask for them.
        if job.state == JobState::Backfilling
            && job.walked
            && !self.has_more
            && !self.items.is_empty()
        {
            self.has_more = true;
            cx.notify();
        }
        // The first part of a chat that had nothing stored is in: its
        // newest messages are shown now, and the chat is used as usual
        // while the walk fetches the rest.
        let first_part = job.recent
            && !self.recent_taken
            && !matches!(job.state, JobState::Done | JobState::Failed);
        if first_part {
            self.recent_taken = true;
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
                    if let Some(Ok(page)) = page {
                        this.recent_shown = true;
                        this.take_page(&chat_id, &page, false, cx);
                        this.seek(cx);
                    }
                })
                .ok();
            })
            .detach();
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
                        // What the catch-up brought is on screen after this,
                        // so a message that is still missing is not loaded.
                        this.reread = true;
                        match page {
                            Some(Ok(page)) => this.take_page(&chat_id, &page, false, cx),
                            _ => {
                                if this.status == ThreadStatus::Loading {
                                    this.status = ThreadStatus::Failed;
                                    cx.notify();
                                }
                            }
                        }
                        this.seek(cx);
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
    /// Brings the open chat up to date: its whole history is walked again,
    /// and the people in it are asked about, since a message carries the
    /// name its sender had when it was written. What came of it is said,
    /// also when nothing changed.
    pub fn refresh_chat(&mut self, cx: &mut Context<Self>) {
        let Some(chat_id) = self.chat_id.clone() else {
            return;
        };
        // The button is lit from the click, before the first word of the
        // sync.
        self.refreshing.insert(chat_id.clone());
        cx.notify();
        let epoch = self.session.read(cx).epoch();
        let backend = self.session.read(cx).backend().clone();
        let work = backend.run({
            let chat_id = chat_id.clone();
            move |service| async move {
                let queued = service.history_refresh(&chat_id);
                let fresh = service.chats_get(&chat_id, None).await;
                (queued, fresh)
            }
        });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| {
                this.refreshing.remove(&chat_id);
                cx.notify();
                // Signed out meanwhile: the answer is another account's.
                if this.session.read(cx).epoch() != epoch {
                    return;
                }
                let Some((queued, fresh)) = answer else {
                    return;
                };
                // Running or waiting already: the button did its work.
                let already = (!queued).then_some(ALREADY_SYNCING);
                match fresh {
                    Ok(fresh) => {
                        this.apply_contact_info(&chat_id, &fresh, Some(already), epoch, cx)
                    }
                    Err(error) => this.toast(format!("contact info: {error}"), true, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Whether a refresh of this chat was asked for and Beeper has not
    /// answered about its people yet.
    pub fn refreshing(&self, chat_id: &str) -> bool {
        self.refreshing.contains(chat_id)
    }

    /// Takes in what Beeper now says about a chat and its people: the
    /// chat's record, the names on the messages held, and the names in the
    /// stored history. With `announce`, what came of it is said, after the
    /// words given with it.
    fn apply_contact_info(
        &mut self,
        chat_id: &str,
        fresh: &Value,
        announce: Option<Option<&'static str>>,
        epoch: u64,
        cx: &mut Context<Self>,
    ) {
        use bb_core::contact_refresh::{
            apply_names, contact_refresh_message, contact_report, merge_chat_info, name_map,
        };
        let people: Vec<bb_core::model::Participant> = fresh
            .pointer("/participants/items")
            .and_then(|items| serde_json::from_value(items.clone()).ok())
            .unwrap_or_default();
        let names = name_map(&people, false);
        self.names = Some((chat_id.to_owned(), names.clone()));
        let now = Utc::now().timestamp_millis();
        let report = self.session.update(cx, |session, cx| {
            // A chat that is gone is not put back by an answer about it.
            session.state().chat(chat_id)?;
            let merged = merge_chat_info(session.state().chat(chat_id), Some(fresh));
            let held = session.state().messages(chat_id).to_vec();
            let report = contact_report(&people, &held, &names);
            let renamed: Vec<Value> = apply_names(&held, &names)
                .renamed
                .iter()
                .filter_map(|message| serde_json::to_value(message).ok())
                .collect();
            let state = session.state_mut(cx);
            // Put, not merged: what Beeper no longer says is gone.
            if let Some(chat) = merged {
                state.put_chat(chat);
            }
            if !renamed.is_empty() {
                state.upsert_messages(chat_id, &renamed, now);
            }
            Some(report)
        });
        let Some(report) = report else {
            return;
        };
        let said = move |written: usize| {
            let found = contact_refresh_message(&report, written);
            match announce {
                Some(Some(first)) => Some(format!("{first}. {found}")),
                Some(None) => Some(found),
                None => None,
            }
        };
        if names.is_empty() {
            if let Some(text) = said(0) {
                self.toast(text, false, cx);
            }
            return;
        }
        // The store holds every message of the chat, not only those held
        // here. The user is left out: their own messages are not renamed
        // on screen either.
        let store_names = name_map(&people, true);
        let backend = self.session.read(cx).backend().clone();
        let work = backend.run({
            let chat_id = chat_id.to_owned();
            move |service| async move { service.history_rename_senders(&chat_id, &store_names) }
        });
        cx.spawn(async move |this, cx| {
            let written = work.await;
            this.update(cx, |this, cx| {
                if this.session.read(cx).epoch() != epoch {
                    return;
                }
                match written {
                    Some(Ok(written)) => {
                        if let Some(text) = said(written as usize) {
                            this.toast(text, false, cx);
                        }
                    }
                    Some(Err(error)) if announce.is_some() => {
                        this.toast(format!("contact names: {error}"), true, cx)
                    }
                    _ => {}
                }
            })
            .ok();
        })
        .detach();
    }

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
            // A message's network badge is worked out from the accounts.
            std::hash::Hash::hash(&format!("{:?}", state.accounts()), &mut hasher);
            std::hash::Hasher::finish(&hasher)
        };
        let version = (
            state.messages_revision(&chat_id),
            state.local_version(),
            record,
        );
        if self.drawn_from == Some(version) {
            self.place_unread_line(cx);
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
        self.place_unread_line(cx);
    }

    /// Places the line above the first message that was unread when the
    /// chat was opened, once the chat's newest messages are here. It stays
    /// there until another chat is opened.
    fn place_unread_line(&mut self, cx: &mut Context<Self>) {
        let newest_known = self.caught_up || self.reread || self.recent_shown;
        if self.unread_at_open == 0 || !newest_known || self.items.is_empty() {
            return;
        }
        // The unread ones are counted back from the newest message there
        // was when the chat's newest page came. One that comes later is
        // not among them.
        if self.unread_newest.is_none() {
            self.unread_newest = self.items.iter().rev().find_map(|item| match item {
                ThreadItem::Message(row) if !row.outgoing => Some(row.id.clone()),
                _ => None,
            });
        }
        // Worked out again as older pages come in: with more unread than
        // are loaded, the first of them is further up.
        let from = first_unread(
            &self.items,
            self.unread_at_open,
            self.unread_newest.as_deref(),
            !self.has_more,
        );
        if from != self.unread_from {
            self.unread_from = from;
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
        // The chats can be listed before the start-up answer is in, and
        // much of the session does nothing until then.
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        (f, session, thread)
    }

    /// What was sent to a chat. The pages a walk asks for in the
    /// background go to the same address and are not counted.
    fn posts_to(f: &Fixture, chat_id: &str) -> Vec<bb_core::testing::RecordedRequest> {
        f.fake
            .requests_to(&format!("/v1/chats/{chat_id}/messages"))
            .into_iter()
            .filter(|r| r.method == "POST")
            .collect()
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
    fn a_chat_opened_with_unread_messages_says_where_they_begin(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        // Two were unread: the line goes above the older of them.
        assert_eq!(
            thread.read_with(cx, |t, _| t.unread_from().map(str::to_owned)),
            Some("m0238".to_owned())
        );
        // It stays there when the chat has been marked read.
        until(cx, &session, |s| {
            s.state().chat("c1").is_some_and(|c| c.unread() == 0)
        });
        f.deliver("c1", json!({"id": "new-1", "senderID": "x", "text": "fresh", "timestamp": chrono::Utc::now().timestamp_millis()}));
        until(cx, &thread, |t| {
            t.items().iter().any(|i| i.key() == "msg:new-1")
        });
        assert_eq!(
            thread.read_with(cx, |t, _| t.unread_from().map(str::to_owned)),
            Some("m0238".to_owned())
        );
        // A chat with nothing unread has no line, and coming back to the
        // first one, now read, has none either.
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        assert_eq!(
            thread.read_with(cx, |t, _| t.unread_from().map(str::to_owned)),
            None
        );
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        assert_eq!(
            thread.read_with(cx, |t, _| t.unread_from().map(str::to_owned)),
            None
        );
    }

    #[gpui::test]
    fn the_unread_line_waits_for_the_first_unread_message_to_be_loaded(cx: &mut TestAppContext) {
        let (f, _session, thread) = opened_app(cx);
        // More unread than one page of messages holds.
        f.fake
            .seed_chat(json!({"id": "c1", "title": "Sam", "type": "single", "unreadCount": 60}));
        f.fake.push_event(
            json!({"type": "chat.upserted", "chatID": "c1", "ids": ["c1"],
            "entries": [{"id": "c1", "title": "Sam", "type": "single", "unreadCount": 60}]}),
        );
        until(cx, &_session, |s| {
            s.state().chat("c1").is_some_and(|c| c.unread() == 60)
        });
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty() && !t.loading_older()
        });
        settle(cx, Duration::from_millis(200));
        let loaded = message_ids(&thread, cx).len();
        assert!(loaded < 60, "one page: {loaded}");
        assert_eq!(
            thread.read_with(cx, |t, _| t.unread_from().map(str::to_owned)),
            None
        );
        thread.update(cx, |t, cx| t.load_older(cx));
        until(cx, &thread, |t| t.unread_from().is_some());
        assert_eq!(
            thread.read_with(cx, |t, _| t.unread_from().map(str::to_owned)),
            Some("m0180".to_owned())
        );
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
        settle(cx, Duration::from_millis(300));
        let paths: Vec<String> = f
            .fake
            .requests()
            .into_iter()
            .map(|r| format!("{} {}", r.method, r.path))
            .filter(|line| line == "POST /v1/chats/c1/read" || line == "GET /v1/chats/c1")
            .collect();
        // One reading, after Beeper was told. It serves the chat's record
        // and the check of its people both.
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
            recent: false,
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
    fn the_newest_messages_show_while_the_rest_of_the_history_is_fetched(cx: &mut TestAppContext) {
        // No live events here: the reports are given by hand, in order.
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main
        });
        thread.update(cx, |t, cx| t.open("fresh", cx));
        // Nothing is stored: the chat waits for Beeper.
        settle(cx, Duration::from_millis(100));
        assert_eq!(
            thread.read_with(cx, |t, _| t.status()),
            ThreadStatus::Loading
        );
        // The first part is in the store and says so. The walk goes on.
        for n in 0..60 {
            f.backend
                .service()
                .history_upsert(
                    "fresh",
                    &serde_json::json!({"id": format!("n{n:03}"), "chatID": "fresh",
                        "timestamp": 1_700_000_000_000_i64 + n, "text": format!("recent {n}"),
                        "senderName": "Sam"}),
                )
                .unwrap();
        }
        let first = Job {
            recent: true,
            fetched: 60,
            ..job("fresh", JobState::Backfilling)
        };
        thread.update(cx, |t, cx| t.on_sync(&first, cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        let shown = message_ids(&thread, cx);
        assert_eq!(shown.len(), 50, "the fifty most recent");
        assert_eq!(shown.last().map(String::as_str), Some("n059"));
        // Older ones are a scroll away, and more is on its way.
        assert!(thread.read_with(cx, |t, _| t.has_more()));
        // The reader reached the oldest message stored so far. The walk
        // brings more, and the next report says they can be asked for.
        thread.update(cx, |t, cx| {
            t.has_more = false;
            let walking = Job {
                recent: true,
                walked: true,
                fetched: 120,
                ..job("fresh", JobState::Backfilling)
            };
            t.on_sync(&walking, cx);
            assert!(t.has_more());
        });
        // The end of the walk is taken as before.
        thread.update(cx, |t, cx| t.on_sync(&job("fresh", JobState::Done), cx));
        until(cx, &thread, |t| t.settled && t.reread);
        assert_eq!(thread.read_with(cx, |t, _| t.status()), ThreadStatus::Ready);
        assert_eq!(message_ids(&thread, cx).len(), 50);
    }

    #[gpui::test]
    fn a_long_chat_fetched_in_two_parts_ends_up_whole(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        f.backend.service().history_recent_first(true);
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        // Shown from the first part or, on a fast run, from the end of
        // the walk: either way the newest message and the unread line.
        assert_eq!(
            message_ids(&thread, cx).last().map(String::as_str),
            Some("m0239")
        );
        assert_eq!(
            thread.read_with(cx, |t, _| t.unread_from().map(str::to_owned)),
            Some("m0238".to_owned())
        );
        // The chat is written in while the rest comes.
        assert!(thread.update(cx, |t, cx| t.send_text("hello", cx)));
        until_true(cx, "the send reached Beeper", || {
            !posts_to(&f, "c1").is_empty()
        });
        // The walk ends with all of it stored.
        until(cx, &thread, |t| t.settled && t.reread);
        let stored = f.backend.service().history_span("c1").unwrap().0;
        assert!(stored >= 240, "{stored} stored");
        assert!(thread.read_with(cx, |t, _| t.has_more()));
        let job = f
            .backend
            .service()
            .history_jobs()
            .unwrap()
            .into_iter()
            .find(|job| job.chat_id == "c1")
            .unwrap();
        assert!(job.recent && job.complete, "{job:?}");
        let _ = session;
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
    fn refreshing_a_chat_puts_the_peoples_new_names_on_its_messages(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        // The check of the people that opening makes is over.
        settle(cx, Duration::from_millis(300));
        // Sam has since taken a new name.
        f.fake.seed_chat(json!({
            "id": "c1", "title": "Samantha",
            "participants": {"items": [
                {"id": "@sam:beeper.com", "fullName": "Samantha"},
                {"id": "me", "fullName": "Me", "isSelf": true},
            ]},
        }));
        // Beeper has the new name on the messages too. The refresh also
        // fetches those, and what it fetches may reach the store after
        // the names were put there.
        f.fake.rename_sender("c1", "@sam:beeper.com", "Samantha");
        thread.update(cx, |t, cx| t.refresh_chat(cx));
        until(cx, &session, |s| {
            s.toast()
                .is_some_and(|toast| toast.text.starts_with("Updated "))
        });
        let toast = session.read_with(cx, |s, _| s.toast().unwrap().text.clone());
        assert!(
            toast.ends_with("names: Samantha") || toast.ends_with("name: Samantha"),
            "{toast}"
        );
        // On screen, in the list's record of the chat, and in the store.
        session.read_with(cx, |s, _| {
            let held = s.state().messages("c1");
            assert!(!held.is_empty());
            assert!(
                held.iter()
                    .filter(|m| !m.is_sender)
                    .all(|m| m.sender_name.as_deref() == Some("Samantha"))
            );
            assert_eq!(
                s.state().chat("c1").unwrap().title.as_deref(),
                Some("Samantha")
            );
        });
        let stored = f.backend.service().history_open("c1").unwrap();
        assert!(
            stored
                .messages
                .iter()
                .filter(|m| !m.is_sender)
                .all(|m| m.sender_name.as_deref() == Some("Samantha"))
        );
    }

    #[gpui::test]
    fn a_refresh_takes_beepers_word_for_muted_and_leaves_no_chat_behind_after_a_sign_out(
        cx: &mut TestAppContext,
    ) {
        let (f, session, thread) = opened_app(cx);
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        settle(cx, Duration::from_millis(300));
        // Held as muted here; Beeper says it is not.
        session.update(cx, |s, cx| {
            s.state_mut(cx)
                .upsert_chat(&json!({"id": "c1", "isMuted": true}));
        });
        f.fake
            .seed_chat(json!({"id": "c1", "title": "Sam", "isMuted": false}));
        thread.update(cx, |t, cx| t.refresh_chat(cx));
        // Lit from the click on.
        assert!(thread.read_with(cx, |t, _| t.refreshing("c1")));
        until(cx, &session, |s| {
            s.state().chat("c1").is_some_and(|chat| !chat.is_muted)
        });
        until(cx, &thread, |t| !t.refreshing("c1"));
        // What the first refresh said has gone by.
        cx.executor().advance_clock(Duration::from_secs(6));
        until(cx, &session, |s| s.toast().is_none());
        // Signed out while Beeper is asked: nothing of the answer is kept
        // and nothing is said.
        thread.update(cx, |t, cx| t.refresh_chat(cx));
        session.update(cx, |s, cx| s.sign_out(cx));
        settle(cx, Duration::from_millis(500));
        session.read_with(cx, |s, _| {
            assert!(s.state().chat("c1").is_none());
            assert!(s.toast().is_none(), "{:?}", s.toast().map(|t| &t.text));
        });
    }

    #[gpui::test]
    fn a_refresh_that_cannot_ask_beeper_says_so(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        settle(cx, Duration::from_millis(300));
        // More than one: the walk of the history asks under the same path.
        for _ in 0..4 {
            f.fake
                .fail_next_on("GET", "/v1/chats/c1", 500, json!({"message": "no"}));
        }
        thread.update(cx, |t, cx| t.refresh_chat(cx));
        until(cx, &session, |s| {
            s.toast()
                .is_some_and(|toast| toast.error && toast.text.starts_with("contact info"))
        });
    }

    #[gpui::test]
    fn the_check_of_the_people_on_opening_renames_without_a_word(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        // Opening asks about the chat's people.
        until_true(cx, "the chat asked about", || {
            !f.fake.requests_to("/v1/chats/c1").is_empty()
        });
        settle(cx, Duration::from_millis(300));
        f.fake.seed_chat(json!({
            "id": "c1", "title": "Samantha",
            "participants": {"items": [{"id": "@sam:beeper.com", "fullName": "Samantha"}]},
        }));
        // What opening does once the messages are there.
        session.update(cx, |s, cx| s.after_open(cx));
        until(cx, &session, |s| {
            let held = s.state().messages("c1");
            !held.is_empty()
                && held
                    .iter()
                    .filter(|m| !m.is_sender)
                    .all(|m| m.sender_name.as_deref() == Some("Samantha"))
        });
        settle(cx, Duration::from_millis(300));
        assert!(session.read_with(cx, |s, _| s.toast().is_none()));
    }

    #[gpui::test]
    fn a_refresh_that_changes_nothing_says_so(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        f.fake.seed_chat(json!({
            "id": "c1", "title": "Sam",
            "participants": {"items": [{"id": "@sam:beeper.com", "fullName": "Sam"}]},
        }));
        thread.update(cx, |t, cx| t.refresh_chat(cx));
        until(cx, &session, |s| {
            s.toast()
                .is_some_and(|toast| toast.text == "No contact changes")
        });
        // Someone Beeper knows only by a number.
        f.fake.seed_chat(json!({
            "id": "c1", "title": "Sam",
            "participants": {"items": [{"id": "@n:beeper.com", "phoneNumber": "+15550100"}]},
        }));
        thread.update(cx, |t, cx| t.refresh_chat(cx));
        until(cx, &session, |s| {
            s.toast()
                .is_some_and(|toast| toast.text == "Beeper has no name yet for +15550100")
        });
    }

    #[gpui::test]
    fn refreshing_with_no_chat_open_does_nothing(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        settle(cx, Duration::from_millis(400));
        let asked = f.fake.requests().len();
        thread.update(cx, |t, cx| t.refresh_chat(cx));
        settle(cx, Duration::from_millis(200));
        assert_eq!(f.fake.requests().len(), asked);
        assert!(session.read_with(cx, |s, _| s.toast().is_none()));
    }

    #[gpui::test]
    fn typing_in_a_chat_marks_it_read(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        // Nothing open: typing marks nothing.
        session.update(cx, |s, cx| s.mark_read_on_typing(cx));
        // Opened in the background, so it is still unread.
        session.update(cx, |s, cx| s.set_window_active(false, cx));
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        settle(cx, Duration::from_millis(300));
        assert!(!f.marked_read("c1"));
        // Typing a reply is reading what is replied to. It does not wait
        // for the window to say it is in front.
        session.update(cx, |s, cx| s.mark_read_on_typing(cx));
        until_true(cx, "marked read on typing", || f.marked_read("c1"));
        until(cx, &session, |s| {
            s.state().chat("c1").is_some_and(|chat| chat.unread() == 0)
        });
        // Read already: typing on asks nothing more.
        let asked = f.fake.requests_to("/v1/chats/c1/read").len();
        session.update(cx, |s, cx| s.mark_read_on_typing(cx));
        settle(cx, Duration::from_millis(300));
        assert_eq!(f.fake.requests_to("/v1/chats/c1/read").len(), asked);
    }

    #[gpui::test]
    fn a_mark_that_failed_is_not_asked_again_at_every_key(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        session.update(cx, |s, cx| s.set_window_active(false, cx));
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        f.fake
            .fail_next_on("POST", "/v1/chats/c1/read", 500, json!({"message": "no"}));
        session.update(cx, |s, cx| s.mark_read_on_typing(cx));
        until_true(cx, "the mark asked for", || f.marked_read("c1"));
        until(cx, &session, |s| s.mark_failed_lately("c1"));
        for _ in 0..5 {
            session.update(cx, |s, cx| s.mark_read_on_typing(cx));
        }
        settle(cx, Duration::from_millis(300));
        assert_eq!(f.fake.requests_to("/v1/chats/c1/read").len(), 1);
        assert!(session.read_with(cx, |s, _| {
            s.state().chat("c1").is_some_and(|chat| chat.unread() > 0)
        }));
    }

    #[gpui::test]
    fn typing_marks_nothing_read_with_the_setting_off(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        let mut patch = serde_json::Map::new();
        patch.insert("markReadOnOpen".into(), json!(false));
        session.update(cx, |s, cx| s.save_settings(patch, cx));
        until(cx, &session, |s| !s.settings().mark_read_on_open);
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        session.update(cx, |s, cx| s.mark_read_on_typing(cx));
        settle(cx, Duration::from_millis(300));
        assert!(!f.marked_read("c1"));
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
        // Opening also asks about the chat's people. That request is let
        // finish, so a test that shuts the fake or fails its next answer
        // meets its own request.
        until_true(cx, "the chat's people asked about", || {
            !f.fake.requests_to("/v1/chats/c1").is_empty()
        });
        settle(cx, Duration::from_millis(150));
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
    fn a_failed_send_can_be_sent_again_or_taken_away(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_chat(cx);
        f.fake.fail_next_send(500, json!({"message": "no"}));
        assert!(thread.update(cx, |t, cx| t.send_text("hello", cx)));
        until(cx, &session, |s| {
            s.state()
                .messages("c1")
                .iter()
                .any(|m| send_state(m) == SendState::Failed)
        });
        let failed = sent(&session, cx)[0].0.clone();
        // Sent again: the failed bubble goes, and a new one goes out with
        // the same words.
        let sends = posts_to(&f, "c1").len();
        thread.update(cx, |t, cx| t.retry_send(&failed, cx));
        until_true(cx, "the message was sent again", || {
            posts_to(&f, "c1").len() > sends
        });
        until(cx, &session, |s| {
            let ours: Vec<_> = s
                .state()
                .messages("c1")
                .iter()
                .filter(|m| m.text.as_deref() == Some("hello"))
                .collect();
            ours.len() == 1 && send_state(ours[0]) != SendState::Failed
        });
        assert!(session.read_with(cx, |s, _| {
            !s.state().messages("c1").iter().any(|m| m.id == failed)
        }));

        // Taken away: nothing is sent.
        f.fake.fail_next_send(500, json!({"message": "no"}));
        assert!(thread.update(cx, |t, cx| t.send_text("second", cx)));
        until(cx, &session, |s| {
            s.state()
                .messages("c1")
                .iter()
                .any(|m| send_state(m) == SendState::Failed)
        });
        let failed = session.read_with(cx, |s, _| {
            s.state()
                .messages("c1")
                .iter()
                .find(|m| send_state(m) == SendState::Failed)
                .map(|m| m.id.clone())
                .unwrap()
        });
        let sends = posts_to(&f, "c1").len();
        thread.update(cx, |t, cx| t.discard_failed(&failed, cx));
        settle(cx, Duration::from_millis(200));
        assert!(session.read_with(cx, |s, _| {
            !s.state().messages("c1").iter().any(|m| m.id == failed)
        }));
        assert_eq!(posts_to(&f, "c1").len(), sends);
        // A message that did not fail is left alone by both.
        thread.update(cx, |t, cx| {
            t.discard_failed("m0239", cx);
            t.retry_send("m0239", cx);
        });
        settle(cx, Duration::from_millis(200));
        assert!(session.read_with(cx, |s, _| {
            s.state().messages("c1").iter().any(|m| m.id == "m0239")
        }));
        assert_eq!(posts_to(&f, "c1").len(), sends);
    }

    #[gpui::test]
    fn a_failed_send_goes_out_again_with_its_file(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_chat(cx);
        thread.update(cx, |t, cx| {
            t.attach_bytes(vec![1, 2], "pasted-image.png", "image/png", 10, cx)
        });
        until(cx, &thread, |t| t.attachments().len() == 1);
        f.fake.fail_next_send(500, json!({"message": "no"}));
        assert!(thread.update(cx, |t, cx| t.send_text("look", cx)));
        until(cx, &session, |s| {
            s.state()
                .messages("c1")
                .iter()
                .any(|m| send_state(m) == SendState::Failed)
        });
        let failed = sent(&session, cx)[0].0.clone();
        let before = posts_to(&f, "c1").len();
        thread.update(cx, |t, cx| t.retry_send(&failed, cx));
        until_true(cx, "sent again", || posts_to(&f, "c1").len() > before);
        let again = posts_to(&f, "c1").pop().unwrap();
        assert_eq!(again.body["text"], "look");
        assert_eq!(again.body["attachment"]["fileName"], "pasted-image.png");
        // The words were handed back to the box by the failure. They are
        // on their way now, and the box is told to let go of them.
        assert_eq!(
            thread.update(cx, |t, _| t.take_withdrawn()),
            Some(("c1".to_owned(), "look".to_owned()))
        );
    }

    #[gpui::test]
    fn sending_the_words_of_a_refused_send_again_replaces_its_bubble(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_chat(cx);
        f.fake.fail_next_send(500, json!({"message": "no"}));
        assert!(thread.update(cx, |t, cx| t.send_text("hello", cx)));
        until(cx, &session, |s| {
            s.state()
                .messages("c1")
                .iter()
                .any(|m| send_state(m) == SendState::Failed)
        });
        // The words are in the box again, and Enter sends them.
        assert!(thread.update(cx, |t, cx| t.send_text("hello", cx)));
        until(cx, &session, |s| {
            let ours: Vec<_> = s
                .state()
                .messages("c1")
                .iter()
                .filter(|m| m.text.as_deref() == Some("hello"))
                .collect();
            ours.len() == 1 && send_state(ours[0]) != SendState::Failed
        });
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

    use crate::model::message_menu::{
        ATTACHMENT_BEFORE_EDIT, DELETED_NOTE, EDITED_NOTE, EMPTY_EDIT_TEXT, NOT_SHOWN, NOT_STORED,
        TOO_FAR_BACK, too_far_text,
    };

    /// The group chat open, with one message of ours in it, sent a minute ago.
    fn opened_with_own(cx: &mut TestAppContext) -> (Fixture, Entity<Session>, Entity<ThreadStore>) {
        let (f, session, thread) = opened_app(cx);
        f.fake.seed_messages(
            "c2",
            vec![
                json!({"id": "mine", "chatID": "c2", "isSender": true, "senderID": "me",
                "text": "Tom &amp; I are late", "sortKey": "9",
                "timestamp": (chrono::Utc::now() - chrono::Duration::seconds(60)).to_rfc3339()}),
            ],
        );
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && t.items().iter().any(|i| i.key() == "msg:mine")
        });
        (f, session, thread)
    }

    fn text_of(session: &Entity<Session>, id: &str, cx: &mut TestAppContext) -> Option<String> {
        session.read_with(cx, |s, _| {
            s.state()
                .messages("c2")
                .iter()
                .find(|m| m.id == id)
                .and_then(|m| m.text.clone())
        })
    }

    #[gpui::test]
    fn a_reply_goes_out_with_the_message_it_answers(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_with_own(cx);
        thread.update(cx, |t, cx| t.start_reply("t0001", cx));
        let reply = thread.read_with(cx, |t, _| t.reply_to().cloned()).unwrap();
        assert_eq!(reply.message_id, "t0001");
        assert!(
            reply.preview.starts_with("Replying to: "),
            "{}",
            reply.preview
        );
        assert!(thread.update(cx, |t, cx| t.send_text("yes", cx)));
        // The reply is used up, and the bubble points at the message.
        assert_eq!(thread.read_with(cx, |t, _| t.reply_to().cloned()), None);
        let linked = session.read_with(cx, |s, _| {
            s.state()
                .messages("c2")
                .iter()
                .find(|m| m.id.starts_with("~txn:"))
                .and_then(|m| m.linked_message_id.clone())
        });
        assert_eq!(linked.as_deref(), Some("t0001"));
        until_true(cx, "the send reached Beeper", || {
            f.fake
                .requests_to("/v1/chats/c2/messages")
                .iter()
                .any(|r| r.method == "POST")
        });
        let posted = f
            .fake
            .requests_to("/v1/chats/c2/messages")
            .into_iter()
            .find(|r| r.method == "POST")
            .unwrap();
        assert_eq!(posted.body["replyToMessageID"], "t0001");
        // Cancelling, and a message that is not there.
        thread.update(cx, |t, cx| {
            t.start_reply("t0000", cx);
            t.cancel_reply(cx);
            assert_eq!(t.reply_to(), None);
            t.start_reply("nope", cx);
            assert_eq!(t.reply_to(), None);
        });
    }

    #[gpui::test]
    fn leaving_the_chat_drops_the_reply_and_the_edit(cx: &mut TestAppContext) {
        let (_f, _session, thread) = opened_with_own(cx);
        thread.update(cx, |t, cx| t.start_reply("t0001", cx));
        thread.update(cx, |t, cx| t.open("c1", cx));
        assert_eq!(thread.read_with(cx, |t, _| t.reply_to().cloned()), None);
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        assert!(
            thread
                .update(cx, |t, cx| t.start_edit("mine", cx))
                .is_some()
        );
        thread.update(cx, |t, cx| t.close(cx));
        assert_eq!(thread.read_with(cx, |t, _| t.editing().cloned()), None);
    }

    #[gpui::test]
    fn an_edit_is_saved_to_beeper_and_shown(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_with_own(cx);
        // Someone else's message cannot be edited.
        assert_eq!(thread.update(cx, |t, cx| t.start_edit("t0001", cx)), None);
        assert_eq!(thread.read_with(cx, |t, _| t.editing().cloned()), None);
        // Starting an edit gives the text as it reads, and drops a reply.
        thread.update(cx, |t, cx| t.start_reply("t0001", cx));
        let original = thread.update(cx, |t, cx| t.start_edit("mine", cx));
        assert_eq!(original.as_deref(), Some("Tom & I are late"));
        assert_eq!(thread.read_with(cx, |t, _| t.reply_to().cloned()), None);
        let editing = thread.read_with(cx, |t, _| t.editing().cloned()).unwrap();
        assert_eq!(editing.message_id, "mine");
        assert_eq!(editing.banner, "Editing message: Tom & I are late");
        // Nothing typed: refused, still editing.
        assert_eq!(
            thread.update(cx, |t, cx| t.save_edit("  ", cx)),
            EditStep::Empty
        );
        assert_eq!(
            thread.read_with(cx, |t, _| t.notice().cloned()),
            Some(Notice {
                text: EMPTY_EDIT_TEXT.into(),
                error: true
            })
        );
        assert!(thread.read_with(cx, |t, _| t.editing().is_some()));
        // New text: saved.
        assert_eq!(
            thread.update(cx, |t, cx| t.save_edit(" Tom & I are here ", cx)),
            EditStep::Save("Tom & I are here".into())
        );
        until(cx, &thread, |t| t.editing().is_none());
        assert_eq!(
            thread.read_with(cx, |t, _| t.notice().cloned()),
            Some(Notice {
                text: EDITED_NOTE.into(),
                error: false
            })
        );
        let put = f
            .fake
            .requests_to("/v1/chats/c2/messages/mine")
            .into_iter()
            .find(|r| r.method == "PUT")
            .unwrap();
        assert_eq!(put.body["text"], "Tom & I are here");
        assert_eq!(
            text_of(&session, "mine", cx).as_deref(),
            Some("Tom &amp; I are here")
        );
        let edited = session.read_with(cx, |s, _| {
            s.state()
                .messages("c2")
                .iter()
                .find(|m| m.id == "mine")
                .map(|m| m.edited_timestamp.is_some())
        });
        assert_eq!(edited, Some(true));
    }

    #[gpui::test]
    fn an_edit_with_the_same_text_or_a_refusal_changes_nothing(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_with_own(cx);
        thread.update(cx, |t, cx| t.start_edit("mine", cx));
        assert_eq!(
            thread.update(cx, |t, cx| t.save_edit("Tom & I are late", cx)),
            EditStep::Unchanged
        );
        assert_eq!(thread.read_with(cx, |t, _| t.editing().cloned()), None);
        assert!(
            f.fake
                .requests_to("/v1/chats/c2/messages/mine")
                .iter()
                .all(|r| r.method != "PUT")
        );
        // Beeper refuses: the edit stays open and the reason is shown.
        thread.update(cx, |t, cx| t.start_edit("mine", cx));
        f.fake.fail_next_on(
            "PUT",
            "/messages/mine",
            403,
            json!({"message": "Too old to edit"}),
        );
        thread.update(cx, |t, cx| t.save_edit("changed", cx));
        until(cx, &thread, |t| t.notice().is_some_and(|n| n.error));
        let notice = thread.read_with(cx, |t, _| t.notice().cloned()).unwrap();
        assert!(
            notice.text.starts_with("Could not edit the message: "),
            "{}",
            notice.text
        );
        assert!(thread.read_with(cx, |t, _| t.editing().is_some()));
        assert_eq!(
            text_of(&session, "mine", cx).as_deref(),
            Some("Tom &amp; I are late")
        );
        thread.update(cx, |t, cx| t.cancel_edit(cx));
        assert_eq!(thread.read_with(cx, |t, _| t.editing().cloned()), None);
    }

    fn reaction_keys(s: &Session, id: &str) -> Vec<String> {
        s.state()
            .messages("c2")
            .iter()
            .find(|m| m.id == id)
            .map(|m| {
                m.reactions
                    .iter()
                    .filter_map(|r| r.key().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }

    #[gpui::test]
    fn a_reaction_is_added_and_taken_away_on_beeper_and_here(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_with_own(cx);
        thread.update(cx, |t, cx| t.toggle_reaction("t0001", "\u{1F44D}", cx));
        until(cx, &session, |s| reaction_keys(s, "t0001") == ["\u{1F44D}"]);
        let posted = f.fake.requests_to("/v1/chats/c2/messages/t0001/reactions");
        assert_eq!(posted.len(), 1);
        assert_eq!(posted[0].method, "POST");
        assert_eq!(posted[0].body["reactionKey"], "\u{1F44D}");
        // Again: taken away.
        thread.update(cx, |t, cx| t.toggle_reaction("t0001", "\u{1F44D}", cx));
        until(cx, &session, |s| reaction_keys(s, "t0001").is_empty());
        let removed: Vec<_> = f
            .fake
            .requests()
            .into_iter()
            .filter(|r| r.method == "DELETE" && r.path.contains("/messages/t0001/reactions/"))
            .collect();
        assert_eq!(removed.len(), 1);
        // Beeper refuses: nothing changes here, and the reason is shown.
        f.fake.fail_next_on(
            "POST",
            "/reactions",
            500,
            json!({"message": "no reactions here"}),
        );
        thread.update(cx, |t, cx| t.toggle_reaction("t0001", "\u{2705}", cx));
        until(cx, &thread, |t| t.notice().is_some_and(|n| n.error));
        assert!(session.read_with(cx, |s, _| reaction_keys(s, "t0001").is_empty()));
    }

    #[gpui::test]
    fn the_id_beeper_gives_our_reaction_is_learned_when_its_list_arrives(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_with_own(cx);
        let target = session.read_with(cx, |s, _| {
            s.state()
                .messages("c2")
                .last()
                .map(|m| m.id.clone())
                .unwrap()
        });
        thread.update(cx, |t, cx| t.toggle_reaction(&target, "+", cx));
        until(cx, &session, |s| reaction_keys(s, &target) == ["+"]);
        // Beeper's own list for the message arrives, as a live event
        // brings it: our reaction under an id the app does not know.
        session.update(cx, |s, cx| {
            let current = s
                .state()
                .messages("c2")
                .iter()
                .find(|m| m.id == target)
                .cloned()
                .unwrap();
            let mut stored = serde_json::to_value(&current).unwrap();
            stored["reactions"] =
                json!([{"id": "r", "reactionKey": "+", "participantID": "@secret-self:beeper"}]);
            s.state_mut(cx).upsert_message("c2", &stored, 1);
        });
        until(cx, &session, |s| {
            s.state()
                .learned_own_ids()
                .iter()
                .any(|id| id == "@secret-self:beeper")
        });
        // The chip is ours, counts one, and the next press takes the
        // reaction away.
        until(cx, &thread, |t| {
            t.items().iter().any(|item| match item {
                crate::model::thread::ThreadItem::Message(row) => {
                    row.id == target
                        && row.reactions.len() == 1
                        && row.reactions[0].mine
                        && row.reactions[0].label == "+ 1"
                }
                _ => false,
            })
        });
        thread.update(cx, |t, cx| t.toggle_reaction(&target, "+", cx));
        until(cx, &session, |s| reaction_keys(s, &target).is_empty());
    }

    #[gpui::test]
    fn on_google_voice_a_reaction_goes_out_as_a_text_message(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_with_own(cx);
        session.update(cx, |s, cx| {
            s.state_mut(cx)
                .upsert_chat(&json!({"id": "c2", "network": "Google Voice"}));
        });
        let sends = |f: &Fixture| {
            f.fake
                .requests()
                .into_iter()
                .filter(|r| r.method == "POST" && r.path == "/v1/chats/c2/messages")
                .collect::<Vec<_>>()
        };
        let chips = |t: &ThreadStore| -> Vec<(String, bool)> {
            t.items()
                .iter()
                .find_map(|item| match item {
                    ThreadItem::Message(row) if row.id == "mine" => Some(
                        row.reactions
                            .iter()
                            .map(|chip| (chip.label.clone(), chip.mine))
                            .collect(),
                    ),
                    _ => None,
                })
                .unwrap_or_default()
        };
        thread.update(cx, |t, cx| t.toggle_reaction("mine", "\u{1F44D}", cx));
        until_true(cx, "the text went out", || sends(&f).len() == 1);
        assert_eq!(
            sends(&f)[0].body["text"],
            "\u{1F44D} to \"Tom & I are late\""
        );
        // Beeper's reactions were not asked for anything.
        assert!(
            f.fake
                .requests()
                .iter()
                .all(|r| !r.path.contains("/reactions"))
        );
        // The message shows the reaction as ours, and the text that
        // carried it is no bubble of its own.
        until(cx, &thread, |t| {
            chips(t) == [("\u{1F44D} 1".to_owned(), true)]
        });
        let shown = message_ids(&thread, cx);
        assert_eq!(shown.iter().filter(|id| id.as_str() == "mine").count(), 1);
        let texts = session.read_with(cx, |s, _| {
            crate::model::sms_reactions::folded(s.state().messages("c2")).hidden
        });
        assert!(shown.iter().all(|id| !texts.contains(id)), "{shown:?}");
        // The same again cannot take it back: it says so and sends
        // nothing.
        thread.update(cx, |t, cx| t.toggle_reaction("mine", "\u{1F44D}", cx));
        assert_eq!(
            thread.read_with(cx, |t, _| t.notice().map(|n| n.text.clone())),
            Some(crate::model::sms_reactions::NO_TAKING_BACK.to_owned())
        );
        settle(cx, Duration::from_millis(100));
        assert_eq!(sends(&f).len(), 1);
        // The key for a favourite goes to the newest real message, not
        // to the text that carried the reaction.
        thread.update(cx, |t, cx| t.react_quick(1, cx));
        until_true(cx, "the second text went out", || sends(&f).len() == 2);
        assert_eq!(
            sends(&f)[1].body["text"],
            "\u{2764}\u{FE0F} to \"Tom & I are late\""
        );
    }

    #[gpui::test]
    fn a_favourite_reaction_goes_to_the_newest_message_by_its_number(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_with_own(cx);
        let newest = session.read_with(cx, |s, _| {
            crate::model::quick_reactions::target(s.state().messages("c2"), |_| false)
                .map(str::to_owned)
                .unwrap()
        });
        // The first favourite, as the settings start with it.
        thread.update(cx, |t, cx| t.react_quick(0, cx));
        until(cx, &session, |s| reaction_keys(s, &newest) == ["\u{1F44D}"]);
        let posted = f
            .fake
            .requests_to(&format!("/v1/chats/c2/messages/{newest}/reactions"));
        assert_eq!(posted.len(), 1);
        assert_eq!(posted[0].body["reactionKey"], "\u{1F44D}");
        // The same key again takes it away.
        thread.update(cx, |t, cx| t.react_quick(0, cx));
        until(cx, &session, |s| reaction_keys(s, &newest).is_empty());
        // A number with no favourite says so and asks Beeper nothing.
        f.fake.clear_requests();
        thread.update(cx, |t, cx| t.react_quick(8, cx));
        assert_eq!(
            thread.read_with(cx, |t, _| t.notice().map(|n| n.text.clone())),
            Some(crate::model::quick_reactions::NONE_THERE.to_owned())
        );
        settle(cx, Duration::from_millis(100));
        assert!(
            f.fake
                .requests()
                .iter()
                .all(|r| !r.path.contains("/reactions"))
        );
    }

    #[gpui::test]
    fn deleting_removes_the_message_on_beeper_and_here(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_with_own(cx);
        // Not ours: nothing happens.
        thread.update(cx, |t, cx| t.delete_message("t0001", cx));
        settle(cx, Duration::from_millis(150));
        assert!(
            f.fake
                .requests_to("/v1/chats/c2/messages/t0001")
                .iter()
                .all(|r| r.method != "DELETE")
        );
        // Refused: it stays.
        f.fake.fail_next_on(
            "DELETE",
            "/messages/mine",
            500,
            json!({"message": "cannot"}),
        );
        thread.update(cx, |t, cx| t.delete_message("mine", cx));
        until(cx, &thread, |t| t.notice().is_some_and(|n| n.error));
        assert!(text_of(&session, "mine", cx).is_some());
        thread.update(cx, |t, cx| t.delete_message("mine", cx));
        until(cx, &session, |s| {
            s.state().messages("c2").iter().all(|m| m.id != "mine")
        });
        until(cx, &thread, |t| {
            t.notice()
                == Some(&Notice {
                    text: DELETED_NOTE.into(),
                    error: false,
                })
        });
        assert!(
            f.fake
                .requests_to("/v1/chats/c2/messages/mine")
                .iter()
                .any(|r| r.method == "DELETE")
        );
        until(cx, &thread, |t| {
            t.items().iter().all(|i| i.key() != "msg:mine")
        });
    }

    #[gpui::test]
    fn two_quick_clicks_on_a_reaction_ask_beeper_once(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_with_own(cx);
        thread.update(cx, |t, cx| {
            t.toggle_reaction("t0001", "\u{1F44D}", cx);
            t.toggle_reaction("t0001", "\u{1F44D}", cx);
        });
        until(cx, &session, |s| reaction_keys(s, "t0001") == ["\u{1F44D}"]);
        settle(cx, Duration::from_millis(200));
        assert!(session.read_with(cx, |s, _| reaction_keys(s, "t0001") == ["\u{1F44D}"]));
        assert_eq!(
            f.fake
                .requests_to("/v1/chats/c2/messages/t0001/reactions")
                .len(),
            1
        );
    }

    #[gpui::test]
    fn a_reaction_a_live_event_already_showed_is_not_undone_by_the_answer(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_with_own(cx);
        thread.update(cx, |t, cx| t.toggle_reaction("t0001", "\u{1F44D}", cx));
        // The event with our reaction lands before the answer.
        session.update(cx, |s, cx| {
            let mut m = serde_json::to_value(
                s.state()
                    .messages("c2")
                    .iter()
                    .find(|m| m.id == "t0001")
                    .unwrap(),
            )
            .unwrap();
            m["reactions"] = json!([{"key": "\u{1F44D}", "count": 1, "isSelf": true}]);
            s.state_mut(cx).upsert_message("c2", &m, 0);
        });
        settle(cx, Duration::from_millis(400));
        assert!(session.read_with(cx, |s, _| reaction_keys(s, "t0001") == ["\u{1F44D}"]));
    }

    #[gpui::test]
    fn a_second_save_while_one_is_on_its_way_sends_nothing(cx: &mut TestAppContext) {
        let (f, _session, thread) = opened_with_own(cx);
        thread.update(cx, |t, cx| {
            t.start_edit("mine", cx);
            t.save_edit("changed", cx);
            t.save_edit("changed", cx);
        });
        until(cx, &thread, |t| t.editing().is_none());
        settle(cx, Duration::from_millis(150));
        let puts = f
            .fake
            .requests_to("/v1/chats/c2/messages/mine")
            .iter()
            .filter(|r| r.method == "PUT")
            .count();
        assert_eq!(puts, 1);
    }

    #[gpui::test]
    fn the_answer_to_an_old_save_does_not_end_a_newer_edit(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_with_own(cx);
        thread.update(cx, |t, cx| {
            t.start_edit("mine", cx);
            t.save_edit("first", cx);
            t.cancel_edit(cx);
            t.start_edit("mine", cx);
        });
        until(cx, &session, |s| {
            s.state()
                .messages("c2")
                .iter()
                .any(|m| m.id == "mine" && m.edited_timestamp.is_some())
        });
        settle(cx, Duration::from_millis(100));
        assert!(thread.read_with(cx, |t, _| t.editing().is_some()));
    }

    #[gpui::test]
    fn an_edit_refused_after_the_chat_was_left_is_still_reported_and_kept(cx: &mut TestAppContext) {
        let (f, _session, thread) = opened_with_own(cx);
        f.fake
            .fail_next_on("PUT", "/messages/mine", 403, json!({"message": "Too old"}));
        thread.update(cx, |t, cx| {
            t.start_edit("mine", cx);
            t.save_edit("my careful rewrite", cx);
            t.open("c1", cx);
        });
        until(cx, &thread, |t| t.notice().is_some_and(|n| n.error));
        let notice = thread.read_with(cx, |t, _| t.notice().cloned()).unwrap();
        assert!(
            notice.text.starts_with("Could not edit the message: "),
            "{}",
            notice.text
        );
        assert_eq!(
            thread.update(cx, |t, _| t.take_restored()),
            Some(("c2".into(), "my careful rewrite".into()))
        );
    }

    #[gpui::test]
    fn a_deleted_message_does_not_come_back_when_the_chat_is_reopened(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_with_own(cx);
        thread.update(cx, |t, cx| t.delete_message("mine", cx));
        until(cx, &session, |s| {
            s.state().messages("c2").iter().all(|m| m.id != "mine")
        });
        settle(cx, Duration::from_millis(200));
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        settle(cx, Duration::from_millis(300));
        let back = session.read_with(cx, |s, _| {
            s.state()
                .messages("c2")
                .iter()
                .find(|m| m.id == "mine")
                .map(|m| (m.is_deleted, m.text.clone()))
        });
        assert!(
            matches!(back, None | Some((true, _))),
            "the deleted message is shown again: {back:?}"
        );
    }

    fn files(dir: &std::path::Path, names: &[(&str, usize)]) -> Vec<std::path::PathBuf> {
        names
            .iter()
            .map(|(name, size)| {
                let path = dir.join(name);
                std::fs::write(&path, vec![7u8; *size]).unwrap();
                path
            })
            .collect()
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
    fn files_are_uploaded_and_wait_in_the_box(cx: &mut TestAppContext) {
        let (f, _session, thread) = opened_chat(cx);
        let dir = tempfile::tempdir().unwrap();
        let paths = files(dir.path(), &[("cat.png", 10), ("notes.txt", 20)]);
        thread.update(cx, |t, cx| t.attach_paths(paths, Some(1000), true, cx));
        until(cx, &thread, |t| t.attachments().len() == 2);
        let waiting = thread.read_with(cx, |t, _| t.attachments().to_vec());
        assert_eq!(waiting[0].file_name, "cat.png");
        assert_eq!(waiting[0].upload_id, "upload-1");
        assert_eq!(waiting[1].file_name, "notes.txt");
        assert_eq!(waiting[1].upload_id, "upload-2");
        assert_eq!(f.fake.requests_to("/v1/assets/upload").len(), 2);
        until(cx, &thread, |t| {
            t.notice()
                == Some(&Notice {
                    text: "Attached 2 files".into(),
                    error: false,
                })
        });
        thread.update(cx, |t, cx| t.remove_attachment(0, cx));
        assert_eq!(thread.read_with(cx, |t, _| t.attachments().len()), 1);
        assert_eq!(
            thread.read_with(cx, |t, _| t.attachments()[0].file_name.clone()),
            "notes.txt"
        );
        // Leaving the chat drops what was waiting.
        thread.update(cx, |t, cx| t.open("c2", cx));
        assert!(thread.read_with(cx, |t, _| t.attachments().is_empty()));
    }

    #[gpui::test]
    fn a_file_over_the_limit_is_refused_by_name(cx: &mut TestAppContext) {
        let (f, _session, thread) = opened_chat(cx);
        let dir = tempfile::tempdir().unwrap();
        let paths = files(
            dir.path(),
            &[("big.bin", 2 * 1024 * 1024), ("small.txt", 5)],
        );
        thread.update(cx, |t, cx| {
            t.attach_paths(paths, Some(1024 * 1024), false, cx)
        });
        until(cx, &thread, |t| t.attachments().len() == 1);
        assert_eq!(
            thread.read_with(cx, |t, _| t.attachments()[0].file_name.clone()),
            "small.txt"
        );
        assert_eq!(
            thread.read_with(cx, |t, _| t.notice().cloned()),
            Some(Notice {
                text: "big.bin is 2.0 MB, over the 1 MB limit".into(),
                error: true
            })
        );
        assert_eq!(f.fake.requests_to("/v1/assets/upload").len(), 1);
    }

    #[gpui::test]
    fn a_failed_upload_says_so_and_attaches_nothing(cx: &mut TestAppContext) {
        let (f, _session, thread) = opened_chat(cx);
        let dir = tempfile::tempdir().unwrap();
        let paths = files(dir.path(), &[("a.txt", 5)]);
        f.fake
            .fail_next_on("POST", "/assets/upload", 500, json!({"message": "no room"}));
        thread.update(cx, |t, cx| t.attach_paths(paths, None, true, cx));
        until(cx, &thread, |t| t.notice().is_some());
        let notice = thread.read_with(cx, |t, _| t.notice().cloned()).unwrap();
        assert!(
            notice.error && notice.text.starts_with("Upload failed: "),
            "{notice:?}"
        );
        assert!(thread.read_with(cx, |t, _| t.attachments().is_empty()));
    }

    #[gpui::test]
    fn pasted_bytes_are_uploaded_under_a_name(cx: &mut TestAppContext) {
        let (f, _session, thread) = opened_chat(cx);
        thread.update(cx, |t, cx| {
            t.attach_bytes(vec![1, 2, 3], "pasted-image.png", "image/png", 10, cx);
            // Too big for a paste.
            t.attach_bytes(vec![0; 50], "pasted-image.png", "image/png", 10, cx);
        });
        until(cx, &thread, |t| t.attachments().len() == 1);
        let waiting = thread.read_with(cx, |t, _| t.attachments()[0].clone());
        assert_eq!(
            (waiting.file_name.as_str(), waiting.mime_type.as_str()),
            ("pasted-image.png", "image/png")
        );
        settle(cx, Duration::from_millis(150));
        assert_eq!(f.fake.requests_to("/v1/assets/upload").len(), 1);
    }

    #[gpui::test]
    fn text_goes_with_the_first_file_and_each_other_file_is_its_own_message(
        cx: &mut TestAppContext,
    ) {
        let (f, session, thread) = opened_chat(cx);
        let dir = tempfile::tempdir().unwrap();
        let paths = files(dir.path(), &[("one.png", 5), ("two.png", 5)]);
        thread.update(cx, |t, cx| t.attach_paths(paths, None, false, cx));
        until(cx, &thread, |t| t.attachments().len() == 2);
        assert!(thread.update(cx, |t, cx| t.send_text("look", cx)));
        // Taken out of the box at once.
        assert!(thread.read_with(cx, |t, _| t.attachments().is_empty()));
        until_true(cx, "both went out", || posts(&f, "c1").len() == 2);
        let sent = posts(&f, "c1");
        assert_eq!(sent[0]["text"], "look");
        assert_eq!(sent[0]["attachment"]["uploadID"], "upload-1");
        assert_eq!(sent[0]["attachment"]["fileName"], "one.png");
        assert!(sent[1].get("text").is_none(), "{}", sent[1]);
        assert_eq!(sent[1]["attachment"]["uploadID"], "upload-2");
        until(cx, &session, |s| {
            s.state()
                .messages("c1")
                .iter()
                .filter(|m| m.id.starts_with("sent-"))
                .count()
                == 2
        });
    }

    #[gpui::test]
    fn a_file_alone_is_a_send(cx: &mut TestAppContext) {
        let (f, _session, thread) = opened_chat(cx);
        let dir = tempfile::tempdir().unwrap();
        let paths = files(dir.path(), &[("one.png", 5)]);
        thread.update(cx, |t, cx| t.attach_paths(paths, None, false, cx));
        until(cx, &thread, |t| t.attachments().len() == 1);
        assert!(thread.update(cx, |t, cx| t.send_text("  ", cx)));
        until_true(cx, "it went out", || posts(&f, "c1").len() == 1);
        let sent = posts(&f, "c1");
        assert!(sent[0].get("text").is_none());
        assert_eq!(sent[0]["attachment"]["uploadID"], "upload-1");
    }

    #[gpui::test]
    fn a_failure_stops_the_rest_of_the_queue(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_chat(cx);
        let dir = tempfile::tempdir().unwrap();
        let paths = files(dir.path(), &[("one.png", 5), ("two.png", 5)]);
        thread.update(cx, |t, cx| t.attach_paths(paths, None, false, cx));
        until(cx, &thread, |t| t.attachments().len() == 2);
        f.fake.fail_next_send(500, json!({"message": "no"}));
        assert!(thread.update(cx, |t, cx| t.send_text("look", cx)));
        until(cx, &thread, |t| t.notice().is_some_and(|n| n.error));
        settle(cx, Duration::from_millis(200));
        // The failing one was not recorded as sent and the second never left.
        assert_eq!(posts(&f, "c1").len(), 1);
        let bubbles = session.read_with(cx, |s, _| {
            s.state()
                .messages("c1")
                .iter()
                .filter(|m| m.id.starts_with("~txn:"))
                .count()
        });
        assert_eq!(bubbles, 1, "only the first message got a bubble");
        assert_eq!(
            thread.update(cx, |t, _| t.take_restored()),
            Some(("c1".into(), "look".into()))
        );
    }

    #[gpui::test]
    fn a_send_waits_for_a_file_that_is_still_uploading(cx: &mut TestAppContext) {
        let (f, _session, thread) = opened_chat(cx);
        let dir = tempfile::tempdir().unwrap();
        let paths = files(dir.path(), &[("one.png", 5)]);
        thread.update(cx, |t, cx| {
            t.attach_paths(paths, None, false, cx);
            assert_eq!(t.uploading(), 1);
            // Too soon: the text stays in the box and the reason is said.
            assert!(!t.send_text("caption", cx));
            assert_eq!(
                t.notice().cloned(),
                Some(Notice {
                    text: composer::UPLOADING_TEXT.into(),
                    error: true
                })
            );
        });
        until(cx, &thread, |t| {
            t.uploading() == 0 && t.attachments().len() == 1
        });
        assert!(posts(&f, "c1").is_empty());
        assert!(thread.update(cx, |t, cx| t.send_text("caption", cx)));
        until_true(cx, "it went out", || posts(&f, "c1").len() == 1);
        assert_eq!(posts(&f, "c1")[0]["attachment"]["fileName"], "one.png");
    }

    #[gpui::test]
    fn an_upload_that_finishes_after_the_chat_was_left_is_not_added_to_another(
        cx: &mut TestAppContext,
    ) {
        let (f, _session, thread) = opened_chat(cx);
        let dir = tempfile::tempdir().unwrap();
        let paths = files(dir.path(), &[("one.png", 5)]);
        thread.update(cx, |t, cx| {
            t.attach_paths(paths, None, true, cx);
            t.attach_bytes(vec![1, 2], "pasted-image.png", "image/png", 10, cx);
            t.open("c2", cx);
            assert_eq!(t.uploading(), 0);
        });
        until_true(cx, "the uploads were answered", || {
            f.fake.requests_to("/v1/assets/upload").len() == 2
        });
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        settle(cx, Duration::from_millis(200));
        assert!(thread.read_with(cx, |t, _| t.attachments().is_empty()));
        assert_eq!(thread.read_with(cx, |t, _| t.notice().cloned()), None);
    }

    #[gpui::test]
    fn a_picture_that_waits_to_be_sent_has_a_small_view_of_itself(cx: &mut TestAppContext) {
        let (_f, _session, thread) = opened_chat(cx);
        let dir = tempfile::tempdir().unwrap();
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(300, 120, image::Rgba([9, 80, 200, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let picture = dir.path().join("one.png");
        std::fs::write(&picture, &png).unwrap();
        let mut paths = files(dir.path(), &[("notes.txt", 5), ("broken.png", 5)]);
        paths.push(picture);
        let pasted = png.len() as u64;
        thread.update(cx, |t, cx| {
            t.attach_paths(paths, None, true, cx);
            t.attach_bytes(png, "pasted-image.png", "image/png", pasted, cx);
        });
        until(cx, &thread, |t| {
            t.attachments().len() == 4 && t.uploading() == 0
        });
        let id_of = |name: &str, cx: &mut TestAppContext| {
            thread.read_with(cx, |t, _| {
                t.attachments()
                    .iter()
                    .find(|a| a.file_name == name)
                    .map(|a| a.upload_id.clone())
                    .unwrap()
            })
        };
        let (file, pasted) = (id_of("one.png", cx), id_of("pasted-image.png", cx));
        until(cx, &thread, |t| {
            t.preview(&file).is_some() && t.preview(&pasted).is_some()
        });
        // Made small, whatever the picture's own size.
        let size = thread.read_with(cx, |t, _| t.preview(&file).unwrap().size(0));
        assert_eq!(
            (size.width.0, size.height.0),
            (PREVIEW_SIDE as i32, PREVIEW_SIDE as i32)
        );
        // A file that is no picture, and one that only says it is, have
        // their names alone.
        settle(cx, Duration::from_millis(200));
        let (notes, broken) = (id_of("notes.txt", cx), id_of("broken.png", cx));
        assert!(thread.read_with(cx, |t, _| {
            t.preview(&notes).is_none() && t.preview(&broken).is_none()
        }));
        // Taken out of the box, its view goes too.
        let index = thread.read_with(cx, |t, _| {
            t.attachments()
                .iter()
                .position(|a| a.upload_id == file)
                .unwrap()
        });
        thread.update(cx, |t, cx| t.remove_attachment(index, cx));
        assert!(thread.read_with(cx, |t, _| t.preview(&file).is_none()));
    }

    #[gpui::test]
    fn a_folder_is_refused_by_name_and_a_refusal_is_not_covered_up(cx: &mut TestAppContext) {
        let (f, _session, thread) = opened_chat(cx);
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Photos");
        std::fs::create_dir(&folder).unwrap();
        thread.update(cx, |t, cx| {
            t.attach_paths(vec![folder], Some(1000), true, cx)
        });
        until(cx, &thread, |t| t.notice().is_some());
        assert_eq!(
            thread.read_with(cx, |t, _| t.notice().cloned()),
            Some(Notice {
                text: "Photos is a folder. Only files can be attached.".into(),
                error: true
            })
        );
        assert!(f.fake.requests_to("/v1/assets/upload").is_empty());
        // A refusal for one paste stays when another paste is attached.
        thread.update(cx, |t, cx| {
            t.attach_bytes(vec![0; 50], "big.png", "image/png", 10, cx);
            t.attach_bytes(vec![1], "small.png", "image/png", 10, cx);
        });
        until(cx, &thread, |t| t.attachments().len() == 1);
        assert_eq!(
            thread.read_with(cx, |t, _| t.notice().map(|n| n.error)),
            Some(true)
        );
    }

    fn toast_of(session: &Entity<Session>, cx: &mut TestAppContext) -> Option<String> {
        session.read_with(cx, |s, _| s.toast().map(|t| t.text.clone()))
    }

    fn opened_with_two_own(
        cx: &mut TestAppContext,
    ) -> (Fixture, Entity<Session>, Entity<ThreadStore>) {
        let (f, session, thread) = opened_app(cx);
        let at = |seconds| (chrono::Utc::now() - chrono::Duration::seconds(seconds)).to_rfc3339();
        f.fake.seed_messages(
            "c2",
            vec![
                json!({"id": "older", "chatID": "c2", "isSender": true, "senderID": "me",
                "text": "first", "sortKey": "8", "timestamp": at(120)}),
                json!({"id": "mine", "chatID": "c2", "isSender": true, "senderID": "me",
                "text": "Tom &amp; I are late", "sortKey": "9", "timestamp": at(60)}),
            ],
        );
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && t.items().iter().any(|i| i.key() == "msg:older")
        });
        (f, session, thread)
    }

    #[gpui::test]
    fn arrows_step_through_the_messages_that_can_be_edited(cx: &mut TestAppContext) {
        let (_f, _session, thread) = opened_with_two_own(cx);
        let editing = |thread: &Entity<ThreadStore>, cx: &mut TestAppContext| {
            thread.read_with(cx, |t, _| t.editing().map(|e| e.message_id.clone()))
        };
        // Something is being written: the arrow is the caret's.
        assert_eq!(
            thread.update(cx, |t, cx| t.arrow_edit(true, "hi", cx)),
            None
        );
        assert_eq!(editing(&thread, cx), None);
        // An empty box: the newest message opens.
        let newest = thread.update(cx, |t, cx| t.arrow_edit(true, " ", cx));
        assert_eq!(newest.as_deref(), Some("Tom & I are late"));
        assert_eq!(editing(&thread, cx).as_deref(), Some("mine"));
        // Changed text keeps the arrows.
        assert_eq!(
            thread.update(cx, |t, cx| t.arrow_edit(true, "Tom & I are here", cx)),
            None
        );
        assert_eq!(editing(&thread, cx).as_deref(), Some("mine"));
        // Untouched: up goes to the older one and stops there.
        let older = thread.update(cx, |t, cx| t.arrow_edit(true, "Tom & I are late", cx));
        assert_eq!(older.as_deref(), Some("first"));
        assert_eq!(editing(&thread, cx).as_deref(), Some("older"));
        assert_eq!(
            thread.update(cx, |t, cx| t.arrow_edit(true, "first", cx)),
            None
        );
        assert_eq!(editing(&thread, cx).as_deref(), Some("older"));
        // Down comes back and stops at the newest.
        let back = thread.update(cx, |t, cx| t.arrow_edit(false, "first", cx));
        assert_eq!(back.as_deref(), Some("Tom & I are late"));
        assert_eq!(
            thread.update(cx, |t, cx| t.arrow_edit(false, "Tom & I are late", cx)),
            None
        );
        assert_eq!(editing(&thread, cx).as_deref(), Some("mine"));
    }

    #[gpui::test]
    fn an_arrow_that_finds_nothing_says_why_and_points_at_the_message(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        // Nothing of ours in the chat.
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        assert_eq!(thread.update(cx, |t, cx| t.arrow_edit(true, "", cx)), None);
        assert_eq!(
            toast_of(&session, cx).as_deref(),
            Some("You have not sent any messages in this chat yet")
        );
        assert_eq!(
            thread.read_with(cx, |t, _| t.not_editable().map(str::to_owned)),
            None
        );
        // Ours, but a file: it is pointed at.
        f.fake.seed_messages(
            "c1",
            vec![
                json!({"id": "file", "chatID": "c1", "isSender": true, "senderID": "me",
                "text": "", "sortKey": "9",
                "attachments": [{"type": "img", "fileName": "a.png"}],
                "timestamp": chrono::Utc::now().to_rfc3339()}),
            ],
        );
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && t.items().iter().any(|i| i.key() == "msg:file")
        });
        assert_eq!(thread.update(cx, |t, cx| t.arrow_edit(true, "", cx)), None);
        assert_eq!(
            toast_of(&session, cx).as_deref(),
            Some("A message with an attachment cannot be edited")
        );
        assert_eq!(
            thread
                .read_with(cx, |t, _| t.not_editable().map(str::to_owned))
                .as_deref(),
            Some("file")
        );
        assert_eq!(
            thread.update(cx, |t, _| t.take_jump()).as_deref(),
            Some("file")
        );
        // The mark goes with the chat.
        thread.update(cx, |t, cx| t.open("c2", cx));
        assert_eq!(
            thread.read_with(cx, |t, _| t.not_editable().map(str::to_owned)),
            None
        );
    }

    #[gpui::test]
    fn an_arrow_does_not_start_an_edit_over_a_file_that_waits(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_with_two_own(cx);
        thread.update(cx, |t, cx| {
            t.attach_bytes(vec![1, 2], "pasted-image.png", "image/png", 10, cx);
        });
        until(cx, &thread, |t| t.attachments().len() == 1);
        assert_eq!(thread.update(cx, |t, cx| t.arrow_edit(true, "", cx)), None);
        assert_eq!(thread.read_with(cx, |t, _| t.editing().cloned()), None);
        assert_eq!(
            toast_of(&session, cx).as_deref(),
            Some(ATTACHMENT_BEFORE_EDIT)
        );
    }

    #[gpui::test]
    fn a_jump_shows_a_loaded_message_and_lights_it_for_a_moment(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_with_two_own(cx);
        thread.update(cx, |t, cx| t.jump_to("older", cx));
        assert_eq!(
            thread
                .read_with(cx, |t, _| t.lit().map(str::to_owned))
                .as_deref(),
            Some("older")
        );
        assert_eq!(
            thread.update(cx, |t, _| t.take_jump()).as_deref(),
            Some("older")
        );
        assert_eq!(thread.update(cx, |t, _| t.take_jump()), None);
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(LIT_MS + 50));
        cx.run_until_parked();
        assert_eq!(
            thread.read_with(cx, |t, _| t.lit().map(str::to_owned)),
            None
        );
        // A message that is not loaded: said, and nothing moves.
        thread.update(cx, |t, cx| t.jump_to("gone", cx));
        assert_eq!(toast_of(&session, cx).as_deref(), Some(TOO_FAR_BACK));
        assert_eq!(thread.update(cx, |t, _| t.take_jump()), None);
    }

    #[gpui::test]
    fn arrows_pass_over_messages_deleted_on_this_device(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_with_two_own(cx);
        session.update(cx, |s, cx| {
            s.state_mut(cx).set_message_deleted("mine", true);
        });
        let text = thread.update(cx, |t, cx| t.arrow_edit(true, "", cx));
        assert_eq!(text.as_deref(), Some("first"));
        // A jump to it has no row to go to, and says so.
        thread.update(cx, |t, cx| t.cancel_edit(cx));
        cx.run_until_parked();
        thread.update(cx, |t, cx| t.jump_to("mine", cx));
        assert_eq!(toast_of(&session, cx).as_deref(), Some(TOO_FAR_BACK));
        assert_eq!(
            thread.read_with(cx, |t, _| t.lit().map(str::to_owned)),
            None
        );
    }

    #[gpui::test]
    fn an_arrow_waits_for_an_upload_and_for_a_save(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_with_two_own(cx);
        // A file is on its way up.
        thread.update(cx, |t, cx| {
            t.attach_bytes(vec![1, 2], "pasted-image.png", "image/png", 10, cx);
            assert_eq!(t.uploading(), 1);
            assert_eq!(t.arrow_edit(true, "", cx), None);
            assert!(t.editing().is_none());
        });
        assert_eq!(
            toast_of(&session, cx).as_deref(),
            Some(ATTACHMENT_BEFORE_EDIT)
        );
        until(cx, &thread, |t| t.attachments().len() == 1);
        thread.update(cx, |t, cx| t.remove_attachment(0, cx));
        // A save is on its way: the edit does not move to another message.
        thread.update(cx, |t, cx| {
            t.start_edit("mine", cx);
            t.save_edit("new words", cx);
            assert_eq!(t.arrow_edit(true, "Tom & I are late", cx), None);
            assert_eq!(t.editing().map(|e| e.message_id.as_str()), Some("mine"));
        });
    }

    #[gpui::test]
    fn a_reply_to_a_message_deleted_here_is_dropped(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_with_two_own(cx);
        thread.update(cx, |t, cx| t.start_reply("older", cx));
        session.update(cx, |s, cx| s.delete_message_here("older", cx));
        cx.run_until_parked();
        assert_eq!(thread.read_with(cx, |t, _| t.reply_to().cloned()), None);
    }

    #[gpui::test]
    fn a_chat_opened_at_a_message_goes_to_it_once_it_is_loaded(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_app(cx);
        session.update(cx, |s, cx| s.open_chat_at("c2", "t0001", cx));
        until(cx, &thread, |t| t.lit() == Some("t0001"));
        assert_eq!(
            thread
                .read_with(cx, |t, _| t.chat_id().map(str::to_owned))
                .as_deref(),
            Some("c2")
        );
        assert_eq!(
            thread.update(cx, |t, _| t.take_jump()).as_deref(),
            Some("t0001")
        );
        // It is asked for once: a later change does not jump again.
        assert_eq!(
            session.read_with(cx, |s, _| s.focus_message("c2").map(str::to_owned)),
            None
        );
        // The same chat, another message, while it is open.
        session.update(cx, |s, cx| s.open_chat_at("c2", "t0002", cx));
        until(cx, &thread, |t| t.lit() == Some("t0002"));
        // A message the chat does not have: said, once the chat is loaded.
        session.update(cx, |s, cx| s.open_chat_at("c2", "nowhere", cx));
        until(cx, &session, |s| {
            s.toast().is_some_and(|t| t.text == TOO_FAR_BACK)
        });
        assert_eq!(
            session.read_with(cx, |s, _| s.focus_message("c2").map(str::to_owned)),
            None
        );
        // Opening a chat in the usual way forgets a message that was asked for.
        session.update(cx, |s, cx| {
            s.open_chat_at("c1", "m0001", cx);
            s.set_active_chat(Some("c2".to_owned()), cx);
            assert_eq!(s.focus_message("c1"), None);
        });
    }

    #[gpui::test]
    fn a_reply_quote_reaches_a_message_that_is_not_loaded(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_app(cx);
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty() && t.has_more()
        });
        settle(cx, Duration::from_millis(300));
        let loaded = message_ids(&thread, cx).len();
        assert!(loaded < 240, "one page is loaded: {loaded}");
        // The message a quote answers is a little above what is loaded.
        // It is read from the stored history and gone to, and little more
        // than the way there is read.
        let target = format!("m{:04}", 240 - loaded - 30);
        assert!(!message_ids(&thread, cx).contains(&target));
        thread.update(cx, |t, cx| t.go_to(&target, cx));
        until(cx, &thread, |t| t.lit() == Some(target.as_str()));
        assert_eq!(
            thread.update(cx, |t, _| t.take_jump()),
            Some(target.clone())
        );
        assert_eq!(toast_of(&session, cx), None);
        // What said that it was being looked for is gone again.
        assert_eq!(thread.read_with(cx, |t, _| t.notice().cloned()), None);
        let now = message_ids(&thread, cx).len();
        assert!(
            now >= loaded + 30 && now <= loaded + 30 + 25,
            "{loaded} then {now}"
        );

        // Further up, in one step.
        let before = thread.read_with(cx, |t, _| t.rebuilds());
        thread.update(cx, |t, cx| t.go_to("m0003", cx));
        until(cx, &thread, |t| t.lit() == Some("m0003"));
        let steps = thread.read_with(cx, |t, _| t.rebuilds()) - before;
        assert!(steps <= 2, "{steps} steps");
        // A message that is loaded is gone to at once.
        thread.update(cx, |t, cx| t.go_to("m0200", cx));
        assert_eq!(
            thread
                .read_with(cx, |t, _| t.lit().map(str::to_owned))
                .as_deref(),
            Some("m0200")
        );
    }

    #[gpui::test]
    fn a_quote_that_cannot_be_reached_says_why_and_loads_nothing(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty() && t.has_more()
        });
        settle(cx, Duration::from_millis(300));
        let loaded = message_ids(&thread, cx).len();
        // Not in the stored history at all.
        thread.update(cx, |t, cx| t.go_to("nowhere", cx));
        until(cx, &session, |s| {
            s.toast().is_some_and(|t| t.text == NOT_STORED)
        });
        assert_eq!(message_ids(&thread, cx).len(), loaded);
        // Stored, and further back than is read for a click.
        thread.update(cx, |t, cx| {
            t.seek_limit = 100;
            t.go_to("m0003", cx)
        });
        let back = 240 - 3 - loaded as u64;
        until(cx, &session, |s| {
            s.toast().is_some_and(|t| t.text == too_far_text(back))
        });
        assert_eq!(message_ids(&thread, cx).len(), loaded);
        // Deleted on this device.
        session.update(cx, |s, cx| s.delete_message_here("m0004", cx));
        thread.update(cx, |t, cx| t.go_to("m0004", cx));
        assert_eq!(toast_of(&session, cx).as_deref(), Some(NOT_SHOWN));
        assert_eq!(message_ids(&thread, cx).len(), loaded);
        let _ = f;
    }

    #[gpui::test]
    fn a_click_on_a_loaded_quote_gives_up_the_way_to_a_far_one(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_app(cx);
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty() && t.has_more()
        });
        settle(cx, Duration::from_millis(300));
        // A far quote, then at once one that is loaded.
        thread.update(cx, |t, cx| {
            t.go_to("m0003", cx);
            t.go_to("m0239", cx);
        });
        assert_eq!(
            thread
                .read_with(cx, |t, _| t.lit().map(str::to_owned))
                .as_deref(),
            Some("m0239")
        );
        settle(cx, Duration::from_millis(500));
        // The reader is not pulled away afterwards.
        assert_eq!(
            thread
                .read_with(cx, |t, _| t.lit().map(str::to_owned))
                .as_deref(),
            Some("m0239")
        );
        assert_eq!(
            session.read_with(cx, |s, _| s.focus_message("c1").map(str::to_owned)),
            None
        );
        assert_eq!(thread.read_with(cx, |t, _| t.notice().cloned()), None);
    }

    #[gpui::test]
    fn a_message_newer_than_what_is_stored_is_gone_to_after_the_catch_up(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        // The chat is stored, then Beeper gets a message the store lacks.
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        settle(cx, Duration::from_millis(300));
        thread.update(cx, |t, cx| t.close(cx));
        f.fake.seed_messages(
            "c2",
            vec![
                json!({"id": "late", "chatID": "c2", "text": "the newest one", "sortKey": "99",
                "timestamp": chrono::Utc::now().to_rfc3339()}),
            ],
        );
        session.update(cx, |s, cx| s.open_chat_at("c2", "late", cx));
        until(cx, &thread, |t| {
            t.items().iter().any(|i| i.key() == "msg:late")
        });
        until(cx, &thread, |t| t.lit() == Some("late"));
        assert!(session.read_with(cx, |s, _| s.toast().is_none_or(|t| t.text != TOO_FAR_BACK)));
        // Signing out forgets a message that was asked for.
        session.update(cx, |s, cx| {
            s.open_chat_at("c1", "m0001", cx);
            s.sign_out(cx);
            assert_eq!(s.focus_message("c1"), None);
        });
    }

    #[gpui::test]
    fn a_message_further_back_is_paged_to(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_app(cx);
        // c1 has 240 messages and opens on the newest page.
        session.update(cx, |s, cx| s.open_chat_at("c1", "m0003", cx));
        until(cx, &thread, |t| t.lit() == Some("m0003"));
        assert_eq!(
            thread.update(cx, |t, _| t.take_jump()).as_deref(),
            Some("m0003")
        );
        // Nothing between it and the newest message was skipped.
        let ids = message_ids(&thread, cx);
        let at = ids.iter().position(|id| id == "m0003").unwrap();
        assert_eq!(ids.len() - at, 240 - 3);
        assert!(session.read_with(cx, |s, _| s.toast().is_none_or(|t| t.text != TOO_FAR_BACK)));
        // A message the chat does not have at all: every page is read, then
        // it is said.
        session.update(cx, |s, cx| s.open_chat_at("c1", "nowhere", cx));
        until(cx, &session, |s| {
            s.toast().is_some_and(|t| t.text == TOO_FAR_BACK)
        });
        assert_eq!(message_ids(&thread, cx).len(), 240);
    }

    #[gpui::test]
    fn a_message_deleted_here_is_not_paged_for(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_app(cx);
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        settle(cx, Duration::from_millis(300));
        let newest = message_ids(&thread, cx).last().cloned().unwrap();
        let loaded = message_ids(&thread, cx).len();
        session.update(cx, |s, cx| {
            s.delete_message_here(&newest, cx);
            s.open_chat_at("c1", &newest, cx);
        });
        until(cx, &session, |s| {
            s.toast().is_some_and(|t| t.text == NOT_SHOWN)
        });
        settle(cx, Duration::from_millis(200));
        // No older page was read for it.
        assert_eq!(message_ids(&thread, cx).len(), loaded - 1);
        assert_eq!(
            session.read_with(cx, |s, _| s.focus_message("c1").map(str::to_owned)),
            None
        );
    }
}
