//! The share dialog: the message's text to edit, the chats to tick, and
//! the run. It follows `openSharePicker` in the Electron app's
//! `modals.js`.

use bb_core::model::{Chat, Message};
use bb_core::share_queue::OutcomeState;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AppContext, Context, Entity, FocusHandle, Focusable as _, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};

use crate::model::share::{SEARCH_PLACEHOLDER, TEXT_PLACEHOLDER, TITLE, again_label, retry_label};
use crate::store::session::Session;
use crate::store::share::ShareStore;
use crate::ui::button::{Kind, button};
use crate::ui::theme::{color, tokens};

pub struct ShareDialog {
    session: Entity<Session>,
    store: Entity<ShareStore>,
    text: Entity<TextareaState>,
    search: Entity<InputState>,
    /// The dialog as a whole, to tell when the keyboard leaves it.
    focus: FocusHandle,
}

impl ShareDialog {
    pub fn new(
        session: Entity<Session>,
        message: Message,
        source: Option<Chat>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let store = cx.new(|_| ShareStore::new(session.clone(), message, source));
        let start = store.read(cx).text().to_owned();
        let text = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx)
                .auto_grow(2, 5)
                .placeholder(TEXT_PLACEHOLDER);
            state.set_value(start, window, cx);
            state
        });
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(SEARCH_PLACEHOLDER));
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&text, |this, text, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let value = text.read(cx).value().to_string();
                this.store
                    .update(cx, |store, cx| store.set_text(&value, cx));
            }
        })
        .detach();
        cx.subscribe(&search, |this, search, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let value = search.read(cx).value().to_string();
                this.store
                    .update(cx, |store, cx| store.set_query(&value, cx));
            }
        })
        .detach();
        // Tab walks the whole window, so it can step to the message box
        // behind the dialog. The keyboard is sent back to the dialog's
        // other box, which makes Tab go round inside it.
        let focus = cx.focus_handle();
        cx.on_focus_out(&focus, window, |this, event, window, cx| {
            let open = this.session.read(cx).share().is_some();
            if !open || this.store.read(cx).running() {
                return;
            }
            let left_text = event.blurred == this.text.read(cx).focus_handle(cx).downgrade();
            if left_text {
                this.search.update(cx, |input, cx| input.focus(window, cx));
            } else {
                this.text.update(cx, |input, cx| input.focus(window, cx));
            }
        })
        .detach();
        // Typing goes to the search, as in the Electron dialog.
        search.update(cx, |input, cx| input.focus(window, cx));
        ShareDialog {
            session,
            store,
            text,
            search,
            focus,
        }
    }

    /// Whether one of the dialog's two boxes has the keyboard.
    pub fn has_focus(&self, window: &Window, cx: &gpui::App) -> bool {
        self.text.read(cx).focus_handle(cx).is_focused(window)
            || self.search.read(cx).focus_handle(cx).is_focused(window)
    }

    pub fn store(&self) -> &Entity<ShareStore> {
        &self.store
    }

    /// The Cancel button: stops a run in progress, or closes the dialog.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.store.read(cx).busy() {
            self.store.update(cx, |store, cx| store.stop(cx));
        } else {
            self.session
                .update(cx, |session, cx| session.close_share(cx));
        }
    }
}

