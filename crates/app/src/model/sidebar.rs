//! The rows of the chat list and the labels around it. Ported from
//! `sidebar.js` (`renderChats`, `chatItem`, `noteItem`, `rowFlags`,
//! `unreadBadge`, `setLiveStatus`, `renderAccountBadges`).

use bb_core::chat_filter::matches_filter;
use bb_core::entities::decode_entities;
use bb_core::events::EventStatus;
use bb_core::inbox_chats::inbox_order;
use bb_core::jsstr::utf16_prefix;
use bb_core::model::Chat;
use bb_core::state::{State, chat_title, is_note_to_self, note_label};
use bb_core::unread::chat_is_unread;
use chrono::{DateTime, FixedOffset};
use serde_json::Value;

use super::format::{hue_for, initials, list_time};

/// Which chats the list shows: the Electron app's filters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    /// Everything that is not archived. The filter chip says "All".
    #[default]
    Inbox,
    Unread,
    /// Not archived and not low priority. The filter chip says "Inbox".
    Primary,
    /// Chats with text in their message box that was not sent.
    Drafts,
    /// Chats kept out of the other views until a time.
    Snoozed,
    Archive,
}

pub const VIEW_MENU_TIP: &str = "Switch view";
pub const FILTERS_TIP: &str = "Filter chats";
pub const FILTERS_GLYPH: &str = "\u{2261}";

impl View {
    /// The filter chips, in their order.
    pub const ALL: [View; 6] = [
        View::Inbox,
        View::Unread,
        View::Primary,
        View::Drafts,
        View::Snoozed,
        View::Archive,
    ];

    /// The entries of the menu on the heading.
    pub const MENU: [View; 5] = [
        View::Inbox,
        View::Unread,
        View::Drafts,
        View::Snoozed,
        View::Archive,
    ];

    /// What the filter chip says.
    pub fn label(self) -> &'static str {
        match self {
            View::Inbox => "All",
            View::Unread => "Unread",
            View::Primary => "Inbox",
            View::Drafts => "Drafts",
            View::Snoozed => "Snoozed",
            View::Archive => "Archive",
        }
    }

    /// What the sidebar's heading says while this filter is on.
    pub fn heading(self) -> &'static str {
        match self {
            View::Unread => "Unread",
            View::Drafts => "Drafts",
            View::Snoozed => "Snoozed",
            View::Archive => "Archive",
            View::Inbox | View::Primary => "Inbox",
        }
    }

    /// The filter the filter button moves on to.
    pub fn next(self) -> View {
        let at = View::ALL.iter().position(|view| *view == self).unwrap_or(0);
        View::ALL[(at + 1) % View::ALL.len()]
    }
}

pub const FLAG_PINNED: &str = "\u{1F4CC}";
pub const FLAG_MUTED: &str = "\u{1F515}";
pub const FLAG_DRAFT: &str = "\u{270F}\u{FE0F}";

/// Everything one row of the chat list draws.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChatRow {
    pub id: String,
    pub title: String,
    pub time: String,
    pub preview: String,
    pub flags: Vec<&'static str>,
    /// The unread count as drawn, when the chat is unread.
    pub unread: Option<String>,
    pub is_unread: bool,
    pub is_active: bool,
    pub is_note: bool,
    pub initials: String,
    pub hue: u16,
    /// Where Beeper says the chat's picture is.
    pub avatar_url: Option<String>,
    pub network: String,
    /// The letters of the network's badge, when it has no mark.
    pub network_abbr: String,
    /// The brand colour of the network's badge.
    pub network_color: String,
}

/// The chat's unsent text: what was left in this app's own box, or
/// else the draft Beeper reports.
fn draft_text<'a>(state: &'a State, chat: &'a Chat) -> Option<&'a str> {
    state.local_draft(&chat.id).or_else(|| {
        chat.draft
            .as_ref()
            .and_then(|draft| draft.get("text"))
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
    })
}

/// The words in the empty filter box.
pub const FILTER_PLACEHOLDER: &str = "Filter chats";

/// The rows the quick filter leaves: those whose chat name contains the
/// text. The order is kept, so pinned chats stay on top.
pub fn narrowed(rows: Vec<ChatRow>, state: &State, needle: &str) -> Vec<ChatRow> {
    if needle.trim().is_empty() {
        return rows;
    }
    rows.into_iter()
        .filter(|row| {
            state
                .chat(&row.id)
                .is_some_and(|chat| matches_filter(chat, needle))
        })
        .collect()
}

