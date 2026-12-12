//! Whether an attachment is a picture, a video or just a file.
//!
//! Beeper is not consistent about how it says so. The MIME type is trusted
//! first, then Beeper's own `type`, then the file extension, because a bridge
//! that sends `application/octet-stream` for a video still names it `.mp4`.
//! Audio is a file here: the app shows it as a row with a play button.

use crate::model::Attachment;

const IMAGE_EXT: [&str; 15] = [
    "png", "jpg", "jpeg", "jfif", "gif", "webp", "bmp", "avif", "heic", "heif", "svg", "tif",
    "tiff", "ico", "apng",
];

const VIDEO_EXT: [&str; 24] = [
    "mp4", "m4v", "mov", "qt", "webm", "mkv", "avi", "wmv", "asf", "flv", "ogv", "mpg", "mpeg",
    "m2v", "m2ts", "mts", "ts", "3gp", "3g2", "vob", "divx", "rm", "rmvb", "mxf",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MediaKind {
    Image,
    Video,
    File,
}

/// `fileName`, or the `name` some payloads use instead.
fn name_of(attachment: &Attachment) -> &str {
    attachment
        .file_name
        .as_deref()
        .filter(|name| !name.is_empty())
        .or_else(|| attachment.extra.get("name").and_then(|v| v.as_str()))
        .unwrap_or("")
}

/// The MIME type without parameters, lowercased.
fn mime_of(attachment: &Attachment) -> String {
    let raw = attachment
        .mime_type
        .as_deref()
        .filter(|mime| !mime.is_empty())
        .or_else(|| attachment.extra.get("mime").and_then(|v| v.as_str()))
        .unwrap_or("");
    raw.split(';').next().unwrap_or("").trim().to_lowercase()
}

/// The lowercase extension: one to eight letters or digits after the last
/// dot, with a name in front of it. `.mp4` on its own has no extension.
pub fn media_extension(attachment: &Attachment) -> String {
    let name = name_of(attachment).trim();
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return String::new();
    };
    let ok = !stem.is_empty()
        && (1..=8).contains(&ext.len())
        && ext.bytes().all(|b| b.is_ascii_alphanumeric());
    if ok {
        ext.to_ascii_lowercase()
    } else {
        String::new()
    }
}

pub fn media_kind(attachment: &Attachment) -> MediaKind {
    let mime = mime_of(attachment);
    if mime.starts_with("image/") {
        return MediaKind::Image;
    }
    if mime.starts_with("video/") {
        return MediaKind::Video;
    }
    let kind = attachment
        .type_
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    match kind.as_str() {
        "img" | "image" => return MediaKind::Image,
        "video" => return MediaKind::Video,
        _ => {}
    }
    let ext = media_extension(attachment);
    if IMAGE_EXT.contains(&ext.as_str()) {
        MediaKind::Image
    } else if VIDEO_EXT.contains(&ext.as_str()) {
        MediaKind::Video
    } else {
        MediaKind::File
    }
}

/// Whether the app shows it as media.
pub fn is_playable(attachment: &Attachment) -> bool {
    media_kind(attachment) != MediaKind::File
}

/// Whether it is a GIF. A MIME type that names another picture or video
/// format wins over a `.gif` name.
pub fn is_gif_attachment(attachment: &Attachment) -> bool {
    let mime = mime_of(attachment);
    if mime == "image/gif" {
        return true;
    }
    if mime.starts_with("image/") || mime.starts_with("video/") {
        return false;
    }
    media_extension(attachment) == "gif"
}

#[cfg(test)]
#[path = "rules_tests/media_kind.rs"]
mod tests;
