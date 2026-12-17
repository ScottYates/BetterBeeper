//! A chat written out as a file: plain text or one HTML page. Only what
//! is stored on this device is written. Pictures are saved in a folder
//! beside the file; other files are named, not carried.

use bb_core::model::{Attachment, Message};
use chrono::TimeZone;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// What the row's menu calls it.
pub const LABEL: &str = "Export chat\u{2026}";
/// Said when the chat has nothing stored.
pub const NOTHING: &str = "Nothing of this chat is stored on this device yet";
/// Said when the file could not be written and the system gave no words.
pub const FAILED: &str = "The chat could not be exported";

/// The setting for pictures inside the page.
pub const INLINE_KEY: &str = "exportPicturesInline";
pub const INLINE_LABEL: &str = "Put pictures inside an exported page";
pub const INLINE_HINT: &str = "An exported HTML page then holds the chat's pictures itself and \
needs no folder beside it. The file is larger. A text export still saves them in a folder.";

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

/// Said while the pictures are fetched.
pub fn saving_text(pictures: usize) -> String {
    let word = if pictures == 1 { "picture" } else { "pictures" };
    format!("Saving {pictures} {word} of the chat\u{2026}")
}

/// `done_text`, with how many pictures were saved beside the file and
/// how many could not be.
pub fn done_text_with(count: usize, name: Option<&str>, saved: usize, failed: usize) -> String {
    let pictures = |n: usize| if n == 1 { "picture" } else { "pictures" };
    let mut said = done_text(count, name);
    if saved > 0 {
        let messages = if count == 1 { "message" } else { "messages" };
        said = format!(
            "Exported {count} {messages} and {saved} {} to {}",
            pictures(saved),
            name.unwrap_or("the file")
        );
    }
    if failed > 0 {
        said.push_str(&format!(
            ". {failed} {} could not be saved",
            pictures(failed)
        ));
    }
    said
}

/// A picture saved beside the exported file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// Its place, counted from the folder of the exported file, with
    /// `/` between the folder and the name.
    pub path: String,
    /// Whether a browser draws this kind. One it does not is linked.
    pub drawn: bool,
    /// The picture is in the page itself: `path` is then what
    /// `data_address` gave for it, and no file is beside the page.
    pub inside: bool,
}

/// A picture as an address that holds the picture itself.
pub fn data_address(ending: &str, bytes: &[u8]) -> String {
    use base64::Engine as _;
    let kind = if ending == "jpg" { "jpeg" } else { ending };
    format!(
        "data:image/{kind};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

/// Whether an address is one `data_address` gives: a picture's kind in
/// small letters and nothing after it but the letters of base64.
fn is_data_address(address: &str) -> bool {
    address
        .strip_prefix("data:image/")
        .and_then(|rest| rest.split_once(";base64,"))
        .is_some_and(|(kind, data)| {
            !kind.is_empty()
                && kind.bytes().all(|b| b.is_ascii_lowercase())
                && data
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
        })
}

/// The saved pictures, by the message's id and the attachment's place
/// in the message.
pub type Pictures = HashMap<(String, usize), Saved>;

/// The folder the pictures go in, beside the exported file: the file's
/// name without its ending, and `_files`.
pub fn folder_name(file: &Path) -> String {
    let stem = file
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "chat".to_owned());
    format!("{stem}_files")
}

/// The name a picture is saved under. Nothing of the name it was sent
/// with is used.
pub fn picture_name(number: usize, ending: &str) -> String {
    format!("{number:04}.{ending}")
}

/// What kind of picture a file is, by its first bytes: its ending, and
/// whether a browser draws it. Nothing for a file that is no picture.
pub fn picture_kind(head: &[u8]) -> Option<(&'static str, bool)> {
    use crate::model::thread::{Sniffed, sniff};
    match sniff(head) {
        Sniffed::Unknown => None,
        Sniffed::Other("heic") => Some(("heic", false)),
        Sniffed::Other(ending) => Some((ending, true)),
        Sniffed::Viewable if head.starts_with(&[0x89, b'P']) => Some(("png", true)),
        Sniffed::Viewable if head.starts_with(&[0xff, 0xd8]) => Some(("jpg", true)),
        Sniffed::Viewable if head.starts_with(b"BM") => Some(("bmp", true)),
        Sniffed::Viewable => Some(("webp", true)),
    }
}

fn written<'a>(
    messages: &'a [Message],
    gone: &'a HashSet<&str>,
) -> impl Iterator<Item = &'a Message> {
    messages
        .iter()
        .filter(|m| !m.is_deleted && !gone.contains(m.id.as_str()))
}

