//! What can be done to a message: the right-click menu, the reaction
//! picker, and the wording around reply, edit and delete. It follows
//! `messageMenuItems`, `toggleReaction`, `deleteMessage` and
//! `updateReplyPreview` in the Electron app's `thread.js`, and
//! `composer-edit.js`.

use bb_core::composer_edit_rules::is_editable_message;
use bb_core::entities::{clip_text, decode_entities};
use bb_core::model::{Chat, Message};
use bb_core::share::can_share;

use crate::model::share::MENU_LABEL;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Reply,
    React,
    CopyText,
    Share,
    Edit,
    DeleteForEveryone,
    CopyId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub label: &'static str,
    pub action: Action,
    pub danger: bool,
}

/// The menu for a message. Edit follows the chat's edit rule and its age
/// limit. Delete is its own rule: any message of ours that is not
/// already deleted.
pub fn menu_items(chat: &Chat, message: &Message, now_ms: i64) -> Vec<Item> {
    let item = |label, action| Item {
        label,
        action,
        danger: false,
    };
    let mut items = vec![
        item("Reply", Action::Reply),
        item("React", Action::React),
        item("Copy text", Action::CopyText),
    ];
    if can_share(message) {
        items.push(item(MENU_LABEL, Action::Share));
    }
    if is_editable_message(chat, message, now_ms) {
        items.push(item("Edit", Action::Edit));
    }
    if message.is_sender && !message.is_deleted {
        items.push(Item {
            label: "Delete for everyone",
            action: Action::DeleteForEveryone,
            danger: true,
        });
    }
    items.push(item("Copy message ID", Action::CopyId));
    items
}

/// The reactions offered by the picker.
pub const EMOJI: [&str; 16] = [
    "\u{1F44D}",
    "\u{2764}\u{FE0F}",
    "\u{1F602}",
    "\u{1F389}",
    "\u{1F440}",
    "\u{1F64F}",
    "\u{1F525}",
    "\u{2705}",
    "\u{1F4AF}",
    "\u{1F914}",
    "\u{1F605}",
    "\u{1F622}",
    "\u{1F44F}",
    "\u{1F680}",
    "\u{2615}",
    "\u{1F41B}",
];

pub const DELETE_TITLE: &str = "Delete message?";
pub const DELETE_TEXT: &str =
    "This removes the message on Beeper and on the network where supported.";
pub const DELETE_CONFIRM: &str = "Delete";
pub const DELETED_NOTE: &str = "Message deleted";
pub const EDITED_NOTE: &str = "Message edited";
pub const EMPTY_EDIT_TEXT: &str = "A message cannot be empty";
pub const SAVE_LABEL: &str = "Save";
pub const CANCEL_REPLY_TIP: &str = "Cancel reply";
pub const CANCEL_EDIT_TIP: &str = "Cancel edit";

/// The text of a message as a person reads it.
pub fn plain_text(message: &Message) -> String {
    decode_entities(message.text.as_deref().unwrap_or_default())
}

/// The line over the box while replying.
pub fn reply_preview(message: &Message) -> String {
    let text = match message.text.as_deref() {
        Some(text) if !text.is_empty() => decode_entities(text),
        _ => message.type_.clone().unwrap_or_default(),
    };
    format!("Replying to: {}", clip_text(&text, 120))
}

/// The line over the box while editing.
pub fn edit_banner(original: &str) -> String {
    format!("Editing message: {}", clip_text(original, 120))
}

pub fn edit_failed_text(message: &str) -> String {
    format!("Could not edit the message: {message}")
}

/// What saving an edit should do with the text in the box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditStep {
    /// Nothing in the box: say so and keep editing.
    Empty,
    /// The same text: stop editing, send nothing.
    Unchanged,
    Save(String),
}

pub fn edit_step(original: &str, typed: &str) -> EditStep {
    let text = typed.trim();
    if text.is_empty() {
        EditStep::Empty
    } else if text == original {
        EditStep::Unchanged
    } else {
        EditStep::Save(text.to_owned())
    }
}

fn key_of(reaction: &Value) -> Option<&str> {
    reaction
        .get("key")
        .and_then(Value::as_str)
        .or_else(|| reaction.get("reactionKey").and_then(Value::as_str))
}

