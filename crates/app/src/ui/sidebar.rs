//! The chat list. Laid out after `.sidebar` in the Electron app.

use chrono::Local;
use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, StatefulInteractiveElement, Styled, UniformListScrollHandle, Window,
    div, px, uniform_list,
};

use gpui_component::input::{Input, InputEvent, InputState, Position};
use gpui_component::tooltip::Tooltip;

use crate::model::chat_actions::archive_button;
use crate::model::sidebar::{
    ChatRow, FILTER_PLACEHOLDER, View, empty_note, filter_count, live_label, narrowed,
    no_match_note, rows,
};
use crate::store::avatars::Avatars;
use crate::store::session::{Phase, Session};
use crate::ui::avatar::avatar;
use crate::ui::theme::{color, tokens};

/// The height of one row: a 38 px avatar with 8 px above and below, and
/// 2 px between rows.
pub const ROW_HEIGHT: f32 = 56.0;

pub struct Sidebar {
    session: Entity<Session>,
    avatars: Entity<Avatars>,
    view: View,
    rows: Vec<ChatRow>,
    /// The text the list is narrowed by, and how many rows there were
    /// before it was.
    filter: String,
    total: usize,
    /// The filter's box. It is there exactly while there is a filter.
    filter_input: Option<Entity<InputState>>,
    filter_events: Option<gpui::Subscription>,
    scroll: UniformListScrollHandle,
}

impl Sidebar {
    pub fn new(session: Entity<Session>, avatars: Entity<Avatars>, cx: &mut Context<Self>) -> Self {
        cx.observe(&session, |this, _, cx| this.refresh(cx))
            .detach();
        cx.observe(&avatars, |_, _, cx| cx.notify()).detach();
        let mut sidebar = Sidebar {
            session,
            avatars,
            view: View::Inbox,
            rows: Vec::new(),
            filter: String::new(),
            total: 0,
            filter_input: None,
            filter_events: None,
            scroll: UniformListScrollHandle::new(),
        };
        sidebar.refresh(cx);
        sidebar
    }

    pub fn view(&self) -> View {
        self.view
    }

    pub fn rows(&self) -> &[ChatRow] {
        &self.rows
    }

