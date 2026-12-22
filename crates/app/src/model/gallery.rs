//! The pictures and videos of the chats, in one list: of every chat, or
//! of one.

use bb_core::history::store::FilesBefore;
use bb_core::model::Message;
use chrono::TimeZone;

use bb_core::media_kind::MediaKind;

use crate::model::thread::{AttachmentRow, attachment_row};

pub const TITLE: &str = "Pictures and videos";
pub const MENU_LABEL: &str = "Pictures and videos";
pub const ALL_CHATS: &str = "All chats";
pub const NONE: &str = "No pictures or videos are stored on this device yet";
pub const LOADING: &str = "Looking\u{2026}";
pub const MORE: &str = "Show older ones";
pub const CLOSE: &str = "Close";
pub const HINT: &str =
    "A click opens the picture or plays the video. The line under it goes to its message.";

/// How many messages are read at a time.
pub const PAGE: usize = 60;

/// One picture or video.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub chat_id: String,
    pub message_id: String,
    pub ts: i64,
    pub who: String,
    /// The file, as the thread shows one.
    pub file: AttachmentRow,
}

/// The pictures and videos of the messages that were read, in their
/// order. Other files are left out, and so are messages that were
/// deleted, at Beeper or on this device.
pub fn entries(found: &[(String, Message)], gone: impl Fn(&str) -> bool) -> Vec<Entry> {
    found
        .iter()
        .filter(|(_, message)| !message.is_deleted && !gone(&message.id))
        .flat_map(|(chat_id, message)| {
            message
                .attachments
                .iter()
                .map(attachment_row)
                .filter(|file| matches!(file.kind, MediaKind::Image | MediaKind::Video))
                .map(move |file| Entry {
                    chat_id: chat_id.clone(),
                    message_id: message.id.clone(),
                    ts: message.ts(),
                    who: if message.is_sender {
                        "Me".to_owned()
                    } else {
                        message.sender_name.clone().unwrap_or_default()
                    },
                    file,
                })
        })
        .collect()
}

/// Where to read the next page from: after the last message read,
/// whatever it carried.
pub fn next_before(found: &[(String, Message)]) -> Option<FilesBefore> {
    found.last().map(|(chat_id, message)| FilesBefore {
        ts: message.ts(),
        id: message.id.clone(),
        chat_id: chat_id.clone(),
    })
}

/// The line under a tile: the chat, when the list is of all chats, and
/// the day.
pub fn caption<Tz: TimeZone>(entry: &Entry, chat: Option<&str>, zone: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let day = zone
        .timestamp_millis_opt(entry.ts)
        .single()
        .filter(|_| entry.ts > 0)
        .map(|at| at.format("%b %-d, %Y").to_string());
    [chat.filter(|c| !c.is_empty()).map(str::to_owned), day]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" \u{00B7} ")
}

/// The heading: of all chats, or of one.
pub fn heading(chat: Option<&str>) -> String {
    match chat.filter(|c| !c.trim().is_empty()) {
        Some(chat) => format!("{TITLE}: {chat}"),
        None => TITLE.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use serde_json::json;

    fn found(value: serde_json::Value) -> Vec<(String, Message)> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|pair| {
                (
                    pair[0].as_str().unwrap().to_owned(),
                    serde_json::from_value(pair[1].clone()).unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn only_pictures_and_videos_of_messages_that_are_there_are_listed() {
        let found = found(json!([
            ["a", {"id": "1", "timestamp": 3000, "senderName": "Sam", "attachments": [
                {"type": "img", "fileName": "cat.jpg"},
                {"type": "file", "fileName": "notes.pdf", "mimeType": "application/pdf"},
                {"type": "video", "fileName": "clip.mp4"}]}],
            ["b", {"id": "2", "timestamp": 2000, "isSender": true,
                   "attachments": [{"mimeType": "image/png", "fileName": "plan.png"}]}],
            ["b", {"id": "3", "timestamp": 1500, "isDeleted": true,
                   "attachments": [{"type": "img", "fileName": "gone.jpg"}]}],
            ["b", {"id": "4", "timestamp": 1000,
                   "attachments": [{"type": "img", "fileName": "here.jpg"}]}],
        ]));
        let list = entries(&found, |id| id == "4");
        let seen: Vec<(&str, &str, &str, &str)> = list
            .iter()
            .map(|e| {
                (
                    e.chat_id.as_str(),
                    e.message_id.as_str(),
                    e.who.as_str(),
                    e.file.name.as_str(),
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                ("a", "1", "Sam", "cat.jpg"),
                ("a", "1", "Sam", "clip.mp4"),
                ("b", "2", "Me", "plan.png"),
            ]
        );
        assert_eq!(list[1].file.kind, MediaKind::Video);
        // The next page starts before the last message read, also when
        // that one carried nothing to list.
        let last = found.last().unwrap();
        assert_eq!(
            next_before(&found),
            Some(FilesBefore {
                ts: 1000,
                id: last.1.id.clone(),
                chat_id: last.0.clone(),
            })
        );
        assert_eq!(next_before(&[]), None);
    }

    #[test]
    fn a_tile_says_its_chat_and_day_and_the_heading_its_chat() {
        let found = found(json!([
            ["a", {"id": "1", "timestamp": 1_796_116_500_000i64,
                   "attachments": [{"type": "img", "fileName": "cat.jpg"}]}],
        ]));
        let entry = &entries(&found, |_| false)[0];
        assert_eq!(
            caption(entry, Some("Family"), &Utc),
            "Family \u{00B7} Dec 1, 2026"
        );
        assert_eq!(caption(entry, None, &Utc), "Dec 1, 2026");
        assert_eq!(heading(Some("Family")), "Pictures and videos: Family");
        assert_eq!(heading(None), "Pictures and videos");
        assert_eq!(heading(Some(" ")), "Pictures and videos");
    }
}