/// Whether the reaction `key` on this message is ours.
pub fn reaction_is_mine(reactions: &[Value], key: &str, self_id: Option<&str>) -> bool {
    let Some(existing) = reactions.iter().find(|r| key_of(r) == Some(key)) else {
        return false;
    };
    match existing.get("isSelf").and_then(Value::as_bool) {
        Some(mine) => mine,
        None => existing
            .get("userIDs")
            .and_then(Value::as_array)
            .is_some_and(|ids| self_id.is_some() && ids.iter().any(|id| id.as_str() == self_id)),
    }
}

/// The reactions after ours with `key` was added or taken away.
pub fn toggled_reactions(reactions: &[Value], key: &str, self_id: Option<&str>) -> Vec<Value> {
    let mine = reaction_is_mine(reactions, key, self_id);
    let mut list = reactions.to_vec();
    let found = list.iter().position(|r| key_of(r) == Some(key));
    let count_of = |r: &Value| r.get("count").and_then(Value::as_i64).unwrap_or(1);
    match (mine, found) {
        (true, Some(ix)) => {
            let count = (count_of(&list[ix]) - 1).max(0);
            if count == 0 {
                list.remove(ix);
            } else {
                list[ix]["count"] = json!(count);
                let kept: Vec<Value> = list[ix]
                    .get("userIDs")
                    .and_then(Value::as_array)
                    .map(|ids| {
                        ids.iter()
                            .filter(|id| id.as_str() != self_id)
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                list[ix]["userIDs"] = Value::Array(kept);
                if list[ix].get("isSelf").is_some() {
                    list[ix]["isSelf"] = json!(false);
                }
            }
        }
        (true, None) => {}
        (false, Some(ix)) => {
            list[ix]["count"] = json!(count_of(&list[ix]) + 1);
            list[ix]["isSelf"] = json!(true);
        }
        (false, None) => list.push(json!({
            "key": key,
            "count": 1,
            "userIDs": self_id.map(|id| vec![id]).unwrap_or_default(),
            "isSelf": true,
        })),
    }
    list
}

/// The reactions with ours for `key` present or absent, as wanted. A
/// list that already agrees is returned as it is, so an answer that
/// comes after a live event has made the change does not undo it.
pub fn with_reaction(
    reactions: &[Value],
    key: &str,
    self_id: Option<&str>,
    mine: bool,
) -> Vec<Value> {
    if reaction_is_mine(reactions, key, self_id) == mine {
        reactions.to_vec()
    } else {
        toggled_reactions(reactions, key, self_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(value: Value) -> Chat {
        serde_json::from_value(value).unwrap()
    }

    fn message(value: Value) -> Message {
        serde_json::from_value(value).unwrap()
    }

    const NOW: i64 = 1_800_000_000_000;

    fn labels(items: &[Item]) -> Vec<&'static str> {
        items.iter().map(|item| item.label).collect()
    }

    #[test]
    fn someone_elses_message_can_be_replied_to_reacted_to_and_copied() {
        let chat = chat(json!({"id": "c", "capabilities": {"edit": true}}));
        let theirs = message(json!({"id": "m", "text": "hi", "timestamp": NOW - 1000}));
        assert_eq!(
            labels(&menu_items(&chat, &theirs, NOW)),
            [
                "Reply",
                "React",
                "Copy text",
                "Share with...",
                "Copy message ID"
            ]
        );
    }

    #[test]
    fn our_own_message_can_be_deleted_and_edited_when_the_chat_allows() {
        let own = json!({"id": "m", "text": "hi", "isSender": true,
            "timestamp": chrono::DateTime::from_timestamp_millis(NOW - 60_000).unwrap().to_rfc3339()});
        let editable = chat(json!({"id": "c", "capabilities": {"edit": true}}));
        let items = menu_items(&editable, &message(own.clone()), NOW);
        assert_eq!(
            labels(&items),
            [
                "Reply",
                "React",
                "Copy text",
                "Share with...",
                "Edit",
                "Delete for everyone",
                "Copy message ID"
            ]
        );
        assert!(
            items
                .iter()
                .all(|item| item.danger == (item.action == Action::DeleteForEveryone))
        );
        // A chat that does not say it can edit: no Edit, still Delete.
        let plain = chat(json!({"id": "c", "capabilities": {"reply": true}}));
        assert_eq!(
            labels(&menu_items(&plain, &message(own.clone()), NOW)),
            [
                "Reply",
                "React",
                "Copy text",
                "Share with...",
                "Delete for everyone",
                "Copy message ID"
            ]
        );
        // Already deleted: neither.
        let mut gone = own;
        gone["isDeleted"] = json!(true);
        assert_eq!(
            labels(&menu_items(&editable, &message(gone), NOW)),
            [
                "Reply",
                "React",
                "Copy text",
                "Share with...",
                "Copy message ID"
            ]
        );
    }

    #[test]
    fn the_lines_over_the_box() {
        let long = "x".repeat(200);
        let m = message(json!({"id": "m", "text": "Tom &amp; Ana"}));
        assert_eq!(reply_preview(&m), "Replying to: Tom & Ana");
        assert_eq!(plain_text(&m), "Tom & Ana");
        let picture = message(json!({"id": "m", "type": "IMAGE"}));
        assert_eq!(reply_preview(&picture), "Replying to: IMAGE");
        let clipped = reply_preview(&message(json!({"id": "m", "text": long})));
        assert!(clipped.chars().count() < 140, "{clipped}");
        assert_eq!(edit_banner("fix the typo"), "Editing message: fix the typo");
        assert_eq!(edit_failed_text("no"), "Could not edit the message: no");
    }

    #[test]
    fn saving_an_edit_needs_text_that_changed() {
        assert_eq!(edit_step("old", "  "), EditStep::Empty);
        assert_eq!(edit_step("old", " old "), EditStep::Unchanged);
        assert_eq!(edit_step("old", " new \n"), EditStep::Save("new".into()));
    }

    #[test]
    fn a_reaction_is_added_counted_and_taken_away() {
        let me = Some("@me");
        // None yet: ours is added.
        let added = toggled_reactions(&[], "\u{1F44D}", me);
        assert_eq!(
            added,
            [json!({"key": "\u{1F44D}", "count": 1, "userIDs": ["@me"], "isSelf": true})]
        );
        assert!(reaction_is_mine(&added, "\u{1F44D}", me));
        // Ours again: taken away, and the chip goes.
        assert!(toggled_reactions(&added, "\u{1F44D}", me).is_empty());
        // Someone else's: ours is counted with it.
        let theirs = [json!({"key": "+", "count": 2, "userIDs": ["@a", "@b"]})];
        assert!(!reaction_is_mine(&theirs, "+", me));
        let joined = toggled_reactions(&theirs, "+", me);
        assert_eq!(joined[0]["count"], 3);
        assert!(reaction_is_mine(&joined, "+", me));
        // Ours among others, known by the id list: one fewer, others stay.
        let shared = [json!({"key": "+", "count": 3, "userIDs": ["@a", "@me", "@b"]})];
        assert!(reaction_is_mine(&shared, "+", me));
        let left = toggled_reactions(&shared, "+", me);
        assert_eq!(left[0]["count"], 2);
        assert_eq!(left[0]["userIDs"], json!(["@a", "@b"]));
        assert!(!reaction_is_mine(&left, "+", me));
        // The older field name for the key.
        let old = [json!({"reactionKey": "+", "count": 1, "isSelf": true})];
        assert!(toggled_reactions(&old, "+", me).is_empty());
        // Another key is left alone.
        let other = toggled_reactions(&theirs, "x", me);
        assert_eq!(other.len(), 2);
        assert_eq!(other[0], theirs[0]);
    }

    #[test]
    fn the_picker_offers_the_sixteen_reactions() {
        assert_eq!(EMOJI.len(), 16);
        assert_eq!(EMOJI[0], "\u{1F44D}");
        assert_eq!(EMOJI[15], "\u{1F41B}");
    }

    #[test]
    fn a_reaction_is_set_to_what_was_asked_for_once() {
        let me = Some("@me");
        let added = with_reaction(&[], "+", me, true);
        assert!(reaction_is_mine(&added, "+", me));
        // Already there (a live event got in first): left as it is.
        assert_eq!(with_reaction(&added, "+", me, true), added);
        let removed = with_reaction(&added, "+", me, false);
        assert!(removed.is_empty());
        assert_eq!(with_reaction(&removed, "+", me, false), removed);
    }

    #[test]
    fn only_a_message_with_text_or_a_file_can_be_shared() {
        let chat = chat(json!({"id": "c"}));
        let has = |m: Value| {
            menu_items(&chat, &message(m), NOW)
                .iter()
                .any(|item| item.action == Action::Share)
        };
        assert!(has(json!({"id": "m", "text": "hi"})));
        assert!(has(
            json!({"id": "m", "attachments": [{"id": "a", "type": "img"}]})
        ));
        assert!(!has(json!({"id": "m", "text": "  "})));
        assert!(!has(json!({"id": "m", "text": "hi", "isDeleted": true})));
    }
}
