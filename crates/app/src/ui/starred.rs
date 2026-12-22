//! The list of starred messages, from every chat. A click goes to the
//! message in its chat.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_component::input::{Enter, Input, InputEvent, InputState};

use crate::model::stars::{self, Star};
use crate::store::session::Session;
use crate::ui::button::{Kind, button};
use crate::ui::theme::{color, tokens};

pub struct StarredDialog {
    session: Entity<Session>,
    input: Entity<InputState>,
}

impl StarredDialog {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(stars::PLACEHOLDER));
        cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        input.update(cx, |input, cx| input.focus(window, cx));
        Self { session, input }
    }

    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
        cx.notify();
    }

    /// The stars listed for what was typed.
    pub fn listed(&self, cx: &gpui::App) -> Vec<Star> {
        stars::listed(
            &self.session.read(cx).stars(),
            self.input.read(cx).value().as_ref(),
        )
    }

    /// Goes to a starred message in its chat, and closes.
    pub fn choose(&mut self, star: &Star, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| {
            session.go_to_message(&star.chat_id, &star.message_id, cx)
        });
    }

    /// Enter: the first one listed.
    pub fn go(&mut self, cx: &mut Context<Self>) {
        if let Some(first) = self.listed(cx).into_iter().next() {
            self.choose(&first, cx);
        }
    }
}

impl Render for StarredDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let listed = self.listed(cx);
        let none_at_all = self.session.read(cx).stars().is_empty();
        let note = |text: &'static str| {
            div()
                .py(px(6.))
                .text_size(px(t.scaled(12.5)))
                .text_color(color(t.text_dim))
                .child(text)
        };
        let rows = listed.iter().enumerate().map(|(n, star)| {
            let (chosen, gone) = (star.clone(), star.message_id.clone());
            div()
                .id(("starred", n))
                .debug_selector(move || format!("starred-{n}"))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(8.))
                .py(px(6.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|style| style.bg(color(t.bg_hover)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().child(star.words.clone()))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(t.scaled(11.5)))
                                .text_color(color(t.text_dim))
                                .child(stars::caption(star, &chrono::Local)),
                        ),
                )
                .child(
                    div()
                        .id(("starred-remove", n))
                        .flex_none()
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(6.))
                        .text_size(px(t.scaled(11.5)))
                        .text_color(color(t.text_dim))
                        .hover(|style| style.bg(color(t.bg_elev_2)))
                        .child(stars::REMOVE)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.session
                                .update(cx, |session, cx| session.unstar(&gone, cx));
                        })),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.choose(&chosen, cx)))
        });
        div()
            .debug_selector(|| "starred-dialog".to_owned())
            .w(px(t.scaled(480.)))
            .max_w(gpui::relative(0.92))
            .max_h(gpui::relative(0.86))
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(18.))
            .rounded(px(t.radius_lg))
            .bg(color(t.bg_elev))
            .border_1()
            .border_color(color(t.border))
            .text_color(color(t.text))
            .text_size(px(t.scaled(13.5)))
            .capture_action(cx.listener(|this, _: &Enter, _, cx| {
                this.go(cx);
                cx.stop_propagation();
            }))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(t.scaled(15.)))
                    .child(stars::TITLE),
            )
            .child(Input::new(&self.input))
            .child(
                div()
                    .id("starred-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .when(none_at_all, |list| list.child(note(stars::NONE)))
                    .when(!none_at_all && listed.is_empty(), |list| {
                        list.child(note(stars::NONE_FOUND))
                    })
                    .children(rows),
            )
            .child(div().flex().justify_end().child(
                button("starred-close", "Close", Kind::Ghost, false, &t).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.session
                            .update(cx, |session, cx| session.close_starred(cx));
                    },
                )),
            ))
    }
}
