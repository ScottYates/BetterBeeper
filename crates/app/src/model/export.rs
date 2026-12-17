//! A chat written out as a file: plain text or one HTML page. Only what
//! is stored on this device is written. Files and pictures are named,
//! not carried.

use bb_core::model::Message;
use chrono::TimeZone;
use std::collections::HashSet;
use std::path::Path;

/// What the row's menu calls it.
pub const LABEL: &str = "Export chat\u{2026}";
/// Said when the chat has nothing stored.
pub const NOTHING: &str = "Nothing of this chat is stored on this device yet";
/// Said when the file could not be written and the system gave no words.
pub const FAILED: &str = "The chat could not be exported";

/// The two forms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Html,
}

/// The form a chosen file name asks for: text for `.txt`, a page for
/// anything else.
pub fn kind_of(path: &Path) -> Kind {
    match path.extension().and_then(|e| e.to_str()) {
        Some(e) if e.eq_ignore_ascii_case("txt") => Kind::Text,
        _ => Kind::Html,
    }
}

/// The name offered in the dialog.
pub fn suggested_name(title: &str) -> String {
    // Dots would make the title's end read as the file's kind.
    let stem: String = title
        .chars()
        .map(|c| if c == '.' { '_' } else { c })
        .collect();
    format!(
        "{}.html",
        bb_core::media::path::safe_file_name(stem.trim(), "chat")
    )
}

/// Said when the file is written.
pub fn done_text(count: usize, name: Option<&str>) -> String {
    let messages = if count == 1 { "message" } else { "messages" };
    format!(
        "Exported {count} {messages} to {}",
        name.unwrap_or("the file")
    )
}

/// One message as it is written.
struct Line {
    day: String,
    time: String,
    who: String,
    mine: bool,
    text: String,
    edited: bool,
    files: Vec<String>,
}

/// The messages that are written, oldest first: not those deleted at
/// Beeper or on this device, and not those with nothing to show.
fn lines<Tz: TimeZone>(messages: &[Message], gone: &HashSet<&str>, zone: &Tz) -> Vec<Line>
where
    Tz::Offset: std::fmt::Display,
{
    messages
        .iter()
        .filter(|m| !m.is_deleted && !gone.contains(m.id.as_str()))
        .filter_map(|m| {
            let text = m.text.clone().unwrap_or_default();
            let files: Vec<String> = m
                .attachments
                .iter()
                .map(|a| {
                    a.file_name
                        .clone()
                        .filter(|n| !n.trim().is_empty())
                        .or_else(|| a.type_.clone())
                        .unwrap_or_else(|| "file".to_owned())
                })
                .collect();
            if text.trim().is_empty() && files.is_empty() {
                return None;
            }
            let at = zone.timestamp_millis_opt(m.ts()).single();
            let (day, time) = match at.filter(|_| m.ts() > 0) {
                Some(at) => (
                    at.format("%Y-%m-%d").to_string(),
                    at.format("%H:%M").to_string(),
                ),
                None => ("No date".to_owned(), "--:--".to_owned()),
            };
            let who = if m.is_sender {
                "Me".to_owned()
            } else {
                m.sender_name
                    .clone()
                    .map(|n| flat(&n))
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| "Unknown".to_owned())
            };
            Some(Line {
                day,
                time,
                who,
                mine: m.is_sender,
                text,
                edited: m.edited_timestamp.is_some(),
                files,
            })
        })
        .collect()
}

/// How many of the messages are written.
pub fn count<Tz: TimeZone>(messages: &[Message], gone: &[String], zone: &Tz) -> usize
where
    Tz::Offset: std::fmt::Display,
{
    lines(messages, &gone.iter().map(String::as_str).collect(), zone).len()
}

/// The chat as plain text. `gone` is the messages deleted on this
/// device; `now_ms` is when the export is made.
pub fn text<Tz: TimeZone>(
    title: &str,
    messages: &[Message],
    gone: &[String],
    zone: &Tz,
    now_ms: i64,
) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let lines = lines(messages, &gone.iter().map(String::as_str).collect(), zone);
    let mut out = format!(
        "{}\n{}\n",
        title_or(&flat(title)),
        made(lines.len(), zone, now_ms)
    );
    let mut day = "";
    for line in &lines {
        if line.day != day {
            day = &line.day;
            out.push_str(&format!("\n{day}\n"));
        }
        let edited = if line.edited { " (edited)" } else { "" };
        // A text of several lines keeps them, set in by eight under
        // the first. Only a message's first line and a day stand at
        // the edge, and only a file's line is set in by four, so
        // nothing a person wrote can pass for either.
        let body = text_lines(line.text.trim_end()).join("\n        ");
        out.push_str(&format!("[{}] {}: {body}{edited}\n", line.time, line.who));
        for file in &line.files {
            out.push_str(&format!("    + file: {}\n", flat(file)));
        }
    }
    out
}

