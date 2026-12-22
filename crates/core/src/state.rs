//! What the app knows: accounts, chats, messages, and the user's own marks.
//!
//! Plain data with no interior mutability. The interface owns one `State`,
//! changes it on its own thread, and redraws when `version()` moves. An
//! update that changes nothing leaves the version alone, which is what keeps
//! a burst of identical events from redrawing the thread: rebuilding it on
//! every event is what used to restart every animated image on screen.
//!
//! Four things are kept here and not at Beeper, because Beeper does not keep
//! them: pins (Beeper accepts `isPinned` and drops it), archive overrides
//! (for the chat Beeper refuses to archive), and messages hidden or deleted
//! "on this device". They are loaded from and saved to the settings file by
//! the caller.

use crate::entities::decode_entities;
use crate::jsstr::utf16_prefix;
use crate::model::{Account, Chat, Message, spread};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// How many chats the sidebar asks Beeper for at a time.
pub const CHAT_PAGE: u32 = 100;

/// How long an optimistic bubble can be claimed by the real message.
const PLACEHOLDER_TTL_MS: i64 = 3 * 60 * 1000;
/// The same, for a bubble with no text: a bare attachment.
const PLACEHOLDER_TTL_MS_NO_TEXT: i64 = 60 * 1000;

/// Where the chat list has been paged to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatPageState {
    pub cursor: String,
    pub has_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkMeta {
    pub name: String,
    /// One or two characters for the monogram badge.
    pub abbr: String,
    pub color: String,
}

const NETWORK_META: [(&str, &str, &str); 12] = [
    ("Beeper", "B", "#4a7dff"),
    ("Facebook", "f", "#1877f2"),
    ("Signal", "S", "#3a76f0"),
    ("WhatsApp", "W", "#25d366"),
    ("Instagram", "IG", "#e1306c"),
    ("Discord", "D", "#5865f2"),
    ("Telegram", "T", "#2aabee"),
    ("Google Voice", "G", "#34a853"),
    ("SMS", "S", "#4caf50"),
    ("Gmail", "M", "#ea4335"),
    ("iMessage", "i", "#34c759"),
    ("X / Twitter", "X", "#e7e9ea"),
];

fn known_network(name: &str) -> Option<NetworkMeta> {
    NETWORK_META
        .iter()
        .find(|(known, _, _)| *known == name)
        .map(|(name, abbr, color)| NetworkMeta {
            name: (*name).to_owned(),
            abbr: (*abbr).to_owned(),
            color: (*color).to_owned(),
        })
}

/// A chat where every participant is you.
///
/// Detected by structure and not by title, so it covers both Beeper's "Note
/// to self" and Signal's "Signal Note to Self".
pub fn is_note_to_self(chat: &Chat) -> bool {
    chat.type_.as_deref() == Some("single")
        && !chat.people().is_empty()
        && chat.people().iter().all(|p| p.is_self)
}

/// The chat's title as drawn.
pub fn chat_title(chat: &Chat) -> String {
    decode_entities(chat.title.as_deref().unwrap_or(""))
}

/// The short name for a note chat in the header.
pub fn note_label(chat: &Chat) -> String {
    let title = chat_title(chat).trim().to_owned();
    if title.eq_ignore_ascii_case("signal note to self") {
        return "Note to self".to_owned();
    }
    if title.is_empty() || title.eq_ignore_ascii_case("note to self") {
        return "Note".to_owned();
    }
    title
}

/// The line a message contributes to the sidebar.
fn preview_line_for(message: &Message) -> String {
    if message.is_deleted {
        return "Message deleted".to_owned();
    }
    if let Some(text) = message.text.as_deref().filter(|t| !t.is_empty()) {
        return crate::rich_text::readable_line(text);
    }
    if let Some(first) = message.attachments.first() {
        let name = first
            .file_name
            .as_deref()
            .filter(|n| !n.is_empty())
            .unwrap_or("Attachment");
        return format!("\u{1F4CE} {name}");
    }
    match message.type_.as_deref() {
        Some(kind) if !kind.is_empty() && kind != "TEXT" => kind.to_lowercase(),
        _ => String::new(),
    }
}

