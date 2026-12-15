//! The list of keys, opened from the Help menu or with F1.

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};

use crate::model::menu::{SHORTCUTS, SHORTCUTS_CLOSE, SHORTCUTS_TITLE};
use crate::store::session::Session;
use crate::ui::button::{Kind, button};
use crate::ui::theme::{color, tokens};

pub fn panel(
    session: &Entity<Session>,
    scroll: &crate::ui::scroll::Scrolled,
    max_height: gpui::Pixels,
    cx: &mut App,
) -> AnyElement {
    let t = tokens(cx);
    let groups = SHORTCUTS.iter().map(|(heading, keys)| {
        div()
            .pb(px(10.))
            .child(
                div()
                    .px(px(8.))
                    .pb(px(4.))
                    .text_size(px(t.scaled(11.5)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color(t.text_faint))
                    .child(*heading),
            )
            .children(keys.iter().map(|(key, what)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(8.))
                    .py(px(3.))
                    .child(div().flex_1().min_w_0().child(*what))
                    .child(
                        div()
                            .flex_none()
                            .px(px(7.))
                            .py(px(1.))
                            .rounded(px(5.))
                            .bg(color(t.bg_elev_2))
                            .border_1()
                            .border_color(color(t.border_soft))
                            .text_size(px(t.scaled(12.)))
                            .text_color(color(t.text_dim))
                            .child(*key),
                    )
            }))
    });
    let close = {
        let session = session.clone();
        button("shortcuts-close", SHORTCUTS_CLOSE, Kind::Ghost, false, &t)
            .debug_selector(|| "shortcuts-close".to_owned())
            .on_click(move |_, _, cx| session.update(cx, |session, cx| session.close_shortcuts(cx)))
    };
    div()
        .debug_selector(|| "shortcuts-panel".to_owned())
        .w(px(t.scaled(420.)))
        .max_w(gpui::relative(0.92))
        // In pixels: what is around the panel has no height of its own
        // for a share of it to be taken from.
        .max_h(max_height)
        .flex()
        .flex_col()
        .rounded(px(t.radius_lg))
        .bg(color(t.bg_elev))
        .border_1()
        .border_color(color(t.border))
        .text_color(color(t.text))
        .text_size(px(t.scaled(13.5)))
        .child(
            div()
                .px(px(18.))
                .pt(px(16.))
                .pb(px(10.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(t.scaled(15.)))
                .child(SHORTCUTS_TITLE),
        )
        .child(
            scroll.frame(
                "shortcuts-list",
                div()
                    .id("shortcuts-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&scroll.handle)
                    .px(px(10.))
                    .children(groups),
                cx,
            ),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .px(px(14.))
                .py(px(10.))
                .child(close),
        )
        .into_any_element()
}
