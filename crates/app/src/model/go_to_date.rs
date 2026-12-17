//! Going to a day in the open chat: what the dialog says, and reading
//! the day that was typed.

use chrono::{Datelike, NaiveDate};

pub const TITLE: &str = "Go to date";
pub const PLACEHOLDER: &str = "2026-11-03, 11/3/2026, 11/3 or yesterday";
pub const GO: &str = "Go";
pub const CANCEL: &str = "Cancel";
pub const HINT: &str = "Goes to the first message of that day, or the first one after it.";
pub const NOT_A_DATE: &str = "That is not a date this understands.";

/// What is said when the chat has nothing on that day or after it.
pub fn none_text(day: NaiveDate) -> String {
    format!("No stored messages on or after {}.", day.format("%Y-%m-%d"))
}

/// Reads a day: year-month-day, month/day/year (the year with two or
/// four digits), month/day, or the words today and yesterday. A month
/// and day alone mean the latest such day that is not after `today`.
pub fn parse(text: &str, today: NaiveDate) -> Option<NaiveDate> {
    let text = text.trim().to_lowercase();
    match text.as_str() {
        "today" => return Some(today),
        "yesterday" => return today.pred_opt(),
        _ => {}
    }
    if let Ok(day) = NaiveDate::parse_from_str(&text, "%Y-%m-%d") {
        return Some(day);
    }
    let parts: Vec<u32> = text
        .split('/')
        .map(|part| part.trim().parse::<u32>())
        .collect::<Result<_, _>>()
        .ok()?;
    match parts[..] {
        [month, day, year] => {
            // Two digits are of this century.
            let year = if year < 100 { 2000 + year } else { year };
            NaiveDate::from_ymd_opt(i32::try_from(year).ok()?, month, day)
        }
        [month, day] => {
            let this_year = NaiveDate::from_ymd_opt(today.year(), month, day);
            match this_year {
                Some(found) if found <= today => Some(found),
                _ => NaiveDate::from_ymd_opt(today.year() - 1, month, day),
            }
        }
        _ => None,
    }
}

/// The first moment of a day where the user is, in milliseconds since
/// 1970. Nothing for a day that has no such moment there.
pub fn start_ms(day: NaiveDate) -> Option<i64> {
    day.and_hms_opt(0, 0, 0)?
        .and_local_timezone(chrono::Local)
        .earliest()
        .map(|start| start.timestamp_millis())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn a_day_is_read_in_the_usual_ways_of_writing_one() {
        let today = day(2026, 12, 17);
        assert_eq!(parse("2026-11-03", today), Some(day(2026, 11, 3)));
        assert_eq!(parse(" 11/3/2026 ", today), Some(day(2026, 11, 3)));
        assert_eq!(parse("11/03/26", today), Some(day(2026, 11, 3)));
        assert_eq!(parse("Today", today), Some(today));
        assert_eq!(parse("yesterday", today), Some(day(2026, 12, 16)));
    }

    #[test]
    fn a_month_and_day_alone_are_the_latest_such_day_not_after_today() {
        let today = day(2026, 12, 17);
        assert_eq!(parse("11/3", today), Some(day(2026, 11, 3)));
        assert_eq!(parse("12/17", today), Some(today));
        // Still to come this year: last year's.
        assert_eq!(parse("12/25", today), Some(day(2025, 12, 25)));
        // Only in a leap year, and this is none.
        assert_eq!(parse("2/29", day(2026, 3, 1)), None);
    }

    #[test]
    fn what_is_no_day_is_not_read() {
        let today = day(2026, 12, 17);
        for text in [
            "",
            "soon",
            "13/1/2026",
            "2026-02-30",
            "1/2/3/4",
            "11/x",
            "-1/2",
        ] {
            assert_eq!(parse(text, today), None, "{text}");
        }
    }

    #[test]
    fn a_day_starts_at_its_first_moment_here() {
        let a = start_ms(day(2026, 11, 3)).unwrap();
        let b = start_ms(day(2026, 11, 4)).unwrap();
        // A day on, give or take an hour where the clocks change.
        assert!(
            (23 * 3_600_000..=25 * 3_600_000).contains(&(b - a)),
            "{}",
            b - a
        );
        assert_eq!(
            none_text(day(2026, 11, 3)),
            "No stored messages on or after 2026-11-03."
        );
    }
}