#[derive(Clone, Debug, Default)]
pub struct State {
    accounts: Vec<Account>,
    chats: Vec<Chat>,
    chat_index: HashMap<String, usize>,
    messages: HashMap<String, Vec<Message>>,
    message_revisions: HashMap<String, u64>,
    pin_overrides: HashMap<String, bool>,
    archived_overrides: Vec<String>,
    hidden_messages: Vec<String>,
    deleted_messages: Vec<String>,
    /// Text typed in this app's message box and left there, by chat.
    /// Kept for as long as the app runs.
    local_drafts: HashMap<String, String>,
    /// Messages the user starred.
    starred: std::collections::HashSet<String>,
    /// Chats kept out of the list for now.
    snoozed: std::collections::HashSet<String>,
    /// Ids Beeper was seen to list our own reactions under, where they
    /// are none of the ids the accounts and chats give for us. Kept for
    /// as long as the app runs.
    learned_own_ids: Vec<String>,
    page: ChatPageState,
    used_cursors: HashSet<String>,
    version: u64,
    local_version: u64,
}

fn strings_of(ids: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in ids
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if !id.is_empty() && !out.iter().any(|known| known == id) {
            out.push(id.to_owned());
        }
    }
    out
}

fn set_member(list: &mut Vec<String>, id: &str, member: bool) {
    let at = list.iter().position(|known| known == id);
    match (at, member) {
        (None, true) => list.push(id.to_owned()),
        (Some(at), false) => {
            list.remove(at);
        }
        _ => {}
    }
}

impl State {
    pub fn new() -> State {
        State::default()
    }

    /// Moves whenever something that can be drawn has changed.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Moves whenever a pin, an archive override or a hidden or deleted
    /// message changes. A row's signature includes it.
    /// Counts the changes to one chat's messages. A view of that chat need
    /// not work its rows out again while this stands still.
    pub fn messages_revision(&self, chat_id: &str) -> u64 {
        self.message_revisions.get(chat_id).copied().unwrap_or(0)
    }

    fn bump_messages(&mut self, chat_id: &str) {
        *self
            .message_revisions
            .entry(chat_id.to_owned())
            .or_insert(0) += 1;
        self.bump();
    }

    pub fn local_version(&self) -> u64 {
        self.local_version
    }

    fn bump(&mut self) {
        self.version += 1;
    }

    fn bump_local(&mut self) {
        self.local_version += 1;
        self.version += 1;
    }

    // ---- accounts

    pub fn accounts(&self) -> &[Account] {
        &self.accounts
    }

    pub fn set_accounts(&mut self, accounts: Vec<Account>) {
        if self.accounts != accounts {
            self.accounts = accounts;
            self.bump();
        }
    }

    pub fn account(&self, account_id: &str) -> Option<&Account> {
        self.accounts
            .iter()
            .find(|a| !account_id.is_empty() && a.account_id == account_id)
    }

    /// Your user id on an account.
    pub fn self_user_id_for(&self, account_id: &str) -> Option<&str> {
        let id = self.account(account_id)?.user.as_ref()?.id.as_str();
        (!id.is_empty()).then_some(id)
    }

    /// The network a chat or message belongs to: its own, its account's, or
    /// failing both the account id.
    pub fn network_name_for(&self, network: Option<&str>, account_id: Option<&str>) -> String {
        if let Some(network) = network.filter(|n| !n.is_empty()) {
            return network.to_owned();
        }
        let account_id = account_id.unwrap_or("");
        self.account(account_id)
            .and_then(|a| a.network.as_deref())
            .filter(|n| !n.is_empty())
            .unwrap_or(account_id)
            .to_owned()
    }

