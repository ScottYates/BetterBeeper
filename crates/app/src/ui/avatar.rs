//! A round avatar: the picture when there is one, initials on a colour
//! taken from the id until then.

use std::path::PathBuf;

use gpui::{
    Div, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, Styled,
    StyledImage, div, hsla, img, px,
};

/// Draws an avatar `size` pixels across.
pub fn avatar(initials: &str, hue: u16, picture: Option<PathBuf>, size: f32) -> Div {
    let circle = div()
        .size(px(size))
        .flex_none()
        .rounded(px(size / 2.0))
        .overflow_hidden()
        .bg(hsla(f32::from(hue) / 360.0, 0.45, 0.32, 1.0))
        .text_color(gpui::white())
        .text_size(px((size * 0.37).max(10.0)))
        .font_weight(FontWeight::SEMIBOLD)
        .flex()
        .items_center()
        .justify_center();
    match picture {
        Some(path) => {
            // A file that cannot be read as a picture gives way to the
            // initials.
            let initials = initials.to_owned();
            circle.child(
                img(path)
                    .size(px(size))
                    .object_fit(ObjectFit::Cover)
                    .with_fallback(move || {
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .debug_selector(|| "avatar-initials".to_owned())
                            .child(initials.clone())
                            .into_any_element()
                    }),
            )
        }
        None => circle.child(initials.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, Render, TestAppContext, Window};

    use super::*;

    struct One(PathBuf);

    impl Render for One {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            avatar("AB", 10, Some(self.0.clone()), 32.0)
        }
    }

    #[gpui::test]
    fn a_picture_that_cannot_be_read_gives_way_to_the_initials(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let broken = dir.path().join("broken.png");
        std::fs::write(&broken, b"this is not a picture").unwrap();
        let window = cx.add_window(|_, _| One(broken));
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let mut shown = false;
        for _ in 0..200 {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
            if let Some(initials) = vcx.debug_bounds("avatar-initials") {
                // They fill the circle, so the letters sit in its middle.
                assert_eq!(initials.size, gpui::size(px(32.), px(32.)));
                shown = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(shown, "the initials were never drawn");
    }
}
