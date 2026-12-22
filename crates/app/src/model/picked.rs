//! Several messages picked at once, to be copied, forwarded or
//! exported together.

use bb_core::model::Message;
use bb_core::rich_text::readable;
use chrono::TimeZone;

pub const MENU_LABEL: &str = "Select messages";
pub const COPY: &str = "Copy";
pub const FORWARD: &str = "Forward";
pub const EXPORT: &str = "Export\u{2026}";
pub const CANCEL: &str = "Cancel";
pub const COPIED_TEXT: &str = "The messages were copied";
pub const NOTHING_TO_FORWARD: &str = "None of the selected messages has text to forward";
pub const FORWARD_NOTE: &str = "Forwarded as one message. Files are not carried.";

/// How many are picked, as the bar says it.
pub fn count_text(count: usize) -> String {
    match count {
        0 => "Click messages to select them".to_owned(),
        1 => "1 message selected".to_owned(),
        many => format!("{many} messages selected"),
    }
}

/// The picked ids with one put in, or taken out.
pub fn toggled(picked: &[String], id: &str) -> Vec<String> {
    let mut list = picked.to_vec();
    match list.iter().position(|one| one == id) {
        Some(at) => {
            list.remove(at);
        }
        None => list.push(id.to_owned()),
    }
    list
}

/// The picked messages, in the order of the chat, without those that
/// were deleted.
pub fn in_order<'a>(messages: &'a [Message], picked: &[String]) -> Vec<&'a Message> {
    messages
        .iter()
        .filter(|m| !m.is_deleted && picked.contains(&m.id))
        .collect()
}

fn who(message: &Message) -> String {
    if message.is_sender {
        return "Me".to_owned();
    }
    message
        .sender_name
        .as_deref()
        .map(|name| name.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Unknown".to_owned())
}

fn files(message: &Message) -> Vec<String> {
    message
        .attachments
        .iter()
        .map(|a| {
            a.file_name
                .clone()
                .filter(|n| !n.trim().is_empty())
                .or_else(|| a.type_.clone())
                .unwrap_or_else(|| "file".to_owned())
        })
        .collect()
}

/// The messages as text for the clipboard: each with when it was sent
/// and by whom, and its files named.
pub fn copy_text<Tz: TimeZone>(messages: &[&Message], zone: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    messages
        .iter()
        .map(|message| {
            let at = zone
                .timestamp_millis_opt(message.ts())
                .single()
                .filter(|_| message.ts() > 0)
                .map(|at| at.format("[%Y-%m-%d %H:%M] ").to_string())
                .unwrap_or_default();
            let mut parts = Vec::new();
            let text = readable(message.text.as_deref().unwrap_or_default());
            if !text.trim().is_empty() {
                parts.push(text.trim().to_owned());
            }
            parts.extend(
                files(message)
                    .into_iter()
                    .map(|file| format!("[file: {file}]")),
            );
            format!("{at}{}: {}", who(message), parts.join(" "))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The texts of the messages as one, to be forwarded together: one
/// after the other with an empty line between. Nothing when none has
/// text.
pub fn forward_text(messages: &[&Message]) -> Option<String> {
    let texts: Vec<String> = messages
        .iter()
        .map(|message| readable(message.text.as_deref().unwrap_or_default()))
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
        .collect();
    (!texts.is_empty()).then(|| texts.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use serde_json::json;

    fn all() -> Vec<Message> {
        serde_json::from_value(json!([
            {"id": "1", "timestamp": 1_796_116_500_000i64, "senderName": "Sam", "text": "first"},
            {"id": "2", "timestamp": 1_796_116_560_000i64, "isSender": true, "text": "one<br>two"},
            {"id": "3", "timestamp": 1_796_116_620_000i64, "senderName": "Sam",
             "attachments": [{"fileName": "cat.jpg", "type": "img"}]},
            {"id": "4", "timestamp": 1_796_116_680_000i64, "senderName": "Sam", "text": "gone",
             "isDeleted": true},
        ]))
        .unwrap()
    }

    #[test]
    fn messages_are_picked_and_unpicked_and_kept_in_the_chats_order() {
        let picked = toggled(&[], "3");
        let picked = toggled(&picked, "1");
        let picked = toggled(&picked, "4");
        assert_eq!(picked, ["3", "1", "4"]);
        let all = all();
        let ids: Vec<&str> = in_order(&all, &picked)
            .iter()
            .map(|m| m.id.as_str())
            .collect();
        assert_eq!(ids, ["1", "3"]);
        assert_eq!(toggled(&picked, "1"), ["3", "4"]);
        assert_eq!(count_text(0), "Click messages to select them");
        assert_eq!(count_text(1), "1 message selected");
        assert_eq!(count_text(3), "3 messages selected");
    }

    #[test]
    fn the_copy_says_when_and_who_and_names_the_files() {
        let all = all();
        let picked = in_order(&all, &["1".into(), "2".into(), "3".into()]);
        assert_eq!(
            copy_text(&picked, &Utc),
            "[2026-12-01 09:15] Sam: first\n\
             [2026-12-01 09:16] Me: one\ntwo\n\
             [2026-12-01 09:17] Sam: [file: cat.jpg]"
        );
        assert_eq!(copy_text(&[], &Utc), "");
    }

    #[test]
    fn the_texts_are_forwarded_as_one_and_files_are_left_out() {
        let all = all();
        let picked = in_order(&all, &["1".into(), "2".into(), "3".into()]);
        assert_eq!(forward_text(&picked).as_deref(), Some("first\n\none\ntwo"));
        let only_file = in_order(&all, &["3".into()]);
        assert_eq!(forward_text(&only_file), None);
    }
}
