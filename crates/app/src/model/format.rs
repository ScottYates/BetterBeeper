//! Times, initials and sizes as the Electron app writes them (`util.js`).
//! Times are en-US, in the zone the caller passes.

use chrono::{DateTime, Datelike, FixedOffset, NaiveDate};

const DAY_MS: i64 = 86_400_000;

fn at(ts_ms: Option<i64>, zone: FixedOffset) -> Option<DateTime<FixedOffset>> {
    // Zero is "no time" in the Electron app: `if (!value) return null`.
    let ts = ts_ms.filter(|ts| *ts != 0)?;
    DateTime::from_timestamp_millis(ts).map(|utc| utc.with_timezone(&zone))
}

/// The time shown on a chat row: the clock today, the weekday within a
/// week, then the date, with the year once it is another year.
pub fn list_time(ts_ms: Option<i64>, now: DateTime<FixedOffset>) -> String {
    let Some(date) = at(ts_ms, *now.offset()) else {
        return String::new();
    };
    if date.date_naive() == now.date_naive() {
        return date.format("%-I:%M %p").to_string();
    }
    if date.timestamp_millis() > now.timestamp_millis() - 7 * DAY_MS {
        return date.format("%a").to_string();
    }
    if date.year() == now.year() {
        return date.format("%b %-d").to_string();
    }
    date.format("%b %-d, %y").to_string()
}

/// The clock time inside a bubble.
pub fn message_time(ts_ms: Option<i64>, zone: FixedOffset) -> String {
    at(ts_ms, zone)
        .map(|d| d.format("%-I:%M %p").to_string())
        .unwrap_or_default()
}

/// The long form shown when hovering a time.
pub fn full_time(ts_ms: Option<i64>, zone: FixedOffset) -> String {
    at(ts_ms, zone)
        .map(|d| d.format("%a, %b %-d, %-I:%M %p").to_string())
        .unwrap_or_default()
}

/// The label of a day separator in a thread.
pub fn day_label(ts_ms: Option<i64>, now: DateTime<FixedOffset>) -> String {
    let Some(date) = at(ts_ms, *now.offset()) else {
        return String::new();
    };
    let days = (now.date_naive() - date.date_naive()).num_days();
    match days {
        0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        _ if days < 7 => date.format("%A").to_string(),
        _ if date.year() == now.year() => date.format("%b %-d").to_string(),
        _ => date.format("%b %-d, %Y").to_string(),
    }
}

/// The local day a message belongs to.
pub fn day_key(ts_ms: i64, zone: FixedOffset) -> NaiveDate {
    DateTime::from_timestamp_millis(ts_ms)
        .unwrap_or_default()
        .with_timezone(&zone)
        .date_naive()
}

/// The first characters of `text` that fit in `units` UTF-16 units.
fn leading(text: &str, units: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        used += ch.len_utf16();
        // A character that needs two units is kept whole: half of one
        // cannot be written.
        if used > units && !out.is_empty() {
            break;
        }
        out.push(ch);
        if used >= units {
            break;
        }
    }
    out
}

/// The letters drawn on an avatar that has no picture.
pub fn initials(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    match words.as_slice() {
        [] => "?".to_owned(),
        [one] => leading(one, 2).to_uppercase(),
        [first, .., last] => format!("{}{}", leading(first, 1), leading(last, 1)).to_uppercase(),
    }
}

/// The hue of an avatar that has no picture, from its id.
pub fn hue_for(seed: &str) -> u16 {
    seed.encode_utf16()
        .fold(0_u32, |hash, unit| (hash * 31 + u32::from(unit)) % 360) as u16
}

