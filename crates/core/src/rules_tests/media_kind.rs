use super::*;
use serde_json::json;

fn att(value: serde_json::Value) -> Attachment {
    serde_json::from_value(value).unwrap()
}

#[test]
fn the_mime_type_decides_first() {
    assert_eq!(
        media_kind(&att(json!({"mimeType": "image/png"}))),
        MediaKind::Image
    );
    assert_eq!(
        media_kind(&att(json!({"mimeType": "video/mp4"}))),
        MediaKind::Video
    );
    assert_eq!(
        media_kind(&att(json!({"mimeType": "VIDEO/MP4; codecs=avc1"}))),
        MediaKind::Video
    );
    assert_eq!(
        media_kind(&att(json!({"mime": "image/webp"}))),
        MediaKind::Image
    );
}

#[test]
fn beepers_own_type_decides_second() {
    assert_eq!(media_kind(&att(json!({"type": "img"}))), MediaKind::Image);
    assert_eq!(
        media_kind(&att(json!({"type": " Video "}))),
        MediaKind::Video
    );
}

#[test]
fn the_extension_decides_last() {
    assert_eq!(
        media_kind(&att(
            json!({"mimeType": "application/octet-stream", "fileName": "clip.mp4"})
        )),
        MediaKind::Video
    );
    assert_eq!(
        media_kind(&att(json!({"fileName": "holiday.JPEG"}))),
        MediaKind::Image
    );
    assert_eq!(
        media_kind(&att(json!({"fileName": "holiday.mov"}))),
        MediaKind::Video
    );
    assert_eq!(
        media_kind(&att(json!({"name": "holiday.mov"}))),
        MediaKind::Video
    );
}

#[test]
fn everything_else_is_a_file() {
    assert_eq!(
        media_kind(&att(
            json!({"mimeType": "application/pdf", "fileName": "a.pdf"})
        )),
        MediaKind::File
    );
    assert_eq!(
        media_kind(&att(json!({"fileName": "backup.zip"}))),
        MediaKind::File
    );
    assert_eq!(
        media_kind(&att(
            json!({"mimeType": "audio/mpeg", "fileName": "song.mp3"})
        )),
        MediaKind::File
    );
    assert_eq!(media_kind(&att(json!({}))), MediaKind::File);
    assert_eq!(
        media_kind(&att(json!({"fileName": ".mp4"}))),
        MediaKind::File
    );
}

#[test]
fn the_extension_is_lowercase_and_needs_a_name_before_it() {
    assert_eq!(
        media_extension(&att(json!({"fileName": " Photo.PNG "}))),
        "png"
    );
    assert_eq!(media_extension(&att(json!({"fileName": ".mp4"}))), "");
    assert_eq!(
        media_extension(&att(json!({"fileName": "archive.tar.gz"}))),
        "gz"
    );
    assert_eq!(
        media_extension(&att(json!({"fileName": "name.toolongext"}))),
        ""
    );
    assert_eq!(media_extension(&att(json!({"fileName": "noext"}))), "");
}

#[test]
fn images_and_videos_are_playable() {
    assert!(is_playable(&att(json!({"mimeType": "image/png"}))));
    assert!(is_playable(&att(json!({"fileName": "a.mkv"}))));
    assert!(!is_playable(&att(json!({"fileName": "a.pdf"}))));
}

#[test]
fn a_gif_is_known_by_mime_then_by_name() {
    assert!(is_gif_attachment(&att(json!({"mimeType": "image/gif"}))));
    assert!(is_gif_attachment(&att(
        json!({"mimeType": "IMAGE/GIF; x=1", "fileName": "a.png"})
    )));
    assert!(!is_gif_attachment(&att(
        json!({"mimeType": "image/png", "fileName": "a.gif"})
    )));
    assert!(!is_gif_attachment(&att(
        json!({"mimeType": "video/mp4", "fileName": "a.gif"})
    )));
    assert!(is_gif_attachment(&att(json!({"fileName": "a.GIF"}))));
    assert!(is_gif_attachment(&att(
        json!({"mimeType": "application/octet-stream", "fileName": "a.gif"})
    )));
    assert!(!is_gif_attachment(&att(json!({}))));
}
