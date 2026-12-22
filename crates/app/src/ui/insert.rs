//! The dialog that puts something in the message box: a saved reply or
//! one of the texts sent most often, or an emoji found by its name.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_component::input::{Enter, Input, InputEvent, InputState};

use crate::model::{emoji_catalog, replies};
use crate::store::session::{InsertKind, Session};
use crate::ui::button::{Kind, button};
use crate::ui::theme::{color, tokens};

pub const EMOJI_TITLE: &str = "Find an emoji";
pub const EMOJI_PLACEHOLDER: &str = "Type a word: heart, laugh, party";
pub const EMOJI_HINT: &str = "Enter puts the first one in the message box.";
pub const EMOJI_NONE: &str = "No emoji has those words";
pub const CLOSE: &str = "Close";

pub struct InsertDialog {
    session: Entity<Session>,
    kind: InsertKind,
    input: Entity<InputState>,
    /// What was in the message box when the dialog opened, to be saved
    /// as a reply.
    box_text: String,
}

impl InsertDialog {
    pub fn new(
        session: Entity<Session>,
        kind: InsertKind,
        box_text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = match kind {
            InsertKind::Replies => replies::PLACEHOLDER,
            InsertKind::Emoji => EMOJI_PLACEHOLDER,
        };
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        // The lists follow what is saved and what the history gives.
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        input.update(cx, |input, cx| input.focus(window, cx));
        Self {
            session,
            kind,
            input,
            box_text,
        }
    }

    /// Puts text in the search box, as typing does.
    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
        cx.notify();
    }

    fn typed(&self, cx: &gpui::App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// What is listed for what was typed: the saved replies and the
    /// often-sent ones, or the emoji.
    pub fn replies(&self, cx: &gpui::App) -> (Vec<String>, Vec<(String, u64)>) {
        let session = self.session.read(cx);
        replies::listed(
            &session.saved_replies(),
            &session.frequent_replies(),
            &self.typed(cx),
        )
    }

    pub fn emoji(&self, cx: &gpui::App) -> Vec<&'static str> {
        emoji_catalog::search(&self.typed(cx))
    }

    /// The first thing listed, which Enter takes.
    pub fn first(&self, cx: &gpui::App) -> Option<String> {
        match self.kind {
            InsertKind::Emoji => self.emoji(cx).first().map(|emoji| (*emoji).to_owned()),
            InsertKind::Replies => {
                let (saved, often) = self.replies(cx);
                saved
                    .into_iter()
                    .next()
                    .or_else(|| often.into_iter().next().map(|(text, _)| text))
            }
        }
    }

    /// Puts something in the message box and closes.
    pub fn choose(&mut self, text: &str, cx: &mut Context<Self>) {
        self.session
            .update(cx, |session, cx| session.insert_text(text, cx));
    }

    /// Enter: the first thing listed.
    pub fn go(&mut self, cx: &mut Context<Self>) {
        if let Some(first) = self.first(cx) {
            self.choose(&first, cx);
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.session
            .update(cx, |session, cx| session.close_insert(cx));
    }
}