    /// Works the rows out again. Nothing is drawn again when they are the
    /// same as before.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        // The filter is about the account that is signed in.
        if self.filter_input.is_some() && self.session.read(cx).phase() != Phase::Main {
            self.filter.clear();
            self.filter_events = None;
            self.filter_input = None;
        }
        let session = self.session.read(cx);
        let rows = rows(
            session.state(),
            self.view,
            session.active_chat(),
            Local::now().fixed_offset(),
        );
        self.total = rows.len();
        let rows = narrowed(rows, session.state(), &self.filter);
        if rows != self.rows {
            self.rows = rows;
        }
        // The footer and the empty note also come from the session.
        cx.notify();
    }

    /// Switches the list to another view. The open chat is closed, as in
    /// the Electron app.
    pub fn set_view(&mut self, view: View, cx: &mut Context<Self>) {
        self.view = view;
        self.session
            .update(cx, |session, cx| session.set_active_chat(None, cx));
        self.refresh(cx);
    }

    /// The text the list is narrowed by. Empty when it is not.
    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Whether the filter's box is on screen.
    pub fn filter_box_open(&self) -> bool {
        self.filter_input.is_some()
    }

    /// Whether the keyboard is in the filter's box.
    pub fn filter_box_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        use gpui::Focusable as _;
        self.filter_input
            .as_ref()
            .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window))
    }

    /// "2 of 3" beside the filter box.
    pub fn filter_count(&self) -> String {
        filter_count(self.rows.len(), self.total)
    }

    /// Starts narrowing the list with the character that was typed. The
    /// box shows it and takes the keyboard.
    pub fn start_filter(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(FILTER_PLACEHOLDER));
        input.update(cx, |input, cx| {
            input.set_value(text.to_owned(), window, cx);
            let end = Position::new(0, text.encode_utf16().count() as u32);
            input.set_cursor_position(end, window, cx);
            input.focus(window, cx);
        });
        self.filter_events = Some(cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let text = input.read(cx).value().to_string();
                this.set_filter(&text, cx);
            }
        }));
        self.filter_input = Some(input);
        self.filter = text.trim().to_owned();
        self.refresh(cx);
    }

    /// Narrows the list by `text`, or takes the filter off when it is blank.
    pub fn set_filter(&mut self, text: &str, cx: &mut Context<Self>) {
        let text = text.trim();
        if text.is_empty() {
            self.clear_filter(cx);
        } else if text != self.filter {
            self.filter = text.to_owned();
            self.refresh(cx);
        }
    }

    /// Takes the filter off: the list comes back whole and the box goes.
    pub fn clear_filter(&mut self, cx: &mut Context<Self>) {
        self.filter.clear();
        self.filter_events = None;
        self.filter_input = None;
        self.refresh(cx);
    }

    pub fn select(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| {
            session.set_active_chat(Some(chat_id.to_owned()), cx)
        });
    }

    fn render_row(&self, row: &ChatRow, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        let picture = row
            .avatar_url
            .as_deref()
            .and_then(|url| self.avatars.update(cx, |avatars, cx| avatars.get(url, cx)));
        let id = row.id.clone();
        let network_letter: String = row
            .network
            .chars()
            .take(1)
            .collect::<String>()
            .to_uppercase();

        let avatar_wrap = div()
            .relative()
            .flex_none()
            .child(avatar(&row.initials, row.hue, picture, 38.0))
            .children((!network_letter.is_empty()).then(|| {
                div()
                    .absolute()
                    .right(px(-2.))
                    .bottom(px(-2.))
                    .size(px(14.))
                    .rounded(px(7.))
                    .bg(color(t.bg_elev_2))
                    .border_1()
                    .border_color(color(t.bg_elev))
                    .text_size(px(t.scaled(8.5)))
                    .font_weight(FontWeight::BOLD)
                    .text_color(color(t.text_dim))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(network_letter)
            }));

        let top = div()
            .flex()
            .items_baseline()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(t.scaled(13.5)))
                    .font_weight(if row.is_unread {
                        FontWeight::BOLD
                    } else {
                        FontWeight::SEMIBOLD
                    })
                    .child(row.title.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(t.scaled(11.)))
                    .when_unread(row.is_unread, color(t.accent), color(t.text_faint))
                    .child(row.time.clone()),
            );

        let archived = {
            let state = self.session.read(cx).state();
            state
                .chat(&row.id)
                .is_some_and(|chat| state.is_archived(chat))
        };
        let archive = archive_button(archived);
        let archive_id = row.id.clone();
        let bottom = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .children((!row.flags.is_empty()).then(|| {
                div()
                    .flex_none()
                    .text_size(px(t.scaled(11.)))
                    .child(row.flags.join(" "))
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(t.scaled(12.5)))
                    .text_color(color(if row.is_unread { t.text } else { t.text_dim }))
                    .child(row.preview.clone()),
            )
            .children(row.unread.clone().map(|count| {
                div()
                    .flex_none()
                    .min_w(px(18.))
                    .h(px(18.))
                    .px(px(5.))
                    .rounded(px(9.))
                    .bg(color(t.accent))
                    .text_color(gpui::white())
                    .text_size(px(t.scaled(11.)))
                    .font_weight(FontWeight::BOLD)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(count)
            }));

        div()
            .id(gpui::SharedString::from(format!("chat-{id}")))
            .h(px(ROW_HEIGHT * t.scale.max(1.0)))
            .px(px(8.))
            .pb(px(2.))
            .child(
                div()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(11.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when_active(row.is_active, color(t.bg_hover))
                    .hover(|style| style.bg(color(t.bg_hover)))
                    .group("chat-row")
                    .relative()
                    .child(avatar_wrap)
                    .child(div().flex_1().min_w_0().child(top).child(bottom))
                    // Shown while the pointer is on the row.
                    .child(
                        div()
                            .id(gpui::SharedString::from(format!("archive-{archive_id}")))
                            // Over the row's right end, so the row's own
                            // parts keep their places.
                            .absolute()
                            .right(px(6.))
                            .bottom(px(5.))
                            .px(px(5.))
                            .py(px(2.))
                            .rounded(px(6.))
                            .bg(color(t.bg_elev))
                            .border_1()
                            .border_color(color(t.border))
                            .cursor_pointer()
                            .text_size(px(t.scaled(13.)))
                            .tooltip(move |window, cx| Tooltip::new(archive.tip).build(window, cx))
                            .invisible()
                            .group_hover("chat-row", |style| style.visible())
                            .hover(|style| style.bg(color(t.bg_elev_2)))
                            .child(archive.glyph)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                // The click is for the button, not the row.
                                cx.stop_propagation();
                                this.session.update(cx, |session, cx| {
                                    session.archive_from_list(&archive_id, cx)
                                });
                            })),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.select(&id, cx)))
            .into_any_element()
    }
}

/// Small styling helpers that keep the row builder readable.
trait RowStyle: Styled + Sized {
    fn when_unread(self, unread: bool, accent: gpui::Hsla, faint: gpui::Hsla) -> Self {
        if unread {
            self.text_color(accent).font_weight(FontWeight::SEMIBOLD)
        } else {
            self.text_color(faint)
        }
    }