/// The attachments to fetch as pictures: those sent as pictures, of
/// the messages that are written. Whether each is one is decided by its
/// bytes once it is fetched.
pub fn wanted(messages: &[Message], gone: &[String]) -> Vec<((String, usize), Attachment)> {
    let gone: HashSet<&str> = gone.iter().map(String::as_str).collect();
    written(messages, &gone)
        .flat_map(|m| {
            m.attachments
                .iter()
                .enumerate()
                .filter(|(_, a)| {
                    a.type_.as_deref() == Some("img")
                        || a.mime_type
                            .as_deref()
                            .is_some_and(|mime| mime.starts_with("image/"))
                })
                .map(|(place, a)| ((m.id.clone(), place), a.clone()))
        })
        .collect()
}

/// One file of a message as it is written.
struct FileLine {
    name: String,
    saved: Option<Saved>,
}

/// One message as it is written.
struct Line {
    day: String,
    time: String,
    who: String,
    mine: bool,
    text: String,
    edited: bool,
    files: Vec<FileLine>,
}

/// The messages that are written, oldest first: not those deleted at
/// Beeper or on this device, and not those with nothing to show.
fn lines<Tz: TimeZone>(
    messages: &[Message],
    gone: &HashSet<&str>,
    zone: &Tz,
    pictures: &Pictures,
) -> Vec<Line>
where
    Tz::Offset: std::fmt::Display,
{
    written(messages, gone)
        .filter_map(|m| {
            // As a person reads it: a body written as HTML is its words.
            let text = bb_core::rich_text::readable(m.text.as_deref().unwrap_or_default());
            let files: Vec<FileLine> = m
                .attachments
                .iter()
                .enumerate()
                .map(|(place, a)| FileLine {
                    name: a
                        .file_name
                        .clone()
                        .filter(|n| !n.trim().is_empty())
                        .or_else(|| a.type_.clone())
                        .unwrap_or_else(|| "file".to_owned()),
                    saved: pictures.get(&(m.id.clone(), place)).cloned(),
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
    lines(
        messages,
        &gone.iter().map(String::as_str).collect(),
        zone,
        &Pictures::new(),
    )
    .len()
}

/// The chat as plain text. `gone` is the messages deleted on this
/// device; `now_ms` is when the export is made.
pub fn text<Tz: TimeZone>(
    title: &str,
    messages: &[Message],
    gone: &[String],
    zone: &Tz,
    now_ms: i64,
    pictures: &Pictures,
) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let lines = lines(
        messages,
        &gone.iter().map(String::as_str).collect(),
        zone,
        pictures,
    );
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
            match &file.saved {
                Some(saved) => out.push_str(&format!(
                    "    + file: {} (saved as {})\n",
                    flat(&file.name),
                    flat(&saved.path)
                )),
                None => out.push_str(&format!("    + file: {}\n", flat(&file.name))),
            }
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
    pictures: &Pictures,
) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let lines = lines(
        messages,
        &gone.iter().map(String::as_str).collect(),
        zone,
        pictures,
    );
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
            let name = escape(&file.name);
            // A picture inside the page is written as its own address.
            // One that does not read as such is treated as a place.
            let place = |saved: &Saved| {
                if saved.inside && is_data_address(&saved.path) {
                    saved.path.clone()
                } else {
                    address(&saved.path)
                }
            };
            match &file.saved {
                Some(saved) if saved.drawn => out.push_str(&format!(
                    "<div class=\"pic\"><img src=\"{}\" alt=\"{name}\" loading=\"lazy\"></div>",
                    place(saved)
                )),
                Some(saved) if saved.inside => out.push_str(&format!(
                    "<div class=\"file\">File: <a href=\"{}\" download=\"{name}\">{name}</a></div>",
                    place(saved)
                )),
                Some(saved) => out.push_str(&format!(
                    "<div class=\"file\">File: <a href=\"{}\">{name}</a></div>",
                    place(saved)
                )),
                None => out.push_str(&format!("<div class=\"file\">File: {name}</div>")),
            }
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
.file{font-size:.85rem;color:#444;font-style:italic}\n\
.pic img{max-width:100%;max-height:24rem;border-radius:.4rem;display:block;margin:.3rem 0}\n";

/// A place beside the page as an address in it: every byte but
/// letters, digits and `/ . - _` is written as its number, so nothing
/// in a folder's name can end the address or start another.
fn address(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'.' | b'-' | b'_' => {
                out.push(byte as char)
            }
            byte => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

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
            text("Sam", &some(), &gone, &Utc, T + 2 * DAY, &Pictures::new()),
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
        let page = html("Sam & <Co>", &some(), &[], &Utc, T, &Pictures::new());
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
        let page = html("t", &bad, &[], &Utc, T, &Pictures::new());
        assert!(page.contains("&lt;b&gt;Eve&lt;/b&gt;"));
        // A text written as HTML is read as such: its script is not
        // among its words. What is left is escaped.
        assert!(page.contains("&amp; &quot;q&quot;"));
        let plain = messages(json!([
            {"id": "1", "timestamp": T, "senderName": "Eve", "text": "1 < 2 & it's \"so\""},
        ]));
        let page2 = html("t", &plain, &[], &Utc, T, &Pictures::new());
        assert!(page2.contains("1 &lt; 2 &amp; it&#39;s &quot;so&quot;"));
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
        let out = text(
            "Sam\nExported never. 0 messages",
            &bad,
            &[],
            &Utc,
            T,
            &Pictures::new(),
        );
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

    fn png(n: u32) -> Saved {
        Saved {
            path: format!("Sam & co_files/{n:04}.png"),
            drawn: true,
            inside: false,
        }
    }

    #[test]
    fn pictures_saved_beside_the_file_are_shown_in_the_page_and_named_in_the_text() {
        let mut pictures = Pictures::new();
        pictures.insert(("3".to_owned(), 0), png(1));
        pictures.insert(
            ("3".to_owned(), 1),
            Saved {
                path: "Sam & co_files/0002.heic".to_owned(),
                drawn: false,
                inside: false,
            },
        );
        let page = html("Sam", &some(), &[], &Utc, T, &pictures);
        // Drawn from the folder beside the page, by a path made safe.
        assert!(page.contains(
            "<img src=\"Sam%20%26%20co_files/0001.png\" alt=\"photo.jpg\" loading=\"lazy\">"
        ));
        // A kind browsers do not draw is linked.
        assert!(page.contains(
            "<div class=\"file\">File: <a href=\"Sam%20%26%20co_files/0002.heic\">video</a></div>"
        ));
        for word in ["<script", "http://", "https://"] {
            assert!(!page.contains(word), "{word}");
        }
        let out = text("Sam", &some(), &[], &Utc, T, &pictures);
        assert!(out.contains("    + file: photo.jpg (saved as Sam & co_files/0001.png)\n"));
        assert!(out.contains("    + file: video (saved as Sam & co_files/0002.heic)\n"));
    }

    #[test]
    fn the_pictures_to_fetch_are_those_of_the_messages_that_are_written() {
        let all = messages(json!([
            {"id": "1", "timestamp": T, "text": "a", "attachments": [
                {"id": "p", "type": "img", "fileName": "p.jpg"},
                {"id": "v", "type": "video", "fileName": "v.mp4"},
                {"id": "q", "mimeType": "image/png"},
                {"id": "f", "type": "file", "mimeType": "application/pdf"}]},
            {"id": "2", "timestamp": T, "isDeleted": true,
             "attachments": [{"id": "x", "type": "img"}]},
            {"id": "3", "timestamp": T, "attachments": [{"id": "y", "type": "img"}]},
        ]));
        let wanted: Vec<(String, usize, Option<String>)> = wanted(&all, &["3".to_owned()])
            .into_iter()
            .map(|(key, attachment)| (key.0, key.1, attachment.id))
            .collect();
        assert_eq!(
            wanted,
            [
                ("1".to_owned(), 0, Some("p".to_owned())),
                ("1".to_owned(), 2, Some("q".to_owned()))
            ]
        );
    }

    #[test]
    fn a_picture_is_named_by_its_number_and_by_what_its_bytes_say() {
        let png_head = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];
        assert_eq!(picture_kind(&png_head), Some(("png", true)));
        assert_eq!(
            picture_kind(&[0xff, 0xd8, 0xff, 0xe0, 0, 0, 0, 0, 0, 0, 0, 0]),
            Some(("jpg", true))
        );
        assert_eq!(picture_kind(b"GIF89a......"), Some(("gif", true)));
        assert_eq!(
            picture_kind(b"RIFF\0\0\0\0WEBPVP8X\0\0\0\0\x02"),
            Some(("webp", true))
        );
        assert_eq!(
            picture_kind(b"\0\0\0\x1cftypavif...."),
            Some(("avif", true))
        );
        assert_eq!(
            picture_kind(b"\0\0\0\x1cftypheic...."),
            Some(("heic", false))
        );
        assert_eq!(
            picture_kind(b"BM\x10\0\0\0\0\0\0\0\0\0"),
            Some(("bmp", true))
        );
        // A program, a page and nothing are no pictures.
        assert_eq!(picture_kind(b"MZ\x90\0\x03\0\0\0\x04\0\0\0"), None);
        assert_eq!(picture_kind(b"<html><script>"), None);
        assert_eq!(picture_kind(b""), None);
        assert_eq!(picture_name(7, "png"), "0007.png");
        assert_eq!(picture_name(12345, "jpg"), "12345.jpg");
        assert_eq!(folder_name(Path::new("out/Sam.html")), "Sam_files");
        assert_eq!(folder_name(Path::new("out/Sam.v2.txt")), "Sam.v2_files");
        assert_eq!(folder_name(Path::new("out/.html")), ".html_files");
        assert_eq!(
            done_text_with(3, Some("Sam.html"), 2, 0),
            "Exported 3 messages and 2 pictures to Sam.html"
        );
        assert_eq!(
            done_text_with(3, Some("Sam.html"), 1, 2),
            "Exported 3 messages and 1 picture to Sam.html. 2 pictures could not be saved"
        );
        assert_eq!(
            done_text_with(3, Some("Sam.html"), 0, 0),
            done_text(3, Some("Sam.html"))
        );
    }

    #[test]
    fn pictures_can_be_written_into_the_page_itself() {
        assert_eq!(
            data_address("png", b"any bytes?>"),
            "data:image/png;base64,YW55IGJ5dGVzPz4="
        );
        assert_eq!(data_address("jpg", b""), "data:image/jpeg;base64,");
        assert_eq!(data_address("heic", b"a"), "data:image/heic;base64,YQ==");
        let mut pictures = Pictures::new();
        pictures.insert(
            ("3".to_owned(), 0),
            Saved {
                path: data_address("png", b"any bytes?>"),
                drawn: true,
                inside: true,
            },
        );
        pictures.insert(
            ("3".to_owned(), 1),
            Saved {
                path: data_address("heic", b"a"),
                drawn: false,
                inside: true,
            },
        );
        let page = html("Sam", &some(), &[], &Utc, T, &pictures);
        assert!(page.contains(
            "<img src=\"data:image/png;base64,YW55IGJ5dGVzPz4=\" alt=\"photo.jpg\" loading=\"lazy\">"
        ));
        // A kind browsers do not draw can be saved out of the page.
        assert!(page.contains(
            "File: <a href=\"data:image/heic;base64,YQ==\" download=\"video\">video</a>"
        ));
        for word in ["<script", "http://", "https://"] {
            assert!(!page.contains(word), "{word}");
        }
        // An address marked as inside that is not one of ours is not
        // written as it stands.
        pictures.insert(
            ("3".to_owned(), 0),
            Saved {
                path: "javascript:alert(1)\"><script>".to_owned(),
                drawn: true,
                inside: true,
            },
        );
        let page = html("Sam", &some(), &[], &Utc, T, &pictures);
        assert!(!page.contains("javascript:alert(1)\""));
        assert!(!page.contains("<script"));
    }

    #[test]
    fn a_folder_name_cannot_break_out_of_the_page() {
        let mut pictures = Pictures::new();
        pictures.insert(
            ("3".to_owned(), 0),
            Saved {
                path: "a\"><script>x</script> #?%_files/0001.png".to_owned(),
                drawn: true,
                inside: false,
            },
        );
        let page = html("Sam", &some(), &[], &Utc, T, &pictures);
        assert!(!page.contains("<script"));
        assert!(
            page.contains("src=\"a%22%3E%3Cscript%3Ex%3C/script%3E%20%23%3F%25_files/0001.png\"")
        );
    }

    #[test]
    fn a_text_written_as_html_is_exported_as_its_words() {
        let rich = messages(json!([
            {"id": "1", "timestamp": T, "senderName": "Sam",
             "text": "first<br>second <b>bold</b> &amp; more"},
        ]));
        let out = text("Sam", &rich, &[], &Utc, T, &Pictures::new());
        assert!(
            out.contains("[09:15] Sam: first\n        second bold & more\n"),
            "{out}"
        );
        let page = html("Sam", &rich, &[], &Utc, T, &Pictures::new());
        assert!(
            page.contains("<div class=\"text\">first\nsecond bold &amp; more</div>"),
            "{page}"
        );
    }

    #[test]
    fn a_message_without_a_time_and_a_chat_without_a_title_are_still_written() {
        let odd = messages(json!([{"id": "1", "senderName": "Sam", "text": "hi"}]));
        let out = text("  ", &odd, &[], &Utc, T, &Pictures::new());
        assert!(out.starts_with("Chat\nExported 2026-12-01 09:15. 1 message stored"));
        assert!(out.contains("\nNo date\n[--:--] Sam: hi\n"));
        let none = text("Sam", &[], &[], &Utc, T, &Pictures::new());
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
