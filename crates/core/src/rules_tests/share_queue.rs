use super::*;
use serde_json::json;
use std::cell::{Cell, RefCell};

fn chat(id: &str, title: &str) -> Target {
    let chat: Chat = serde_json::from_value(json!({"id": id, "title": title})).unwrap();
    chat_target(&chat, None)
}

fn contact(id: &str, name: &str) -> Target {
    let person: Participant = serde_json::from_value(json!({"id": id, "fullName": name})).unwrap();
    contact_target(&person, None)
}

fn text(body: &str) -> Payload {
    Payload {
        text: Some(body.into()),
        attachment: None,
    }
}

fn keys(list: &[&str]) -> Vec<String> {
    list.iter().map(|k| k.to_string()).collect()
}

#[test]
fn a_chat_and_a_contact_with_the_same_id_are_two_different_places() {
    assert_eq!(target_key(&chat("!a", "A")), "chat:!a");
    assert_eq!(target_key(&contact("!a", "A")), "contact:!a");
    assert_eq!(target_key(&chat("", "A")), "");
}

#[test]
fn targets_are_labelled() {
    assert_eq!(chat("!a", "").label, "Chat");
    assert_eq!(contact("!p", "").label, "Contact");
    let by_user_id: Participant =
        serde_json::from_value(json!({"userID": "@u:x", "username": "u"})).unwrap();
    let target = contact_target(&by_user_id, None);
    assert_eq!(
        (
            target.id.as_str(),
            target.label.as_str(),
            target.chat_id.as_str()
        ),
        ("@u:x", "u", "")
    );
    assert_eq!(contact_target(&by_user_id, Some("Given")).label, "Given");
}

#[test]
fn ticking_adds_once_and_ticking_twice_unticks() {
    let once = toggle_selection(&[], "chat:!a");
    assert_eq!(once, keys(&["chat:!a"]));
    assert!(toggle_selection(&once, "chat:!a").is_empty());
    let three = toggle_selection(&toggle_selection(&once, "chat:!b"), "chat:!c");
    assert_eq!(three, keys(&["chat:!a", "chat:!b", "chat:!c"]));
    assert_eq!(toggle_selection(&once, ""), once);
}

#[test]
fn the_destinations_come_back_in_the_order_they_were_picked() {
    let targets = [chat("!a", "A"), chat("!b", "B")];
    let picked = ordered_targets(&targets, &keys(&["chat:!b", "chat:!a"]));
    assert_eq!(
        picked.iter().map(|t| t.label.as_str()).collect::<Vec<_>>(),
        ["B", "A"]
    );
    let stale = ordered_targets(&targets, &keys(&["chat:!a", "chat:!gone"]));
    assert_eq!(stale.len(), 1);
}

#[test]
fn the_plan_has_one_entry_per_destination_each_with_its_own_payloads() {
    let targets = [chat("!a", "A"), chat("!b", "B"), chat("!a", "A again")];
    let plan = build_plan(&targets, &[text("one"), text("two")]);
    assert_eq!(
        plan.iter().map(|e| e.label.as_str()).collect::<Vec<_>>(),
        ["A", "B"]
    );
    assert_eq!(plan_send_count(&plan), 4);
    assert_eq!(plan_target_count(&plan), 2);
    let own = Target {
        payloads: Some(vec![text("only this")]),
        ..chat("!c", "C")
    };
    let plan = build_plan(&[own], &[text("one"), text("two")]);
    assert_eq!(plan[0].payloads, [text("only this")]);
}

/// Records every send, refuses whatever is listed, and can be told to stop.
#[derive(Default)]
struct Run {
    sends: RefCell<Vec<(String, Option<String>)>>,
    refuse_chats: Vec<&'static str>,
    refuse_text: Option<&'static str>,
    refuse_resolve: bool,
    resolve_to: &'static str,
    stop_after_sends: Option<usize>,
    resolved: Cell<usize>,
}

impl ShareIo for Run {
    fn should_stop(&self) -> bool {
        self.stop_after_sends
            .is_some_and(|n| self.sends.borrow().len() >= n)
    }
    async fn resolve_chat(&self, _entry: &PlanEntry) -> Result<String, String> {
        self.resolved.set(self.resolved.get() + 1);
        if self.refuse_resolve {
            Err(String::new())
        } else {
            Ok(self.resolve_to.to_owned())
        }
    }
    async fn reupload(&self, _attachment: &Attachment) -> Result<Value, String> {
        Ok(json!({"uploadID": "u"}))
    }
    async fn send(
        &self,
        chat_id: &str,
        text: Option<&str>,
        _attachment: Option<Value>,
    ) -> Result<(), String> {
        if self.refuse_chats.contains(&chat_id) || (text.is_some() && text == self.refuse_text) {
            return Err("Beeper said no".into());
        }
        self.sends
            .borrow_mut()
            .push((chat_id.to_owned(), text.map(str::to_owned)));
        Ok(())
    }
}

#[tokio::test]
async fn a_refusal_for_one_person_does_not_stop_the_others() {
    let plan = build_plan(
        &[chat("!a", "A"), chat("!b", "B"), chat("!c", "C")],
        &[text("hi")],
    );
    let io = Run {
        refuse_chats: vec!["!b"],
        ..Run::default()
    };
    let outcomes = deliver_plan(&plan, &io).await;
    let states: Vec<OutcomeState> = outcomes.iter().map(|o| o.state).collect();
    assert_eq!(
        states,
        [OutcomeState::Sent, OutcomeState::Failed, OutcomeState::Sent]
    );
    assert_eq!(outcomes[1].error, "Beeper said no");
    assert_eq!(outcomes[1].pending, [text("hi")]);
    assert_eq!(io.sends.borrow().len(), 2);
    assert_eq!(run_summary(&outcomes), "1 could not be sent.");
    assert_eq!(sent_summary(&outcomes), "Shared to 2 people as 2 messages");
}

