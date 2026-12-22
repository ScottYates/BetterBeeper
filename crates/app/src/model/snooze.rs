//! Snoozed chats: out of the list until a time, or until someone
//! writes in them.

use chrono::{DateTime, Duration, TimeZone};
use serde_json::{Map, Value};

/// The setting they are kept under: chat id to the moment the snooze
/// ends, in milliseconds.
pub const KEY: &str = "snoozedUntil";
pub const WAKE_LABEL: &str = "Bring back from snooze";
pub const WOKEN_TEXT: &str = "The chat is back in the list";

/// How long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum For {
    ThreeHours,
    Tomorrow,
    AWeek,
}

impl For {
    pub const ALL: [For; 3] = [For::ThreeHours, For::Tomorrow, For::AWeek];

    pub fn label(self) -> &'static str {
        match self {
            For::ThreeHours => "Snooze for 3 hours",
            For::Tomorrow => "Snooze until tomorrow at 9:00",
            For::AWeek => "Snooze for a week",
        }
    }

    /// The moment the snooze ends.
    pub fn until<Tz: TimeZone>(self, now: &DateTime<Tz>) -> i64 {
        match self {
            For::ThreeHours => (now.clone() + Duration::hours(3)).timestamp_millis(),
            For::AWeek => (now.clone() + Duration::days(7)).timestamp_millis(),
            For::Tomorrow => crate::model::reminders::When::Tomorrow.at(now),
        }
    }
}

/// The ends that are still to come, by chat.
pub fn read(value: &Map<String, Value>, now_ms: i64) -> std::collections::HashMap<String, i64> {
    value
        .iter()
        .filter_map(|(chat, until)| Some((chat.clone(), until.as_i64()?)))
        .filter(|(chat, until)| !chat.is_empty() && *until > now_ms)
        .collect()
}

/// The setting with one chat's end set, or taken out.
pub fn with(value: &Map<String, Value>, chat_id: &str, until: Option<i64>) -> Map<String, Value> {
    let mut value = value.clone();
    match until {
        Some(until) => value.insert(chat_id.to_owned(), Value::from(until)),
        None => value.remove(chat_id),
    };
    value
}

/// The chats whose snooze has run out, or that hold no number.
pub fn over(value: &Map<String, Value>, now_ms: i64) -> Vec<String> {
    value
        .iter()
        .filter(|(_, until)| until.as_i64().is_none_or(|until| until <= now_ms))
        .map(|(chat, _)| chat.clone())
        .collect()
}

/// What is said when a chat is snoozed.
pub fn set_text<Tz: TimeZone>(until_ms: i64, zone: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    match zone.timestamp_millis_opt(until_ms).single() {
        Some(at) => format!(
            "Snoozed until {}, or until a new message",
            at.format("%a %b %-d, %H:%M")
        ),
        None => "Snoozed".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;
    use serde_json::json;

    #[test]
    fn a_snooze_ends_at_the_time_its_choice_says() {
        let zone = FixedOffset::west_opt(6 * 3600).unwrap();
        let now = zone.with_ymd_and_hms(2026, 12, 22, 15, 30, 0).unwrap();
        let at = |how: For| {
            zone.timestamp_millis_opt(how.until(&now))
                .unwrap()
                .format("%Y-%m-%d %H:%M")
                .to_string()
        };
        assert_eq!(at(For::ThreeHours), "2026-12-22 18:30");
        assert_eq!(at(For::Tomorrow), "2026-12-23 09:00");
        assert_eq!(at(For::AWeek), "2026-12-29 15:30");
        assert_eq!(
            set_text(For::Tomorrow.until(&now), &zone),
            "Snoozed until Wed Dec 23, 09:00, or until a new message"
        );
    }

    #[test]
    fn the_snoozes_are_kept_by_chat_and_run_out() {
        let none = Map::new();
        let one = with(&none, "c1", Some(500));
        let two = with(&one, "c2", Some(900));
        assert_eq!(Value::Object(two.clone()), json!({"c1": 500, "c2": 900}));
        assert_eq!(read(&two, 499).len(), 2);
        assert_eq!(read(&two, 500).keys().collect::<Vec<_>>(), ["c2"]);
        assert_eq!(over(&two, 500), ["c1"]);
        assert!(with(&one, "c1", None).is_empty());
        // What holds no number is taken as over.
        let mut odd = two.clone();
        odd.insert("c3".into(), json!("soon"));
        assert!(over(&odd, 0).contains(&"c3".to_owned()));
        assert!(!read(&odd, 0).contains_key("c3"));
    }
}