/// The chat an arrow key goes to from the open one: the next row down, or
/// up with `back`. With `unread_only` only unread chats are stopped at.
/// With no chat open it is the first row, or the last with `back`.
/// Nothing at the end of the list.
pub fn neighbour(rows: &[ChatRow], back: bool, unread_only: bool) -> Option<String> {
    let wanted = |row: &&ChatRow| !unread_only || row.is_unread;
    let found = match rows.iter().position(|row| row.is_active) {
        Some(at) if back => rows[..at].iter().rev().find(wanted),
        Some(at) => rows[at + 1..].iter().find(wanted),
        None if back => rows.iter().rev().find(wanted),
        None => rows.iter().find(wanted),
    };
    found.map(|row| row.id.clone())
}

/// The networks of the listed chats, each once, by name.
pub fn networks(rows: &[ChatRow]) -> Vec<String> {
    let mut names: Vec<String> = rows
        .iter()
        .map(|row| row.network.clone())
        .filter(|name| !name.is_empty())
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    names
}

/// The rows of one network, or all of them when none is chosen.
pub fn of_network(rows: Vec<ChatRow>, network: Option<&str>) -> Vec<ChatRow> {
    match network {
        Some(network) => rows
            .into_iter()
            .filter(|row| row.network == network)
            .collect(),
        None => rows,
    }
}

use crate::model::notify::ChatMode;

pub const NETWORKS_TIP: &str = "Show only the chats of this network";

/// What the menu of a chat's row does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowAction {
    Pin,
    /// Mutes until it is unmuted, or unmutes.
    Mute,
    /// Mutes for so many hours. Offered for a chat that is not muted.
    MuteHours(u32),
    /// Goes to the next of the chat's notification modes.
    Notify,
    Archive,
    MarkUnread,
    /// Writes the chat's stored messages to a file.
    Export,
    /// Keeps the chat out of the list for a while.
    Snooze(crate::model::snooze::For),
    /// Brings a snoozed chat back.
    Wake,
    /// Opens the chat's pictures and videos.
    Gallery,
}

/// The menu of a chat's row, opened with the right button. The words are
/// those of the buttons in the chat's header.
pub fn row_menu(state: &State, chat: &Chat, notify: ChatMode) -> Vec<(&'static str, RowAction)> {
    use crate::model::chat_actions::{UNREAD_TIP, archive_button, mute_button, pin_button};
    let mut menu = vec![
        (pin_button(state.is_pinned(chat)).tip, RowAction::Pin),
        (mute_button(chat.is_muted).tip, RowAction::Mute),
    ];
    if !chat.is_muted {
        menu.extend(
            crate::model::mute::TIMED
                .iter()
                .map(|(hours, label)| (*label, RowAction::MuteHours(*hours))),
        );
    }
    menu.extend([
        (notify.label(), RowAction::Notify),
        (
            archive_button(state.is_archived(chat)).tip,
            RowAction::Archive,
        ),
        (UNREAD_TIP, RowAction::MarkUnread),
    ]);
    if state.is_snoozed(&chat.id) {
        menu.push((crate::model::snooze::WAKE_LABEL, RowAction::Wake));
    } else {
        menu.extend(
            crate::model::snooze::For::ALL
                .iter()
                .map(|how| (how.label(), RowAction::Snooze(*how))),
        );
    }
    menu.push((crate::model::gallery::MENU_LABEL, RowAction::Gallery));
    menu.push((crate::model::export::LABEL, RowAction::Export));
    menu
}

/// How many rows the filter left, beside its box.
pub fn filter_count(shown: usize, total: usize) -> String {
    if shown == 0 {
        "No matches".to_owned()
    } else {
        format!("{shown} of {total}")
    }
}

/// What the list says when the filter left nothing.
pub fn no_match_note(filter: &str) -> String {
    format!("No chat matches \"{filter}\".")
}

/// What the list says when a view has no rows.
pub fn empty_note(state: &State) -> &'static str {
    if state.chat_list().is_empty() {
        "No chats loaded yet."
    } else {
        "Nothing in this view."
    }
}

