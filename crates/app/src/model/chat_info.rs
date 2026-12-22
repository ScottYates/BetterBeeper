//! What is known about a chat, for the top of the dialog its members
//! button opens: where it is, how it notifies, and how much of it is
//! stored on this device.

use bb_core::model::Chat;
use bb_core::settings::Settings;
use bb_core::state::State;
use chrono::TimeZone;

use crate::model::notify::{ChatMode, mode_of};

pub const BUTTON_TIP: &str = "Chat details and everyone in this conversation";
pub const COPY_ID: &str = "Copy chat ID";
pub const ID_COPIED: &str = "The chat's ID was copied";

/// How much of a chat is stored on this device: how many messages, and
/// the times of the oldest and the newest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stored {
    pub count: u64,
    pub oldest: i64,
    pub newest: i64,
}

fn day<Tz: TimeZone>(ms: i64, zone: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    zone.timestamp_millis_opt(ms)
        .single()
        .map(|at| at.format("%b %-d, %Y").to_string())
        .unwrap_or_default()
}

fn moment<Tz: TimeZone>(ms: i64, zone: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    zone.timestamp_millis_opt(ms)
        .single()
        .map(|at| at.format("%a %b %-d, %H:%M").to_string())
        .unwrap_or_default()
}

/// A count with its thousands set apart.
fn counted(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// The facts, each with its name, in the order they are shown. `stored`
/// is nothing while it is being read.
pub fn facts<Tz: TimeZone>(
    chat: &Chat,
    state: &State,
    settings: &Settings,
    stored: Option<Stored>,
    now_ms: i64,
    zone: &Tz,
) -> Vec<(&'static str, String)>
where
    Tz::Offset: std::fmt::Display,
{
    let mut facts = Vec::new();
    let network = state.network_name_for(chat.network.as_deref(), chat.account_id.as_deref());
    if !network.trim().is_empty() {
        facts.push(("Network", network));
    }
    facts.push((
        "Kind",
        match chat.type_.as_deref() {
            Some("single") => "One person".to_owned(),
            Some("group") => "Group".to_owned(),
            other => other.unwrap_or("Chat").to_owned(),
        },
    ));
    // How it notifies: Beeper's mute first, then the app's own mode.
    let until = settings
        .mute_until
        .get(&chat.id)
        .and_then(serde_json::Value::as_i64)
        .filter(|until| *until > now_ms);
    let notifies = if chat.is_muted {
        match until {
            Some(until) => format!("Muted until {}", moment(until, zone)),
            None => "Muted".to_owned(),
        }
    } else {
        match mode_of(&settings.chat_notify, &chat.id) {
            ChatMode::All => "Every message",
            ChatMode::Mentions => "Only when I am named",
            ChatMode::Quiet => "Every message, without sound",
            ChatMode::Off => "Never",
        }
        .to_owned()
    };
    facts.push(("Notifications", notifies));
    let mut places = Vec::new();
    if state.is_pinned(chat) {
        places.push("Pinned to the top".to_owned());
    }
    if state.is_archived(chat) {
        places.push("Archived".to_owned());
    }
    if let Some(until) = settings
        .snoozed_until
        .get(&chat.id)
        .and_then(serde_json::Value::as_i64)
        .filter(|until| *until > now_ms)
    {
        places.push(format!("Snoozed until {}", moment(until, zone)));
    }
    if !places.is_empty() {
        facts.push(("In the list", places.join(", ")));
    }
    facts.push((
        "Stored here",
        match stored {
            None => "Counting\u{2026}".to_owned(),
            Some(Stored { count: 0, .. }) => "No messages yet".to_owned(),
            Some(Stored {
                count: 1, oldest, ..
            }) => {
                format!("1 message, from {}", day(oldest, zone))
            }
            Some(stored) => {
                let (from, to) = (day(stored.oldest, zone), day(stored.newest, zone));
                if from == to {
                    format!("{} messages, all from {from}", counted(stored.count))
                } else {
                    format!("{} messages, {from} to {to}", counted(stored.count))
                }
            }
        },
    ));
    facts
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use serde_json::json;

    // 2026-12-01 09:15 UTC.
    const T: i64 = 1_796_116_500_000;
    const DAY: i64 = 86_400_000;

    fn chat(value: serde_json::Value) -> Chat {
        serde_json::from_value(value).unwrap()
    }

    fn said(facts: &[(&'static str, String)], name: &str) -> Option<String> {
        facts
            .iter()
            .find(|(label, _)| *label == name)
            .map(|(_, value)| value.clone())
    }

    #[test]
    fn a_plain_chat_says_where_it_is_and_how_much_is_stored() {
        let state = State::new();
        let settings = Settings::default();
        let c = chat(json!({"id": "c", "type": "single", "network": "Signal"}));
        let stored = Stored {
            count: 12_340,
            oldest: T - 400 * DAY,
            newest: T,
        };
        let facts = facts(&c, &state, &settings, Some(stored), T, &Utc);
        let names: Vec<&str> = facts.iter().map(|(name, _)| *name).collect();
        assert_eq!(names, ["Network", "Kind", "Notifications", "Stored here"]);
        assert_eq!(said(&facts, "Network").as_deref(), Some("Signal"));
        assert_eq!(said(&facts, "Kind").as_deref(), Some("One person"));
        assert_eq!(
            said(&facts, "Notifications").as_deref(),
            Some("Every message")
        );
        assert_eq!(
            said(&facts, "Stored here").as_deref(),
            Some("12,340 messages, Oct 27, 2025 to Dec 1, 2026")
        );
    }

    #[test]
    fn the_stored_part_is_said_in_every_size() {
        let state = State::new();
        let settings = Settings::default();
        let c = chat(json!({"id": "c", "type": "group"}));
        let with = |stored| {
            said(
                &facts(&c, &state, &settings, stored, T, &Utc),
                "Stored here",
            )
            .unwrap()
        };
        assert_eq!(with(None), "Counting\u{2026}");
        let none = Stored {
            count: 0,
            oldest: 0,
            newest: 0,
        };
        assert_eq!(with(Some(none)), "No messages yet");
        let one = Stored {
            count: 1,
            oldest: T,
            newest: T,
        };
        assert_eq!(with(Some(one)), "1 message, from Dec 1, 2026");
        let day_only = Stored {
            count: 999,
            oldest: T,
            newest: T + 60_000,
        };
        assert_eq!(with(Some(day_only)), "999 messages, all from Dec 1, 2026");
        assert_eq!(counted(1_000_000), "1,000,000");
        assert_eq!(counted(100), "100");
    }

    #[test]
    fn mute_mode_and_place_in_the_list_are_said() {
        let mut state = State::new();
        state.upsert_chat(&json!({"id": "c", "type": "group", "isMuted": true}));
        state.set_pinned("c", true);
        let mut settings = Settings::default();
        settings.mute_until.insert("c".into(), json!(T + 3_600_000));
        settings.snoozed_until.insert("c".into(), json!(T + DAY));
        let c = state.chat("c").unwrap().clone();
        let got = facts(&c, &state, &settings, None, T, &Utc);
        assert_eq!(
            said(&got, "Notifications").as_deref(),
            Some("Muted until Tue Dec 1, 10:15")
        );
        assert_eq!(
            said(&got, "In the list").as_deref(),
            Some("Pinned to the top, Snoozed until Wed Dec 2, 09:15")
        );
        // An end that has passed is not said, and the app's own mode
        // shows for a chat that is not muted.
        let open = chat(json!({"id": "c", "type": "group"}));
        settings.chat_notify.insert("c".into(), json!("mentions"));
        let later = facts(&open, &State::new(), &settings, None, T + 2 * DAY, &Utc);
        assert_eq!(
            said(&later, "Notifications").as_deref(),
            Some("Only when I am named")
        );
        assert_eq!(said(&later, "In the list"), None);
    }
}