    /// The badge for a network. An unknown network gets a monogram.
    pub fn network_meta(&self, network: Option<&str>, account_id: Option<&str>) -> NetworkMeta {
        let raw = self.network_name_for(network, account_id).trim().to_owned();
        if raw.is_empty() {
            return known_network("Beeper").expect("Beeper is a known network");
        }
        if let Some(meta) = known_network(&raw) {
            return meta;
        }
        // "Signal (work)" is Signal.
        let stripped = match raw.find('(') {
            Some(at) if raw.trim_end().ends_with(')') => raw[..at].trim(),
            _ => raw.as_str(),
        };
        let candidates = std::iter::once(stripped).chain(stripped.split('/'));
        if let Some(meta) = candidates.map(str::trim).find_map(known_network) {
            return meta;
        }
        let name = if stripped.is_empty() {
            raw.as_str()
        } else {
            stripped
        };
        NetworkMeta {
            name: name.to_owned(),
            abbr: utf16_prefix(name, 2).to_owned(),
            color: "hsl(220 16% 40%)".to_owned(),
        }
    }

    // ---- chats

    /// Every chat, in the order first seen.
    pub fn chat_list(&self) -> &[Chat] {
        &self.chats
    }

    pub fn chat(&self, chat_id: &str) -> Option<&Chat> {
        self.chat_index.get(chat_id).map(|&at| &self.chats[at])
    }

    /// Lays a chat as Beeper sent it over the one held. A key the incoming
    /// chat does not carry keeps its value.
    pub fn upsert_chat(&mut self, chat: &Value) {
        let Some(id) = chat
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        else {
            return;
        };
        let merged: Chat = spread(self.chat(id), chat);
        self.put_chat(merged);
    }

    /// Replaces a chat with one already merged.
    pub fn put_chat(&mut self, chat: Chat) {
        if chat.id.is_empty() {
            return;
        }
        match self.chat_index.get(&chat.id) {
            Some(&at) if self.chats[at] == chat => {}
            Some(&at) => {
                self.chats[at] = chat;
                self.bump();
            }
            None => {
                self.chat_index.insert(chat.id.clone(), self.chats.len());
                self.chats.push(chat);
                self.bump();
            }
        }
    }

    pub fn remove_chat(&mut self, chat_id: &str) {
        let Some(at) = self.chat_index.remove(chat_id) else {
            return;
        };
        self.chats.remove(at);
        for index in self.chat_index.values_mut().filter(|index| **index > at) {
            *index -= 1;
        }
        self.messages.remove(chat_id);
        self.bump_messages(chat_id);
    }

    /// Records a page of the chat list. A cursor seen before is ignored, so
    /// a Beeper that hands back the same cursor cannot make the list page
    /// forever.
    pub fn note_chat_page(&mut self, cursor: Option<&str>, has_more: bool) -> ChatPageState {
        let id = cursor.unwrap_or("");
        if !id.is_empty() && !self.used_cursors.insert(id.to_owned()) {
            return self.page.clone();
        }
        let has_more = has_more && !id.is_empty();
        self.page = ChatPageState {
            cursor: if has_more {
                id.to_owned()
            } else {
                String::new()
            },
            has_more,
        };
        self.page.clone()
    }

    pub fn chat_page_state(&self) -> ChatPageState {
        self.page.clone()
    }

    // ---- messages

    /// A chat's loaded messages, oldest first.
    pub fn messages(&self, chat_id: &str) -> &[Message] {
        self.messages.get(chat_id).map_or(&[], Vec::as_slice)
    }

    /// Adds or updates one message, as Beeper sent it. `now_ms` stands in
    /// for the time of a message that arrives without one.
    pub fn upsert_message(&mut self, chat_id: &str, message: &Value, now_ms: i64) {
        self.upsert_messages(chat_id, std::slice::from_ref(message), now_ms);
    }