/// The row of one chat, for the search results. Nothing when the chat is
/// not known.
pub fn row_for(
    state: &State,
    chat_id: &str,
    active: Option<&str>,
    now: DateTime<FixedOffset>,
) -> Option<ChatRow> {
    state
        .chat(chat_id)
        .map(|chat| row(state, chat, active, now))
}

/// The chats of a view, in the order they are listed: pinned first, then
/// newest activity first.
pub fn rows(
    state: &State,
    view: View,
    active: Option<&str>,
    now: DateTime<FixedOffset>,
) -> Vec<ChatRow> {
    let mut shown: Vec<&Chat> = state
        .chat_list()
        .iter()
        .filter(|chat| chat.merged_into_chat_id.as_deref().unwrap_or("").is_empty())
        // A snoozed chat is in its own view and in no other, the
        // archive apart.
        .filter(|chat| match view {
            View::Snoozed => state.is_snoozed(&chat.id),
            View::Archive => true,
            _ => !state.is_snoozed(&chat.id),
        })
        .filter(|chat| match view {
            View::Inbox => !state.is_archived(chat),
            View::Snoozed => true,
            View::Unread => chat.unread() > 0,
            View::Primary => {
                !state.is_archived(chat)
                    && chat.extra.get("isLowPriority").and_then(Value::as_bool) != Some(true)
            }
            View::Drafts => draft_text(state, chat).is_some_and(|text| !text.trim().is_empty()),
            View::Archive => state.is_archived(chat),
        })
        .collect();
    shown.sort_by(|a, b| inbox_order(a, b, &|chat: &Chat| state.is_pinned(chat)));
    shown
        .into_iter()
        .map(|chat| row(state, chat, active, now))
        .collect()
}

fn row(state: &State, chat: &Chat, active: Option<&str>, now: DateTime<FixedOffset>) -> ChatRow {
    let name = chat_title(chat);
    let is_note = is_note_to_self(chat);
    let draft = draft_text(state, chat);
    let mut flags = Vec::new();
    if state.is_pinned(chat) {
        flags.push(FLAG_PINNED);
    }
    if chat.is_muted {
        flags.push(FLAG_MUTED);
    }
    if draft.is_some() {
        flags.push(FLAG_DRAFT);
    }
    let is_unread = chat_is_unread(chat);
    let title = if is_note {
        note_label(chat)
    } else if name.is_empty() {
        "Untitled chat".to_owned()
    } else {
        name.clone()
    };
    let preview = match draft {
        // A note row shows its preview even when it has a draft.
        Some(text) if !is_note => format!(
            "Draft: {}",
            decode_entities(text)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        ),
        _ => state.chat_preview_text(chat),
    };
    // The avatar is seeded from the chat's id and lettered from its name.
    let label = if name.is_empty() { "?" } else { name.as_str() };
    let seed = if chat.id.is_empty() {
        label
    } else {
        chat.id.as_str()
    };
    let meta = state.network_meta(chat.network.as_deref(), chat.account_id.as_deref());
    ChatRow {
        id: chat.id.clone(),
        title,
        time: list_time(chat.last_activity.as_ref().map(|ts| ts.millis()), now),
        preview,
        flags,
        unread: is_unread.then(|| match chat.unread() {
            count if count > 99 => "99+".to_owned(),
            count => count.to_string(),
        }),
        is_unread,
        is_active: active == Some(chat.id.as_str()),
        is_note,
        initials: initials(label),
        hue: hue_for(seed),
        avatar_url: chat
            .extra
            .get("imgURL")
            .and_then(Value::as_str)
            .filter(|url| !url.is_empty())
            .map(str::to_owned),
        network: meta.name,
        network_abbr: meta.abbr,
        network_color: meta.color,
    }
}

/// The word in the sidebar's footer for the state of the live stream.
pub fn live_label(status: EventStatus) -> &'static str {
    match status {
        EventStatus::Ready | EventStatus::Connected => "live",
        EventStatus::Connecting => "connecting\u{2026}",
        EventStatus::Reconnecting => "reconnecting\u{2026}",
        EventStatus::Disconnected | EventStatus::Idle => "offline",
        EventStatus::Error => "connection error",
        EventStatus::Unauthenticated => "signed out",
    }
}

/// One connected account, as the sidebar's header names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Badge {
    pub text: String,
    pub title: String,
}

