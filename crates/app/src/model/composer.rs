//! The message box: when a key sends, what is sent, and what is said
//! when a send goes wrong. It follows `sendCurrent` in the Electron app's
//! `thread.js`.

use bb_core::model::Chat;
use serde_json::{Value, json};

pub const PLACEHOLDER: &str = "Write a message\u{2026}";
pub const SEND_LABEL: &str = "Send";
pub const READ_ONLY_TEXT: &str = "This chat is read-only on Beeper";
/// The confirmation landed before the error did: the message went out.
pub const ARRIVED_TEXT: &str = "Beeper did not confirm the send, but the message arrived.";
/// No answer is not a failure: the message may be on its way.
pub const NO_ANSWER_TEXT: &str =
    "Beeper did not answer, so this may not have sent. The text is still in the message.";

/// The text that would be sent: trimmed, and nothing when it is empty.
pub fn sendable(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Whether Enter sends. Ctrl+Enter (Cmd on a Mac) always does. Plain
/// Enter does when the setting says so. With Shift it is a new line.
pub fn enter_sends(send_on_enter: bool, shift: bool, secondary: bool) -> bool {
    !shift && (send_on_enter || secondary)
}

/// Whether a failed send hands its text back to the box. After a
/// timeout or an unreachable Beeper the message may still go out, and
/// sending the same text again would double it.
pub fn should_restore(code: &str) -> bool {
    !matches!(code, "timeout" | "unreachable")
}

/// What is said about a failed send.
pub fn failure_text(code: &str, message: &str) -> String {
    if should_restore(code) {
        format!("Could not send: {message}")
    } else {
        NO_ANSWER_TEXT.to_owned()
    }
}

/// The id of a bubble shown before Beeper has answered.
pub fn txn_id(now_ms: i64, seq: u64) -> String {
    format!("~txn:local:{now_ms}:{seq}")
}

/// The bubble shown at once, before the round trip. Beeper can deliver
/// the real message while the answer is still on its way; a bubble added
/// afterwards would sit beside it on "sending" for good.
pub fn pending_message(
    chat: &Chat,
    self_user_id: Option<&str>,
    text: &str,
    reply_to: Option<&str>,
    id: &str,
    now_ms: i64,
) -> Value {
    let timestamp = chrono::DateTime::from_timestamp_millis(now_ms)
        .map(|at| at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .unwrap_or_default();
    let mut message = json!({
        "id": id,
        "chatID": chat.id,
        "accountID": chat.account_id,
        "senderID": self_user_id.unwrap_or("me"),
        "senderName": "You",
        "timestamp": timestamp,
        "sortKey": now_ms.to_string(),
        "type": "TEXT",
        "text": text,
        "isSender": true,
        "sendStatus": "pending",
        "attachments": [],
    });
    if let Some(reply_to) = reply_to {
        message["linkedMessageID"] = Value::from(reply_to);
    }
    message
}

/// The most a pasted file may weigh, and a dropped one.
pub const PASTE_LIMIT: u64 = 25 * 1024 * 1024;
pub const DROP_LIMIT: u64 = 100 * 1024 * 1024;
pub const ATTACH_TIP: &str = "Attach a file";
pub const ATTACH_IMAGE_TIP: &str = "Attach an image";
pub const EMOJI_TIP: &str = "Insert emoji";
pub const SEND_TIP: &str = "Send (Enter)";
pub const SAVE_TIP: &str = "Save edit (Enter)";
/// The file dialog's own button.
pub const ATTACH_PROMPT: &str = "Attach files";
pub const REMOVE_TIP: &str = "Remove";
pub const DROP_HINT: &str = "Drop files to attach them";

/// Whether a waiting file is a picture that can be shown small: by what
/// Beeper called it, or by its name when Beeper did not say.
pub fn is_picture(mime_type: &str, file_name: &str) -> bool {
    let mime = mime_type.to_ascii_lowercase();
    if !mime.is_empty() && mime != "application/octet-stream" {
        return [
            "image/png",
            "image/jpeg",
            "image/gif",
            "image/webp",
            "image/bmp",
        ]
        .contains(&mime.as_str());
    }
    let name = file_name.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"]
        .iter()
        .any(|ending| name.ends_with(ending))
}

/// A file that is uploaded and waits in the message box to be sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingAttachment {
    pub upload_id: String,
    pub mime_type: String,
    pub file_name: String,
}

impl PendingAttachment {
    /// What Beeper answered to an upload, or nothing when it gave no id.
    /// `name` and `mime` are what is known here, used where the answer
    /// says nothing.
    pub fn from_upload(answer: &Value, name: &str, mime: &str) -> Option<Self> {
        let text = |key: &str| {
            answer
                .get(key)
                .and_then(Value::as_str)
                .filter(|v| !v.is_empty())
        };
        Some(PendingAttachment {
            upload_id: text("uploadID")?.to_owned(),
            mime_type: text("mimeType").unwrap_or(mime).to_owned(),
            file_name: text("fileName").unwrap_or(name).to_owned(),
        })
    }

    /// The attachment as a send carries it.
    pub fn payload(&self) -> Value {
        json!({"uploadID": self.upload_id, "mimeType": self.mime_type, "fileName": self.file_name})
    }

    /// The chip in the message box: an icon for the kind, and the name.
    pub fn chip(&self) -> String {
        let mime = self.mime_type.to_ascii_lowercase();
        let icon = if mime.starts_with("image/") {
            "\u{1F5BC}"
        } else if mime.starts_with("video/") {
            "\u{1F3AC}"
        } else {
            "\u{1F4CE}"
        };
        format!("{icon} {}", self.file_name)
    }
}

/// One message of a send: text, an attachment, or both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    pub text: Option<String>,
    pub attachment: Option<PendingAttachment>,
}

