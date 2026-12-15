//! The badge on a chat's picture that says which network the chat is on:
//! the network's mark on a disc of its brand colour, or its letters when
//! there is no mark for it. It follows `networkBadge` in the Electron
//! app's `sidebar.js`.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    App, FontWeight, Global, IntoElement, ParentElement, StatefulInteractiveElement as _, Styled,
    StyledImage as _, div, px,
};

use crate::model::network_icons;
use crate::ui::theme::{color, tokens};

/// The marks that have been made into pictures, by network mark. They are all white.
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
    let digits = colour.strip_prefix('#')?;
    if digits.len() != 6 {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    Some(gpui::rgb(value).into())
}

/// The disc of a network that has no brand colour: `hsl(220 16% 40%)`, as
/// in the Electron app. It is the same in both themes, so the white mark
/// on it can always be read.
const SLATE: gpui::Hsla = gpui::Hsla {
    h: 220.0 / 360.0,
    s: 0.16,
    l: 0.40,
    a: 1.0,
};

/// The disc's size, whatever the size of the mark on it.
const DISC: f32 = 21.0;

/// The colour of a network's disc: the one its mark needs, or its brand
/// colour, or the slate.
fn disc_colour(network: &str, brand: &str) -> gpui::Hsla {
    network_icons::badge_background(network)
        .and_then(hex)
        .or_else(|| hex(brand))
        .unwrap_or(SLATE)
}

/// What the badge says under the pointer: the network's name, as in the
/// Electron app.
pub fn tip(network: &str) -> Option<gpui::SharedString> {
    let name = network.trim();
    (!name.is_empty()).then(|| name.to_owned().into())
}

/// The badge for a network. `glyph` is the size of the mark. `id` tells
/// this badge from the others, for its tooltip.
pub fn network_badge(
    id: gpui::ElementId,
    network: &str,
    abbr: &str,
    brand: &str,
    glyph: f32,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let t = tokens(cx);
    let disc = DISC;
    let background = disc_colour(network, brand);
    let badge = gpui::InteractiveElement::id(div(), id)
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
    let badge = match tip(network) {
        Some(name) => badge.tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(name.clone()).build(window, cx)
        }),
        None => badge,
    };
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

    #[test]
    fn the_tip_is_the_networks_name_when_it_has_one() {
        assert_eq!(tip("WhatsApp").as_deref(), Some("WhatsApp"));
        assert_eq!(tip("  Signal ").as_deref(), Some("Signal"));
        assert_eq!(tip(""), None);
        assert_eq!(tip("   "), None);
    }

    #[gpui::test]
    fn every_mark_can_be_drawn_and_is_made_once(cx: &mut TestAppContext) {
        cx.update(|cx| {
            for (name, _) in network_icons::ALIASES {
                let image = mark(name, cx).unwrap_or_else(|| panic!("{name} has no mark"));
                let drawn = image
                    .to_image_data(cx.svg_renderer())
                    .unwrap_or_else(|error| panic!("{name}: {error}"));
                assert!(drawn.size(0).width.0 >= 32, "{name}");
                // A mark that parses but draws nothing would pass the line
                // above, so count what was drawn.
                let ink = drawn
                    .as_bytes(0)
                    .unwrap()
                    .chunks(4)
                    .filter(|pixel| pixel[3] > 0)
                    .count();
                assert!(ink > 100, "{name} drew {ink} pixels");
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

    #[test]
    fn a_network_without_a_brand_colour_gets_the_slate_disc() {
        // Core gives an unknown network this colour, which is not a hex one.
        let slate = disc_colour("Slack", "hsl(220 16% 40%)");
        assert_eq!(slate, SLATE);
        assert_eq!(disc_colour("Some bridge", "nonsense"), SLATE);
        // A known brand colour is used as it is.
        assert_eq!(
            disc_colour("Signal", "#3a76f0"),
            gpui::Hsla::from(gpui::rgb(0x3a76f0))
        );
        // Only six digits are a colour here.
        assert!(hex("#fff").is_none());
        assert!(hex("#3a76f0").is_some());
    }
}
