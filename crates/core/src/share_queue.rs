//! Sharing one message with several people at once.
//!
//! Ticking a row picks a destination and sends nothing. The Send button
//! sends to everyone ticked, one after another. A refusal for one person
//! does not stop the others, each destination reports what happened to it,
//! and a failure can be sent again without sending a second copy of the
//! messages that already arrived.

use crate::model::{Attachment, Chat, Participant};
use crate::share::{Payload, PayloadIo, deliver_payloads};
use serde_json::Value;
use std::collections::HashSet;
use std::future::Future;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TargetKind {
    Chat,
    Contact,
}

/// A destination: a chat that exists, or a contact a chat must be started
/// with first.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub kind: TargetKind,
    pub id: String,
    pub label: String,
    /// The chat to send into. Empty for a contact until one is started.
    pub chat_id: String,
    /// Payloads of its own, on a retry. Without them it gets the shared ones.
    pub payloads: Option<Vec<Payload>>,
}

/// A chat and a contact with the same id are two different places.
pub fn target_key(target: &Target) -> String {
    if target.id.is_empty() {
        return String::new();
    }
    match target.kind {
        TargetKind::Contact => format!("contact:{}", target.id),
        TargetKind::Chat => format!("chat:{}", target.id),
    }
}

fn first_text<'a>(candidates: &[Option<&'a str>], fallback: &'a str) -> &'a str {
    candidates
        .iter()
        .flatten()
        .copied()
        .find(|text| !text.is_empty())
        .unwrap_or(fallback)
}

pub fn chat_target(chat: &Chat, label: Option<&str>) -> Target {
    Target {
        kind: TargetKind::Chat,
        id: chat.id.clone(),
        label: first_text(&[label, chat.title.as_deref()], "Chat").to_owned(),
        chat_id: chat.id.clone(),
        payloads: None,
    }
}

pub fn contact_target(contact: &Participant, label: Option<&str>) -> Target {
    let user_id = contact.extra.get("userID").and_then(Value::as_str);
    Target {
        kind: TargetKind::Contact,
        id: first_text(&[Some(contact.id.as_str()), user_id], "").to_owned(),
        label: first_text(
            &[
                label,
                contact.full_name.as_deref(),
                contact.username.as_deref(),
            ],
            "Contact",
        )
        .to_owned(),
        chat_id: String::new(),
        payloads: None,
    }
}

/// Ticks or unticks a destination. Picks keep the order they were made in.
pub fn toggle_selection(selected: &[String], key: &str) -> Vec<String> {
    if key.is_empty() {
        return selected.to_vec();
    }
    if selected.iter().any(|k| k == key) {
        selected.iter().filter(|k| *k != key).cloned().collect()
    } else {
        selected.iter().cloned().chain([key.to_owned()]).collect()
    }
}

/// The picked destinations, in the order they were picked. A pick that is
/// no longer on offer is left out.
pub fn ordered_targets<'a>(targets: &'a [Target], selected: &[String]) -> Vec<&'a Target> {
    selected
        .iter()
        .filter_map(|key| {
            targets
                .iter()
                .rev()
                .find(|target| target_key(target) == *key)
        })
        .collect()
}

/// One destination's part of a run.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanEntry {
    pub key: String,
    pub kind: TargetKind,
    pub id: String,
    pub label: String,
    pub chat_id: String,
    pub payloads: Vec<Payload>,
}

/// One entry per destination, in order, each with its own copy of the
/// payloads. The same destination cannot be in the plan twice.
pub fn build_plan<'a>(
    targets: impl IntoIterator<Item = &'a Target>,
    payloads: &[Payload],
) -> Vec<PlanEntry> {
    let mut seen = HashSet::new();
    targets
        .into_iter()
        .filter_map(|target| {
            let key = target_key(target);
            (!key.is_empty() && seen.insert(key.clone())).then(|| PlanEntry {
                key,
                kind: target.kind,
                id: target.id.clone(),
                label: target.label.clone(),
                chat_id: target.chat_id.clone(),
                payloads: target.payloads.clone().unwrap_or_else(|| payloads.to_vec()),
            })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OutcomeState {
    Waiting,
    Sent,
    Failed,
    Stopped,
}

/// What happened to one destination.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub key: String,
    pub kind: TargetKind,
    pub id: String,
    pub label: String,
    pub state: OutcomeState,
    pub sent: usize,
    pub total: usize,
    pub error: String,
    pub chat_id: String,
    /// What did not go: everything, for a destination never reached.
    pub pending: Vec<Payload>,
}

/// What a run needs from the outside.
pub trait ShareIo {
    /// The user pressed Stop. Destinations not yet started are left unsent.
    fn should_stop(&self) -> bool {
        false
    }
    /// Starts a chat with a contact and returns its id.
    fn resolve_chat(&self, entry: &PlanEntry) -> impl Future<Output = Result<String, String>>;
    fn reupload(&self, attachment: &Attachment) -> impl Future<Output = Result<Value, String>>;
    fn send(
        &self,
        chat_id: &str,
        text: Option<&str>,
        attachment: Option<Value>,
    ) -> impl Future<Output = Result<(), String>>;
}

struct Into<'a, Io> {
    io: &'a Io,
    chat_id: &'a str,
}

impl<Io: ShareIo> PayloadIo for Into<'_, Io> {
    async fn reupload(&self, attachment: &Attachment) -> Result<Value, String> {
        self.io.reupload(attachment).await
    }
    async fn send(&self, text: Option<&str>, attachment: Option<Value>) -> Result<(), String> {
        self.io.send(self.chat_id, text, attachment).await
    }
}

