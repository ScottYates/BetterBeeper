//! Sharing a message into other chats.
//!
//! Beeper takes one file per message. A message with three pictures is
//! therefore shared as three sends, and every destination needs its own
//! upload of every file. The functions here work out what will be sent and
//! deliver it in order, stopping at the first refusal and reporting what was
//! left, so a retry sends only what did not arrive.

use crate::entities::decode_entities;
use crate::inbox_chats::{inbox_chats, inbox_order, last_activity_of};
use crate::model::{Attachment, Chat, Message};
use serde_json::Value;
use std::collections::HashMap;
use std::future::Future;

/// How many chats the picker asks Beeper for at a time.
pub const CHAT_CHUNK: u32 = 50;

/// One send: some text, one file, or both.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Payload {
    pub text: Option<String>,
    pub attachment: Option<Attachment>,
}

/// Whether there is anything in the message to share.
pub fn can_share(message: &Message) -> bool {
    !message.is_deleted && (!share_text(message).is_empty() || !message.attachments.is_empty())
}

pub fn share_text(message: &Message) -> String {
    message.text.as_deref().unwrap_or("").trim().to_owned()
}

/// The sends one destination gets. The text rides on the first file.
///
/// `text` replaces the message's own text when the user edited it in the
/// picker.
pub fn share_queue(message: &Message, text: Option<&str>) -> Vec<Payload> {
    let body = text.map_or_else(|| share_text(message), str::to_owned);
    let Some((first, rest)) = message.attachments.split_first() else {
        return vec![Payload {
            text: Some(body),
            attachment: None,
        }];
    };
    let head = Payload {
        text: (!body.is_empty()).then_some(body),
        attachment: Some(first.clone()),
    };
    std::iter::once(head)
        .chain(rest.iter().map(|attachment| Payload {
            text: None,
            attachment: Some(attachment.clone()),
        }))
        .collect()
}

pub fn share_send_count(message: &Message, text: Option<&str>) -> usize {
    share_queue(message, text).len()
}

/// The line under the picker's list before anything is ticked.
pub fn share_notice(message: &Message, text: Option<&str>) -> String {
    match share_send_count(message, text) {
        0 | 1 => "Pick one or more people to send this to.".to_owned(),
        sends => format!(
            "Each person gets {sends} messages, one per file - Beeper takes a single file at a time."
        ),
    }
}

/// What makes two rows the same destination to the eye: title and network.
/// Empty for an untitled chat, which is never merged with another.
pub fn share_identity(chat: &Chat) -> String {
    let title = chat.title.as_deref().unwrap_or("").trim().to_lowercase();
    if title.is_empty() {
        return String::new();
    }
    let network = chat.network.as_deref().unwrap_or("").trim().to_lowercase();
    format!("{title}\0{network}")
}

/// The chats the picker offers: the Inbox without the chat being shared
/// from, narrowed by the query, with look-alike rows reduced to the most
/// recently active one.
pub fn shareable_chats<'a>(
    chats: impl IntoIterator<Item = &'a Chat>,
    source_chat_id: &str,
    query: &str,
    is_pinned: impl Fn(&Chat) -> bool,
    is_archived: impl Fn(&Chat) -> bool,
) -> Vec<&'a Chat> {
    let needle = query.trim().to_lowercase();
    let set = inbox_chats(chats, source_chat_id, &is_pinned, is_archived);
    let mut newest: Vec<&Chat> = Vec::new();
    let mut by_identity: HashMap<String, usize> = HashMap::new();
    let mut untitled: Vec<&Chat> = Vec::new();
    for chat in set {
        let title = decode_entities(chat.title.as_deref().unwrap_or(""));
        if !needle.is_empty() && !title.to_lowercase().contains(&needle) {
            continue;
        }
        let key = share_identity(chat);
        if key.is_empty() {
            untitled.push(chat);
        } else if let Some(&at) = by_identity.get(&key) {
            if last_activity_of(chat) > last_activity_of(newest[at]) {
                newest[at] = chat;
            }
        } else {
            by_identity.insert(key, newest.len());
            newest.push(chat);
        }
    }
    newest.extend(untitled);
    newest.sort_by(|a, b| inbox_order(a, b, &is_pinned));
    newest
}

/// Chats that can be sent into, and the read-only ones the picker greys out.
pub fn partition_shareable<'a>(list: &[&'a Chat]) -> (Vec<&'a Chat>, Vec<&'a Chat>) {
    list.iter().copied().partition(|chat| !chat.is_read_only)
}

pub fn chat_display_name(chat: &Chat) -> String {
    let title = decode_entities(chat.title.as_deref().unwrap_or(""))
        .trim()
        .to_owned();
    if title.is_empty() {
        "Untitled chat".to_owned()
    } else {
        title
    }
}

/// What delivering payloads needs from the outside.
pub trait PayloadIo {
    /// Uploads a file again for this destination and returns what the send
    /// should reference.
    fn reupload(&self, attachment: &Attachment) -> impl Future<Output = Result<Value, String>>;
    fn send(
        &self,
        text: Option<&str>,
        attachment: Option<Value>,
    ) -> impl Future<Output = Result<(), String>>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Delivery {
    pub ok: bool,
    pub sent: Vec<Payload>,
    /// The payload that was refused and everything after it.
    pub pending: Vec<Payload>,
    pub error: String,
}

/// Sends the payloads in order and stops at the first refusal.
pub async fn deliver_payloads(payloads: &[Payload], io: &impl PayloadIo) -> Delivery {
    let mut sent = Vec::new();
    for (index, payload) in payloads.iter().enumerate() {
        let result = async {
            let attachment = match &payload.attachment {
                Some(attachment) => Some(io.reupload(attachment).await?),
                None => None,
            };
            io.send(payload.text.as_deref(), attachment).await
        }
        .await;
        match result {
            Ok(()) => sent.push(payload.clone()),
            Err(message) => {
                return Delivery {
                    ok: false,
                    sent,
                    pending: payloads[index..].to_vec(),
                    error: if message.is_empty() {
                        "Could not share this.".to_owned()
                    } else {
                        message
                    },
                };
            }
        }
    }
    Delivery {
        ok: true,
        sent,
        pending: Vec::new(),
        error: String::new(),
    }
}

#[cfg(test)]
#[path = "rules_tests/share.rs"]
mod tests;