    pub fn upsert_messages(&mut self, chat_id: &str, messages: &[Value], now_ms: i64) {
        let mut list = self.messages.get(chat_id).cloned().unwrap_or_default();
        let mut any = false;
        for message in messages {
            if message
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| !id.is_empty())
            {
                apply_message(&mut list, message, now_ms);
                any = true;
            }
        }
        if !any {
            return;
        }
        sort_for_display(&mut list);
        self.store_messages(chat_id, list);
    }

    /// Adds a message the app made itself: an optimistic bubble.
    pub fn upsert_local(&mut self, chat_id: &str, message: &Message, now_ms: i64) {
        if let Ok(raw) = serde_json::to_value(message) {
            self.upsert_message(chat_id, &raw, now_ms);
        }
    }

    fn store_messages(&mut self, chat_id: &str, list: Vec<Message>) {
        if self.messages.get(chat_id).is_some_and(|held| *held == list) {
            return;
        }
        self.messages.insert(chat_id.to_owned(), list);
        self.bump_messages(chat_id);
    }

    fn change_message(
        &mut self,
        chat_id: &str,
        message_id: &str,
        change: impl FnOnce(&mut Message),
    ) -> bool {
        let Some(list) = self.messages.get_mut(chat_id) else {
            return false;
        };
        let Some(message) = list.iter_mut().find(|m| m.id == message_id) else {
            return false;
        };
        change(message);
        self.bump_messages(chat_id);
        true
    }

    /// Gives an optimistic bubble the id Beeper assigned to it.
    pub fn rekey_message(&mut self, chat_id: &str, from_id: &str, to_id: &str) -> bool {
        if to_id.is_empty() || from_id == to_id {
            return false;
        }
        self.change_message(chat_id, from_id, |message| message.id = to_id.to_owned())
    }

    pub fn mark_send_failed(&mut self, chat_id: &str, message_id: &str) -> bool {
        self.mark_send(chat_id, message_id, crate::send_status::FAILED)
    }

    /// Marks a bubble whose send got no answer. It shows as failed, and
    /// the real message takes its place if it arrives after all.
    pub fn mark_send_unsure(&mut self, chat_id: &str, message_id: &str) -> bool {
        self.mark_send(chat_id, message_id, crate::send_status::UNSURE)
    }

    fn mark_send(&mut self, chat_id: &str, message_id: &str, flag: &str) -> bool {
        self.change_message(chat_id, message_id, |message| {
            message.send_status = Some(Value::String(flag.to_owned()));
        })
    }

    pub fn remove_message(&mut self, chat_id: &str, message_id: &str) {
        let Some(list) = self.messages.get_mut(chat_id) else {
            return;
        };
        let before = list.len();
        list.retain(|m| m.id != message_id);
        if list.len() != before {
            self.bump_messages(chat_id);
        }
    }

    // ---- pins

    /// Loads the pin choices from the settings file.
    pub fn load_pins(&mut self, map: &Map<String, Value>) {
        self.pin_overrides = map
            .iter()
            .filter_map(|(id, value)| Some((id.clone(), value.as_bool()?)))
            .collect();
        self.bump_local();
    }

    /// The pin choices, for the settings file.
    pub fn pin_map(&self) -> Map<String, Value> {
        let mut ids: Vec<&String> = self.pin_overrides.keys().collect();
        ids.sort();
        ids.into_iter()
            .map(|id| (id.clone(), Value::Bool(self.pin_overrides[id])))
            .collect()
    }

    /// Whether a chat is pinned: the user's choice when there is one,
    /// otherwise Beeper's flag, and a note to self is pinned until the user
    /// says otherwise.
    pub fn is_pinned(&self, chat: &Chat) -> bool {
        match self.pin_overrides.get(&chat.id) {
            Some(choice) => *choice,
            None => chat.is_pinned || is_note_to_self(chat),
        }
    }

    pub fn set_pinned(&mut self, chat_id: &str, pinned: bool) -> bool {
        if chat_id.is_empty() {
            return false;
        }
        self.pin_overrides.insert(chat_id.to_owned(), pinned);
        self.bump_local();
        pinned
    }

    // ---- archive

    pub fn load_archived(&mut self, ids: &Value) {
        self.archived_overrides = strings_of(ids);
        self.bump_local();
    }

    pub fn archived_list(&self) -> &[String] {
        &self.archived_overrides
    }

    /// Archived at Beeper, or archived here because Beeper ignored the
    /// request.
    pub fn is_archived(&self, chat: &Chat) -> bool {
        chat.is_archived || self.archived_overrides.contains(&chat.id)
    }

    pub fn set_archived_override(&mut self, chat_id: &str, archived: bool) -> bool {
        if chat_id.is_empty() {
            return false;
        }
        set_member(&mut self.archived_overrides, chat_id, archived);
        self.bump_local();
        archived
    }

    // ---- messages hidden or deleted on this device

    pub fn load_hidden_messages(&mut self, ids: &Value) {
        self.hidden_messages = strings_of(ids);
        self.bump_local();
    }

    pub fn load_deleted_messages(&mut self, ids: &Value) {
        self.deleted_messages = strings_of(ids);
        self.bump_local();
    }

    pub fn hidden_list(&self) -> &[String] {
        &self.hidden_messages
    }

    pub fn deleted_list(&self) -> &[String] {
        &self.deleted_messages
    }

    /// Brings every locally deleted message back and says how many.
    pub fn clear_deleted_messages(&mut self) -> usize {
        let count = self.deleted_messages.len();
        self.deleted_messages.clear();
        self.bump_local();
        count
    }

    pub fn is_message_hidden(&self, message_id: &str) -> bool {
        !message_id.is_empty() && self.hidden_messages.iter().any(|id| id == message_id)
    }

    pub fn is_message_deleted(&self, message_id: &str) -> bool {
        !message_id.is_empty() && self.deleted_messages.iter().any(|id| id == message_id)
    }

    pub fn set_message_hidden(&mut self, message_id: &str, hidden: bool) -> bool {
        if message_id.is_empty() {
            return false;
        }
        set_member(&mut self.hidden_messages, message_id, hidden);
        self.bump_local();
        hidden
    }

    /// Deletes a message for this device only. A deleted message is no
    /// longer merely hidden.
    pub fn set_message_deleted(&mut self, message_id: &str, deleted: bool) -> bool {
        if message_id.is_empty() {
            return false;
        }
        set_member(&mut self.deleted_messages, message_id, deleted);
        if deleted {
            set_member(&mut self.hidden_messages, message_id, false);
        }
        self.bump_local();
        deleted
    }

    /// Replaces the texts left unsent in this app's message box. Texts
    /// of nothing but spaces are not kept. False when nothing changed.
    pub fn set_local_drafts(&mut self, mut drafts: HashMap<String, String>) -> bool {
        drafts.retain(|chat, text| !chat.is_empty() && !text.trim().is_empty());
        if drafts == self.local_drafts {
            return false;
        }
        self.local_drafts = drafts;
        self.bump_local();
        true
    }

    /// Replaces the messages that are starred. False when nothing
    /// changed.
    pub fn set_starred(&mut self, messages: std::collections::HashSet<String>) -> bool {
        if messages == self.starred {
            return false;
        }
        self.starred = messages;
        self.bump_local();
        true
    }

    pub fn is_starred(&self, message_id: &str) -> bool {
        self.starred.contains(message_id)
    }

    /// Replaces the chats that are snoozed. False when nothing changed.
    pub fn set_snoozed(&mut self, chats: std::collections::HashSet<String>) -> bool {
        if chats == self.snoozed {
            return false;
        }
        self.snoozed = chats;
        self.bump_local();
        true
    }

    /// Whether a chat is kept out of the list for now.
    pub fn is_snoozed(&self, chat_id: &str) -> bool {
        self.snoozed.contains(chat_id)
    }

    /// Notes an id as one of ours. False when it was known or is empty.
    pub fn learn_own_id(&mut self, id: &str) -> bool {
        if id.is_empty() || self.learned_own_ids.iter().any(|known| known == id) {
            return false;
        }
        self.learned_own_ids.push(id.to_owned());
        self.bump_local();
        true
    }

    /// The ids noted as ours.
    pub fn learned_own_ids(&self) -> &[String] {
        &self.learned_own_ids
    }

    /// How many chats have such a text.
    pub fn local_draft_count(&self) -> usize {
        self.local_drafts.len()
    }

    /// The text left unsent in this app's message box for a chat.
    pub fn local_draft(&self, chat_id: &str) -> Option<&str> {
        self.local_drafts.get(chat_id).map(String::as_str)
    }

    // ---- the sidebar's preview line

    fn newest_visible_preview_text(&self, chat_id: &str) -> String {
        self.messages(chat_id)
            .iter()
            .rev()
            .filter(|m| !m.is_hidden && !self.is_message_deleted(&m.id))
            .map(preview_line_for)
            .find(|line| !line.is_empty())
            .unwrap_or_default()
    }

    /// The line under a chat's name.
    ///
    /// When the newest message was deleted on this device, the line is the
    /// newest message still visible, or nothing: a preview pointing at
    /// something the user deleted would bring it back into view.
    pub fn chat_preview_text(&self, chat: &Chat) -> String {
        let Some(preview) = &chat.preview else {
            return String::new();
        };
        if self.is_message_deleted(&preview.id) {
            let visible = self.newest_visible_preview_text(&chat.id);
            if !visible.is_empty() || !self.messages(&chat.id).is_empty() {
                return visible;
            }
        }
        preview_line_for(preview)
    }
}

