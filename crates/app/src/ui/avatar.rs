//! A round avatar: the picture when there is one, initials on a colour
//! taken from the id until then.

use std::path::PathBuf;

use gpui::{Div, FontWeight, ObjectFit, ParentElement, Styled, StyledImage, div, hsla, img, px};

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
        Some(path) => circle.child(img(path).size(px(size)).object_fit(ObjectFit::Cover)),
        None => circle.child(initials.to_owned()),
    }
}