/// What a send goes out as. Beeper takes one attachment per message: the
/// text goes with the first, and each further attachment is a message of
/// its own. Nothing when there is neither text nor a file.
pub fn send_queue(text: &str, attachments: &[PendingAttachment]) -> Vec<Outgoing> {
    let text = sendable(text);
    match attachments.split_first() {
        None => text
            .map(|text| Outgoing {
                text: Some(text),
                attachment: None,
            })
            .into_iter()
            .collect(),
        Some((first, rest)) => std::iter::once(Outgoing {
            text,
            attachment: Some(first.clone()),
        })
        .chain(rest.iter().map(|attachment| Outgoing {
            text: None,
            attachment: Some(attachment.clone()),
        }))
        .collect(),
    }
}

pub fn too_big_text(file_name: &str, bytes: u64, limit: u64) -> String {
    format!(
        "{file_name} is {:.1} MB, over the {:.0} MB limit",
        bytes as f64 / 1_048_576.0,
        limit as f64 / 1_048_576.0
    )
}

pub fn attached_text(count: usize) -> String {
    format!("Attached {count} file{}", if count > 1 { "s" } else { "" })
}

pub fn upload_failed_text(message: &str) -> String {
    format!("Upload failed: {message}")
}

/// The name a pasted picture is uploaded under.
pub fn pasted_name(extension: &str) -> String {
    format!("pasted-image.{extension}")
}

pub const UPLOADING_TEXT: &str = "A file is still uploading. Send when it has finished.";
pub const UPLOADING_CHIP: &str = "Uploading\u{2026}";

pub fn folder_text(name: &str) -> String {
    format!("{name} is a folder. Only files can be attached.")
}

