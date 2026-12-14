//! The badge on a chat's picture that says which network the chat is on:
//! the network's mark on a disc of its brand colour, or its letters when
//! there is no mark for it. It follows `networkBadge` in the Electron
//! app's `sidebar.js`.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    App, FontWeight, Global, IntoElement, ParentElement, Styled, StyledImage as _, div, px,
};

use crate::model::network_icons;
use crate::ui::theme::{color, tokens};

/// The marks that have been made into pictures, by network mark and colour.
#[derive(Default)]
struct Marks(HashMap<String, Arc<gpui::Image>>);

impl Global for Marks {}

/// The picture of a network's mark, in white. Made once for each mark.
fn mark(network: &str, cx: &mut App) -> Option<Arc<gpui::Image>> {
    let glyph = network_icons::glyph_for(network)?;
    if let Some(known) = cx
        .try_global::<Marks>()
        .and_then(|marks| marks.0.get(glyph))
    {
        return Some(known.clone());
    }
    let document = network_icons::svg(network, "#ffffff")?;
    let image = Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Svg,
        document.into_bytes(),
    ));
    cx.default_global::<Marks>()
        .0
        .insert(glyph.to_owned(), image.clone());
    Some(image)
}

fn hex(colour: &str) -> Option<gpui::Hsla> {
    let value = u32::from_str_radix(colour.strip_prefix('#')?, 16).ok()?;
    Some(gpui::rgb(value).into())
}

/// The badge for a network. `glyph` is the size of the mark; the disc is
/// ten larger, as in the Electron app.
pub fn network_badge(
    network: &str,
    abbr: &str,
    brand: &str,
    glyph: f32,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let t = tokens(cx);
    let disc = glyph + 10.0;
    let background = network_icons::badge_background(network)
        .and_then(hex)
        .or_else(|| hex(brand))
        .unwrap_or_else(|| color(t.bg_elev_2));
    let badge = div()
        .flex_none()
        .h(px(disc))
        .min_w(px(disc))
        .rounded(px(disc / 2.0))
        .bg(background)
        .border_2()
        .border_color(color(t.bg_elev))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden();
    match mark(network, cx) {
        Some(image) => badge.w(px(disc)).child(
            gpui::img(image)
                .w(px(glyph))
                .h(px(glyph))
                .object_fit(gpui::ObjectFit::Contain),
        ),
        // Letters: the disc widens into a pill for two of them.
        None => badge
            .px(px(if abbr.chars().count() > 1 { 5.0 } else { 0.0 }))
            .text_size(px(9.5))
            .font_weight(FontWeight::EXTRA_BOLD)
            .text_color(gpui::white())
            .child(abbr.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn every_mark_can_be_drawn_and_is_made_once(cx: &mut TestAppContext) {
        cx.update(|cx| {
            for (name, _) in network_icons::ALIASES {
                let image = mark(name, cx).unwrap_or_else(|| panic!("{name} has no mark"));
                let drawn = image
                    .to_image_data(cx.svg_renderer())
                    .unwrap_or_else(|error| panic!("{name}: {error}"));
                assert!(drawn.size(0).width.0 >= 48, "{name}");
                // Asked for again: the same picture, not a new one.
                assert!(Arc::ptr_eq(&image, &mark(name, cx).unwrap()));
            }
            assert!(mark("Unknown Net", cx).is_none());
            // Two names of one network share a picture.
            assert!(Arc::ptr_eq(
                &mark("Twitter", cx).unwrap(),
                &mark("X", cx).unwrap()
            ));
        });
    }
}