/// A file size in the largest unit that keeps it readable.
pub fn file_size(bytes: Option<u64>) -> String {
    let Some(bytes) = bytes else {
        return String::new();
    };
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 10.0 || unit == 0 {
        format!("{} {}", (value + 0.5).floor(), UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc() -> FixedOffset {
        FixedOffset::east_opt(0).unwrap()
    }

    fn ms(text: &str) -> i64 {
        DateTime::parse_from_rfc3339(text)
            .unwrap()
            .timestamp_millis()
    }

    /// Friday 2026-12-11, 18:00 UTC.
    fn now() -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339("2026-12-11T18:00:00Z").unwrap()
    }

    #[test]
    fn list_time_shortens_with_age() {
        assert_eq!(
            list_time(Some(ms("2026-12-11T12:17:00Z")), now()),
            "12:17 PM"
        );
        assert_eq!(
            list_time(Some(ms("2026-12-11T00:05:00Z")), now()),
            "12:05 AM"
        );
        assert_eq!(list_time(Some(ms("2026-12-08T09:00:00Z")), now()), "Tue");
        assert_eq!(list_time(Some(ms("2026-11-10T08:03:00Z")), now()), "Nov 10");
        assert_eq!(
            list_time(Some(ms("2025-11-10T08:03:00Z")), now()),
            "Nov 10, 25"
        );
        assert_eq!(list_time(None, now()), "");
        assert_eq!(list_time(Some(0), now()), "");
    }

    #[test]
    fn a_week_is_measured_in_hours_not_days() {
        // Exactly seven days ago is not "after a week ago", so it shows the date.
        assert_eq!(list_time(Some(ms("2026-12-04T18:00:00Z")), now()), "Dec 4");
        assert_eq!(list_time(Some(ms("2026-12-04T18:00:01Z")), now()), "Fri");
    }

    #[test]
    fn day_label_names_recent_days() {
        assert_eq!(day_label(Some(ms("2026-12-11T01:00:00Z")), now()), "Today");
        assert_eq!(
            day_label(Some(ms("2026-12-10T23:59:00Z")), now()),
            "Yesterday"
        );
        assert_eq!(
            day_label(Some(ms("2026-12-08T09:00:00Z")), now()),
            "Tuesday"
        );
        assert_eq!(day_label(Some(ms("2026-12-04T09:00:00Z")), now()), "Dec 4");
        assert_eq!(
            day_label(Some(ms("2025-11-10T08:03:00Z")), now()),
            "Nov 10, 2025"
        );
        assert_eq!(day_label(None, now()), "");
    }

    #[test]
    fn message_and_full_time() {
        assert_eq!(
            message_time(Some(ms("2026-11-10T08:03:00Z")), utc()),
            "8:03 AM"
        );
        assert_eq!(
            full_time(Some(ms("2026-11-10T08:03:00Z")), utc()),
            "Tue, Nov 10, 8:03 AM"
        );
        assert_eq!(message_time(None, utc()), "");
        assert_eq!(full_time(None, utc()), "");
    }

    #[test]
    fn the_zone_decides_the_day() {
        let plus9 = FixedOffset::east_opt(9 * 3600).unwrap();
        assert_eq!(
            message_time(Some(ms("2026-11-10T23:30:00Z")), plus9),
            "8:30 AM"
        );
        assert_eq!(
            day_key(ms("2026-11-10T23:30:00Z"), plus9),
            NaiveDate::from_ymd_opt(2026, 11, 11).unwrap()
        );
        let now_plus9 = now().with_timezone(&plus9);
        // 16:00 UTC on the 10th is 01:00 on the 11th in +9, the same local
        // day as "now" (03:00 on the 12th is not).
        assert_eq!(
            day_label(Some(ms("2026-12-11T16:00:00Z")), now_plus9),
            "Today"
        );
        assert_eq!(
            day_label(Some(ms("2026-12-11T14:00:00Z")), now_plus9),
            "Yesterday"
        );
    }

    #[test]
    fn initials_and_hue_match_the_electron_app() {
        assert_eq!(initials("Sam Lee"), "SL");
        assert_eq!(initials("sam"), "SA");
        assert_eq!(initials("Ana Maria de Souza"), "AS");
        assert_eq!(initials("x"), "X");
        assert_eq!(initials(""), "?");
        assert_eq!(initials("   "), "?");
        assert_eq!(initials("\u{1F600}\u{1F600} b"), "\u{1F600}B");
        assert_eq!(hue_for("abc"), 234);
        assert_eq!(hue_for("!room:beeper.com"), 28);
        assert_eq!(hue_for(""), 0);
        // Counted in UTF-16 units, as charCodeAt does.
        assert_eq!(hue_for("\u{1F600}"), 259);
    }

    #[test]
    fn file_sizes() {
        assert_eq!(file_size(None), "");
        assert_eq!(file_size(Some(0)), "0 B");
        assert_eq!(file_size(Some(1023)), "1023 B");
        assert_eq!(file_size(Some(1024)), "1.0 KB");
        assert_eq!(file_size(Some(1536)), "1.5 KB");
        assert_eq!(file_size(Some(10 * 1024)), "10 KB");
        assert_eq!(file_size(Some(1024 * 1024)), "1.0 MB");
        assert_eq!(file_size(Some(1024_u64.pow(4))), "1024 GB");
    }
}