pub fn account_badges(state: &State) -> Vec<Badge> {
    let text_of = |value: Option<&Value>| {
        value
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    state
        .accounts()
        .iter()
        .map(|account| {
            let name = account
                .network
                .clone()
                .filter(|n| !n.is_empty())
                .or_else(|| text_of(account.extra.get("bridge").and_then(|b| b.get("id"))))
                .unwrap_or_else(|| account.account_id.clone());
            let who = account
                .user
                .as_ref()
                .and_then(|user| user.full_name.clone())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| account.account_id.clone());
            let status =
                text_of(account.extra.get("status")).unwrap_or_else(|| "undefined".to_owned());
            Badge {
                text: utf16_prefix(&name, 10).to_owned(),
                title: format!("{who} \u{b7} {status}"),
            }
        })
        .collect()
}

pub const MARK_ALL_TIP: &str = "Mark all chats as read";
pub const MARK_ALL_GLYPH: &str = "\u{2713}";

/// How many chats are marked read at once.
pub const MARK_ALL_BATCH: usize = 4;

/// What is said when marking all chats read is over.
pub fn mark_all_text(marked: usize, failed: usize) -> (String, bool) {
    let chats = |count: usize| format!("{count} chat{}", if count == 1 { "" } else { "s" });
    if failed == 0 {
        (format!("Marked {} as read", chats(marked)), false)
    } else if marked > 0 {
        (format!("Marked {marked} read, {failed} failed"), true)
    } else {
        (format!("Could not mark {} read", chats(failed)), true)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Friday 2026-12-11, 18:00 UTC.
    fn now() -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339("2026-12-11T18:00:00Z").unwrap()
    }

    fn state_with(chats: Value) -> State {
        let mut state = State::new();
        for chat in chats.as_array().unwrap() {
            state.upsert_chat(chat);
        }
        state
    }

    #[test]
    fn a_row_carries_what_the_electron_row_shows() {
        let state = state_with(json!([
            {"id": "c1", "title": "Sam Lee", "unreadCount": 3, "lastActivity": "2026-12-11T12:17:00Z",
             "preview": {"id": "m1", "text": "see you &amp; Ana at 5", "senderName": "Sam"}, "network": "Signal",
             "imgURL": "mxc://beeper.com/abc"},
        ]));
        let row = &rows(&state, View::Inbox, Some("c1"), now())[0];
        assert_eq!(
            (row.title.as_str(), row.time.as_str()),
            ("Sam Lee", "12:17 PM")
        );
        assert_eq!(row.unread.as_deref(), Some("3"));
        assert!(row.is_unread && row.is_active && !row.is_note);
        assert_eq!((row.initials.as_str(), row.hue), ("SL", hue_for("c1")));
        assert!(
            row.preview.contains("see you & Ana at 5"),
            "{}",
            row.preview
        );
        assert!(row.flags.is_empty());
        assert_eq!(row.avatar_url.as_deref(), Some("mxc://beeper.com/abc"));
        assert_eq!(row.network, "Signal");
    }

    #[test]
    fn a_row_says_which_network_its_badge_is_for() {
        let state = state_with(json!([
            {"id": "c1", "title": "A", "network": "Signal"},
            {"id": "c2", "title": "B"},
            {"id": "c3", "title": "C", "network": "Some Bridge"},
        ]));
        let all = rows(&state, View::Inbox, None, now());
        let of = |id: &str| {
            let row = all.iter().find(|row| row.id == id).unwrap();
            (
                row.network.clone(),
                row.network_abbr.clone(),
                row.network_color.clone(),
            )
        };
        let signal = of("c1");
        assert_eq!(signal.0, "Signal");
        assert!(signal.2.starts_with('#'), "{}", signal.2);
        // No network at all: Beeper's own badge, as in the Electron app.
        assert_eq!(
            of("c2"),
            ("Beeper".to_owned(), "B".to_owned(), "#4a7dff".to_owned())
        );
        // A network nobody knows: its letters, on a colour that is not hex.
        let unknown = of("c3");
        assert_eq!(unknown.0, "Some Bridge");
        assert!(!unknown.1.is_empty() && !unknown.2.starts_with('#'));
    }

    #[test]
    fn an_arrow_goes_to_the_next_chat_or_the_next_unread_one() {
        let state = state_with(json!([
            {"id": "a", "title": "A", "lastActivity": "2026-12-10T10:05:00Z", "unreadCount": 1},
            {"id": "b", "title": "B", "lastActivity": "2026-12-10T10:04:00Z"},
            {"id": "c", "title": "C", "lastActivity": "2026-12-10T10:03:00Z"},
            {"id": "d", "title": "D", "lastActivity": "2026-12-10T10:02:00Z", "unreadCount": 2},
        ]));
        let at = |active: Option<&str>| rows(&state, View::Inbox, active, now());
        let ids = |rows: &[ChatRow]| rows.iter().map(|r| r.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&at(None)), ["a", "b", "c", "d"]);
        let go = |active, back, unread| neighbour(&at(active), back, unread);
        assert_eq!(go(Some("b"), false, false).as_deref(), Some("c"));
        assert_eq!(go(Some("b"), true, false).as_deref(), Some("a"));
        // The ends of the list are where it stops.
        assert_eq!(go(Some("a"), true, false), None);
        assert_eq!(go(Some("d"), false, false), None);
        // Only unread chats are stopped at.
        assert_eq!(go(Some("b"), false, true).as_deref(), Some("d"));
        assert_eq!(go(Some("b"), true, true).as_deref(), Some("a"));
        assert_eq!(go(Some("d"), false, true), None);
        // With no chat open: the first, or the last going up.
        assert_eq!(go(None, false, false).as_deref(), Some("a"));
        assert_eq!(go(None, true, false).as_deref(), Some("d"));
        assert_eq!(go(None, true, true).as_deref(), Some("d"));
    }

    #[test]
    fn the_list_can_be_held_to_one_network() {
        let state = state_with(json!([
            {"id": "a", "title": "A", "network": "WhatsApp"},
            {"id": "b", "title": "B", "network": "Signal"},
            {"id": "c", "title": "C", "network": "WhatsApp"},
        ]));
        let all = rows(&state, View::Inbox, None, now());
        assert_eq!(networks(&all), ["Signal", "WhatsApp"]);
        let ids = |rows: Vec<ChatRow>| rows.into_iter().map(|r| r.id).collect::<Vec<_>>();
        let mut whatsapp = ids(of_network(all.clone(), Some("WhatsApp")));
        whatsapp.sort();
        assert_eq!(whatsapp, ["a", "c"]);
        assert_eq!(ids(of_network(all.clone(), None)).len(), 3);
        assert!(of_network(all, Some("Telegram")).is_empty());
    }

    #[test]
    fn a_snoozed_chat_is_in_its_own_view_and_no_other() {
        let mut state = state_with(json!([
            {"id": "a", "title": "A", "unreadCount": 2, "lastActivity": "2026-12-10T10:00:00Z"},
            {"id": "b", "title": "B", "lastActivity": "2026-12-10T09:00:00Z"},
        ]));
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-11T10:00:00Z").unwrap();
        let ids = |state: &State, view| -> Vec<String> {
            rows(state, view, None, now)
                .into_iter()
                .map(|row| row.id)
                .collect()
        };
        assert!(state.set_snoozed(["a".to_owned()].into()));
        assert!(!state.set_snoozed(["a".to_owned()].into()));
        assert_eq!(ids(&state, View::Inbox), ["b"]);
        assert!(ids(&state, View::Unread).is_empty());
        assert_eq!(ids(&state, View::Primary), ["b"]);
        assert_eq!(ids(&state, View::Snoozed), ["a"]);
        // Its menu brings it back; another chat's offers the snoozes.
        let labels = |id: &str| -> Vec<&str> {
            row_menu(&state, state.chat(id).unwrap(), ChatMode::All)
                .into_iter()
                .map(|(label, _)| label)
                .collect()
        };
        assert!(labels("a").contains(&"Bring back from snooze"));
        assert!(!labels("a").contains(&"Snooze for 3 hours"));
        assert!(labels("b").contains(&"Snooze for 3 hours"));
        assert!(labels("b").contains(&"Snooze until tomorrow at 9:00"));
        assert!(state.set_snoozed(Default::default()));
        assert_eq!(ids(&state, View::Inbox), ["a", "b"]);
        assert_eq!(View::Snoozed.label(), "Snoozed");
        assert!(View::MENU.contains(&View::Snoozed));
    }

    #[test]
    fn the_menu_of_a_row_says_what_each_entry_will_do() {
        let mut state = state_with(json!([
            {"id": "a", "title": "A"},
            {"id": "b", "title": "B", "isMuted": true, "isArchived": true},
        ]));
        let labels = |state: &State, id: &str| -> Vec<&'static str> {
            row_menu(state, state.chat(id).unwrap(), ChatMode::All)
                .into_iter()
                .map(|(label, _)| label)
                .collect()
        };
        assert_eq!(
            labels(&state, "a"),
            [
                "Pin to top",
                "Mute notifications",
                "Mute for 1 hour",
                "Mute for 8 hours",
                "Notify: every message",
                "Archive chat",
                "Mark as unread",
                "Snooze for 3 hours",
                "Snooze until tomorrow at 9:00",
                "Snooze for a week",
                "Pictures and videos",
                "Export chat\u{2026}"
            ]
        );
        state.set_pinned("b", true);
        assert_eq!(
            labels(&state, "b"),
            [
                "Unpin from top",
                "Unmute notifications",
                "Notify: every message",
                "Move back to inbox",
                "Mark as unread",
                "Snooze for 3 hours",
                "Snooze until tomorrow at 9:00",
                "Snooze for a week",
                "Pictures and videos",
                "Export chat\u{2026}"
            ]
        );
        assert_eq!(
            row_menu(&state, state.chat("a").unwrap(), ChatMode::All)
                .into_iter()
                .map(|(_, action)| action)
                .collect::<Vec<_>>(),
            [
                RowAction::Pin,
                RowAction::Mute,
                RowAction::MuteHours(1),
                RowAction::MuteHours(8),
                RowAction::Notify,
                RowAction::Archive,
                RowAction::MarkUnread,
                RowAction::Snooze(crate::model::snooze::For::ThreeHours),
                RowAction::Snooze(crate::model::snooze::For::Tomorrow),
                RowAction::Snooze(crate::model::snooze::For::AWeek),
                RowAction::Gallery,
                RowAction::Export
            ]
        );
        // The entry for notifications says the mode the chat is in.
        let said = |mode| {
            row_menu(&state, state.chat("a").unwrap(), mode)
                .into_iter()
                .find(|(_, action)| *action == RowAction::Notify)
                .unwrap()
                .0
        };
        assert_eq!(said(ChatMode::All), "Notify: every message");
        assert_eq!(said(ChatMode::Mentions), "Notify: when I am named");
    }

    #[test]
    fn flags_drafts_and_large_counts() {
        let mut state = state_with(json!([
            {"id": "c1", "title": "", "unreadCount": 250, "isMuted": true, "draft": {"text": "half a &lt;thought&gt;"}},
        ]));
        state.set_pinned("c1", true);
        let row = &rows(&state, View::Inbox, None, now())[0];
        assert_eq!(row.title, "Untitled chat");
        assert_eq!(row.initials, "?");
        assert_eq!(row.unread.as_deref(), Some("99+"));
        assert_eq!(row.preview, "Draft: half a <thought>");
        // A draft of several lines is shown on one.
        let lines = state_with(json!([
            {"id": "c9", "title": "Sam", "draft": {"text": "first\n\nsecond line"}},
        ]));
        assert_eq!(
            rows(&lines, View::Inbox, None, now())[0].preview,
            "Draft: first second line"
        );
        assert_eq!(row.flags, vec![FLAG_PINNED, FLAG_MUTED, FLAG_DRAFT]);
        assert!(!row.is_active);
        assert_eq!(row.time, "");
    }

    #[test]
    fn each_view_lists_its_own_chats() {
        let mut state = state_with(json!([
            {"id": "read", "title": "Read", "lastActivity": "2026-12-11T10:00:00Z"},
            {"id": "new", "title": "New", "unreadCount": 1, "lastActivity": "2026-12-11T09:00:00Z"},
            {"id": "old", "title": "Old", "isArchived": true, "lastActivity": "2026-12-01T09:00:00Z"},
            {"id": "part", "title": "Part", "mergedIntoChatID": "read", "unreadCount": 4},
        ]));
        let ids = |state: &State, view| {
            rows(state, view, None, now())
                .into_iter()
                .map(|r| r.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&state, View::Inbox), ["read", "new"]);
        assert_eq!(ids(&state, View::Unread), ["new"]);
        assert_eq!(ids(&state, View::Archive), ["old"]);
        state.set_pinned("new", true);
        assert_eq!(ids(&state, View::Inbox), ["new", "read"]);
    }

    #[test]
    fn an_archived_chat_with_unread_messages_is_in_the_unread_view() {
        let state = state_with(
            json!([{"id": "old", "title": "Old", "isArchived": true, "unreadCount": 2}]),
        );
        assert_eq!(rows(&state, View::Unread, None, now()).len(), 1);
        assert!(rows(&state, View::Inbox, None, now()).is_empty());
    }

    #[test]
    fn a_note_to_self_is_labelled_as_a_note() {
        let state = state_with(json!([
            {"id": "n", "title": "Note to self", "type": "single", "draft": {"text": "later"},
             "participants": {"items": [{"id": "me", "isSelf": true}]}},
        ]));
        let row = &rows(&state, View::Inbox, None, now())[0];
        assert!(row.is_note);
        assert_eq!(row.title, "Note");
        assert!(!row.preview.starts_with("Draft: "), "{}", row.preview);
        // The note chat is pinned unless the user unpinned it.
        assert_eq!(row.flags, vec![FLAG_PINNED, FLAG_DRAFT]);
    }

    #[test]
    fn the_empty_list_says_why_it_is_empty() {
        assert_eq!(empty_note(&State::new()), "No chats loaded yet.");
        assert_eq!(
            empty_note(&state_with(json!([{"id": "c"}]))),
            "Nothing in this view."
        );
    }

    #[test]
    fn live_status_labels() {
        assert_eq!(live_label(EventStatus::Ready), "live");
        assert_eq!(live_label(EventStatus::Connected), "live");
        assert_eq!(live_label(EventStatus::Connecting), "connecting\u{2026}");
        assert_eq!(
            live_label(EventStatus::Reconnecting),
            "reconnecting\u{2026}"
        );
        assert_eq!(live_label(EventStatus::Disconnected), "offline");
        assert_eq!(live_label(EventStatus::Idle), "offline");
        assert_eq!(live_label(EventStatus::Error), "connection error");
        assert_eq!(live_label(EventStatus::Unauthenticated), "signed out");
    }

    #[test]
    fn account_badges_are_short_and_say_who_and_how() {
        let mut state = State::new();
        let accounts = json!([
            {"accountID": "wa-1", "network": "WhatsApp Business", "user": {"id": "u", "fullName": "Me Myself"}, "status": "connected"},
            {"accountID": "local-signal", "bridge": {"id": "signal"}},
            {"accountID": "bare"},
        ]);
        state.set_accounts(serde_json::from_value(accounts).unwrap());
        assert_eq!(
            account_badges(&state),
            vec![
                Badge {
                    text: "WhatsApp B".into(),
                    title: "Me Myself \u{b7} connected".into()
                },
                Badge {
                    text: "signal".into(),
                    title: "local-signal \u{b7} undefined".into()
                },
                Badge {
                    text: "bare".into(),
                    title: "bare \u{b7} undefined".into()
                },
            ]
        );
    }

    #[test]
    fn the_quick_filter_narrows_the_rows_by_chat_name() {
        let state = state_with(json!([
            {"id": "a", "title": "Tom &amp; Ana", "lastActivity": "2026-12-11T10:00:00Z"},
            {"id": "b", "title": "Platform team", "lastActivity": "2026-12-11T09:00:00Z"},
            {"id": "c", "title": "anagram club", "lastActivity": "2026-12-11T08:00:00Z"},
        ]));
        let all = rows(&state, View::Inbox, None, now());
        let ids = |rows: Vec<ChatRow>| rows.into_iter().map(|r| r.id).collect::<Vec<_>>();
        assert_eq!(ids(narrowed(all.clone(), &state, " ANA ")), ["a", "c"]);
        assert_eq!(ids(narrowed(all.clone(), &state, "& a")), ["a"]);
        assert_eq!(ids(narrowed(all.clone(), &state, "")), ["a", "b", "c"]);
        assert!(narrowed(all, &state, "zzz").is_empty());
        assert_eq!(filter_count(2, 3), "2 of 3");
        assert_eq!(filter_count(0, 3), "No matches");
        assert_eq!(no_match_note("zzz"), "No chat matches \"zzz\".");
    }

    #[test]
    fn the_outcome_of_marking_all_read_is_said_once() {
        assert_eq!(
            mark_all_text(1, 0),
            ("Marked 1 chat as read".to_owned(), false)
        );
        assert_eq!(
            mark_all_text(12, 0),
            ("Marked 12 chats as read".to_owned(), false)
        );
        assert_eq!(
            mark_all_text(3, 2),
            ("Marked 3 read, 2 failed".to_owned(), true)
        );
        assert_eq!(
            mark_all_text(0, 1),
            ("Could not mark 1 chat read".to_owned(), true)
        );
        assert_eq!(
            mark_all_text(0, 5),
            ("Could not mark 5 chats read".to_owned(), true)
        );
    }

    #[test]
    fn the_filters_and_what_the_heading_says_for_each() {
        let labels: Vec<&str> = View::ALL.iter().map(|view| view.label()).collect();
        assert_eq!(
            labels,
            ["All", "Unread", "Inbox", "Drafts", "Snoozed", "Archive"]
        );
        let headings: Vec<&str> = View::ALL.iter().map(|view| view.heading()).collect();
        assert_eq!(
            headings,
            ["Inbox", "Unread", "Inbox", "Drafts", "Snoozed", "Archive"]
        );
        let menu: Vec<&str> = View::MENU.iter().map(|view| view.heading()).collect();
        assert_eq!(menu, ["Inbox", "Unread", "Drafts", "Snoozed", "Archive"]);
        // The filter button goes round them.
        let mut view = View::Inbox;
        let mut round = Vec::new();
        for _ in 0..7 {
            view = view.next();
            round.push(view);
        }
        assert_eq!(
            round,
            [
                View::Unread,
                View::Primary,
                View::Drafts,
                View::Snoozed,
                View::Archive,
                View::Inbox,
                View::Unread
            ]
        );
    }

    #[test]
    fn the_drafts_view_lists_the_chats_with_text_waiting_to_be_sent() {
        let mut state = State::new();
        state.upsert_chat(&json!({"id": "a", "title": "A", "draft": {"text": "half a thought"}}));
        state.upsert_chat(&json!({"id": "b", "title": "B"}));
        state.upsert_chat(&json!({"id": "c", "title": "C", "draft": {"text": "   "}}));
        // An archived chat with a draft is listed too: the text is
        // waiting wherever the chat is.
        state.upsert_chat(
            &json!({"id": "d", "title": "D", "isArchived": true, "draft": {"text": "later"}}),
        );
        let now = DateTime::parse_from_rfc3339("2026-12-11T12:00:00Z").unwrap();
        let mut ids: Vec<String> = rows(&state, View::Drafts, None, now)
            .into_iter()
            .map(|row| row.id)
            .collect();
        ids.sort();
        assert_eq!(ids, ["a", "d"]);
        // Text typed in this app's own box and left there counts, and
        // is what the row shows.
        let typed = [("b", "typed here"), ("a", "newer words"), ("c", "  ")]
            .into_iter()
            .map(|(id, text)| (id.to_owned(), text.to_owned()))
            .collect();
        assert!(state.set_local_drafts(typed));
        let listed = rows(&state, View::Drafts, None, now);
        let mut ids: Vec<&str> = listed.iter().map(|row| row.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, ["a", "b", "d"]);
        let preview = |id: &str| {
            listed
                .iter()
                .find(|row| row.id == id)
                .map(|row| row.preview.clone())
                .unwrap()
        };
        assert_eq!(preview("b"), "Draft: typed here");
        assert_eq!(preview("a"), "Draft: newer words");
        assert_eq!(preview("d"), "Draft: later");
        // Sent or cleared: the chat leaves the view.
        assert!(state.set_local_drafts(Default::default()));
        assert!(!state.set_local_drafts(Default::default()));
        assert_eq!(rows(&state, View::Drafts, None, now).len(), 2);
    }

    #[test]
    fn the_inbox_filter_leaves_out_low_priority_chats() {
        let mut state = State::new();
        state
            .upsert_chat(&json!({"id": "a", "title": "A", "lastActivity": "2026-12-11T10:00:00Z"}));
        state.upsert_chat(&json!({"id": "low", "title": "Low", "isLowPriority": true,
            "lastActivity": "2026-12-11T11:00:00Z"}));
        state.upsert_chat(&json!({"id": "old", "title": "Old", "isArchived": true}));
        let ids = |view| -> Vec<String> {
            rows(&state, view, None, now())
                .into_iter()
                .map(|row| row.id)
                .collect()
        };
        assert_eq!(ids(View::Inbox), ["low", "a"]);
        assert_eq!(ids(View::Primary), ["a"]);
    }
}
