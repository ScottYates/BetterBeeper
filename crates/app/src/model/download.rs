//! Saving attachments to a place the user chooses: what the menu offers
//! and the wording. It follows `download.js` and `saveAttachment` in the
//! Electron app.

use std::path::PathBuf;

use bb_core::media::path::safe_file_name;
use bb_core::model::{Attachment, Message};

/// The title of the dialog that asks where to save.
pub const DIALOG_TITLE: &str = "Save attachment";
pub const FAILED: &str = "Could not save this file.";
/// The glyph on a row's save button.
pub const SAVE_GLYPH: &str = "\u{2B07}";

/// The folder the dialog starts in: the user's Downloads folder, or the
/// home folder, or the folder the app runs in.
pub fn downloads_folder() -> PathBuf {
    // The system knows where Downloads is, also when it was moved.
    dirs::download_dir()
        .filter(|folder| folder.is_dir())
        .unwrap_or_else(|| downloads_under(dirs::home_dir()))
}

/// The Downloads folder under `home` when there is one.
pub fn downloads_under(home: Option<PathBuf>) -> PathBuf {
    match home {
        Some(home) => {
            let downloads = home.join("Downloads");
            if downloads.is_dir() { downloads } else { home }
        }
        None => PathBuf::from("."),
    }
}

/// The menu entry that saves a message's attachments. Nothing when it has
/// none.
pub fn menu_label(message: &Message) -> Option<String> {
    match message.attachments.len() {
        0 => None,
        1 => Some("Download attachment".to_owned()),
        count => Some(format!("Download all ({count})")),
    }
}

/// The tip on the save button of one attachment.
pub fn save_tip(name: &str) -> String {
    format!("Save {name}")
}

/// The file name the dialog starts with.
pub fn suggested_name(attachment: &Attachment) -> String {
    safe_file_name(attachment.file_name.as_deref().unwrap_or(""), "attachment")
}

/// Said when a file was saved as `saved`, the name the user gave it.
pub fn saved_text(saved: Option<&str>, attachment: &Attachment) -> String {
    let name = saved
        .or(attachment.file_name.as_deref())
        .filter(|name| !name.is_empty())
        .unwrap_or("the file");
    format!("Saved {name}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn message(attachments: serde_json::Value) -> Message {
        serde_json::from_value(json!({"id": "m", "attachments": attachments})).unwrap()
    }

    fn attachment(value: serde_json::Value) -> Attachment {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn the_menu_offers_one_download_or_all_of_them() {
        assert_eq!(menu_label(&message(json!([]))), None);
        assert_eq!(
            menu_label(&message(json!([{"id": "a"}]))).as_deref(),
            Some("Download attachment")
        );
        assert_eq!(
            menu_label(&message(json!([{"id": "a"}, {"id": "b"}, {"id": "c"}]))).as_deref(),
            Some("Download all (3)")
        );
    }

    #[test]
    fn the_wording_of_a_save() {
        assert_eq!(save_tip("clip.mp4"), "Save clip.mp4");
        let named = attachment(json!({"id": "a", "fileName": "notes: draft?.pdf"}));
        // The name is made safe for a file system.
        let safe = suggested_name(&named);
        assert!(
            safe.ends_with(".pdf") && !safe.contains(':') && !safe.contains('?'),
            "{safe}"
        );
        assert_eq!(
            suggested_name(&attachment(json!({"id": "a"}))),
            "attachment"
        );
        assert_eq!(saved_text(Some("mine.pdf"), &named), "Saved mine.pdf");
        assert_eq!(saved_text(None, &named), "Saved notes: draft?.pdf");
        assert_eq!(
            saved_text(None, &attachment(json!({"id": "a"}))),
            "Saved the file"
        );
    }

    #[test]
    fn the_dialog_starts_in_downloads_when_there_is_one() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(
            downloads_under(Some(home.path().to_path_buf())),
            home.path()
        );
        std::fs::create_dir(home.path().join("Downloads")).unwrap();
        assert_eq!(
            downloads_under(Some(home.path().to_path_buf())),
            home.path().join("Downloads")
        );
        assert_eq!(downloads_under(None), PathBuf::from("."));
    }
}