/// A pasted picture as it is uploaded. Windows can hand over a
/// screenshot as an uncompressed bitmap of many megabytes; that is turned
/// into a PNG. Gives the bytes, the file ending and the type.
pub fn web_picture(bytes: Vec<u8>, extension: &str, mime: &str) -> (Vec<u8>, String, String) {
    let as_it_is = |bytes| (bytes, extension.to_owned(), mime.to_owned());
    if mime != "image/bmp" {
        return as_it_is(bytes);
    }
    let Ok(picture) = image::load_from_memory_with_format(&bytes, image::ImageFormat::Bmp) else {
        return as_it_is(bytes);
    };
    let mut png = Vec::new();
    match picture.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png) {
        Ok(()) => (png, "png".to_owned(), "image/png".to_owned()),
        Err(_) => as_it_is(bytes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_text_with_something_in_it_is_sent() {
        assert_eq!(sendable("  hello \n"), Some("hello".into()));
        assert_eq!(sendable("two\nlines"), Some("two\nlines".into()));
        // Blank lines inside the text go out as typed.
        assert_eq!(sendable("\none\n\n\ntwo\n\n"), Some("one\n\n\ntwo".into()));
        assert_eq!(sendable(""), None);
        assert_eq!(sendable(" \n\t "), None);
    }

    #[test]
    fn enter_sends_by_the_setting_and_ctrl_enter_always() {
        assert!(enter_sends(true, false, false));
        assert!(!enter_sends(true, true, false));
        assert!(!enter_sends(false, false, false));
        assert!(!enter_sends(false, true, false));
        assert!(enter_sends(false, false, true));
        // Shift makes a line, whatever else is held.
        assert!(!enter_sends(true, true, true));
        assert!(!enter_sends(false, true, true));
    }

    #[test]
    fn the_text_comes_back_only_when_the_send_surely_failed() {
        assert!(should_restore("http_500"));
        assert!(should_restore("http_403"));
        assert!(should_restore(""));
        assert!(!should_restore("timeout"));
        assert!(!should_restore("unreachable"));
        assert_eq!(
            failure_text("http_500", "Server said no"),
            "Could not send: Server said no"
        );
        assert_eq!(
            failure_text("timeout", "Beeper did not respond in time."),
            NO_ANSWER_TEXT
        );
    }

    #[test]
    fn the_bubble_shown_at_once_is_ours_and_pending() {
        let chat: Chat =
            serde_json::from_value(json!({"id": "c1", "accountID": "whatsapp"})).unwrap();
        let id = txn_id(1_800_000_000_123, 4);
        assert_eq!(id, "~txn:local:1800000000123:4");
        let message = pending_message(
            &chat,
            Some("@me:beeper"),
            "hi",
            None,
            &id,
            1_800_000_000_123,
        );
        assert_eq!(message["id"], id);
        assert_eq!(message["chatID"], "c1");
        assert_eq!(message["accountID"], "whatsapp");
        assert_eq!(message["senderID"], "@me:beeper");
        assert_eq!(message["text"], "hi");
        assert_eq!(message["isSender"], true);
        assert_eq!(message["sendStatus"], "pending");
        assert_eq!(message["timestamp"], "2027-01-15T08:00:00.123Z");
        assert_eq!(message["sortKey"], "1800000000123");
        assert!(message.get("linkedMessageID").is_none());
        let reply = pending_message(&chat, None, "hi", Some("m9"), &id, 0);
        assert_eq!(reply["senderID"], "me");
        assert_eq!(reply["linkedMessageID"], "m9");
        // The core reads it as a pending message of ours.
        let read: bb_core::model::Message = serde_json::from_value(message).unwrap();
        assert_eq!(
            bb_core::send_status::send_state(&read),
            bb_core::send_status::SendState::Pending
        );
    }

    fn pending(id: &str, mime: &str, name: &str) -> PendingAttachment {
        PendingAttachment {
            upload_id: id.into(),
            mime_type: mime.into(),
            file_name: name.into(),
        }
    }

    #[test]
    fn an_upload_answer_becomes_a_waiting_attachment() {
        let full = json!({"uploadID": "u1", "mimeType": "image/png", "fileName": "cat.png"});
        assert_eq!(
            PendingAttachment::from_upload(&full, "local.bin", ""),
            Some(pending("u1", "image/png", "cat.png"))
        );
        // The answer names only the id: what is known here fills in.
        let bare = json!({"uploadID": "u2", "fileName": ""});
        assert_eq!(
            PendingAttachment::from_upload(&bare, "notes.txt", "text/plain"),
            Some(pending("u2", "text/plain", "notes.txt"))
        );
        assert_eq!(PendingAttachment::from_upload(&json!({}), "a", "b"), None);
        assert_eq!(
            PendingAttachment::from_upload(&json!({"uploadID": ""}), "a", "b"),
            None
        );
        assert_eq!(
            pending("u1", "image/png", "cat.png").payload(),
            json!({"uploadID": "u1", "mimeType": "image/png", "fileName": "cat.png"})
        );
    }

    #[test]
    fn the_chip_shows_the_kind_and_the_name() {
        assert_eq!(
            pending("u", "image/PNG", "cat.png").chip(),
            "\u{1F5BC} cat.png"
        );
        assert_eq!(
            pending("u", "video/mp4", "clip.mp4").chip(),
            "\u{1F3AC} clip.mp4"
        );
        assert_eq!(
            pending("u", "application/pdf", "a.pdf").chip(),
            "\u{1F4CE} a.pdf"
        );
        assert_eq!(pending("u", "", "thing").chip(), "\u{1F4CE} thing");
    }

    #[test]
    fn text_goes_with_the_first_attachment_and_the_rest_go_alone() {
        let (a, b) = (pending("a", "", "a"), pending("b", "", "b"));
        assert_eq!(send_queue("  ", &[]), []);
        assert_eq!(
            send_queue(" hi ", &[]),
            [Outgoing {
                text: Some("hi".into()),
                attachment: None
            }]
        );
        assert_eq!(
            send_queue(" hi ", &[a.clone(), b.clone()]),
            [
                Outgoing {
                    text: Some("hi".into()),
                    attachment: Some(a.clone())
                },
                Outgoing {
                    text: None,
                    attachment: Some(b.clone())
                },
            ]
        );
        // A file with no text is a send too.
        assert_eq!(
            send_queue("", std::slice::from_ref(&a)),
            [Outgoing {
                text: None,
                attachment: Some(a)
            }]
        );
    }

    #[test]
    fn the_wording_for_uploads() {
        assert_eq!(
            too_big_text("film.mkv", 131_072_000, DROP_LIMIT),
            "film.mkv is 125.0 MB, over the 100 MB limit"
        );
        assert_eq!(
            too_big_text("shot.png", 27_262_976, PASTE_LIMIT),
            "shot.png is 26.0 MB, over the 25 MB limit"
        );
        assert_eq!(attached_text(1), "Attached 1 file");
        assert_eq!(attached_text(3), "Attached 3 files");
        assert_eq!(upload_failed_text("no room"), "Upload failed: no room");
        assert_eq!(pasted_name("png"), "pasted-image.png");
    }

    #[test]
    fn a_pasted_bitmap_is_uploaded_as_a_png() {
        let mut bmp = Vec::new();
        image::RgbImage::from_pixel(40, 30, image::Rgb([9, 99, 199]))
            .write_to(&mut std::io::Cursor::new(&mut bmp), image::ImageFormat::Bmp)
            .unwrap();
        let (bytes, extension, mime) = web_picture(bmp.clone(), "bmp", "image/bmp");
        assert_eq!((extension.as_str(), mime.as_str()), ("png", "image/png"));
        assert!(bytes.len() < bmp.len());
        let back = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).unwrap();
        assert_eq!((back.width(), back.height()), (40, 30));
        assert_eq!(back.to_rgb8().get_pixel(3, 3), &image::Rgb([9, 99, 199]));
        // What the web already shows is left alone.
        let png = bytes.clone();
        assert_eq!(
            web_picture(png.clone(), "png", "image/png"),
            (png, "png".to_owned(), "image/png".to_owned())
        );
        // Bytes that are not the picture they claim to be are left alone too.
        assert_eq!(
            web_picture(vec![1, 2, 3], "bmp", "image/bmp"),
            (vec![1, 2, 3], "bmp".to_owned(), "image/bmp".to_owned())
        );
        assert_eq!(
            folder_text("Photos"),
            "Photos is a folder. Only files can be attached."
        );
    }
}
