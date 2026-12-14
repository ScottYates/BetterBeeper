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

/// The picture in `bytes` as a PNG for the clipboard, or nothing when the
/// bytes are not a picture that can be read. The kind is taken from the
/// bytes: a file's ending is what its sender called it. An animation gives
/// its first frame.
pub fn clipboard_png(bytes: &[u8]) -> Option<Vec<u8>> {
    let picture = image::load_from_memory(bytes).ok()?;
    let mut png = Vec::new();
    picture
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(png)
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

    fn encoded(format: image::ImageFormat) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbImage::from_pixel(3, 2, image::Rgb([10, 200, 30]))
            .write_to(&mut std::io::Cursor::new(&mut bytes), format)
            .unwrap();
        bytes
    }

    #[test]
    fn the_clipboard_gets_a_png_whatever_kind_the_bytes_are() {
        for format in [
            image::ImageFormat::Png,
            image::ImageFormat::Jpeg,
            image::ImageFormat::Gif,
            image::ImageFormat::Bmp,
            image::ImageFormat::WebP,
        ] {
            let png = clipboard_png(&encoded(format)).unwrap_or_else(|| panic!("{format:?}"));
            assert_eq!(image::guess_format(&png).unwrap(), image::ImageFormat::Png);
            let back = image::load_from_memory(&png).unwrap();
            assert_eq!((back.width(), back.height()), (3, 2), "{format:?}");
        }
    }

    #[test]
    fn bytes_that_are_not_a_picture_give_nothing() {
        assert_eq!(clipboard_png(b""), None);
        assert_eq!(clipboard_png(b"not a picture at all"), None);
        // A PNG cut short: the kind is known but it cannot be read.
        let png = encoded(image::ImageFormat::Png);
        assert_eq!(clipboard_png(&png[..png.len() / 2]), None);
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