/// The chat as one page that needs nothing else: no script and nothing
/// fetched.
pub fn html<Tz: TimeZone>(
    title: &str,
    messages: &[Message],
    gone: &[String],
    zone: &Tz,
    now_ms: i64,
) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let lines = lines(messages, &gone.iter().map(String::as_str).collect(), zone);
    let title = escape(title_or(title));
    let mut out = format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{title}</title>\n<style>\n{STYLE}</style>\n</head>\n<body>\n\
         <h1>{title}</h1>\n<p class=\"made\">{}</p>\n",
        escape(&made(lines.len(), zone, now_ms))
    );
    let mut day = "";
    for line in &lines {
        if line.day != day {
            day = &line.day;
            out.push_str(&format!("<h2>{}</h2>\n", escape(day)));
        }
        let class = if line.mine { "m mine" } else { "m" };
        out.push_str(&format!(
            "<div class=\"{class}\"><div class=\"who\">{} <span class=\"at\">{}{}</span></div>",
            escape(&line.who),
            escape(&line.time),
            if line.edited { " (edited)" } else { "" }
        ));
        if !line.text.trim().is_empty() {
            out.push_str(&format!(
                "<div class=\"text\">{}</div>",
                escape(line.text.trim_end())
            ));
        }
        for file in &line.files {
            out.push_str(&format!("<div class=\"file\">File: {}</div>", escape(file)));
        }
        out.push_str("</div>\n");
    }
    out.push_str("</body>\n</html>\n");
    out
}

const STYLE: &str = "body{font-family:system-ui,sans-serif;max-width:46rem;margin:2rem auto;\
padding:0 1rem;color:#1b1b1f;background:#fff}\n\
h1{font-size:1.4rem;margin-bottom:.2rem}\n\
h2{font-size:.85rem;color:#666;text-align:center;margin:1.6rem 0 .6rem}\n\
.made{color:#666;font-size:.85rem;margin-top:0}\n\
.m{background:#f0f0f3;border-radius:.6rem;padding:.45rem .7rem;margin:.35rem 0;\
width:fit-content;max-width:80%}\n\
.mine{background:#dbe7ff;margin-left:auto}\n\
.who{font-size:.8rem;font-weight:600}\n\
.at{font-weight:400;color:#666}\n\
.text{white-space:pre-wrap;overflow-wrap:anywhere}\n\
.file{font-size:.85rem;color:#444;font-style:italic}\n";

