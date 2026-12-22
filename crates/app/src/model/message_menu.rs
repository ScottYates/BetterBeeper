//! What can be done to a message: the right-click menu, the reaction
//! picker, and the wording around reply, edit and delete. It follows
//! `messageMenuItems`, `toggleReaction`, `deleteMessage` and
//! `updateReplyPreview` in the Electron app's `thread.js`, and
//! `composer-edit.js`.

use bb_core::composer_edit_rules::{ChatRefusal, Refusal, is_editable_message};
use bb_core::entities::clip_text;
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
    Download,
    Edit,
    DeleteForEveryone,
    CopyId,
    /// Selects the text of every message of the chat that is loaded.
    SelectAll,
    /// Copies the selected text with who wrote each message and when.
    CopyWithNames,
    /// Sets a reminder about the message.
    Remind(crate::model::reminders::When),
    /// Takes the message's reminder away.
    CancelReminder,
    /// Stars the message, or takes its star away.
    Star,
    /// Starts picking several messages, with this one.
    Pick,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub label: String,
    pub action: Action,
    pub danger: bool,
}

/// The menu for a message. Edit follows the chat's edit rule and its age
/// limit. Delete is its own rule: any message of ours that is not
/// already deleted.
pub fn menu_items(chat: &Chat, message: &Message, now_ms: i64) -> Vec<Item> {
    let item = |label: &str, action| Item {
        label: label.to_owned(),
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
    if let Some(label) = crate::model::download::menu_label(message) {
        items.push(item(&label, Action::Download));
    }
    if is_editable_message(chat, message, now_ms) {
        items.push(item("Edit", Action::Edit));
    }
    if message.is_sender && !message.is_deleted {
        items.push(Item {
            label: "Delete for everyone".to_owned(),
            action: Action::DeleteForEveryone,
            danger: true,
        });
    }
    items.push(item("Copy message ID", Action::CopyId));
    items
}

/// The entry that stars a message, or takes its star away.
pub fn star_item(starred: bool) -> Item {
    Item {
        label: if starred {
            crate::model::stars::UNSTAR_LABEL
        } else {
            crate::model::stars::STAR_LABEL
        }
        .to_owned(),
        action: Action::Star,
        danger: false,
    }
}

/// The entries about a reminder: the times to choose from, or, for a
/// message that has one waiting, the way to cancel it.
pub fn reminder_items(waiting: bool) -> Vec<Item> {
    use crate::model::reminders::{CANCEL_LABEL, When};
    let item = |label: &str, action| Item {
        label: label.to_owned(),
        action,
        danger: false,
    };
    if waiting {
        vec![item(CANCEL_LABEL, Action::CancelReminder)]
    } else {
        When::ALL
            .iter()
            .map(|when| item(when.label(), Action::Remind(*when)))
            .collect()
    }
}

pub const SELECT_ALL_LABEL: &str = "Select all in this chat";
pub const COPY_WITH_NAMES_LABEL: &str = "Copy selection with names and times";

/// The entries about selected text, which close the menu of any message.
/// Copying with names is offered while text is selected.
pub fn selection_items(selected: bool) -> Vec<Item> {
    let item = |label: &str, action| Item {
        label: label.to_owned(),
        action,
        danger: false,
    };
    let mut items = Vec::new();
    if selected {
        items.push(item(COPY_WITH_NAMES_LABEL, Action::CopyWithNames));
    }
    items.push(item(SELECT_ALL_LABEL, Action::SelectAll));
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
    bb_core::rich_text::readable(message.text.as_deref().unwrap_or_default())
}

/// The line over the box while replying.
pub fn reply_preview(message: &Message) -> String {
    let text = match message.text.as_deref() {
        Some(text) if !text.is_empty() => bb_core::rich_text::readable_line(text),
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

/// Said when an arrow would start an edit while a file waits to be sent.
pub const ATTACHMENT_BEFORE_EDIT: &str = "Send or remove the attachment before editing";
/// Said when a quote points at a message that is not loaded.
pub const TOO_FAR_BACK: &str = "That message is further back than this chat has loaded.";

/// Said when a quote points at a message the stored history does not
/// have.
pub const NOT_STORED: &str = "That message is not in this chat's stored history.";
/// Shown while older messages are read on the way to a quoted message.
pub const LOOKING: &str = "Looking for that message\u{2026}";

/// Said when a quoted message is further back than is read for a click.
pub fn too_far_text(back: u64) -> String {
    format!("That message is {back} messages back, too far to go to from here.")
}

/// Said when a message that is asked for is deleted on this device.
pub const NOT_SHOWN: &str = "That message is deleted on this device.";
/// Said when Beeper does not give a match it found.
pub const MATCH_NOT_LOADED: &str = "Could not load that match.";

/// How long ago, in the short form of the Electron app's `relative`.
pub fn relative(then_ms: i64, now_ms: i64) -> String {
    let seconds = ((now_ms - then_ms) as f64 / 1000.0).round() as i64;
    if seconds < 60 {
        "just now".to_owned()
    } else if seconds < 3600 {
        format!("{}m ago", seconds / 60)
    } else if seconds < 86_400 {
        format!("{}h ago", seconds / 3600)
    } else {
        format!("{}d ago", seconds / 86_400)
    }
}

/// Why an arrow key found nothing to edit, in the words of
/// `refusalMessage`. `window` is the chat's edit window ("24 hours"), or
/// empty when it has none.
pub fn refusal_text(window: &str, refusal: &ChatRefusal, now_ms: i64) -> String {
    match refusal.code {
        Refusal::ChatCannotEdit => "This chat does not support editing messages".to_owned(),
        Refusal::ChatReadOnly => "This chat is read-only, so there is nothing to edit".to_owned(),
        Refusal::NoOwnMessages => "You have not sent any messages in this chat yet".to_owned(),
        Refusal::TooOld => {
            let window = if window.is_empty() {
                String::new()
            } else {
                format!(" for {window} after you send them")
            };
            let last = match refusal.newest_own_at.filter(|at| *at != 0) {
                Some(at) => format!(" Your last one here was sent {}.", relative(at, now_ms)),
                None => String::new(),
            };
            format!("Messages can only be edited{window}.{last}")
        }
        Refusal::HasAttachment => "A message with an attachment cannot be edited".to_owned(),
        Refusal::NotConfirmed => "That message has not been sent yet".to_owned(),
        _ => "There is nothing here to edit".to_owned(),
    }
}

/// A button shown beside a message while the pointer is on its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hover {
    React,
    Hide,
    DeleteHere,
    More,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoverButton {
    pub action: Hover,
    pub glyph: &'static str,
    pub tip: &'static str,
}

pub const HIDDEN_NOTE: &str = "Message hidden";
pub const SHOWN_NOTE: &str = "Message shown";
pub const DELETED_HERE_NOTE: &str = "Deleted on this device";
/// The tip on a folded message.
pub const SHOW_TIP: &str = "Show this message";

/// The buttons beside a message, as `wrapMessageRow` lists them. A folded
/// message opens again from its own line, so it has no Hide.
pub fn hover_buttons(folded: bool) -> Vec<HoverButton> {
    let button = |action, glyph, tip| HoverButton { action, glyph, tip };
    let mut buttons = vec![button(Hover::React, "\u{1F60A}", "React")];
    if !folded {
        buttons.push(button(Hover::Hide, "\u{1F441}", "Hide message"));
    }
    buttons.push(button(
        Hover::DeleteHere,
        "\u{1F5D1}",
        "Delete on this device",
    ));
    buttons.push(button(Hover::More, "\u{22EF}", "More"));
    buttons
}

/// The mark on a bubble.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    None,
    /// Open in the message box: a solid line.
    Editing,
    /// Pointed at because it cannot be edited: a dashed line.
    NotEditable,
}

impl Mark {
    /// The message that is open in the message box is drawn as a grey
    /// bubble with the accent line round it, so the line can be seen.
    pub fn grey_bubble(self) -> bool {
        self == Mark::Editing
    }
}

pub fn mark(id: &str, editing: Option<&str>, not_editable: Option<&str>) -> Mark {
    if editing == Some(id) {
        Mark::Editing
    } else if not_editable == Some(id) {
        Mark::NotEditable
    } else {
        Mark::None
    }
}

/// What an Up or Down arrow in the message box does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    /// The key is the caret's.
    Leave,
    /// Open an edit on the newest message that can be edited.
    Start,
    /// Go to the message this many places later in the list.
    Step(i32),
}

/// `original` is the text the edit was loaded with, when one is open.
/// Text that was typed or changed keeps the arrows for the caret.
pub fn arrow(original: Option<&str>, typed: &str, up: bool) -> Arrow {
    match original {
        None if typed.trim().is_empty() => Arrow::Start,
        None => Arrow::Leave,
        Some(original) if typed == original => Arrow::Step(if up { -1 } else { 1 }),
        Some(_) => Arrow::Leave,
    }
}

/// The place a step lands on in a list of `len`, from `current` or from
/// the newest when the current message is not in the list. A step off
/// either end goes nowhere.
pub fn step_index(len: usize, current: Option<usize>, delta: i32) -> Option<usize> {
    let from = current.unwrap_or(len.checked_sub(1)?) as i64;
    let next = from + i64::from(delta);
    (0..len as i64).contains(&next).then_some(next as usize)
}

fn key_of(reaction: &Value) -> Option<&str> {
    reaction
        .get("key")
        .and_then(Value::as_str)
        .or_else(|| reaction.get("reactionKey").and_then(Value::as_str))
}

/// Whether one entry of a message's reactions is ours. Beeper sends one
/// entry for each person, with that person's id. Older lists had one
/// entry for each emoji, with a count, the ids of all who gave it, and
/// sometimes a word on whether we are among them. `own` is every id
/// known to be ours.
fn entry_is_mine(entry: &Value, own: &[String]) -> bool {
    if let Some(mine) = entry.get("isSelf").and_then(Value::as_bool) {
        return mine;
    }
    let ours =
        |id: Option<&str>| id.is_some_and(|id| !id.is_empty() && own.iter().any(|o| o == id));
    ours(entry.get("participantID").and_then(Value::as_str))
        || entry
            .get("userIDs")
            .and_then(Value::as_array)
            .is_some_and(|ids| ids.iter().any(|id| ours(id.as_str())))
}

/// Whether an entry counts several people: the older shape.
fn counts_many(entry: &Value) -> bool {
    entry.get("count").is_some() || entry.get("userIDs").is_some()
}

fn one(self_id: Option<&str>) -> Vec<String> {
    self_id
        .filter(|me| !me.is_empty())
        .map(str::to_owned)
        .into_iter()
        .collect()
}

/// Whether the reaction `key` on this message is ours.
pub fn reaction_is_mine(reactions: &[Value], key: &str, self_id: Option<&str>) -> bool {
    reaction_is_mine_of(reactions, key, &one(self_id))
}

/// `reaction_is_mine`, with every id known to be ours.
pub fn reaction_is_mine_of(reactions: &[Value], key: &str, own: &[String]) -> bool {
    reactions
        .iter()
        .any(|r| key_of(r) == Some(key) && entry_is_mine(r, own))
}

/// The reactions after ours with `key` was added or taken away.
pub fn toggled_reactions(reactions: &[Value], key: &str, self_id: Option<&str>) -> Vec<Value> {
    toggled_reactions_of(reactions, key, &one(self_id))
}

/// `toggled_reactions`, with every id known to be ours. A new entry of
/// ours carries the first of them.
pub fn toggled_reactions_of(reactions: &[Value], key: &str, own: &[String]) -> Vec<Value> {
    let mut list = reactions.to_vec();
    if reaction_is_mine_of(reactions, key, own) {
        // Ours goes: an entry of our own altogether, and from an entry
        // that counts several people we are taken out.
        list.retain_mut(|entry| {
            if key_of(entry) != Some(key) || !entry_is_mine(entry, own) {
                return true;
            }
            if !counts_many(entry) {
                return false;
            }
            let count = entry.get("count").and_then(Value::as_i64).unwrap_or(1) - 1;
            if count <= 0 {
                return false;
            }
            entry["count"] = json!(count);
            let kept: Vec<Value> = entry
                .get("userIDs")
                .and_then(Value::as_array)
                .map(|ids| {
                    ids.iter()
                        .filter(|id| !id.as_str().is_some_and(|id| own.iter().any(|o| o == id)))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            entry["userIDs"] = Value::Array(kept);
            if entry.get("isSelf").is_some() {
                entry["isSelf"] = json!(false);
            }
            true
        });
        return list;
    }
    // Ours is added. To an entry that counts several people it is
    // counted in; otherwise it is an entry of its own, as Beeper sends
    // one, and other people's entries are left as they are.
    match list
        .iter()
        .position(|entry| key_of(entry) == Some(key) && counts_many(entry))
    {
        Some(ix) => {
            let count = list[ix].get("count").and_then(Value::as_i64).unwrap_or(1);
            list[ix]["count"] = json!(count + 1);
            list[ix]["isSelf"] = json!(true);
        }
        None => {
            let mut entry = json!({"reactionKey": key, "isSelf": true});
            if let Some(me) = own.first() {
                entry["id"] = json!(format!("{me}{key}"));
                entry["participantID"] = json!(me);
            }
            list.push(entry);
        }
    }
    list
}

/// The reactions with ours for `key` present or absent, as wanted.
pub fn with_reaction(
    reactions: &[Value],
    key: &str,
    self_id: Option<&str>,
    mine: bool,
) -> Vec<Value> {
    with_reaction_of(reactions, key, &one(self_id), mine)
}

/// `with_reaction`, with every id known to be ours.
pub fn with_reaction_of(reactions: &[Value], key: &str, own: &[String], mine: bool) -> Vec<Value> {
    if reaction_is_mine_of(reactions, key, own) == mine {
        reactions.to_vec()
    } else {
        toggled_reactions_of(reactions, key, own)
    }
}

/// The id Beeper lists our new reaction under, when it is none we know.
/// `before` is the message's reactions when we asked for ours, `now`
/// what they are since. One entry with this emoji that was not there
/// before, from someone not known as us, is ours. Two such cannot be
/// told apart, and give nothing.
pub fn our_new_entry(before: &[Value], now: &[Value], key: &str, own: &[String]) -> Option<String> {
    let who = |entry: &Value| {
        entry
            .get("participantID")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
    };
    // Listed under an id we know: no other entry is ours.
    let known = now.iter().any(|entry| {
        key_of(entry) == Some(key)
            && entry.get("isSelf").is_none()
            && who(entry).is_some_and(|id| own.contains(&id))
    });
    if known {
        return None;
    }
    let there_before: Vec<String> = before
        .iter()
        .filter(|entry| key_of(entry) == Some(key))
        .filter_map(who)
        .collect();
    let mut new = now
        .iter()
        .filter(|entry| key_of(entry) == Some(key) && !counts_many(entry))
        .filter(|entry| !entry_is_mine(entry, own))
        .filter_map(who)
        .filter(|id| !there_before.contains(id));
    match (new.next(), new.next()) {
        (Some(id), None) => Some(id),
        _ => None,
    }
}

/// The reactions to keep once Beeper has done what we asked, and an id
/// learned to be ours. `before` is the list when we asked and `now`
/// the list as it stands: a live event may have brought the change
/// already, under an id we do not know as ours. Then nothing is added,
/// and the id is told.
pub fn settled(
    before: &[Value],
    now: &[Value],
    key: &str,
    own: &[String],
    wanted: bool,
) -> (Vec<Value>, Option<String>) {
    if wanted
        && !reaction_is_mine_of(now, key, own)
        && let Some(id) = our_new_entry(before, now, key, own)
    {
        return (now.to_vec(), Some(id));
    }
    (with_reaction_of(now, key, own, wanted), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_reaction_is_found_even_when_beeper_names_us_by_an_id_we_do_not_know() {
        let up = "\u{1F44D}";
        let own = vec!["@account-id".to_owned()];
        let theirs = json!({"id": "t", "reactionKey": up, "participantID": "@them:x"});
        let before = vec![theirs.clone()];
        // The live event came before the answer, and names us by an id
        // that is none of the ones we know as ours.
        let live = vec![
            theirs.clone(),
            json!({"id": "s", "reactionKey": up, "participantID": "@secret-self:beeper"}),
        ];
        assert_eq!(
            our_new_entry(&before, &live, up, &own),
            Some("@secret-self:beeper".to_owned())
        );
        // Settling the answer adds nothing then, and tells the id.
        let (list, learned) = settled(&before, &live, up, &own, true);
        assert_eq!(list, live);
        assert_eq!(learned, Some("@secret-self:beeper".to_owned()));
        // With the id known, the entry is ours: taking it away leaves
        // theirs.
        let own2 = vec!["@secret-self:beeper".to_owned(), "@account-id".to_owned()];
        assert!(reaction_is_mine_of(&live, up, &own2));
        assert_eq!(settled(&live, &live, up, &own2, false).0, before);
        // The answer came first: nothing new is there, ours is added.
        let (list, learned) = settled(&before, &before, up, &own, true);
        assert_eq!(list.len(), 2);
        assert_eq!(list[1]["isSelf"], true);
        assert_eq!(learned, None);
        // Nothing is learned from an entry that was there before, from
        // another emoji, from an entry known as ours, or from two new
        // ones, where it cannot be told which is ours.
        assert_eq!(our_new_entry(&live, &live, up, &own), None);
        let other = vec![json!({"reactionKey": "x", "participantID": "@new:x"})];
        assert_eq!(our_new_entry(&[], &other, up, &own), None);
        let known = vec![json!({"reactionKey": up, "participantID": "@account-id"})];
        assert_eq!(our_new_entry(&[], &known, up, &own), None);
        let two = vec![
            json!({"reactionKey": up, "participantID": "@a:x"}),
            json!({"reactionKey": up, "participantID": "@b:x"}),
        ];
        assert_eq!(our_new_entry(&[], &two, up, &own), None);
        assert_eq!(settled(&[], &two, up, &own, true).0.len(), 3);
        // Beeper lists us under an id we know, and someone else gave
        // the same emoji in the same moment: theirs is not taken for
        // ours.
        let with_known = vec![
            json!({"reactionKey": up, "participantID": "@account-id"}),
            json!({"reactionKey": up, "participantID": "@someone:x"}),
        ];
        assert_eq!(our_new_entry(&[], &with_known, up, &own), None);
        // The entry the app put there itself is beside Beeper's: the
        // id is still learned.
        let beside = vec![
            json!({"reactionKey": up, "participantID": "@account-id", "isSelf": true}),
            json!({"reactionKey": up, "participantID": "@secret-self:beeper"}),
        ];
        assert_eq!(
            our_new_entry(&[], &beside, up, &own),
            Some("@secret-self:beeper".to_owned())
        );
    }

    #[test]
    fn a_message_offers_reminders_or_the_cancelling_of_the_one_it_has() {
        let labels = |waiting| -> Vec<String> {
            reminder_items(waiting)
                .into_iter()
                .map(|item| item.label)
                .collect()
        };
        assert_eq!(
            labels(false),
            [
                "Remind me in 1 hour",
                "Remind me in 3 hours",
                "Remind me tomorrow at 9:00",
                "Remind me next Monday at 9:00"
            ]
        );
        assert_eq!(labels(true), ["Cancel reminder"]);
        assert_eq!(reminder_items(true)[0].action, Action::CancelReminder);
    }

    #[test]
    fn a_reaction_beeper_already_lists_as_ours_is_not_added_again() {
        let me = Some("@me:x");
        let up = "\u{1F44D}";
        // As Beeper sends them: one entry for each person.
        let ours = vec![json!({"id": "@me:x+", "reactionKey": up, "participantID": "@me:x"})];
        assert!(reaction_is_mine(&ours, up, me));
        // The answer to our request comes after the live event that
        // already brought the reaction: nothing changes.
        assert_eq!(with_reaction(&ours, up, me, true), ours);
        // Taking it away removes our entry.
        assert!(with_reaction(&ours, up, me, false).is_empty());
        // Someone else's is not ours. Ours is added beside it, as an
        // entry of our own, and theirs stays as it was.
        let theirs = vec![json!({"id": "@them:x+", "reactionKey": up, "participantID": "@them:x"})];
        assert!(!reaction_is_mine(&theirs, up, me));
        let both = with_reaction(&theirs, up, me, true);
        assert_eq!(both.len(), 2);
        assert_eq!(both[0], theirs[0]);
        assert_eq!(both[1]["participantID"], "@me:x");
        assert_eq!(both[1]["reactionKey"], up);
        assert!(both[0].get("count").is_none());
        assert!(reaction_is_mine(&both, up, me));
        // Taking ours away again leaves theirs.
        assert_eq!(with_reaction(&both, up, me, false), theirs);
        // Ours listed after theirs is still found.
        let mixed = vec![theirs[0].clone(), ours[0].clone()];
        assert!(reaction_is_mine(&mixed, up, me));
        assert_eq!(with_reaction(&mixed, up, me, false), theirs);
    }

    #[test]
    fn copying_with_names_is_offered_while_text_is_selected() {
        let labels = |selected| -> Vec<String> {
            selection_items(selected)
                .into_iter()
                .map(|item| item.label)
                .collect()
        };
        assert_eq!(labels(false), [SELECT_ALL_LABEL]);
        assert_eq!(labels(true), [COPY_WITH_NAMES_LABEL, SELECT_ALL_LABEL]);
    }

    fn chat(value: Value) -> Chat {
        serde_json::from_value(value).unwrap()
    }

    fn message(value: Value) -> Message {
        serde_json::from_value(value).unwrap()
    }

    const NOW: i64 = 1_800_000_000_000;

    fn labels(items: &[Item]) -> Vec<String> {
        items.iter().map(|item| item.label.clone()).collect()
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
        // Already deleted: neither, and nothing to share.
        let mut gone = own;
        gone["isDeleted"] = json!(true);
        assert_eq!(
            labels(&menu_items(&editable, &message(gone), NOW)),
            ["Reply", "React", "Copy text", "Copy message ID"]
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
            [
                json!({"id": "@me\u{1F44D}", "reactionKey": "\u{1F44D}", "participantID": "@me", "isSelf": true})
            ]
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

    #[test]
    fn how_long_ago() {
        let now = 1_000_000_000;
        assert_eq!(relative(now - 59_400, now), "just now");
        assert_eq!(relative(now - 60_000, now), "1m ago");
        assert_eq!(relative(now - 3_599_000, now), "59m ago");
        assert_eq!(relative(now - 3_600_000, now), "1h ago");
        assert_eq!(relative(now - 4 * 86_400_000, now), "4d ago");
    }

    #[test]
    fn why_nothing_can_be_edited() {
        let now = 1_000_000_000;
        let refusal = |code, newest_own_at| ChatRefusal {
            code,
            message: None,
            max_age_seconds: None,
            newest_own_at,
        };
        assert_eq!(
            refusal_text(
                "24 hours",
                &refusal(Refusal::TooOld, Some(now - 4 * 86_400_000)),
                now
            ),
            "Messages can only be edited for 24 hours after you send them. \
             Your last one here was sent 4d ago."
        );
        assert_eq!(
            refusal_text("", &refusal(Refusal::TooOld, None), now),
            "Messages can only be edited."
        );
        for (code, text) in [
            (
                Refusal::ChatCannotEdit,
                "This chat does not support editing messages",
            ),
            (
                Refusal::ChatReadOnly,
                "This chat is read-only, so there is nothing to edit",
            ),
            (
                Refusal::NoOwnMessages,
                "You have not sent any messages in this chat yet",
            ),
            (
                Refusal::HasAttachment,
                "A message with an attachment cannot be edited",
            ),
            (Refusal::NotConfirmed, "That message has not been sent yet"),
            (Refusal::Deleted, "There is nothing here to edit"),
        ] {
            assert_eq!(refusal_text("24 hours", &refusal(code, None), now), text);
        }
    }

    #[test]
    fn arrows_edit_only_from_an_empty_or_untouched_box() {
        assert_eq!(arrow(None, "  \n", true), Arrow::Start);
        assert_eq!(arrow(None, "", false), Arrow::Start);
        assert_eq!(arrow(None, "hi", true), Arrow::Leave);
        assert_eq!(arrow(Some("old"), "old", true), Arrow::Step(-1));
        assert_eq!(arrow(Some("old"), "old", false), Arrow::Step(1));
        assert_eq!(arrow(Some("old"), "old ", true), Arrow::Leave);
    }

    #[test]
    fn a_step_stops_at_both_ends() {
        assert_eq!(step_index(3, Some(1), -1), Some(0));
        assert_eq!(step_index(3, Some(0), -1), None);
        assert_eq!(step_index(3, Some(2), 1), None);
        assert_eq!(step_index(3, None, -1), Some(1));
        assert_eq!(step_index(0, None, -1), None);
    }

    #[test]
    fn a_bubble_is_marked_as_edited_or_as_not_editable() {
        assert_eq!(mark("a", Some("a"), None), Mark::Editing);
        assert_eq!(mark("a", None, Some("a")), Mark::NotEditable);
        assert_eq!(mark("a", Some("a"), Some("a")), Mark::Editing);
        assert_eq!(mark("a", Some("b"), Some("c")), Mark::None);
    }

    #[test]
    fn only_the_message_being_edited_is_drawn_grey() {
        assert!(Mark::Editing.grey_bubble());
        assert!(!Mark::NotEditable.grey_bubble());
        assert!(!Mark::None.grey_bubble());
    }

    #[test]
    fn the_buttons_beside_a_message() {
        let tips = |folded| -> Vec<(Hover, &str, &str)> {
            hover_buttons(folded)
                .into_iter()
                .map(|b| (b.action, b.glyph, b.tip))
                .collect()
        };
        assert_eq!(
            tips(false),
            [
                (Hover::React, "\u{1F60A}", "React"),
                (Hover::Hide, "\u{1F441}", "Hide message"),
                (Hover::DeleteHere, "\u{1F5D1}", "Delete on this device"),
                (Hover::More, "\u{22EF}", "More"),
            ]
        );
        assert_eq!(
            tips(true).iter().map(|b| b.0).collect::<Vec<_>>(),
            [Hover::React, Hover::DeleteHere, Hover::More]
        );
    }

    #[test]
    fn a_message_with_files_offers_to_download_them_after_share() {
        let chat = chat(json!({"id": "c"}));
        let one = message(json!({"id": "m", "text": "see", "timestamp": NOW - 1000,
            "attachments": [{"id": "a", "fileName": "a.pdf"}]}));
        let found = labels(&menu_items(&chat, &one, NOW));
        let at = found
            .iter()
            .position(|l| *l == "Download attachment")
            .unwrap();
        assert_eq!(found[at - 1], "Share with...");
        assert_eq!(menu_items(&chat, &one, NOW)[at].action, Action::Download);
        let two = message(json!({"id": "m", "timestamp": NOW - 1000,
            "attachments": [{"id": "a"}, {"id": "b"}]}));
        assert!(labels(&menu_items(&chat, &two, NOW)).contains(&"Download all (2)".to_owned()));
    }
}