/// Sends to every destination in the plan, one after another.
pub async fn deliver_plan(plan: &[PlanEntry], io: &impl ShareIo) -> Vec<Outcome> {
    let mut outcomes = Vec::with_capacity(plan.len());
    for entry in plan {
        let mut outcome = Outcome {
            key: entry.key.clone(),
            kind: entry.kind,
            id: entry.id.clone(),
            label: entry.label.clone(),
            state: OutcomeState::Waiting,
            sent: 0,
            total: entry.payloads.len(),
            error: String::new(),
            chat_id: entry.chat_id.clone(),
            pending: entry.payloads.clone(),
        };
        if io.should_stop() {
            outcome.state = OutcomeState::Stopped;
            outcomes.push(outcome);
            continue;
        }
        if outcome.chat_id.is_empty() {
            match io.resolve_chat(entry).await {
                Ok(chat_id) => outcome.chat_id = chat_id,
                Err(message) => {
                    outcome.state = OutcomeState::Failed;
                    outcome.error = if message.is_empty() {
                        "Could not start that chat.".to_owned()
                    } else {
                        message
                    };
                    outcomes.push(outcome);
                    continue;
                }
            }
        }
        if outcome.chat_id.is_empty() {
            outcome.state = OutcomeState::Failed;
            outcome.error = "Beeper did not return a chat to send into.".to_owned();
            outcomes.push(outcome);
            continue;
        }
        let delivery = deliver_payloads(
            &entry.payloads,
            &Into {
                io,
                chat_id: &outcome.chat_id,
            },
        )
        .await;
        outcome.sent = delivery.sent.len();
        outcome.pending = delivery.pending;
        outcome.state = if delivery.ok {
            OutcomeState::Sent
        } else {
            OutcomeState::Failed
        };
        outcome.error = delivery.error;
        outcomes.push(outcome);
    }
    outcomes
}

fn again(outcome: &Outcome) -> Target {
    Target {
        kind: outcome.kind,
        id: outcome.id.clone(),
        label: outcome.label.clone(),
        chat_id: outcome.chat_id.clone(),
        payloads: Some(outcome.pending.clone()),
    }
}

/// The destinations that failed, each with only what did not go. A contact
/// keeps the chat it was given, so the retry does not start a second one.
pub fn retryable_targets(outcomes: &[Outcome]) -> Vec<Target> {
    outcomes
        .iter()
        .filter(|o| o.state == OutcomeState::Failed && !o.pending.is_empty())
        .map(again)
        .collect()
}

/// Everything that did not go: the failures and the destinations a Stop
/// left unreached.
pub fn unsent_targets(outcomes: &[Outcome]) -> Vec<Target> {
    outcomes
        .iter()
        .filter(|o| {
            matches!(o.state, OutcomeState::Failed | OutcomeState::Stopped) && !o.pending.is_empty()
        })
        .map(again)
        .collect()
}

pub fn plan_send_count(plan: &[PlanEntry]) -> usize {
    plan.iter().map(|entry| entry.payloads.len()).sum()
}

pub fn plan_target_count(plan: &[PlanEntry]) -> usize {
    plan.len()
}

/// The line under the list while destinations are being ticked.
pub fn selection_summary(selected_count: usize, message_count: usize) -> String {
    if selected_count == 0 {
        return "Pick one or more people to send this to.".to_owned();
    }
    let plural = if message_count == 1 { "" } else { "s" };
    format!("{selected_count} selected - {message_count} message{plural} will be sent.")
}

/// The toast for what arrived. Empty when nothing did.
pub fn sent_summary(outcomes: &[Outcome]) -> String {
    let sent: Vec<&Outcome> = outcomes
        .iter()
        .filter(|o| o.state == OutcomeState::Sent)
        .collect();
    let Some(first) = sent.first() else {
        return String::new();
    };
    let messages: usize = sent.iter().map(|o| o.sent).sum();
    let place = if sent.len() == 1 {
        first.label.clone()
    } else {
        format!("{} people", sent.len())
    };
    if messages > 1 {
        format!("Shared to {place} as {messages} messages")
    } else {
        format!("Shared to {place}")
    }
}

/// The line for what did not arrive. Empty when everything did.
pub fn run_summary(outcomes: &[Outcome]) -> String {
    let count = |state| outcomes.iter().filter(|o| o.state == state).count();
    let (failed, stopped) = (count(OutcomeState::Failed), count(OutcomeState::Stopped));
    let mut bits = Vec::new();
    if failed > 0 {
        bits.push(format!("{failed} could not be sent"));
    }
    if stopped > 0 {
        bits.push(format!("{stopped} were not sent"));
    }
    if bits.is_empty() {
        String::new()
    } else {
        format!("{}.", bits.join(", "))
    }
}

#[cfg(test)]
#[path = "rules_tests/share_queue.rs"]
mod tests;
