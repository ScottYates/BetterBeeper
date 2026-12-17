//! The dialog that asks for a day and goes to it in the open chat.

use gpui::{
    AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_component::input::{Enter, Input, InputEvent, InputState};

use crate::model::go_to_date::{CANCEL, GO, HINT, NOT_A_DATE, PLACEHOLDER, TITLE, parse, start_ms};
use crate::store::session::Session;
use crate::store::thread::ThreadStore;
use crate::ui::button::{Kind, button};
use crate::ui::theme::{color, tokens};

pub struct GoToDateDialog {
    session: Entity<Session>,
    thread: Entity<ThreadStore>,
    input: Entity<InputState>,
    /// What was typed could not be read as a day.
    refused: bool,
}

impl GoToDateDialog {
    pub fn new(
        session: Entity<Session>,
        thread: Entity<ThreadStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(PLACEHOLDER));
        cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            // The complaint goes when the text is changed.
            if matches!(event, InputEvent::Change) && std::mem::take(&mut this.refused) {
                cx.notify();
            }
        })
        .detach();
        input.update(cx, |input, cx| input.focus(window, cx));
        Self {
            session,
            thread,
            input,
            refused: false,
        }
    }

    /// Puts text in the box, as typing does.
    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
    }

    pub fn refused(&self) -> bool {
        self.refused
    }

    /// Goes to the day in the box and closes, or says that it is none.
    pub fn go(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        let today = chrono::Local::now().date_naive();
        let Some((day, start)) = parse(&text, today).and_then(|day| Some((day, start_ms(day)?)))
        else {
            self.refused = true;
            cx.notify();
            return;
        };
        self.session
            .update(cx, |session, cx| session.close_go_to_date(cx));
        self.thread
            .update(cx, |thread, cx| thread.go_to_date(day, start, cx));
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.session
            .update(cx, |session, cx| session.close_go_to_date(cx));
    }
}

impl Render for GoToDateDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let note = if self.refused { NOT_A_DATE } else { HINT };
        let note_color = if self.refused { t.danger } else { t.text_dim };
        div()
            .debug_selector(|| "go-to-date".to_owned())
            .w(px(t.scaled(380.)))
            .max_w(gpui::relative(0.92))
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(18.))
            .rounded(px(t.radius_lg))
            .bg(color(t.bg_elev))
            .border_1()
            .border_color(color(t.border))
            .text_color(color(t.text))
            .text_size(px(t.scaled(13.5)))
            // Enter goes, once for each press.
            .capture_action(cx.listener(|this, _: &Enter, _, cx| {
                this.go(cx);
                cx.stop_propagation();
            }))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(t.scaled(15.)))
                    .child(TITLE),
            )
            .child(Input::new(&self.input))
            .child(
                div()
                    .text_size(px(t.scaled(12.5)))
                    .text_color(color(note_color))
                    .debug_selector(|| "go-to-date-note".to_owned())
                    .child(note),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        button("go-to-date-cancel", CANCEL, Kind::Ghost, false, &t)
                            .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                    )
                    .child(
                        button("go-to-date-go", GO, Kind::Primary, false, &t)
                            .debug_selector(|| "go-to-date-go".to_owned())
                            .on_click(cx.listener(|this, _, _, cx| this.go(cx))),
                    ),
            )
    }
}