impl Render for ShareDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let store = self.store.read(cx);
        let (running, busy) = (store.running(), store.busy());
        let dim = color(t.text_dim);
        let line = |text: String| {
            div()
                .py(px(3.))
                .text_size(px(t.scaled(12.5)))
                .text_color(dim)
                .child(text)
        };

        let body = if running {
            let rows = store.run_rows();
            let summary = store.run_line();
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .children(rows.into_iter().map(|row| {
                    let tint = match row.state {
                        OutcomeState::Sent => t.success,
                        OutcomeState::Failed => t.danger,
                        _ => t.text_dim,
                    };
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .py(px(5.))
                        .border_b_1()
                        .border_color(color(t.border_soft))
                        .child(div().flex_1().min_w_0().truncate().child(row.label))
                        .child(
                            div()
                                .flex_none()
                                .max_w(gpui::relative(0.6))
                                .truncate()
                                .text_size(px(t.scaled(12.5)))
                                .text_color(color(tint))
                                .child(row.text),
                        )
                }))
                .children((!summary.is_empty()).then(|| line(summary)))
        } else {
            let from = store.from_line();
            let files = store.files_line();
            let notice = store.notice();
            let selection = store.selection_line(cx);
            let complaint = store.complaint();
            let rows = store.rows(cx);
            // Chats first, then the contacts the search found.
            let chat_rows = rows.len();
            let searching = store.contacts_searching();
            let rows: Vec<_> = rows.into_iter().chain(store.contact_rows()).collect();
            let summary = store.list_summary(cx);
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .children((!from.is_empty()).then(|| line(from)))
                .child(
                    div()
                        .text_size(px(t.scaled(13.5)))
                        .child(Textarea::new(&self.text)),
                )
                .children(files.map(line))
                .child(div().pt(px(6.)).child(Input::new(&self.search)))
                .child(line(notice))
                .child(
                    div()
                        .py(px(3.))
                        .text_size(px(t.scaled(12.5)))
                        .text_color(color(if complaint { t.danger } else { t.text_dim }))
                        .child(selection),
                )
                .child(
                    div()
                        .id("share-list")
                        .max_h(px(t.scaled(240.)))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .children(rows.into_iter().enumerate().map(|(n, row)| {
                            let (key, selector) = (row.key.clone(), row.key.clone());
                            div()
                                .id(("share-row", n))
                                .debug_selector(move || format!("share-{selector}"))
                                .when(n == chat_rows && n > 0, |this| {
                                    this.mt(px(4.)).border_t_1().border_color(color(t.border))
                                })
                                .flex()
                                .items_center()
                                .gap_3()
                                .px(px(8.))
                                .py(px(6.))
                                .rounded(px(7.))
                                .cursor_pointer()
                                .when(row.selected, |this| this.bg(color(t.accent_soft)))
                                .hover(|style| style.bg(color(t.bg_hover)))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(div().truncate().child(row.title))
                                        .children((!row.sub.is_empty()).then(|| {
                                            div()
                                                .truncate()
                                                .text_size(px(t.scaled(12.)))
                                                .text_color(dim)
                                                .child(row.sub)
                                        })),
                                )
                                .children(row.selected.then(|| {
                                    div()
                                        .flex_none()
                                        .text_color(color(t.accent))
                                        .child("\u{2713}")
                                }))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.store.update(cx, |store, cx| store.toggle(&key, cx));
                                }))
                        }))
                        .children(
                            searching
                                .then(|| line(crate::model::share::CONTACTS_SEARCHING.to_owned())),
                        ),
                )
                .child(line(summary))
        };

        let store = self.store.read(cx);
        let (failed, stopped) = (store.failed(), store.stopped());
        let can_send = store.can_send(cx);
        let send_label = store.send_label(cx);
        let cancel_label = if busy {
            "Stop"
        } else if running {
            "Close"
        } else {
            "Cancel"
        };
        let footer = div()
            .flex()
            .justify_end()
            .gap_2()
            .px(px(20.))
            .py(px(12.))
            .border_t_1()
            .border_color(color(t.border_soft))
            .child(
                button("share-cancel", cancel_label, Kind::Ghost, false, &t)
                    .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
            )
            .children((stopped > 0).then(|| {
                button("share-again", &again_label(stopped), Kind::Ghost, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.store.update(cx, |store, cx| store.send_stopped(cx));
                    }),
                )
            }))
            .children((failed > 0).then(|| {
                button("share-retry", &retry_label(failed), Kind::Ghost, false, &t).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.store.update(cx, |store, cx| store.retry(cx));
                    }),
                )
            }))
            .children((!running).then(|| {
                let send = button("share-send", &send_label, Kind::Primary, !can_send, &t);
                if can_send {
                    send.on_click(cx.listener(|this, _, _, cx| {
                        this.store.update(cx, |store, cx| store.start(cx));
                    }))
                } else {
                    send
                }
            }));

        div()
            .track_focus(&self.focus)
            .w(px(t.scaled(520.).min(720.)))
            .max_w(gpui::relative(0.96))
            .max_h(gpui::relative(0.9))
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
                    .px(px(20.))
                    .pt(px(16.))
                    .pb(px(8.))
                    .text_size(px(t.scaled(17.)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(TITLE),
            )
            .child(
                div()
                    .id("share-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(20.))
                    .pb(px(12.))
                    .child(body),
            )
            .child(footer)
    }
}
