//! The menu on a picture in the thread: open it, save it, copy it, copy
//! its address. It follows `imageMenu` and `copyImage` in the Electron
//! app's `ui.js`.

use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureAction {
    Open,
    Save,
    Copy,
    CopyAddress,
}

pub const COPIED: &str = "Image copied";
pub const COPY_FAILED: &str = "Could not copy the image.";
pub const NOT_AN_IMAGE: &str = "That file is not an image the clipboard can hold.";

/// The entries, in the Electron order.
pub fn items() -> [(&'static str, PictureAction); 4] {
    [
        ("Open image", PictureAction::Open),
        ("Save image...", PictureAction::Save),
        ("Copy image", PictureAction::Copy),
        ("Copy image address", PictureAction::CopyAddress),
    ]
}

/// The kinds of picture the clipboard is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Png,
    Jpeg,
    Webp,
    Gif,
    Bmp,
}

/// The kind of a picture file, by its ending. Nothing for a file the
/// clipboard is not given.
pub fn kind_of(path: &Path) -> Option<Kind> {
    let ending = path.extension()?.to_str()?.to_ascii_lowercase();
    match ending.as_str() {
        "png" => Some(Kind::Png),
        "jpg" | "jpeg" => Some(Kind::Jpeg),
        "webp" => Some(Kind::Webp),
        "gif" => Some(Kind::Gif),
        "bmp" => Some(Kind::Bmp),
        _ => None,
    }
}

/// What "Copy image address" copies: the address Beeper gave for the
/// attachment `source` (its JSON), or the file's path when it gave none.
pub fn address(source: &str, path: &Path) -> String {
    serde_json::from_str::<serde_json::Value>(source)
        .ok()
        .and_then(|attachment| {
            attachment
                .get("srcURL")
                .and_then(|src| src.as_str())
                .filter(|src| !src.is_empty())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entries_of_the_picture_menu() {
        assert_eq!(
            items(),
            [
                ("Open image", PictureAction::Open),
                ("Save image...", PictureAction::Save),
                ("Copy image", PictureAction::Copy),
                ("Copy image address", PictureAction::CopyAddress),
            ]
        );
    }

    #[test]
    fn the_kind_is_read_from_the_ending() {
        assert_eq!(kind_of(Path::new("/m/a.PNG")), Some(Kind::Png));
        assert_eq!(kind_of(Path::new("/m/a.jpg")), Some(Kind::Jpeg));
        assert_eq!(kind_of(Path::new("/m/a.jpeg")), Some(Kind::Jpeg));
        assert_eq!(kind_of(Path::new("/m/a.webp")), Some(Kind::Webp));
        assert_eq!(kind_of(Path::new("/m/a.gif")), Some(Kind::Gif));
        assert_eq!(kind_of(Path::new("/m/a.bmp")), Some(Kind::Bmp));
        assert_eq!(kind_of(Path::new("/m/a.heic")), None);
        assert_eq!(kind_of(Path::new("/m/noending")), None);
    }

    #[test]
    fn the_address_is_the_one_beeper_gave() {
        let path = Path::new("/media/a.png");
        assert_eq!(
            address(r#"{"id":"a","srcURL":"file:///media/a.png"}"#, path),
            "file:///media/a.png"
        );
        assert_eq!(address(r#"{"id":"a","srcURL":""}"#, path), "/media/a.png");
        assert_eq!(address("not json", path), "/media/a.png");
    }
}
