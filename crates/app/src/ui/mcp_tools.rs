//! The list of what Beeper's MCP server offers. It follows
//! `showToolsCatalog` in the Electron app's `modals.js`.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};

use crate::model::mcp_tools::{self, CLOSE, LOADING, NONE, TITLE};
use crate::store::session::Session;
use crate::ui::button::{Kind, button};
use crate::ui::theme::{color, tokens};

/// The dialog, when the session says the list is open.
pub fn panel(
    session: &Entity<Session>,
    scroll: &crate::ui::scroll::Scrolled,
    cx: &mut App,
) -> Option<AnyElement> {
    let t = tokens(cx);
    let list = session.read(cx).tools()?.clone();
    let note = |text: String| {
        div()
            .px(px(8.))
            .py(px(6.))
            .text_size(px(t.scaled(12.5)))
            .text_color(color(t.text_dim))
            .child(text)
    };
    let close = {
        let session = session.clone();
        button("tools-close", CLOSE, Kind::Ghost, false, &t)
            .debug_selector(|| "tools-close".to_owned())
            .on_click(move |_, _, cx| session.update(cx, |session, cx| session.close_tools(cx)))
    };
    let count = list.rows.len();
    Some(
        div()
            .w(px(t.scaled(520.)))
            .max_w(gpui::relative(0.92))
            .max_h(gpui::relative(0.86))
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
                    .child(TITLE),
            )
            .child(
                scroll.frame(
                    "tools-frame",
                    div()
                        .id("tools-list")
                        .track_scroll(&scroll.handle)
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px(px(10.))
                        .when(list.loading, |body| body.child(note(LOADING.to_owned())))
                        .when(!list.loading && count == 0, |body| {
                            body.child(note(NONE.to_owned()))
                        })
                        .when(count > 0, |body| {
                            body.child(note(mcp_tools::heading(count)))
                        })
                        .children(list.rows.into_iter().map(|row| {
                            let selector = row.name.clone();
                            div()
                                .px(px(8.))
                                .py(px(6.))
                                .debug_selector(move || format!("tool-{selector}"))
                                .child(div().font_weight(FontWeight::MEDIUM).child(row.name))
                                .when(!row.description.is_empty(), |item| {
                                    item.child(
                                        div()
                                            .text_size(px(t.scaled(12.)))
                                            .text_color(color(t.text_dim))
                                            .child(row.description),
                                    )
                                })
                        })),
                    cx,
                ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .px(px(18.))
                    .py(px(12.))
                    .child(close),
            )
            .into_any_element(),
    )
}
