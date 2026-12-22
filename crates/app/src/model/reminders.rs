//! Reminders about messages: at a time the user picked, the app shows
//! a notification that opens the chat at the message.

use chrono::{DateTime, Datelike, Duration, TimeZone};
use serde_json::{Value, json};

/// The setting they are kept under, so that they outlast the app.
pub const KEY: &str = "reminders";
/// As many as are kept. More would be a list nobody reads.
pub const MOST: usize = 200;
/// The hour of "tomorrow" and "next week".
const MORNING: u32 = 9;

pub const CANCEL_LABEL: &str = "Cancel reminder";
pub const CANCELLED_TEXT: &str = "The reminder was cancelled";
pub const TITLE: &str = "Reminder";
pub const FULL_TEXT: &str = "There are too many reminders already";

/// When to be reminded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    InAnHour,
    InThreeHours,
    Tomorrow,
    NextWeek,
}

impl When {
    pub const ALL: [When; 4] = [
        When::InAnHour,
        When::InThreeHours,
        When::Tomorrow,
        When::NextWeek,
    ];

    pub fn label(self) -> &'static str {
        match self {
            When::InAnHour => "Remind me in 1 hour",
            When::InThreeHours => "Remind me in 3 hours",
            When::Tomorrow => "Remind me tomorrow at 9:00",
            When::NextWeek => "Remind me next Monday at 9:00",
        }
    }

    /// The time alone, for a menu whose heading says what happens then.
    pub fn short(self) -> &'static str {
        match self {
            When::InAnHour => "In 1 hour",
            When::InThreeHours => "In 3 hours",
            When::Tomorrow => "Tomorrow at 9:00",
            When::NextWeek => "Next Monday at 9:00",
        }
    }

    /// The moment, counted from `now` in the user's own time.
    pub fn at<Tz: TimeZone>(self, now: &DateTime<Tz>) -> i64 {
        // Days are counted on the calendar. A day on which the clocks
        // change is not 24 hours long.
        let morning_in = |days: u64| {
            let day = now
                .date_naive()
                .checked_add_days(chrono::Days::new(days))
                .unwrap_or_else(|| now.date_naive());
            // A morning hour that does not exist that day: the next
            // hour that does.
            (0..=3)
                .filter_map(|later| day.and_hms_opt(MORNING + later, 0, 0))
                .find_map(|at| now.timezone().from_local_datetime(&at).earliest())
                .map(|at| at.timestamp_millis())
                .unwrap_or_else(|| (now.clone() + Duration::days(days as i64)).timestamp_millis())
        };
        match self {
            When::InAnHour => (now.clone() + Duration::hours(1)).timestamp_millis(),
            When::InThreeHours => (now.clone() + Duration::hours(3)).timestamp_millis(),
            When::Tomorrow => morning_in(1),
            When::NextWeek => {
                let ahead = 7 - u64::from(now.weekday().num_days_from_monday());
                morning_in(ahead)
            }
        }
    }
}

/// One reminder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reminder {
    pub chat_id: String,
    pub message_id: String,
    pub at: i64,
    /// The chat's name and the start of the message, kept so that the
    /// reminder can be shown before the chat is loaded.
    pub chat: String,
    pub words: String,
}

