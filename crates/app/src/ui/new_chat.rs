//! The New chat dialog: the account, a search of its contacts, the ones
//! picked, and Start chat. It follows `openNewChat` in the Electron app's
//! `modals.js`.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_component::input::{Input, InputEvent, InputState};

use crate::model::format::{hue_for, initials};
use crate::model::new_chat::{self, ACCOUNT_LABEL, CANCEL, CREATING, PLACEHOLDER, START, TITLE};
use crate::store::avatars::Avatars;
use crate::store::new_chat::NewChat;
use crate::store::session::Session;
use crate::ui::avatar::avatar;
use crate::ui::button::{Kind, button};
use crate::ui::theme::{color, tokens};

pub struct NewChatDialog {
    session: Entity<Session>,
    avatars: Entity<Avatars>,
    store: Entity<NewChat>,
    search: Entity<InputState>,
    /// The dialog as a whole, to tell when the keyboard leaves it.
    focus: gpui::FocusHandle,
    scroll: crate::ui::scroll::Scrolled,
}

impl NewChatDialog {
    pub fn new(
        session: Entity<Session>,
        avatars: Entity<Avatars>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let store = cx.new(|cx| NewChat::new(session.clone(), cx));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(PLACEHOLDER));
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        cx.observe(&avatars, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&search, |this, search, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let value = search.read(cx).value().to_string();
                this.store
                    .update(cx, |store, cx| store.set_query(&value, cx));
            }
        })
        .detach();
        // Tab walks the whole window, so it can step to the message box
        // behind the dialog. The keyboard is sent back to the search box.
        let focus = cx.focus_handle();
        cx.on_focus_out(&focus, window, |this, _, window, cx| {
            if this.session.read(cx).new_chat_open() {
                this.search.update(cx, |input, cx| input.focus(window, cx));
            }
        })
        .detach();
        // Typing goes to the search, as in the Electron dialog.
        search.update(cx, |input, cx| input.focus(window, cx));
        Self {
            scroll: crate::ui::scroll::Scrolled::default(),
            session,
            avatars,
            store,
            search,
            focus,
        }
    }

    /// Puts text in the search box, as typing does.
    pub fn set_search(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
        self.store.update(cx, |store, cx| store.set_query(text, cx));
    }

    /// Whether the dialog's search box has the keyboard.
    pub fn has_focus(&self, window: &Window, cx: &gpui::App) -> bool {
        use gpui::Focusable as _;
        self.search.read(cx).focus_handle(cx).is_focused(window)
    }

    pub fn store(&self) -> &Entity<NewChat> {
        &self.store
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.session
            .update(cx, |session, cx| session.close_new_chat(cx));
    }
}

impl Render for NewChatDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let dim = color(t.text_dim);
        let (accounts, picked_account) = {
            let session = self.session.read(cx);
            let accounts: Vec<(String, String)> = session
                .state()
                .accounts()
                .iter()
                .map(|account| (account.account_id.clone(), new_chat::account_label(account)))
                .collect();
            (accounts, self.store.read(cx).account().map(str::to_owned))
        };
        let (status, found, selected_count, creating, can_create) = {
            let store = self.store.read(cx);
            (
                store.status_text(),
                store.found().to_vec(),
                store.selected().len(),
                store.creating(),
                store.can_create(),
            )
        };
        let line = |text: String| {
            div()
                .py(px(4.))
                .text_size(px(t.scaled(12.5)))
                .text_color(dim)
                .child(text)
        };

        let account_rows: Vec<AnyElement> = accounts
            .into_iter()
            .enumerate()
            .map(|(n, (id, label))| {
                let on = picked_account.as_deref() == Some(id.as_str());
                let selector = id.clone();
                div()
                    .id(("new-chat-account", n))
                    .px(px(9.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(color(if on { t.accent } else { t.border }))
                    .when(on, |chip| chip.bg(color(t.accent_soft)))
                    .text_size(px(t.scaled(12.5)))
                    .cursor_pointer()
                    .hover(|style| style.bg(color(t.bg_hover)))
                    .debug_selector(move || format!("new-chat-account-{selector}"))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.store
                            .update(cx, |store, cx| store.set_account(&id, cx));
                    }))
                    .into_any_element()
            })
            .collect();

        let rows: Vec<AnyElement> = found
            .iter()
            .enumerate()
            .map(|(n, contact)| {
                let on = self.store.read(cx).is_selected(&contact.id);
                let picture = contact
                    .img_url
                    .as_deref()
                    .and_then(|url| self.avatars.update(cx, |avatars, cx| avatars.get(url, cx)));
                let (id, selector) = (contact.id.clone(), contact.id.clone());
                div()
                    .id(("contact", n))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(on, |row| row.bg(color(t.accent_soft)))
                    .hover(|style| style.bg(color(t.bg_hover)))
                    .debug_selector(move || format!("contact-{selector}"))
                    .child(avatar(
                        &initials(&contact.title),
                        hue_for(&contact.id),
                        picture,
                        30.0,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(contact.title.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(t.scaled(12.)))
                                    .text_color(dim)
                                    .child(contact.sub.clone()),
                            ),
                    )
                    .when(on, |row| {
                        row.child(
                            div()
                                .flex_none()
                                .text_color(color(t.accent))
                                .child("\u{2713}"),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.store.update(cx, |store, cx| store.toggle(&id, cx));
                    }))
                    .into_any_element()
            })
            .collect();

        let start = button(
            "new-chat-start",
            if creating { CREATING } else { START },
            Kind::Primary,
            !can_create,
            &t,
        )
        .debug_selector(|| "new-chat-start".to_owned())
        .when(can_create, |start| {
            start.on_click(cx.listener(|this, _, _, cx| {
                this.store.update(cx, |store, cx| store.create(cx));
            }))
        });
        let cancel = button("new-chat-cancel", CANCEL, Kind::Ghost, false, &t)
            .debug_selector(|| "new-chat-cancel".to_owned())
            .on_click(cx.listener(|this, _, _, cx| this.close(cx)));

        div()
            .track_focus(&self.focus)
            .w(px(t.scaled(460.)))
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
                    .pb(px(8.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(t.scaled(15.)))
                    .child(TITLE),
            )
            .child(
                div()
                    .px(px(18.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(line(ACCOUNT_LABEL.to_owned()))
                    .child(div().flex().flex_wrap().gap(px(6.)).children(account_rows))
                    .child(div().pt(px(6.)).child(Input::new(&self.search)))
                    .child(line(status)),
            )
            .child(
                self.scroll.frame(
                    "new-chat-frame",
                    div()
                        .id("new-chat-results")
                        .track_scroll(&self.scroll.handle)
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px(px(10.))
                        .children(rows),
                    cx,
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(18.))
                    .py(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(t.scaled(12.5)))
                            .text_color(dim)
                            .child(new_chat::selected_text(selected_count)),
                    )
                    .child(cancel)
                    .child(start),
            )
    }
}