#[tokio::test]
async fn the_retry_sends_only_what_did_not_go() {
    let plan = build_plan(
        &[chat("!a", "A")],
        &[text("one"), text("two"), text("three")],
    );
    let io = Run {
        refuse_text: Some("two"),
        ..Run::default()
    };
    let outcomes = deliver_plan(&plan, &io).await;
    assert_eq!((outcomes[0].sent, outcomes[0].total), (1, 3));
    let retry = retryable_targets(&outcomes);
    assert_eq!(retry.len(), 1);
    assert_eq!(
        retry[0].payloads.as_deref(),
        Some(&[text("two"), text("three")][..])
    );

    let again = Run::default();
    let second = deliver_plan(&build_plan(&retry, &[]), &again).await;
    assert_eq!(second[0].state, OutcomeState::Sent);
    let sent: Vec<Option<String>> = again
        .sends
        .borrow()
        .iter()
        .map(|(_, t)| t.clone())
        .collect();
    assert_eq!(sent, [Some("two".to_owned()), Some("three".to_owned())]);
    assert!(retryable_targets(&second).is_empty());
}

#[tokio::test]
async fn a_contact_is_given_a_chat_and_the_retry_keeps_it() {
    let plan = build_plan(&[contact("!p", "Pat")], &[text("hi")]);
    let io = Run {
        resolve_to: "!new-chat",
        refuse_chats: vec!["!new-chat"],
        ..Run::default()
    };
    let outcomes = deliver_plan(&plan, &io).await;
    assert_eq!(outcomes[0].state, OutcomeState::Failed);
    assert_eq!(outcomes[0].chat_id, "!new-chat");
    let retry = retryable_targets(&outcomes);
    assert_eq!(retry[0].chat_id, "!new-chat");
    assert_eq!(target_key(&retry[0]), "contact:!p");

    let again = Run::default();
    deliver_plan(&build_plan(&retry, &[]), &again).await;
    assert_eq!(again.resolved.get(), 0, "the retry started a second chat");
    assert_eq!(again.sends.borrow()[0].0, "!new-chat");
}

#[tokio::test]
async fn a_chat_that_cannot_be_started_is_a_failure_with_everything_pending() {
    let plan = build_plan(&[contact("!p", "Pat")], &[text("hi")]);
    let refused = deliver_plan(
        &plan,
        &Run {
            refuse_resolve: true,
            ..Run::default()
        },
    )
    .await;
    assert_eq!(refused[0].error, "Could not start that chat.");
    assert_eq!(refused[0].pending.len(), 1);
    let empty = deliver_plan(&plan, &Run::default()).await;
    assert_eq!(empty[0].error, "Beeper did not return a chat to send into.");
    assert_eq!(empty[0].state, OutcomeState::Failed);
}

#[tokio::test]
async fn stop_leaves_the_destinations_not_yet_started_unsent() {
    let plan = build_plan(
        &[chat("!a", "A"), chat("!b", "B"), chat("!c", "C")],
        &[text("hi")],
    );
    let outcomes = deliver_plan(
        &plan,
        &Run {
            stop_after_sends: Some(1),
            ..Run::default()
        },
    )
    .await;
    let states: Vec<OutcomeState> = outcomes.iter().map(|o| o.state).collect();
    assert_eq!(
        states,
        [
            OutcomeState::Sent,
            OutcomeState::Stopped,
            OutcomeState::Stopped
        ]
    );
    assert!(retryable_targets(&outcomes).is_empty());
    assert_eq!(unsent_targets(&outcomes).len(), 2);
    assert_eq!(run_summary(&outcomes), "2 were not sent.");
    assert_eq!(sent_summary(&outcomes), "Shared to A");
}

#[test]
fn the_summaries_read_as_the_javascript_ones() {
    assert_eq!(
        selection_summary(0, 3),
        "Pick one or more people to send this to."
    );
    assert_eq!(
        selection_summary(2, 6),
        "2 selected - 6 messages will be sent."
    );
    assert_eq!(
        selection_summary(1, 1),
        "1 selected - 1 message will be sent."
    );
    assert_eq!(sent_summary(&[]), "");
    assert_eq!(run_summary(&[]), "");
    let outcome = |state, sent| Outcome {
        key: "chat:!a".into(),
        kind: TargetKind::Chat,
        id: "!a".into(),
        label: "Other chat".into(),
        state,
        sent,
        total: 3,
        error: String::new(),
        chat_id: "!a".into(),
        pending: vec![],
    };
    assert_eq!(
        sent_summary(&[outcome(OutcomeState::Sent, 1)]),
        "Shared to Other chat"
    );
    assert_eq!(
        sent_summary(&[outcome(OutcomeState::Sent, 3)]),
        "Shared to Other chat as 3 messages"
    );
    assert_eq!(
        run_summary(&[
            outcome(OutcomeState::Failed, 0),
            outcome(OutcomeState::Stopped, 0)
        ]),
        "1 could not be sent, 1 were not sent."
    );
}