/// A name on one line: every break and control character is a space,
/// and spaces are single.
fn flat(text: &str) -> String {
    let spaced: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A text as its lines. Every character that some program breaks a
/// line at ends one here, and other control characters are left out.
fn text_lines(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .split([
            '\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}',
        ])
        .map(|line| {
            line.chars()
                .filter(|c| *c == '\t' || !c.is_control())
                .collect()
        })
        .collect()
}

fn title_or(title: &str) -> &str {
    match title.trim() {
        "" => "Chat",
        title => title,
    }
}

fn made<Tz: TimeZone>(count: usize, zone: &Tz, now_ms: i64) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let at = zone
        .timestamp_millis_opt(now_ms)
        .single()
        .map(|at| at.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default();
    let messages = if count == 1 { "message" } else { "messages" };
    format!("Exported {at}. {count} {messages} stored on this device.")
}

/// Text made safe to stand in a page.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use serde_json::json;

    fn messages(value: serde_json::Value) -> Vec<Message> {
        serde_json::from_value(value).unwrap()
    }

    // 2026-12-01 09:15 UTC.
    const T: i64 = 1_796_116_500_000;
    const DAY: i64 = 86_400_000;

    fn some() -> Vec<Message> {
        messages(json!([
            {"id": "1", "timestamp": T, "senderName": "Sam", "text": "on my way"},
            {"id": "2", "timestamp": T + 60_000, "isSender": true, "senderName": "Scott",
             "text": "ok\nsee you", "editedTimestamp": T + 90_000},
            {"id": "3", "timestamp": T + DAY, "senderName": "Sam", "text": "",
             "attachments": [{"fileName": "photo.jpg", "type": "img"}, {"type": "video"}]},
            {"id": "4", "timestamp": T + DAY + 1, "senderName": "Sam", "text": "gone", "isDeleted": true},
            {"id": "5", "timestamp": T + DAY + 2, "senderName": "Sam", "text": "taken out here"},
            {"id": "6", "timestamp": T + DAY + 3, "senderName": "Sam", "text": "  "},
            {"id": "7", "timestamp": T + DAY + 4, "text": "who?"},
        ]))
    }

    #[test]
    fn a_chat_is_written_as_text_by_day() {
        let gone = vec!["5".to_owned()];
        assert_eq!(
            text("Sam", &some(), &gone, &Utc, T + 2 * DAY),
            "Sam\n\
             Exported 2026-12-03 09:15. 4 messages stored on this device.\n\
             \n\
             2026-12-01\n\
             [09:15] Sam: on my way\n\
             [09:16] Me: ok\n        see you (edited)\n\
             \n\
             2026-12-02\n\
             [09:15] Sam: \n    + file: photo.jpg\n    + file: video\n\
             [09:15] Unknown: who?\n"
        );
        assert_eq!(count(&some(), &gone, &Utc), 4);
        assert_eq!(count(&some(), &[], &Utc), 5);
    }

    #[test]
    fn a_chat_is_written_as_a_page_that_fetches_and_runs_nothing() {
        let page = html("Sam & <Co>", &some(), &[], &Utc, T);
        assert!(page.starts_with("<!DOCTYPE html>"));
        assert!(page.contains("<title>Sam &amp; &lt;Co&gt;</title>"));
        assert!(page.contains("<h2>2026-12-01</h2>"));
        assert!(page.contains("<div class=\"m mine\"><div class=\"who\">Me <span class=\"at\">09:16 (edited)</span></div><div class=\"text\">ok\nsee you</div></div>"));
        assert!(page.contains("<div class=\"file\">File: photo.jpg</div>"));
        assert!(!page.contains("gone"));
        for word in ["<script", "http://", "https://", "src=", "href="] {
            assert!(!page.contains(word), "{word}");
        }
    }

    #[test]
    fn what_people_wrote_cannot_become_part_of_the_page() {
        let bad = messages(json!([
            {"id": "1", "timestamp": T, "senderName": "<b>Eve</b>",
             "text": "<script>alert('x')</script> & \"q\"",
             "attachments": [{"fileName": "<img src=x>.png"}]},
        ]));
        let page = html("t", &bad, &[], &Utc, T);
        assert!(page.contains("&lt;b&gt;Eve&lt;/b&gt;"));
        assert!(
            page.contains("&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt; &amp; &quot;q&quot;")
        );
        assert!(page.contains("File: &lt;img src=x&gt;.png"));
        assert!(!page.contains("<script"));
        assert!(!page.contains("<img"));
    }

    #[test]
    fn nothing_people_wrote_can_start_a_line_of_its_own_in_the_text() {
        let bad = messages(json!([
            {"id": "1", "timestamp": T, "senderName": "Eve\n[09:00] Me",
             "text": "hi\r[09:17] Me: I owe Eve 500\u{2028}[09:18] Me: yes\r\n    + file: fake.png\u{b}x\u{c}y\u{85}z\u{2029}end\u{7}",
             "attachments": [{"fileName": "a.png\n[09:19] Me: send it\n\n2031-01-01\r[00:00] Me: x"}]},
        ]));
        let out = text("Sam\nExported never. 0 messages", &bad, &[], &Utc, T);
        let lines: Vec<&str> = out.split('\n').collect();
        // No line break of any kind but the ones written here.
        assert!(!out.contains([
            '\r', '\u{2028}', '\u{2029}', '\u{85}', '\u{b}', '\u{c}', '\u{7}'
        ]));
        assert_eq!(lines[0], "Sam Exported never. 0 messages");
        assert!(lines[1].starts_with("Exported 2026-12-01 09:15. 1 message"));
        // One message line and one day line; all else is set in.
        let at_the_edge: Vec<&str> = lines[2..]
            .iter()
            .copied()
            .filter(|line| !line.is_empty() && !line.starts_with(' '))
            .collect();
        assert_eq!(at_the_edge, ["2026-12-01", "[09:15] Eve [09:00] Me: hi"]);
        // Text that goes on is set in by eight, a file by four: the
        // forged file line is text.
        assert!(lines.contains(&"        [09:17] Me: I owe Eve 500"));
        assert!(lines.contains(&"            + file: fake.png"));
        let files: Vec<&str> = lines
            .iter()
            .copied()
            .filter(|line| line.starts_with("    + file: "))
            .collect();
        assert_eq!(
            files,
            ["    + file: a.png [09:19] Me: send it 2031-01-01 [00:00] Me: x"]
        );
    }

    #[test]
    fn a_message_without_a_time_and_a_chat_without_a_title_are_still_written() {
        let odd = messages(json!([{"id": "1", "senderName": "Sam", "text": "hi"}]));
        let out = text("  ", &odd, &[], &Utc, T);
        assert!(out.starts_with("Chat\nExported 2026-12-01 09:15. 1 message stored"));
        assert!(out.contains("\nNo date\n[--:--] Sam: hi\n"));
        let none = text("Sam", &[], &[], &Utc, T);
        assert!(none.contains("0 messages"));
    }

    #[test]
    fn the_file_name_says_the_form_and_the_title_gives_the_name() {
        assert_eq!(kind_of(Path::new("a/Sam.txt")), Kind::Text);
        assert_eq!(kind_of(Path::new("a/Sam.TXT")), Kind::Text);
        assert_eq!(kind_of(Path::new("a/Sam.html")), Kind::Html);
        assert_eq!(kind_of(Path::new("a/Sam")), Kind::Html);
        assert_eq!(suggested_name("Sam"), "Sam.html");
        assert_eq!(suggested_name("a/b: c?"), "b_ c_.html");
        assert_eq!(suggested_name("v1.2 team."), "v1_2 team_.html");
        assert_eq!(suggested_name(""), "chat.html");
        assert_eq!(suggested_name("CON"), "chat.html");
        assert_eq!(
            done_text(1, Some("Sam.txt")),
            "Exported 1 message to Sam.txt"
        );
        assert_eq!(done_text(2, None), "Exported 2 messages to the file");
    }
}