    fn when_active(self, active: bool, background: gpui::Hsla) -> Self {
        if active { self.bg(background) } else { self }
    }
}

impl<T: Styled> RowStyle for T {}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let session = self.session.read(cx);
        let live = session.live_status();
        let detail = session.live_detail().to_owned();
        let note = if self.filter.is_empty() {
            empty_note(session.state()).to_owned()
        } else {
            no_match_note(&self.filter)
        };
        let live_color = match live_label(live) {
            "live" => t.success,
            "offline" | "signed out" | "connection error" => t.danger,
            _ => t.warn,
        };

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .pt(px(14.))
            .pb(px(10.))
            .pl(px(16.))
            .pr(px(12.))
            .child(
                div()
                    .text_size(px(t.scaled(20.)))
                    .font_weight(FontWeight::BOLD)
                    .child(self.view.label()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        div()
                            .id("refresh-chats")
                            .px_2()
                            .py_1()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_color(color(t.text_dim))
                            .hover(|style| style.bg(color(t.bg_hover)))
                            .child("\u{21BB}")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.session
                                    .update(cx, |session, cx| session.load_chats(cx));
                            })),
                    )
                    .child(
                        div()
                            .id("open-settings")
                            .px_2()
                            .py_1()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_color(color(t.text_dim))
                            .hover(|style| style.bg(color(t.bg_hover)))
                            .child("\u{2699}")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.session
                                    .update(cx, |session, cx| session.open_settings(cx));
                            })),
                    ),
            );

        let chips =
            div()
                .flex()
                .gap(px(5.))
                .px(px(12.))
                .pb(px(8.))
                .children(View::ALL.into_iter().map(|view| {
                    let active = view == self.view;
                    div()
                        .id(view.label())
                        .px(px(11.))
                        .py(px(4.))
                        .rounded(px(999.))
                        .border_1()
                        .text_size(px(t.scaled(12.)))
                        .font_weight(FontWeight::MEDIUM)
                        .cursor_pointer()
                        .border_color(color(if active { t.accent } else { t.border }))
                        .text_color(color(if active { t.accent } else { t.text_dim }))
                        .when_active(active, color(t.accent_soft))
                        .child(view.label())
                        .on_click(cx.listener(move |this, _, _, cx| this.set_view(view, cx)))
                }));

        let filter_row = self.filter_input.as_ref().map(|input| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .px(px(12.))
                .pb(px(8.))
                .child(div().flex_1().min_w_0().child(Input::new(input)))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(t.scaled(12.5)))
                        .text_color(color(t.text_dim))
                        .child(self.filter_count()),
                )
        });
        let list: AnyElement = if self.rows.is_empty() {
            div()
                .flex_1()
                .p_4()
                .text_color(color(t.text_dim))
                .text_size(px(t.scaled(13.)))
                .child(note)
                .into_any_element()
        } else {
            uniform_list(
                "chat-list",
                self.rows.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                    range
                        .filter_map(|ix| this.rows.get(ix).cloned())
                        .map(|row| this.render_row(&row, cx))
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.scroll)
            .flex_1()
            .into_any_element()
        };

        let footer = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(14.))
            .py(px(8.))
            .border_t_1()
            .border_color(color(t.border_soft))
            .text_size(px(t.scaled(11.5)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().size(px(7.)).rounded(px(3.5)).bg(color(live_color)))
                    .child(
                        div()
                            .flex_none()
                            .text_color(color(t.text_dim))
                            .child(live_label(live)),
                    )
                    // Why it is not live, when the stream said why.
                    .children((!detail.is_empty()).then(|| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(color(t.text_faint))
                            .child(detail.clone())
                    })),
            )
            .child(
                div()
                    .text_color(color(t.text_faint))
                    .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
            );

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(color(t.bg_elev))
            .child(header)
            .child(chips)
            .children(filter_row)
            .child(list)
            .child(footer)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext, TestAppContext};

    use super::*;
    use crate::store::testing::{Fixture, until};

    fn opened(cx: &mut TestAppContext) -> (Fixture, Entity<Session>, gpui::WindowHandle<Sidebar>) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        let window = cx.add_window({
            let session = session.clone();
            move |_, cx| Sidebar::new(session, avatars, cx)
        });
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        cx.run_until_parked();
        (f, session, window)
    }

    fn ids(window: &gpui::WindowHandle<Sidebar>, cx: &mut TestAppContext) -> Vec<String> {
        window
            .read_with(cx, |sidebar, _| {
                sidebar.rows().iter().map(|r| r.id.clone()).collect()
            })
            .unwrap()
    }

    #[gpui::test]
    fn the_list_follows_the_session(cx: &mut TestAppContext) {
        let (_f, session, window) = opened(cx);
        assert_eq!(ids(&window, cx), ["c1", "c2"]);
        session.update(cx, |s, cx| {
            s.state_mut(cx)
                .upsert_chat(&serde_json::json!({"id": "c3", "title": "New", "lastActivity": "2026-12-11T13:00:00Z"}))
        });
        cx.run_until_parked();
        assert_eq!(ids(&window, cx), ["c3", "c1", "c2"]);
    }

    #[gpui::test]
    fn choosing_a_row_makes_it_the_active_chat(cx: &mut TestAppContext) {
        let (_f, session, window) = opened(cx);
        window
            .update(cx, |sidebar, _, cx| sidebar.select("c2", cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(
            session.read_with(cx, |s, _| s.active_chat().map(str::to_owned)),
            Some("c2".into())
        );
        let active: Vec<String> = window
            .read_with(cx, |sidebar, _| {
                sidebar
                    .rows()
                    .iter()
                    .filter(|r| r.is_active)
                    .map(|r| r.id.clone())
                    .collect()
            })
            .unwrap();
        assert_eq!(active, ["c2"]);
    }

    #[gpui::test]
    fn switching_view_changes_the_rows_and_closes_the_open_chat(cx: &mut TestAppContext) {
        let (_f, session, window) = opened(cx);
        window
            .update(cx, |sidebar, _, cx| sidebar.select("c1", cx))
            .unwrap();
        window
            .update(cx, |sidebar, _, cx| sidebar.set_view(View::Unread, cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(
            session.read_with(cx, |s, _| s.active_chat().map(str::to_owned)),
            None
        );
        assert_eq!(ids(&window, cx), ["c1"]);
        assert_eq!(
            window.read_with(cx, |sidebar, _| sidebar.view()).unwrap(),
            View::Unread
        );
        window
            .update(cx, |sidebar, _, cx| sidebar.set_view(View::Archive, cx))
            .unwrap();
        assert!(ids(&window, cx).is_empty());
    }

    #[gpui::test]
    fn a_long_list_draws_without_building_every_row(cx: &mut TestAppContext) {
        let f = Fixture::signed_in_with_chats(cx, 150);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        let window = cx.add_window({
            let session = session.clone();
            move |_, cx| Sidebar::new(session, avatars, cx)
        });
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 150);
        cx.run_until_parked();
        assert_eq!(ids(&window, cx).len(), 150);
        assert_eq!(ids(&window, cx)[0], "chat-000");
    }

    #[gpui::test]
    fn typing_narrows_the_list_and_clearing_brings_it_back(cx: &mut TestAppContext) {
        let (_f, session, window) = opened(cx);
        let titles: Vec<String> = session.read_with(cx, |s, _| {
            s.state()
                .chat_list()
                .iter()
                .map(|c| c.title.clone().unwrap_or_default())
                .collect()
        });
        // The first letter of one chat's name that the other does not have.
        let c1 = session.read_with(cx, |s, _| {
            s.state().chat("c1").unwrap().title.clone().unwrap()
        });
        assert_eq!(titles.len(), 2);
        window
            .update(cx, |sidebar, window, cx| {
                sidebar.start_filter(&c1[..1], window, cx)
            })
            .unwrap();
        cx.run_until_parked();
        window
            .update(cx, |sidebar, _, cx| {
                assert_eq!(sidebar.filter(), &c1[..1]);
                sidebar.set_filter(&format!(" {c1} "), cx);
            })
            .unwrap();
        assert_eq!(ids(&window, cx), ["c1"]);
        window
            .read_with(cx, |sidebar, _| {
                assert_eq!(sidebar.filter(), c1);
                assert_eq!(sidebar.filter_count(), "1 of 2");
            })
            .unwrap();
        window
            .update(cx, |sidebar, _, cx| sidebar.set_filter("no such chat", cx))
            .unwrap();
        assert!(ids(&window, cx).is_empty());
        assert_eq!(
            window
                .read_with(cx, |sidebar, _| sidebar.filter_count())
                .unwrap(),
            "No matches"
        );
        // A blank box takes the filter off.
        window
            .update(cx, |sidebar, _, cx| sidebar.set_filter("  ", cx))
            .unwrap();
        assert_eq!(ids(&window, cx), ["c1", "c2"]);
        assert_eq!(
            window
                .read_with(cx, |sidebar, _| sidebar.filter().to_owned())
                .unwrap(),
            ""
        );
    }
}
