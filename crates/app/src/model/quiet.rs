//! Quiet hours: a part of each day, and a pause asked for by hand, in
//! which no notification is shown. Messages arrive and are counted as
//! ever; only the notification is left out.

use bb_core::settings::Settings;

pub const ENABLED_KEY: &str = "quietHoursEnabled";
pub const FROM_KEY: &str = "quietHoursFrom";
pub const TO_KEY: &str = "quietHoursTo";
/// The moment a pause ends, in milliseconds. Nought for none.
pub const PAUSE_KEY: &str = "notifyPausedUntil";

pub const LABEL: &str = "Quiet hours: no notifications in this part of the day";
pub const HINT: &str = "Messages still arrive and are counted. A reminder you set still shows.";
pub const FROM_LABEL: &str = "From";
pub const TO_LABEL: &str = "To";
/// The menu's words for the pause.
pub const PAUSE: &str = "Pause Notifications for an Hour";
pub const RESUME: &str = "Resume Notifications";
pub const PAUSED_TEXT: &str = "Notifications are paused for an hour";
pub const RESUMED_TEXT: &str = "Notifications are on again";
/// How long a pause lasts.
pub const PAUSE_MS: i64 = 3_600_000;

/// A time of day as minutes after midnight, from `H:MM` or `HH:MM`.
pub fn minutes(text: &str) -> Option<u32> {
    let (hours, minutes) = text.trim().split_once(':')?;
    let ok = |part: &str, most: usize| {
        !part.is_empty() && part.len() <= most && part.bytes().all(|b| b.is_ascii_digit())
    };
    if !ok(hours, 2) || !ok(minutes, 2) || minutes.len() != 2 {
        return None;
    }
    let (hours, minutes): (u32, u32) = (hours.parse().ok()?, minutes.parse().ok()?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

/// Minutes after midnight as `HH:MM`.
pub fn clock(minutes: u32) -> String {
    format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60)
}

/// A time of day moved by so many minutes, round the clock.
pub fn stepped(text: &str, by: i32) -> String {
    let now = minutes(text).unwrap_or(0) as i32;
    clock((now + by).rem_euclid(24 * 60) as u32)
}

/// Whether a time of day lies in the quiet part. The part may run over
/// midnight. Its end is not in it. A part that starts and ends at the
/// same time is no part.
pub fn in_hours(from: u32, to: u32, now: u32) -> bool {
    match from.cmp(&to) {
        std::cmp::Ordering::Less => from <= now && now < to,
        std::cmp::Ordering::Greater => now >= from || now < to,
        std::cmp::Ordering::Equal => false,
    }
}

/// Whether a pause asked for by hand is still running.
pub fn paused(settings: &Settings, now_ms: i64) -> bool {
    settings.notify_paused_until > now_ms
}

/// Whether notifications are held back now. `minute_of_day` is the
/// local time of day. Times that cannot be read give no quiet hours.
pub fn is_quiet(settings: &Settings, minute_of_day: u32, now_ms: i64) -> bool {
    if paused(settings, now_ms) {
        return true;
    }
    settings.quiet_hours_enabled
        && minutes(&settings.quiet_hours_from)
            .zip(minutes(&settings.quiet_hours_to))
            .is_some_and(|(from, to)| in_hours(from, to, minute_of_day))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_of_day_is_read_and_written() {
        assert_eq!(minutes("22:00"), Some(1320));
        assert_eq!(minutes(" 7:05 "), Some(425));
        assert_eq!(minutes("00:00"), Some(0));
        assert_eq!(minutes("23:59"), Some(1439));
        for bad in [
            "", "7", "24:00", "12:60", "12:5", "a:00", "-1:00", "1:2:3", "123:00", "+1:00",
        ] {
            assert_eq!(minutes(bad), None, "{bad}");
        }
        assert_eq!(clock(425), "07:05");
        assert_eq!(stepped("23:45", 30), "00:15");
        assert_eq!(stepped("00:15", -30), "23:45");
        assert_eq!(stepped("nonsense", 60), "01:00");
    }

    #[test]
    fn the_quiet_part_may_run_over_midnight() {
        let (ten_pm, seven_am) = (22 * 60, 7 * 60);
        assert!(in_hours(ten_pm, seven_am, 23 * 60));
        assert!(in_hours(ten_pm, seven_am, 0));
        assert!(in_hours(ten_pm, seven_am, ten_pm));
        assert!(!in_hours(ten_pm, seven_am, seven_am));
        assert!(!in_hours(ten_pm, seven_am, 12 * 60));
        // Within one day.
        assert!(in_hours(9 * 60, 17 * 60, 12 * 60));
        assert!(!in_hours(9 * 60, 17 * 60, 18 * 60));
        // The same start and end: none.
        assert!(!in_hours(60, 60, 60));
    }

    #[test]
    fn notifications_are_held_in_the_quiet_hours_and_during_a_pause() {
        let mut settings = Settings::default();
        // As it starts: off, with hours that only wait to be turned on.
        assert!(!is_quiet(&settings, 23 * 60, 1000));
        assert_eq!(
            (
                settings.quiet_hours_from.as_str(),
                settings.quiet_hours_to.as_str()
            ),
            ("22:00", "07:00")
        );
        settings.quiet_hours_enabled = true;
        assert!(is_quiet(&settings, 23 * 60, 1000));
        assert!(!is_quiet(&settings, 12 * 60, 1000));
        // Hours that cannot be read hold nothing back.
        settings.quiet_hours_to = "late".into();
        assert!(!is_quiet(&settings, 23 * 60, 1000));
        // A pause holds at any time of day, until it ends.
        settings.quiet_hours_enabled = false;
        settings.notify_paused_until = 5000;
        assert!(paused(&settings, 4999) && is_quiet(&settings, 12 * 60, 4999));
        assert!(!paused(&settings, 5000) && !is_quiet(&settings, 12 * 60, 5000));
    }
}