impl Render for InsertDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let heading = |text: &'static str| {
            div()
                .pt(px(6.))
                .text_size(px(t.scaled(11.5)))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(t.text_dim))
                .child(text)
        };
        let note = |text: &'static str| {
            div()
                .py(px(4.))
                .text_size(px(t.scaled(12.5)))
                .text_color(color(t.text_dim))
                .child(text)
        };
        let small = |id: (&'static str, usize), label: &'static str| {
            div()
                .id(id)
                .flex_none()
                .px(px(8.))
                .py(px(2.))
                .rounded(px(6.))
                .text_size(px(t.scaled(11.5)))
                .text_color(color(t.text_dim))
                .cursor_pointer()
                .hover(|style| style.bg(color(t.bg_hover)))
                .child(label)
        };
        let body = match self.kind {
            InsertKind::Emoji => {
                let found = self.emoji(cx);
                div()
                    .flex()
                    .flex_wrap()
                    .when(found.is_empty(), |list| list.child(note(EMOJI_NONE)))
                    .children(found.into_iter().enumerate().map(|(n, emoji)| {
                        div()
                            .id(("insert-emoji", n))
                            .debug_selector(move || format!("insert-emoji-{n}"))
                            .size(px(t.scaled(40.)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(px(t.scaled(20.)))
                            .hover(|style| style.bg(color(t.bg_hover)))
                            .child(emoji)
                            .on_click(cx.listener(move |this, _, _, cx| this.choose(emoji, cx)))
                    }))
            }
            InsertKind::Replies => {
                let (saved, often) = self.replies(cx);
                let nothing_saved = self.session.read(cx).saved_replies().is_empty();
                let nothing = saved.is_empty() && often.is_empty();
                let line = |n: usize, text: &str| {
                    div()
                        .id(("insert-reply", n))
                        .debug_selector(move || format!("insert-reply-{n}"))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(8.))
                        .py(px(5.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|style| style.bg(color(t.bg_hover)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(replies::one_line(text)),
                        )
                };
                div()
                    .flex()
                    .flex_col()
                    .child(heading(replies::SAVED_HEADING))
                    .when(nothing_saved, |list| list.child(note(replies::NONE_SAVED)))
                    .children(saved.iter().enumerate().map(|(n, text)| {
                        let (chosen, gone) = (text.clone(), text.clone());
                        line(n, text)
                            .child(small(("insert-remove", n), "Remove").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.session
                                        .update(cx, |session, cx| session.remove_reply(&gone, cx));
                                },
                            )))
                            .on_click(cx.listener(move |this, _, _, cx| this.choose(&chosen, cx)))
                    }))
                    .when(!often.is_empty(), |list| {
                        list.child(heading(replies::FREQUENT_HEADING))
                    })
                    .children(often.iter().enumerate().map(|(n, (text, count))| {
                        let (chosen, kept) = (text.clone(), text.clone());
                        line(1000 + n, text)
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(t.scaled(11.5)))
                                    .text_color(color(t.text_dim))
                                    .child(replies::times(*count)),
                            )
                            .child(small(("insert-save", n), "Save").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.session
                                        .update(cx, |session, cx| session.save_reply(&kept, cx));
                                },
                            )))
                            .on_click(cx.listener(move |this, _, _, cx| this.choose(&chosen, cx)))
                    }))
                    .when(nothing && !nothing_saved, |list| {
                        list.child(note(replies::NONE_FOUND))
                    })
            }
        };
        let (title, hint) = match self.kind {
            InsertKind::Replies => (replies::TITLE, replies::HINT),
            InsertKind::Emoji => (EMOJI_TITLE, EMOJI_HINT),
        };
        let save_box = (self.kind == InsertKind::Replies).then(|| {
            button(
                "insert-save-box",
                replies::SAVE_BOX,
                Kind::Ghost,
                self.box_text.trim().is_empty(),
                &t,
            )
            .when(!self.box_text.trim().is_empty(), |save| {
                save.on_click(cx.listener(|this, _, _, cx| {
                    let text = this.box_text.clone();
                    this.session
                        .update(cx, |session, cx| session.save_reply(&text, cx));
                }))
            })
        });
        div()
            .debug_selector(|| "insert-dialog".to_owned())
            .w(px(t.scaled(440.)))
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
            // Enter takes the first, once for each press.
            .capture_action(cx.listener(|this, _: &Enter, _, cx| {
                this.go(cx);
                cx.stop_propagation();
            }))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(t.scaled(15.)))
                    .child(title),
            )
            .child(Input::new(&self.input))
            .child(
                div()
                    .id("insert-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body),
            )
            .child(
                div()
                    .text_size(px(t.scaled(12.)))
                    .text_color(color(t.text_dim))
                    .child(hint),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .children(save_box)
                    .child(
                        button("insert-close", CLOSE, Kind::Ghost, false, &t)
                            .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                    ),
            )
    }
}