fn is_pending(message: &Message) -> bool {
    message.send_status.as_ref().and_then(Value::as_str) == Some("pending")
}

/// A bubble the real message can take the place of: one that is on its
/// way, or one whose send got no answer and may have gone out.
fn awaits_its_message(message: &Message) -> bool {
    is_pending(message) || crate::send_status::may_have_sent(message)
}

/// Merges an incoming message into a chat's list.
fn apply_message(list: &mut Vec<Message>, incoming: &Value, now_ms: i64) {
    let id = incoming.get("id").and_then(Value::as_str).unwrap_or("");
    if let Some(existing) = list.iter_mut().find(|m| m.id == id) {
        let mut merged: Message = spread(Some(&*existing), incoming);
        // A real message has no send status of its own. Without this, the
        // optimistic bubble's "pending" would outlive the send.
        if incoming.get("sendStatus").is_none() {
            merged.send_status = None;
        }
        *existing = merged;
        return;
    }
    let message: Message = spread(None, incoming);
    absorb_pending_placeholder(list, &message, now_ms);
    list.push(message);
}

/// Removes the optimistic bubble a real message of ours replaces.
///
/// Beeper's echo of a sent message arrives under its own id, so the bubble
/// cannot be matched by id. It is matched by being pending, close in time,
/// and of the same text. Failing an exact text match, the oldest pending
/// bubble in the window is taken, because bridges rewrite text (a trailing
/// space, a link preview) and a bubble left behind shows the message twice.
fn absorb_pending_placeholder(list: &mut Vec<Message>, incoming: &Message, now_ms: i64) -> bool {
    if !incoming.is_sender || is_pending(incoming) {
        return false;
    }
    let incoming_at = incoming.timestamp.as_ref().map_or(now_ms, |t| t.millis());
    let incoming_text = incoming.text.as_deref().unwrap_or("");
    let mut oldest_in_window = None;
    for (at, existing) in list.iter().enumerate() {
        if !awaits_its_message(existing) {
            continue;
        }
        let existing_text = existing.text.as_deref().unwrap_or("");
        let window = if existing_text.is_empty() {
            PLACEHOLDER_TTL_MS_NO_TEXT
        } else {
            PLACEHOLDER_TTL_MS
        };
        if (incoming_at - existing.ts()).abs() > window {
            continue;
        }
        if existing_text == incoming_text {
            list.remove(at);
            return true;
        }
        oldest_in_window.get_or_insert(at);
    }
    match oldest_in_window {
        Some(at) => {
            list.remove(at);
            true
        }
        None => false,
    }
}

fn sort_for_display(list: &mut [Message]) {
    let sort_key = |m: &Message| match &m.sort_key {
        Some(Value::String(key)) => key.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    list.sort_by(|a, b| {
        a.ts()
            .cmp(&b.ts())
            .then_with(|| sort_key(a).cmp(&sort_key(b)))
    });
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