/// The reminders in a setting's value. What is not one is left out.
pub fn read(value: &[Value]) -> Vec<Reminder> {
    let text = |entry: &Value, key: &str| {
        entry
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    value
        .iter()
        .filter_map(|entry| {
            let reminder = Reminder {
                chat_id: text(entry, "chatId"),
                message_id: text(entry, "messageId"),
                at: entry.get("at").and_then(Value::as_i64)?,
                chat: text(entry, "chat"),
                words: text(entry, "words"),
            };
            (!reminder.chat_id.is_empty() && !reminder.message_id.is_empty()).then_some(reminder)
        })
        .take(MOST)
        .collect()
}

/// The reminders as the setting keeps them.
pub fn written(all: &[Reminder]) -> Vec<Value> {
    all.iter()
        .map(|r| {
            json!({"chatId": r.chat_id, "messageId": r.message_id, "at": r.at,
                   "chat": r.chat, "words": r.words})
        })
        .collect()
}

/// The list with a reminder for a message put in, in place of any it
/// had. Nothing when the list is full.
pub fn with(all: &[Reminder], new: Reminder) -> Option<Vec<Reminder>> {
    let mut list = without(all, &new.message_id);
    if list.len() >= MOST {
        return None;
    }
    list.push(new);
    list.sort_by_key(|r| r.at);
    Some(list)
}

/// The list without a message's reminder.
pub fn without(all: &[Reminder], message_id: &str) -> Vec<Reminder> {
    all.iter()
        .filter(|r| r.message_id != message_id)
        .cloned()
        .collect()
}

/// Whether a message has a reminder waiting.
pub fn has(all: &[Reminder], message_id: &str) -> bool {
    all.iter().any(|r| r.message_id == message_id)
}

/// Those whose time has come, and the rest.
pub fn due(all: &[Reminder], now_ms: i64) -> (Vec<Reminder>, Vec<Reminder>) {
    all.iter().cloned().partition(|r| r.at <= now_ms)
}

/// What is said when one is set.
pub fn set_text<Tz: TimeZone>(at_ms: i64, zone: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    match zone.timestamp_millis_opt(at_ms).single() {
        Some(at) => format!("Reminder set for {}", at.format("%a %b %-d, %H:%M")),
        None => "Reminder set".to_owned(),
    }
}

/// The notification's heading and body.
pub fn notice(reminder: &Reminder) -> (String, String) {
    let title = if reminder.chat.is_empty() {
        TITLE.to_owned()
    } else {
        format!("{TITLE}: {}", reminder.chat)
    };
    let body = if reminder.words.is_empty() {
        "A message you wanted to come back to".to_owned()
    } else {
        reminder.words.clone()
    };
    (title, body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{FixedOffset, Utc};

    fn reminder(message: &str, at: i64) -> Reminder {
        Reminder {
            chat_id: "c".into(),
            message_id: message.into(),
            at,
            chat: "Sam".into(),
            words: "lunch?".into(),
        }
    }

    /// United States Central time in 2027: clocks go forward on March 14
    /// and back on November 7, at 2:00.
    #[derive(Clone, Copy, Debug)]
    struct Central;

    impl Central {
        fn summer_utc(utc: &chrono::NaiveDateTime) -> bool {
            let from = chrono::NaiveDate::from_ymd_opt(2027, 3, 14)
                .unwrap()
                .and_hms_opt(8, 0, 0)
                .unwrap();
            let to = chrono::NaiveDate::from_ymd_opt(2027, 11, 7)
                .unwrap()
                .and_hms_opt(7, 0, 0)
                .unwrap();
            *utc >= from && *utc < to
        }
    }

    impl TimeZone for Central {
        type Offset = FixedOffset;

        fn from_offset(_: &FixedOffset) -> Self {
            Central
        }

        fn offset_from_local_date(
            &self,
            local: &chrono::NaiveDate,
        ) -> chrono::LocalResult<FixedOffset> {
            self.offset_from_local_datetime(&local.and_hms_opt(12, 0, 0).unwrap())
        }

        fn offset_from_local_datetime(
            &self,
            local: &chrono::NaiveDateTime,
        ) -> chrono::LocalResult<FixedOffset> {
            let winter = FixedOffset::west_opt(6 * 3600).unwrap();
            let summer = FixedOffset::west_opt(5 * 3600).unwrap();
            let as_winter = Self::summer_utc(&(*local + Duration::hours(6)));
            let as_summer = Self::summer_utc(&(*local + Duration::hours(5)));
            match (!as_winter, as_summer) {
                (true, true) => chrono::LocalResult::Ambiguous(summer, winter),
                (true, false) => chrono::LocalResult::Single(winter),
                (false, true) => chrono::LocalResult::Single(summer),
                (false, false) => chrono::LocalResult::None,
            }
        }

        fn offset_from_utc_date(&self, utc: &chrono::NaiveDate) -> FixedOffset {
            self.offset_from_utc_datetime(&utc.and_hms_opt(12, 0, 0).unwrap())
        }

        fn offset_from_utc_datetime(&self, utc: &chrono::NaiveDateTime) -> FixedOffset {
            let hours = if Self::summer_utc(utc) { 5 } else { 6 };
            FixedOffset::west_opt(hours * 3600).unwrap()
        }
    }

    #[test]
    fn a_morning_is_on_the_right_day_when_the_clocks_change_on_the_way() {
        let at = |now: DateTime<Central>, when: When| {
            Central
                .timestamp_millis_opt(when.at(&now))
                .unwrap()
                .format("%a %Y-%m-%d %H:%M")
                .to_string()
        };
        // The test zone itself: an hour is missing in March, and one
        // comes twice in November.
        let day = |m, d| chrono::NaiveDate::from_ymd_opt(2027, m, d).unwrap();
        assert!(matches!(
            Central.from_local_datetime(&day(3, 14).and_hms_opt(2, 30, 0).unwrap()),
            chrono::LocalResult::None
        ));
        assert!(matches!(
            Central.from_local_datetime(&day(11, 7).and_hms_opt(1, 30, 0).unwrap()),
            chrono::LocalResult::Ambiguous(..)
        ));
        // Late on the evening before the clocks go forward: a day of 23
        // hours follows.
        let spring = Central.with_ymd_and_hms(2027, 3, 13, 23, 30, 0).unwrap();
        assert_eq!(at(spring, When::Tomorrow), "Sun 2027-03-14 09:00");
        assert_eq!(at(spring, When::NextWeek), "Mon 2027-03-15 09:00");
        let tuesday = Central.with_ymd_and_hms(2027, 3, 9, 23, 30, 0).unwrap();
        assert_eq!(at(tuesday, When::NextWeek), "Mon 2027-03-15 09:00");
        // Just after midnight before the clocks go back: a day of 25
        // hours follows.
        let autumn = Central.with_ymd_and_hms(2027, 11, 6, 0, 30, 0).unwrap();
        assert_eq!(at(autumn, When::Tomorrow), "Sun 2027-11-07 09:00");
        assert_eq!(at(autumn, When::NextWeek), "Mon 2027-11-08 09:00");
    }

    #[test]
    fn the_times_offered_are_counted_in_the_users_own_time() {
        // Tuesday 2026-12-22 15:30, six hours behind UTC.
        let zone = FixedOffset::west_opt(6 * 3600).unwrap();
        let now = zone.with_ymd_and_hms(2026, 12, 22, 15, 30, 0).unwrap();
        let at = |when: When| {
            zone.timestamp_millis_opt(when.at(&now))
                .unwrap()
                .format("%Y-%m-%d %H:%M")
                .to_string()
        };
        assert_eq!(at(When::InAnHour), "2026-12-22 16:30");
        assert_eq!(at(When::InThreeHours), "2026-12-22 18:30");
        assert_eq!(at(When::Tomorrow), "2026-12-23 09:00");
        assert_eq!(at(When::NextWeek), "2026-12-28 09:00");
        // On a Monday, next Monday is a week on.
        let monday = zone.with_ymd_and_hms(2026, 12, 21, 8, 0, 0).unwrap();
        assert_eq!(
            zone.timestamp_millis_opt(When::NextWeek.at(&monday))
                .unwrap()
                .format("%Y-%m-%d %H:%M")
                .to_string(),
            "2026-12-28 09:00"
        );
        assert_eq!(
            set_text(When::Tomorrow.at(&now), &zone),
            "Reminder set for Wed Dec 23, 09:00"
        );
    }

    #[test]
    fn reminders_are_kept_one_to_a_message_and_in_the_order_they_come_due() {
        let list = with(&[], reminder("a", 300)).unwrap();
        let list = with(&list, reminder("b", 100)).unwrap();
        let list = with(&list, reminder("a", 200)).unwrap();
        assert_eq!(
            list.iter()
                .map(|r| (r.message_id.as_str(), r.at))
                .collect::<Vec<_>>(),
            [("b", 100), ("a", 200)]
        );
        assert!(has(&list, "a") && !has(&list, "z"));
        assert_eq!(without(&list, "a").len(), 1);
        let (now, later) = due(&list, 100);
        assert_eq!((now.len(), later.len()), (1, 1));
        assert_eq!(now[0].message_id, "b");
        // A full list takes no more, but a message in it can be moved.
        let full: Vec<Reminder> = (0..MOST)
            .map(|n| reminder(&format!("m{n}"), n as i64))
            .collect();
        assert_eq!(with(&full, reminder("new", 1)), None);
        assert!(with(&full, reminder("m3", 999)).is_some());
    }

    #[test]
    fn reminders_come_back_from_the_settings_as_they_went() {
        let list = vec![reminder("a", 5), reminder("b", 6)];
        assert_eq!(read(&written(&list)), list);
        // What is no reminder is left out.
        let odd = vec![
            json!("text"),
            json!({"chatId": "c", "messageId": "m"}),
            json!({"chatId": "", "messageId": "m", "at": 1}),
            json!({"chatId": "c", "messageId": "m", "at": 1}),
        ];
        assert_eq!(read(&odd).len(), 1);
        let _ = Utc;
    }

    #[test]
    fn the_notification_names_the_chat_and_the_message() {
        assert_eq!(
            notice(&reminder("a", 1)),
            ("Reminder: Sam".to_owned(), "lunch?".to_owned())
        );
        let bare = Reminder {
            chat: String::new(),
            words: String::new(),
            ..reminder("a", 1)
        };
        assert_eq!(notice(&bare).0, "Reminder");
        assert!(!notice(&bare).1.is_empty());
    }
}
