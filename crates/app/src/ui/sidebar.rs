//! The chat list. Laid out after `.sidebar` in the Electron app.

use chrono::Local;
use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, HighlightStyle, InteractiveElement,
    IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, StyledText,
    UniformListScrollHandle, Window, div, px, uniform_list,
};

use gpui_component::input::{Enter, Input, InputEvent, InputState, Position, SelectAll};
use gpui_component::tooltip::Tooltip;

use crate::model::chat_actions::archive_button;
use crate::model::format::{hue_for, initials};
use crate::model::search::{self, Hit};
use crate::model::sidebar::{
    ChatRow, FILTER_PLACEHOLDER, FILTERS_GLYPH, FILTERS_TIP, NETWORKS_TIP, RowAction,
    VIEW_MENU_TIP, View, empty_note, filter_count, live_label, narrowed, neighbour, networks,
    no_match_note, of_network, row_for, row_menu, rows,
};
use crate::store::avatars::Avatars;
use crate::store::search::{ResultRow, SearchStore};
use crate::store::session::{Phase, Session};
use crate::ui::avatar::avatar;
use crate::ui::theme::{color, tokens};
use bb_core::state::chat_title;

/// The height of one row: a 38 px avatar with 8 px above and below, and
/// 2 px between rows.
pub const ROW_HEIGHT: f32 = 56.0;
/// The height of a chat's row with compact rows.
pub const COMPACT_ROW_HEIGHT: f32 = 44.0;

/// How high a chat's row is: it grows with the text and is lower with
/// compact rows.
pub fn row_height(t: &crate::model::theme::Tokens) -> f32 {
    t.dense(ROW_HEIGHT, COMPACT_ROW_HEIGHT) * t.scale.max(1.0)
}

pub struct Sidebar {
    session: Entity<Session>,
    avatars: Entity<Avatars>,
    view: View,
    /// The row of filters is shown.
    filters_open: bool,
    /// The menu on the heading is open.
    view_menu: bool,
    rows: Vec<ChatRow>,
    /// The text the list is narrowed by, and how many rows there were
    /// before it was.
    filter: String,
    total: usize,
    /// The filter's box. It is there exactly while there is a filter.
    filter_input: Option<Entity<InputState>>,
    filter_events: Option<gpui::Subscription>,
    scroll: UniformListScrollHandle,
    search: Entity<SearchStore>,
    /// The search's box. It is there while the search row is.
    search_input: Option<Entity<InputState>>,
    search_events: Option<gpui::Subscription>,
    /// Counts changes to the box, so only the last one is searched for.
    typed: u64,
    /// The box's text when it last changed.
    last_typed: String,
    results_scroll: gpui::ScrollHandle,
    /// The right-button drag of each list.
    drag: crate::ui::scroll::Drag,
    results_drag: crate::ui::scroll::Drag,
    /// The one network the list is held to.
    network: Option<String>,
    /// The networks of the chats of the view, for the chips.
    networks: Vec<String>,
    /// The chat whose menu is open, and where.
    row_menu: Option<(String, gpui::Point<gpui::Pixels>)>,
}

impl Sidebar {
    pub fn new(session: Entity<Session>, avatars: Entity<Avatars>, cx: &mut Context<Self>) -> Self {
        cx.observe(&session, |this, _, cx| this.refresh(cx))
            .detach();
        cx.observe(&avatars, |_, _, cx| cx.notify()).detach();
        let search = cx.new(|cx| SearchStore::new(session.clone(), cx));
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        let mut sidebar = Sidebar {
            search,
            search_input: None,
            search_events: None,
            typed: 0,
            last_typed: String::new(),
            results_scroll: gpui::ScrollHandle::new(),
            drag: crate::ui::scroll::Drag::new(),
            results_drag: crate::ui::scroll::Drag::new(),
            network: None,
            networks: Vec::new(),
            row_menu: None,
            session,
            avatars,
            view: View::Inbox,
            filters_open: false,
            view_menu: false,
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
        // The search and the filter are about the account that is signed in.
        let signed_out = self.session.read(cx).phase() != Phase::Main;
        if signed_out && self.search.read(cx).active() {
            self.cancel_search(cx);
        }
        if self.filter_input.is_some() && signed_out {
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
        // A network that has no chat in the view any more is let go, so
        // the list is not left empty with no chip to undo it.
        let networks = networks(&rows);
        if self
            .network
            .as_ref()
            .is_some_and(|network| !networks.contains(network))
        {
            self.network = None;
        }
        self.networks = networks;
        let rows = of_network(rows, self.network.as_deref());
        self.total = rows.len();
        let rows = narrowed(rows, session.state(), &self.filter);
        if rows != self.rows {
            self.rows = rows;
        }
        // A menu about a chat that is not listed any more closes, and
        // the session is told: it holds the keys back while a menu is open.
        if self
            .row_menu
            .as_ref()
            .is_some_and(|(id, _)| !self.rows.iter().any(|row| row.id == *id))
        {
            self.close_row_menu(cx);
        }
        // The footer and the empty note also come from the session.
        cx.notify();
    }

    /// Whether the row of filters is shown.
    pub fn filters_open(&self) -> bool {
        self.filters_open
    }

    /// The filter button.
    pub fn toggle_filters(&mut self, cx: &mut Context<Self>) {
        self.filters_open = !self.filters_open;
        cx.notify();
        // The chips go with the row. A network that stayed chosen would
        // narrow the list with nothing on screen saying so.
        if !self.filters_open {
            self.set_network(None, cx);
        }
        // Opening the row also moves on to the next filter, as in the
        // Electron app: a second way to go round them.
        if self.filters_open {
            self.set_view(self.view.next(), cx);
        }
    }

    /// Whether the menu on the heading is open.
    pub fn view_menu_open(&self) -> bool {
        self.view_menu
    }

    /// Closes the menu on the heading. Says whether it was open.
    pub fn close_view_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let was = std::mem::take(&mut self.view_menu);
        if was {
            cx.notify();
        }
        was
    }

    /// Shows the row of filters without moving on to another filter.
    pub fn show_filters(&mut self, cx: &mut Context<Self>) {
        self.filters_open = true;
        cx.notify();
    }

    /// Opens or closes the menu on the heading.
    pub fn toggle_view_menu(&mut self, cx: &mut Context<Self>) {
        self.view_menu = !self.view_menu;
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

    pub fn search(&self) -> &Entity<SearchStore> {
        &self.search
    }

    /// Shows the search row and puts the keyboard in its box, with what
    /// is in it selected.
    pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| search.open(cx));
        let input = match self.search_input.clone() {
            Some(input) => input,
            None => {
                let input =
                    cx.new(|cx| InputState::new(window, cx).placeholder(search::PLACEHOLDER));
                self.search_events =
                    Some(cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
                        if matches!(event, InputEvent::Change) {
                            let text = input.read(cx).value().to_string();
                            // A change that changes nothing is not typing.
                            if text != this.last_typed {
                                this.search_typed(&text, cx);
                            }
                        }
                    }));
                self.search_input = Some(input.clone());
                input
            }
        };
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            window.dispatch_action(Box::new(SelectAll), cx);
        });
        cx.notify();
    }

    /// Opens the search with `text` in the box and asks for it at once.
    pub fn search_for(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_search(window, cx);
        if let Some(input) = self.search_input.clone() {
            input.update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
        }
        self.typed += 1;
        self.search.update(cx, |search, cx| search.ask(text, cx));
    }

    /// Takes the search off: the list comes back and the row goes.
    pub fn cancel_search(&mut self, cx: &mut Context<Self>) {
        self.typed += 1;
        self.last_typed.clear();
        self.search_events = None;
        self.search_input = None;
        self.search.update(cx, |search, cx| search.cancel(cx));
        cx.notify();
    }

    /// The text in the search box changed. It is searched for when no key
    /// has followed for a moment.
    pub fn search_typed(&mut self, text: &str, cx: &mut Context<Self>) {
        self.last_typed = text.to_owned();
        self.typed += 1;
        let (typed, text) = (self.typed, text.to_owned());
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(search::DEBOUNCE_MS))
                .await;
            this.update(cx, |this, cx| {
                if this.typed == typed {
                    this.search.update(cx, |search, cx| search.ask(&text, cx));
                }
            })
            .ok();
        })
        .detach();
    }

    /// Enter in the search box: a changed text is searched for at once,
    /// otherwise the marker steps, back with Shift.
    pub fn search_enter(&mut self, back: bool, cx: &mut Context<Self>) {
        let Some(input) = self.search_input.clone() else {
            return;
        };
        let text = input.read(cx).value().to_string();
        // Enter does not wait for the pause in typing.
        self.typed += 1;
        self.last_typed = text.clone();
        self.search
            .update(cx, |search, cx| search.enter(&text, back, cx));
        self.reveal_current(cx);
    }

    /// Moves the marker and brings the result it is on into view.
    pub fn step_search(&mut self, back: bool, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| search.step(back, cx));
        self.reveal_current(cx);
    }

    fn reveal_current(&mut self, cx: &mut Context<Self>) {
        let search = self.search.read(cx);
        if let Some(current) = search.current() {
            self.results_scroll
                .scroll_to_item(result_child(search.rows(), current));
        }
    }

    /// A result was clicked: its chat opens, at the message for a message.
    pub fn open_result(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(row) = self.search.read(cx).rows().get(index).cloned() else {
            return;
        };
        self.session.update(cx, |session, cx| match row {
            ResultRow::Chat(chat_id) => session.set_active_chat(Some(chat_id), cx),
            ResultRow::Message(hit) => session.open_chat_at(&hit.chat_id, &hit.id, cx),
        });
    }

    fn render_hit(
        &self,
        index: usize,
        hit: &Hit,
        current: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = tokens(cx);
        let session = self.session.read(cx);
        let chat = session.state().chat(&hit.chat_id);
        let chat_name = chat.map(chat_title);
        let (sub, title) = search::hit_lines(hit, chat_name.as_deref());
        let name = search::hit_avatar_name(hit, chat_name.as_deref());
        let marks = search::marks(&title, self.search.read(cx).query())
            .into_iter()
            .map(|range| {
                (
                    range,
                    HighlightStyle {
                        color: Some(color(t.accent)),
                        background_color: Some(color(t.accent_soft)),
                        ..HighlightStyle::default()
                    },
                )
            })
            .collect::<Vec<_>>();
        div()
            .id(("hit", index))
            .flex()
            .items_center()
            .gap(px(11.))
            .mx(px(8.))
            .px(px(11.))
            .py(px(9.))
            .rounded(px(10.))
            .border_1()
            .border_color(if current {
                color(t.accent)
            } else {
                gpui::transparent_black()
            })
            .when_active(current, color(t.accent_soft))
            .hover(|style| style.bg(color(t.bg_hover)))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.open_result(index, cx)))
            .child(avatar(&initials(&name), hue_for(&hit.chat_id), None, 30.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(t.scaled(12.)))
                            .text_color(color(t.text_dim))
                            .child(sub),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(t.scaled(13.5)))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(StyledText::new(title).with_highlights(marks)),
                    ),
            )
            .into_any_element()
    }

    /// The results, in place of the chat list.
    fn render_results(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        let search = self.search.read(cx);
        let line = |text: String| {
            div()
                .px(px(15.))
                .py(px(9.))
                .text_size(px(t.scaled(12.5)))
                .text_color(color(t.text_dim))
                .child(text)
        };
        let mut list = div()
            .id("search-results")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.results_scroll);
        if search.searching() {
            return list
                .child(line(search::SEARCHING.to_owned()))
                .into_any_element();
        }
        let rows = search.rows().to_vec();
        let current = search.current();
        list = list.child(line(search.summary()));
        let now = Local::now().fixed_offset();
        let mut heading = None;
        for (index, row) in rows.iter().enumerate() {
            let wanted = match row {
                ResultRow::Chat(_) => search::CHATS_HEADING,
                ResultRow::Message(_) => search::MESSAGES_HEADING,
            };
            if heading != Some(wanted) {
                heading = Some(wanted);
                list = list.child(line(wanted.to_owned()));
            }
            let is_current = current == Some(index);
            list = list.child(match row {
                ResultRow::Chat(chat_id) => {
                    let chat_row = {
                        let session = self.session.read(cx);
                        row_for(session.state(), chat_id, session.active_chat(), now)
                    };
                    match chat_row {
                        Some(chat_row) => div()
                            .rounded(px(10.))
                            .when_active(is_current, color(t.accent_soft))
                            .child(self.render_row(&chat_row, cx))
                            .into_any_element(),
                        None => div().into_any_element(),
                    }
                }
                ResultRow::Message(hit) => self.render_hit(index, hit, is_current, cx),
            });
        }
        if rows.is_empty() {
            list = list.child(
                div()
                    .p_4()
                    .text_size(px(t.scaled(13.)))
                    .text_color(color(t.text_dim))
                    .child(search::NO_MATCHES_NOTE),
            );
        }
        list.into_any_element()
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

    /// Puts the keyboard in the filter's box, if the box is there.
    pub fn focus_filter_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = self.filter_input.clone() {
            input.update(cx, |input, cx| input.focus(window, cx));
        }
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

    /// Opens the first chat the filter left and takes the filter off,
    /// as Enter in the filter box does. Nothing with no chat left.
    pub fn open_first(&mut self, cx: &mut Context<Self>) {
        let Some(first) = self.rows.first().map(|row| row.id.clone()) else {
            return;
        };
        self.clear_filter(cx);
        self.select(&first, cx);
    }

    pub fn select(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| {
            session.set_active_chat(Some(chat_id.to_owned()), cx)
        });
    }

    /// Goes to the chat above or below the open one, as Alt with an arrow
    /// does. With `unread_only`, to the next one that is unread.
    pub fn step(&mut self, back: bool, unread_only: bool, cx: &mut Context<Self>) {
        let Some(id) = neighbour(&self.rows, back, unread_only) else {
            return;
        };
        if let Some(ix) = self.rows.iter().position(|row| row.id == id) {
            self.scroll
                .scroll_to_item(ix, gpui::ScrollStrategy::Nearest);
        }
        self.select(&id, cx);
    }

    /// The one network the list is held to.
    pub fn network(&self) -> Option<&str> {
        self.network.as_deref()
    }

    /// Holds the list to one network, or shows all of them again.
    pub fn set_network(&mut self, network: Option<String>, cx: &mut Context<Self>) {
        if self.network != network {
            self.network = network;
            self.refresh(cx);
        }
    }

    /// The chat whose menu is open.
    pub fn row_menu(&self) -> Option<&str> {
        self.row_menu.as_ref().map(|(id, _)| id.as_str())
    }

    pub fn open_row_menu(
        &mut self,
        chat_id: &str,
        at: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.row_menu = Some((chat_id.to_owned(), at));
        self.session
            .update(cx, |session, cx| session.set_menu_open(true, cx));
        cx.notify();
    }

    /// Closes the menu of a chat's row. False when none was open.
    pub fn close_row_menu(&mut self, cx: &mut Context<Self>) -> bool {
        if self.row_menu.take().is_none() {
            return false;
        }
        self.session
            .update(cx, |session, cx| session.set_menu_open(false, cx));
        cx.notify();
        true
    }

    /// Does what an entry of a row's menu says, to the chat it is about.
    pub fn choose_row(&mut self, action: RowAction, cx: &mut Context<Self>) {
        let Some((id, _)) = self.row_menu.clone() else {
            return;
        };
        self.close_row_menu(cx);
        self.session.update(cx, |session, cx| match action {
            RowAction::Pin => session.toggle_pin(&id, cx),
            RowAction::Mute => session.toggle_mute(&id, cx),
            RowAction::MuteHours(hours) => session.mute_for(&id, hours, cx),
            RowAction::Archive => session.archive_from_list(&id, cx),
            RowAction::MarkUnread => session.mark_unread(&id, cx),
            RowAction::Notify => session.next_chat_notify(&id, cx),
            RowAction::Export => session.export_chat(&id, cx),
            RowAction::Snooze(how) => session.snooze(&id, how, cx),
            RowAction::Wake => session.wake(&id, true, cx),
            RowAction::Gallery => session.open_gallery(Some(id.clone()), cx),
        });
    }

    fn render_row(&self, row: &ChatRow, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        let picture = row
            .avatar_url
            .as_deref()
            .and_then(|url| self.avatars.update(cx, |avatars, cx| avatars.get(url, cx)));
        let id = row.id.clone();
        let (menu_id, menu_for) = (row.id.clone(), row.id.clone());
        // The network's badge sits on the picture's lower left corner.
        let badge = crate::ui::network_badge::network_badge(
            gpui::SharedString::from(format!("net-badge-{}", row.id)).into(),
            &row.network,
            &row.network_abbr,
            &row.network_color,
            11.0,
            cx,
        );
        let avatar_wrap = div()
            .relative()
            .flex_none()
            .child(avatar(&row.initials, row.hue, picture, t.dense(38.0, 30.0)))
            .child(
                div()
                    .absolute()
                    .left(px(-2.))
                    .bottom(px(-2.))
                    .debug_selector({
                        let id = row.id.clone();
                        move || format!("net-badge-{id}")
                    })
                    .child(badge),
            );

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
            .h(px(row_height(&t)))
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
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .debug_selector({
                                let id = row.id.clone();
                                move || format!("chat-words-{id}")
                            })
                            .child(top)
                            .child(bottom),
                    )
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
            .debug_selector(move || format!("chat-row-{menu_id}"))
            // The press leaves the keyboard where it is, so that it is
            // there again when the menu has closed.
            .on_mouse_down(gpui::MouseButton::Right, |_, window, _| {
                window.prevent_default()
            })
            // The menu, at the release of the right button, and only when
            // the press did not travel: a drag with it scrolls the list.
            .on_mouse_up(
                gpui::MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseUpEvent, _, cx| {
                    if this.drag.clicked() {
                        this.open_row_menu(&menu_for, event.position, cx);
                    }
                }),
            )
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

        // The Electron app fills account badges beside the name and keeps
        // them hidden. They are not drawn here.
        let anything_unread = self.session.read(cx).anything_unread();
        // The menu on the heading: the three views, the one on show ticked.
        let view_menu =
            self.view_menu.then(|| {
                let on = self.view.heading();
                gpui::deferred(
                    // Under the heading, whatever the size of the text.
                    div().absolute().top_full().left_0().child(
                        div()
                            .mt(px(6.))
                            .w(px(t.scaled(180.)))
                            .p(px(5.))
                            .rounded(px(8.))
                            .bg(color(t.bg_elev))
                            .border_1()
                            .border_color(color(t.border))
                            .text_size(px(t.scaled(13.)))
                            .font_weight(FontWeight::NORMAL)
                            .occlude()
                            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                if this.view_menu {
                                    this.view_menu = false;
                                    cx.notify();
                                }
                            }))
                            .children(View::MENU.into_iter().enumerate().map(|(n, view)| {
                                div()
                                    .id(("view-menu", n))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px(px(10.))
                                    .py(px(5.))
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .hover(|style| style.bg(color(t.bg_hover)))
                                    .debug_selector(move || format!("view-menu-{}", view.heading()))
                                    .child(view.heading())
                                    .children((view.heading() == on).then(|| {
                                        div().text_color(color(t.accent)).child("\u{2713}")
                                    }))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.view_menu = false;
                                        cx.stop_propagation();
                                        this.set_view(view, cx);
                                    }))
                            })),
                    ),
                )
                .with_priority(1)
            });
        // The heading names the view and is never cut short. When it and
        // the buttons do not fit side by side (large text, a narrow
        // list) the buttons go to a line of their own under it.
        let header = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(6.))
            .gap_y(px(4.))
            .justify_between()
            .pt(px(14.))
            .pb(px(10.))
            .pl(px(16.))
            .pr(px(12.))
            .child(
                div().flex_none().flex().items_center().gap(px(8.)).child(
                    div()
                        .id("view-switch")
                        .relative()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(4.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|style| style.bg(color(t.bg_hover)))
                        .when_active(self.view_menu, color(t.bg_hover))
                        .tooltip(|window, cx| Tooltip::new(VIEW_MENU_TIP).build(window, cx))
                        .debug_selector(|| "view-switch".to_owned())
                        .child(
                            div()
                                .flex_none()
                                .whitespace_nowrap()
                                .text_size(px(t.scaled(20.)))
                                .font_weight(FontWeight::BOLD)
                                .debug_selector(|| "view-heading".to_owned())
                                .child(self.view.heading()),
                        )
                        .child(
                            // Says that the heading opens a menu.
                            div()
                                .flex_none()
                                .text_size(px(t.scaled(14.)))
                                .text_color(color(t.text_dim))
                                .child("\u{25BE}"),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_view_menu(cx)))
                        .children(view_menu),
                ),
            )
            .child(
                div()
                    // The buttons keep their room, at the right.
                    .flex_none()
                    .ml_auto()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .debug_selector(|| "header-buttons".to_owned())
                    .child(
                        div()
                            .id("open-search")
                            .px_2()
                            .py_1()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_color(color(t.text_dim))
                            .hover(|style| style.bg(color(t.bg_hover)))
                            .tooltip(|window, cx| Tooltip::new(search::OPEN_TIP).build(window, cx))
                            .child("\u{2315}")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_search(window, cx);
                            })),
                    )
                    .child(
                        div()
                            .id("new-chat")
                            .px_2()
                            .py_1()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_color(color(t.text_dim))
                            .hover(|style| style.bg(color(t.bg_hover)))
                            .tooltip(|window, cx| {
                                Tooltip::new(crate::model::new_chat::TIP).build(window, cx)
                            })
                            .debug_selector(|| "new-chat".to_owned())
                            .child(crate::model::new_chat::GLYPH)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.session
                                    .update(cx, |session, cx| session.open_new_chat(cx));
                            })),
                    )
                    // Only there when it would do something.
                    .children(anything_unread.then(|| {
                        div()
                            .id("mark-all-read")
                            .px_2()
                            .py_1()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_color(color(t.text_dim))
                            .hover(|style| style.bg(color(t.bg_hover)))
                            .tooltip(|window, cx| {
                                Tooltip::new(crate::model::sidebar::MARK_ALL_TIP).build(window, cx)
                            })
                            .debug_selector(|| "mark-all-read".to_owned())
                            .child(crate::model::sidebar::MARK_ALL_GLYPH)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.session
                                    .update(cx, |session, cx| session.mark_all_read(cx));
                            }))
                    }))
                    .child(
                        div()
                            .id("toggle-filters")
                            .px_2()
                            .py_1()
                            .rounded(px(6.))
                            .cursor_pointer()
                            // Lit while the row is shown, and while a filter
                            // is on that the heading does not name: with
                            // the row hidden nothing else would say so.
                            .text_color(color(if self.filters_open || self.view != View::Inbox {
                                t.accent
                            } else {
                                t.text_dim
                            }))
                            .when_active(self.filters_open, color(t.accent_soft))
                            .hover(|style| style.bg(color(t.bg_hover)))
                            .tooltip(|window, cx| Tooltip::new(FILTERS_TIP).build(window, cx))
                            .debug_selector(|| "toggle-filters".to_owned())
                            .child(FILTERS_GLYPH)
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_filters(cx))),
                    )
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
                        .debug_selector(move || format!("chip-{}", view.label()))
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

        let searching_for = !self.search.read(cx).query().is_empty();
        let search_row = self.search_input.clone().map(|input| {
            let search = self.search.read(cx);
            let scope = search.scope();
            let small = |id: &'static str, glyph: &'static str, tip: &'static str| {
                div()
                    .id(id)
                    .flex_none()
                    .px(px(5.))
                    .py(px(2.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(t.scaled(11.)))
                    .text_color(color(t.text_dim))
                    .hover(|style| style.bg(color(t.bg_hover)))
                    .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
                    .child(glyph)
            };
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.))
                .px(px(12.))
                .pb(px(10.))
                // Enter is taken here, once for each press. The box's own
                // report of it can come twice.
                .capture_action(cx.listener(|this, enter: &Enter, _, cx| {
                    this.search_enter(enter.shift, cx);
                    cx.stop_propagation();
                }))
                .child(div().flex_1().min_w_0().child(Input::new(&input)))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(t.scaled(12.5)))
                        .text_color(color(t.text_dim))
                        .child(search.count_text()),
                )
                .child(
                    small("search-prev", "\u{25B2}", search::PREVIOUS_TIP)
                        .on_click(cx.listener(|this, _, _, cx| this.step_search(true, cx))),
                )
                .child(
                    small("search-next", "\u{25BC}", search::NEXT_TIP)
                        .on_click(cx.listener(|this, _, _, cx| this.step_search(false, cx))),
                )
                // One button in place of the Electron app's drop-down: a
                // click goes to the next scope.
                .child(
                    small("search-scope", scope.label(), search::SCOPE_TIP)
                        .border_1()
                        .border_color(color(t.border))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.search
                                .update(cx, |search, cx| search.set_scope(scope.next(), cx));
                        })),
                )
        });
        // The search takes the pane over, and one box is shown at a time.
        let filter_row = self
            .filter_input
            .as_ref()
            .filter(|_| !searching_for)
            .map(|input| {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .px(px(12.))
                    .pb(px(8.))
                    // Enter opens the first chat that is left.
                    .capture_action(cx.listener(|this, _: &Enter, _, cx| {
                        this.open_first(cx);
                        cx.stop_propagation();
                    }))
                    .child(div().flex_1().min_w_0().child(Input::new(input)))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(t.scaled(12.5)))
                            .text_color(color(t.text_dim))
                            .child(self.filter_count()),
                    )
            });
        let list: AnyElement = if searching_for {
            crate::ui::scroll::frame(
                "search-results-frame",
                &self.results_scroll,
                &self.results_drag,
                self.render_results(cx),
                cx,
            )
            .into_any_element()
        } else if self.rows.is_empty() {
            div()
                .flex_1()
                .p_4()
                .text_color(color(t.text_dim))
                .text_size(px(t.scaled(13.)))
                .child(note)
                .into_any_element()
        } else {
            let rows = uniform_list(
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
            .flex_1();
            crate::ui::scroll::frame("chat-list-frame", &self.scroll, &self.drag, rows, cx)
                .into_any_element()
        };

        let (jobs, job_names) = self.session.read(cx).jobs_view();
        let jobs_showing = jobs.showing;
        let footer = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .justify_between()
            .px(px(14.))
            .py(px(8.))
            .border_t_1()
            .border_color(color(t.border_soft))
            .text_size(px(t.scaled(11.5)))
            .child(
                div()
                    .flex_none()
                    .max_w(gpui::relative(0.45))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_none()
                            .size(px(7.))
                            .rounded(px(3.5))
                            .bg(color(live_color)),
                    )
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
            // What the background sync is doing. A press folds or
            // unfolds the list above.
            .child(
                div()
                    .id("jobs-toggle")
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap(px(5.))
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_color(color(if jobs.busy { t.text } else { t.text_dim }))
                    .hover(|style| style.bg(color(t.bg_hover)))
                    .tooltip(move |window, cx| {
                        Tooltip::new(if jobs_showing {
                            crate::model::jobs::COLLAPSE_TIP
                        } else {
                            crate::model::jobs::EXPAND_TIP
                        })
                        .build(window, cx)
                    })
                    .debug_selector(|| "jobs-toggle".to_owned())
                    .children(jobs.busy.then(|| {
                        div()
                            .flex_none()
                            .size(px(6.))
                            .rounded(px(3.))
                            .bg(color(t.accent))
                    }))
                    .child(div().min_w_0().truncate().child(jobs.summary.clone()))
                    .child(
                        div()
                            .flex_none()
                            .text_color(color(t.text_faint))
                            .child(if jobs_showing { "\u{25BE}" } else { "\u{25B8}" }),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.session
                            .update(cx, |session, cx| session.toggle_jobs(cx));
                    })),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(color(t.text_faint))
                    .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
            );

        // The jobs, while there is work and the list is unfolded.
        let jobs_list = jobs.showing.then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .px(px(14.))
                .pt(px(8.))
                .border_t_1()
                .border_color(color(t.border_soft))
                .text_size(px(t.scaled(11.5)))
                .children(jobs.rows.iter().zip(job_names.iter()).map(|(row, name)| {
                    let id = row.chat_id.clone();
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .debug_selector(move || format!("job-{id}"))
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_color(color(if row.queued {
                                            t.text_dim
                                        } else {
                                            t.text
                                        }))
                                        .child(name.clone()),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_color(color(if row.failed {
                                            t.danger
                                        } else {
                                            t.text_dim
                                        }))
                                        .child(row.detail.clone()),
                                ),
                        )
                        // A bar under work in hand: part of it lit while
                        // messages are fetched, plain grey for a chat that
                        // waits, so a long queue does not look like a
                        // hundred downloads. None once it is over.
                        .children((!row.done).then(|| {
                            let bar = div().h(px(2.)).rounded(px(1.));
                            if row.queued {
                                bar.bg(color(t.border))
                            } else {
                                bar.bg(color(t.accent_soft)).child(
                                    div().h_full().w(gpui::relative(0.4)).bg(color(t.accent)),
                                )
                            }
                        }))
                }))
                .children((jobs.more > 0).then(|| {
                    div()
                        .text_color(color(t.text_faint))
                        .child(format!("and {} more", jobs.more))
                }))
        });

        // One chip for each network, when there is more than one to
        // choose between. A click on the chosen one shows all again.
        let network_chips = (self.filters_open && self.networks.len() > 1).then(|| {
            div()
                .flex()
                .flex_wrap()
                .gap(px(5.))
                .px(px(12.))
                .pb(px(8.))
                .children(self.networks.iter().enumerate().map(|(ix, network)| {
                    let active = self.network.as_deref() == Some(network.as_str());
                    let (name, chosen) = (network.clone(), network.clone());
                    div()
                        .id(("network-chip", ix))
                        .debug_selector(move || format!("network-chip-{name}"))
                        .px(px(9.))
                        .py(px(3.))
                        .rounded(px(999.))
                        .border_1()
                        .text_size(px(t.scaled(11.5)))
                        .cursor_pointer()
                        .border_color(color(if active { t.accent } else { t.border }))
                        .text_color(color(if active { t.accent } else { t.text_dim }))
                        .when_active(active, color(t.accent_soft))
                        .tooltip(|window, cx| Tooltip::new(NETWORKS_TIP).build(window, cx))
                        .child(network.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let next = (this.network.as_deref() != Some(chosen.as_str()))
                                .then(|| chosen.clone());
                            this.set_network(next, cx);
                        }))
                }))
        });
        let row_menu = self.row_menu.clone().and_then(|(id, at)| {
            let session = self.session.read(cx);
            let chat = session.state().chat(&id)?;
            let panel = div()
                .p(px(5.))
                .rounded(px(8.))
                .bg(color(t.bg_elev))
                .border_1()
                .border_color(color(t.border))
                .text_color(color(t.text))
                .text_size(px(t.scaled(13.)))
                .min_w(px(t.scaled(190.)))
                .occlude()
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                })
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.close_row_menu(cx);
                }))
                .children(
                    row_menu(session.state(), chat, session.chat_notify(&chat.id))
                        .into_iter()
                        .enumerate()
                        .map(|(n, (label, action))| {
                            div()
                                .id(("row-menu", n))
                                .debug_selector(move || format!("row-menu-{n}"))
                                .px(px(10.))
                                .py(px(5.))
                                .rounded(px(5.))
                                .cursor_pointer()
                                .hover(|style| style.bg(color(t.bg_hover)))
                                .child(label)
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.choose_row(action, cx)),
                                )
                        }),
                );
            Some(
                gpui::deferred(
                    gpui::anchored()
                        .position(at)
                        .snap_to_window_with_margin(px(8.))
                        .child(panel),
                )
                .with_priority(1),
            )
        });

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(color(t.bg_elev))
            .child(header)
            .children(search_row)
            .children(self.filters_open.then_some(chips))
            .children(network_chips)
            .children(filter_row)
            .child(list)
            .children(jobs_list)
            .child(footer)
            .children(row_menu)
    }
}

/// The place of result `index` among the children of the results list,
/// which also holds the summary line and a heading over each kind.
fn result_child(rows: &[ResultRow], index: usize) -> usize {
    let chats = rows
        .iter()
        .filter(|row| matches!(row, ResultRow::Chat(_)))
        .count();
    let headings = if index < chats {
        1
    } else {
        1 + usize::from(chats > 0)
    };
    1 + headings + index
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
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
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
    fn the_chat_list_scrolls_with_the_right_button_held(cx: &mut TestAppContext) {
        let f = Fixture::signed_in_with_chats(cx, 150);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        cx.update(gpui_component::init);
        let window = cx.add_window({
            let session = session.clone();
            move |_, cx| Sidebar::new(session, avatars, cx)
        });
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 150);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        let list = vcx
            .debug_bounds("chat-list-frame")
            .expect("the list's frame");
        let offset = |vcx: &mut gpui::VisualTestContext| {
            use gpui_component::scroll::ScrollbarHandle;
            window
                .read_with(vcx, |sidebar, _| f32::from(sidebar.scroll.offset().y))
                .unwrap()
        };
        assert_eq!(offset(&mut vcx), 0.0);
        let none = gpui::Modifiers::default();
        let right = gpui::MouseButton::Right;
        let from = list.center();
        // The pointer goes up by 150: the list shows what is further down.
        let to = gpui::point(from.x, from.y - px(150.));
        vcx.simulate_mouse_down(from, right, none);
        vcx.simulate_mouse_move(to, Some(right), none);
        draw(&mut vcx);
        assert_eq!(offset(&mut vcx), -150.0);
        // The drag goes on when the pointer has left the list.
        let outside = gpui::point(from.x, list.origin.y - px(20.));
        vcx.simulate_mouse_move(outside, Some(right), none);
        draw(&mut vcx);
        assert_eq!(
            offset(&mut vcx),
            f32::from(outside.y - from.y),
            "followed outside the list"
        );
        // Back down past where it began: the list stops at its top.
        let below = gpui::point(from.x, from.y + px(80.));
        vcx.simulate_mouse_move(below, Some(right), none);
        vcx.simulate_mouse_up(below, right, none);
        draw(&mut vcx);
        assert_eq!(offset(&mut vcx), 0.0);
        // With the button up, moving the pointer scrolls nothing.
        vcx.simulate_mouse_move(to, None, none);
        draw(&mut vcx);
        assert_eq!(offset(&mut vcx), 0.0);

        // Set to go against the pointer at double speed: the pointer down
        // by 50 shows what is 100 further down.
        vcx.update(|_, cx| {
            let settings = bb_core::settings::Settings {
                drag_scroll_reversed: true,
                drag_scroll_speed: 2.0,
                ..Default::default()
            };
            crate::ui::scroll::sync(&settings, cx);
        });
        let down = gpui::point(from.x, from.y + px(50.));
        vcx.simulate_mouse_down(from, right, none);
        vcx.simulate_mouse_move(down, Some(right), none);
        draw(&mut vcx);
        vcx.simulate_mouse_up(down, right, none);
        draw(&mut vcx);
        assert_eq!(offset(&mut vcx), -100.0);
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

    #[gpui::test]
    fn a_right_click_on_a_chat_opens_its_menu(cx: &mut TestAppContext) {
        let (_f, session, window) = opened(cx);
        cx.update(gpui_component::init);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        let row = vcx.debug_bounds("chat-row-c2").expect("the chat's row");
        let none = gpui::Modifiers::default();
        let right = gpui::MouseButton::Right;
        vcx.simulate_mouse_down(row.center(), right, none);
        vcx.simulate_mouse_up(row.center(), right, none);
        draw(&mut vcx);
        assert_eq!(
            window
                .read_with(&vcx, |sidebar, _| sidebar.row_menu().map(str::to_owned))
                .unwrap()
                .as_deref(),
            Some("c2")
        );
        // The chat was not opened by that.
        assert_eq!(
            session.read_with(&vcx, |s, _| s.active_chat().map(str::to_owned)),
            None
        );
        let pin = vcx.debug_bounds("row-menu-0").expect("the first entry");
        vcx.simulate_click(pin.center(), none);
        draw(&mut vcx);
        assert!(session.read_with(&vcx, |s, _| {
            s.state()
                .chat("c2")
                .is_some_and(|chat| s.state().is_pinned(chat))
        }));
        assert_eq!(
            window
                .read_with(&vcx, |sidebar, _| sidebar.row_menu().map(str::to_owned))
                .unwrap(),
            None
        );
        assert!(vcx.debug_bounds("row-menu-0").is_none());

        // A press beside the menu closes it and does nothing else.
        vcx.simulate_mouse_down(row.center(), right, none);
        vcx.simulate_mouse_up(row.center(), right, none);
        draw(&mut vcx);
        assert!(vcx.debug_bounds("row-menu-0").is_some());
        window
            .update(&mut vcx, |sidebar, _, cx| sidebar.close_row_menu(cx))
            .unwrap();
        draw(&mut vcx);
        assert!(vcx.debug_bounds("row-menu-0").is_none());
    }

    #[gpui::test]
    fn a_row_menu_goes_with_its_chat_and_frees_the_keys(cx: &mut TestAppContext) {
        let (f, session, window) = opened(cx);
        cx.update(gpui_component::init);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.run_until_parked();
        window
            .update(&mut vcx, |sidebar, _, cx| {
                sidebar.open_row_menu("c2", gpui::point(px(40.), px(40.)), cx)
            })
            .unwrap();
        assert!(session.read_with(&vcx, |s, _| s.menu_open()));
        // The chat is archived somewhere else and leaves the list.
        f.fake.seed_chat(
            serde_json::json!({"id": "c2", "title": "Team chat", "type": "group",
            "isArchived": true}),
        );
        session.update(&mut vcx, |s, cx| s.load_chats(cx));
        until(&mut vcx, &session, |s| {
            s.state().chat("c2").is_some_and(|chat| chat.is_archived)
        });
        vcx.run_until_parked();
        assert_eq!(
            window
                .read_with(&vcx, |sidebar, _| sidebar.row_menu().map(str::to_owned))
                .unwrap(),
            None
        );
        assert!(!session.read_with(&vcx, |s, _| s.menu_open()));
    }

    #[gpui::test]
    fn a_rows_words_fit_in_the_row_at_every_text_size(cx: &mut TestAppContext) {
        let (_f, session, window) = opened(cx);
        cx.update(gpui_component::init);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        for (scale, compact) in [
            (1.0, false),
            (1.3, false),
            (1.6, false),
            (1.0, true),
            (1.3, true),
        ] {
            vcx.update(|_, cx| {
                let settings = bb_core::settings::Settings {
                    compact_density: compact,
                    text_scale: scale,
                    ..session.read(cx).settings().clone()
                };
                crate::ui::theme::sync(&settings, true, cx);
            });
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                window.refresh();
                let _ = window.draw(cx);
            });
            let list = vcx.debug_bounds("chat-list-frame").expect("the list");
            for id in ["c1", "c2"] {
                let row = vcx
                    .debug_bounds(Box::leak(format!("chat-row-{id}").into_boxed_str()))
                    .expect("a row");
                let words = vcx
                    .debug_bounds(Box::leak(format!("chat-words-{id}").into_boxed_str()))
                    .expect("its words");
                assert!(
                    row.top() >= list.top()
                        && words.top() >= row.top()
                        && words.bottom() <= row.bottom(),
                    "scale {scale}, compact {compact}, {id}: list from {:?}, row {:?} to {:?}, words {:?} to {:?}",
                    list.top(),
                    row.top(),
                    row.bottom(),
                    words.top(),
                    words.bottom()
                );
            }
        }
    }

    #[gpui::test]
    fn compact_rows_are_lower(cx: &mut TestAppContext) {
        let (_f, session, window) = opened(cx);
        cx.update(gpui_component::init);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let height = |vcx: &mut gpui::VisualTestContext, compact: bool| {
            vcx.update(|_, cx| {
                let settings = bb_core::settings::Settings {
                    compact_density: compact,
                    ..session.read(cx).settings().clone()
                };
                crate::ui::theme::sync(&settings, true, cx);
            });
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                window.refresh();
                let _ = window.draw(cx);
            });
            vcx.debug_bounds("chat-row-c1").expect("a row").size.height
        };
        assert_eq!(height(&mut vcx, false), px(ROW_HEIGHT));
        assert_eq!(height(&mut vcx, true), px(COMPACT_ROW_HEIGHT));
    }

    #[gpui::test]
    fn closing_the_row_of_filters_shows_every_network_again(cx: &mut TestAppContext) {
        let (f, session, window) = opened(cx);
        f.fake.seed_chat(
            serde_json::json!({"id": "w1", "title": "On WhatsApp", "type": "single",
            "network": "WhatsApp"}),
        );
        session.update(cx, |s, cx| s.load_chats(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 3);
        cx.run_until_parked();
        window
            .update(cx, |sidebar, _, cx| {
                sidebar.show_filters(cx);
                sidebar.set_network(Some("WhatsApp".to_owned()), cx);
                assert_eq!(sidebar.rows().len(), 1);
                // The button that opened the row closes it.
                sidebar.toggle_filters(cx);
                assert!(!sidebar.filters_open());
                assert_eq!(sidebar.network(), None);
                assert_eq!(sidebar.rows().len(), 3);
            })
            .unwrap();
    }

    #[gpui::test]
    fn the_list_is_held_to_one_network_by_its_chip(cx: &mut TestAppContext) {
        let (f, session, window) = opened(cx);
        f.fake.seed_chat(
            serde_json::json!({"id": "w1", "title": "On WhatsApp", "type": "single",
            "network": "WhatsApp"}),
        );
        f.fake.seed_chat(
            serde_json::json!({"id": "s1", "title": "On Signal", "type": "single",
            "network": "Signal"}),
        );
        session.update(cx, |s, cx| s.load_chats(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 4);
        cx.run_until_parked();
        cx.update(gpui_component::init);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        window
            .update(&mut vcx, |sidebar, _, cx| sidebar.show_filters(cx))
            .unwrap();
        draw(&mut vcx);
        let chip = vcx
            .debug_bounds("network-chip-WhatsApp")
            .expect("a chip for the network");
        vcx.simulate_click(chip.center(), gpui::Modifiers::default());
        draw(&mut vcx);
        let shown = |vcx: &mut gpui::VisualTestContext| -> Vec<String> {
            window
                .read_with(vcx, |sidebar, _| {
                    sidebar.rows().iter().map(|r| r.network.clone()).collect()
                })
                .unwrap()
        };
        assert!(!shown(&mut vcx).is_empty());
        assert!(shown(&mut vcx).iter().all(|network| network == "WhatsApp"));
        // A second click on the chip shows every network again.
        vcx.simulate_click(chip.center(), gpui::Modifiers::default());
        draw(&mut vcx);
        assert_eq!(shown(&mut vcx).len(), 4);
    }

    #[gpui::test]
    fn the_search_waits_for_typing_to_stop_and_a_result_opens_its_chat(cx: &mut TestAppContext) {
        let (f, session, window) = opened(cx);
        f.fake.seed_messages(
            "c2",
            vec![
                serde_json::json!({"id": "w1", "chatID": "c2", "text": "the team meets at 5",
                "senderName": "Ana", "timestamp": "2026-12-11T09:00:00Z"}),
            ],
        );
        let search = window
            .read_with(cx, |sidebar, _| sidebar.search().clone())
            .unwrap();
        window
            .update(cx, |sidebar, window, cx| {
                sidebar.open_search(window, cx);
                sidebar.search_typed("te", cx);
                sidebar.search_typed("team", cx);
            })
            .unwrap();
        assert!(search.read_with(cx, |s, _| s.is_open() && s.query().is_empty()));
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(200));
        cx.run_until_parked();
        assert_eq!(search.read_with(cx, |s, _| s.query().to_owned()), "");
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(200));
        cx.run_until_parked();
        assert_eq!(search.read_with(cx, |s, _| s.query().to_owned()), "team");
        until(cx, &search, |s| !s.searching());
        // Only "team" was asked for, not "te".
        assert_eq!(f.fake.requests_to("/v1/chats/search").len(), 1);
        let rows = search.read_with(cx, |s, _| s.rows().to_vec());
        assert_eq!(rows[0], ResultRow::Chat("c2".into()));
        let hit = rows
            .iter()
            .position(|row| matches!(row, ResultRow::Message(hit) if hit.id == "w1"))
            .expect("the message is found");
        window
            .update(cx, |sidebar, _, cx| sidebar.open_result(hit, cx))
            .unwrap();
        session.read_with(cx, |s, _| {
            assert_eq!(s.active_chat(), Some("c2"));
            assert_eq!(s.focus_message("c2"), Some("w1"));
        });
        window
            .update(cx, |sidebar, _, cx| sidebar.open_result(0, cx))
            .unwrap();
        assert_eq!(
            session.read_with(cx, |s, _| s.focus_message("c2").map(str::to_owned)),
            None
        );
        // Cancelling brings the chat list back.
        window
            .update(cx, |sidebar, _, cx| sidebar.cancel_search(cx))
            .unwrap();
        assert!(!search.read_with(cx, |s, _| s.active()));
        assert_eq!(ids(&window, cx), ["c1", "c2"]);
    }

    #[gpui::test]
    fn the_jobs_panel_lists_the_sync_and_its_caret_folds_the_list(cx: &mut TestAppContext) {
        use bb_core::history::sync::{Job, JobKind, JobState};
        let (_f, session, window) = opened(cx);
        cx.update(gpui_component::init);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        // Nothing going on: the summary is there, and no rows.
        assert!(vcx.debug_bounds("jobs-toggle").is_some());
        assert!(vcx.debug_bounds("job-c2").is_none());
        session.update(&mut vcx, |s, cx| {
            s.on_sync(
                Job {
                    chat_id: "c2".to_owned(),
                    state: JobState::Backfilling,
                    kind: JobKind::Sync,
                    pages: 3,
                    fetched: 120,
                    walked: true,
                    complete: false,
                    stalled: false,
                    tombstoned: 0,
                    recent: false,
                    error: None,
                    started_at: 0,
                    updated_at: 0,
                },
                cx,
            )
        });
        draw(&mut vcx);
        assert!(vcx.debug_bounds("job-c2").is_some(), "a row for the chat");
        let caret = vcx.debug_bounds("jobs-toggle").unwrap();
        vcx.simulate_click(caret.center(), gpui::Modifiers::default());
        draw(&mut vcx);
        assert!(vcx.debug_bounds("job-c2").is_none(), "folded");
        vcx.simulate_click(caret.center(), gpui::Modifiers::default());
        draw(&mut vcx);
        assert!(vcx.debug_bounds("job-c2").is_some(), "unfolded");
    }

    #[gpui::test]
    fn the_heading_has_a_mark_all_read_button_when_it_would_do_something(cx: &mut TestAppContext) {
        let (_f, session, window) = opened(cx);
        cx.update(gpui_component::init);
        session.update(cx, |s, cx| {
            for id in ["c1", "c2"] {
                s.state_mut(cx)
                    .upsert_chat(&serde_json::json!({"id": id, "unreadCount": 0}));
            }
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        // Each chat's picture carries its network's badge.
        assert!(vcx.debug_bounds("net-badge-c1").is_some());
        // Nothing unread: no button.
        assert!(vcx.debug_bounds("mark-all-read").is_none());
        session.update(&mut vcx, |s, cx| {
            s.state_mut(cx)
                .upsert_chat(&serde_json::json!({"id": "c2", "unreadCount": 3}));
            cx.notify();
        });
        draw(&mut vcx);
        let button = vcx.debug_bounds("mark-all-read").expect("the button");
        vcx.simulate_click(button.center(), gpui::Modifiers::default());
        draw(&mut vcx);
        assert!(vcx.debug_bounds("mark-all-read").is_none());
        assert!(!session.read_with(&vcx, |s, _| s.anything_unread()));
    }

    #[gpui::test]
    fn the_chats_stay_listed_under_the_open_menu_and_the_heading_is_whole(cx: &mut TestAppContext) {
        let (_f, _session, window) = opened(cx);
        cx.update(gpui_component::init);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        assert!(vcx.debug_bounds("chat-row-c1").is_some());
        window
            .update(&mut vcx, |sidebar, _, cx| {
                sidebar.show_filters(cx);
                sidebar.toggle_view_menu(cx);
            })
            .unwrap();
        draw(&mut vcx);
        assert!(vcx.debug_bounds("view-menu-Inbox").is_some());
        assert!(
            vcx.debug_bounds("chat-row-c1").is_some(),
            "the list is gone"
        );
    }

    /// With large text the heading and the buttons do not fit side by
    /// side in a list of the usual width. The heading keeps its width
    /// and the buttons go under it.
    #[gpui::test]
    fn the_heading_is_never_cut_short(cx: &mut TestAppContext) {
        let (_f, _session, window) = opened(cx);
        cx.update(gpui_component::init);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        let usual = vcx.debug_bounds("view-heading").expect("the heading");
        let buttons = vcx.debug_bounds("header-buttons").expect("the buttons");
        // Side by side at the usual text size.
        assert!(buttons.top() < usual.bottom());
        // A list too narrow for both, as large text makes the usual one.
        vcx.simulate_resize(gpui::size(px(200.), px(700.)));
        window
            .update(&mut vcx, |sidebar, _, cx| {
                sidebar.set_view(View::Archive, cx)
            })
            .unwrap();
        draw(&mut vcx);
        let heading = vcx.debug_bounds("view-heading").expect("the heading");
        let buttons = vcx.debug_bounds("header-buttons").expect("the buttons");
        // Wider than "Inbox" was, for the longer word: not held to what
        // the buttons left over.
        assert!(
            heading.size.width > usual.size.width,
            "{heading:?} {usual:?}"
        );
        // The buttons are under it, inside the list.
        assert!(buttons.top() >= heading.bottom(), "{buttons:?} {heading:?}");
        assert!(buttons.right() <= px(200.));
    }

    #[gpui::test]
    fn the_heading_opens_a_menu_of_views_and_the_filter_button_shows_the_filters(
        cx: &mut TestAppContext,
    ) {
        let (_f, _session, window) = opened(cx);
        cx.update(gpui_component::init);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        let view = |vcx: &mut gpui::VisualTestContext| {
            window.read_with(vcx, |sidebar, _| sidebar.view()).unwrap()
        };
        draw(&mut vcx);
        // The filters are away until they are asked for.
        assert!(vcx.debug_bounds("chip-Unread").is_none());
        let filters = vcx.debug_bounds("toggle-filters").expect("a filter button");
        vcx.simulate_click(filters.center(), gpui::Modifiers::default());
        draw(&mut vcx);
        // Shown, and moved on to the next filter, as in the Electron app.
        assert!(vcx.debug_bounds("chip-Unread").is_some());
        assert_eq!(view(&mut vcx), View::Unread);
        let inbox = vcx.debug_bounds("chip-Inbox").expect("the Inbox filter");
        vcx.simulate_click(inbox.center(), gpui::Modifiers::default());
        draw(&mut vcx);
        assert_eq!(view(&mut vcx), View::Primary);
        // Hidden again: the filter stays as it is.
        vcx.simulate_click(filters.center(), gpui::Modifiers::default());
        draw(&mut vcx);
        assert!(vcx.debug_bounds("chip-Unread").is_none());
        assert_eq!(view(&mut vcx), View::Primary);

        // The heading is a menu of the views.
        assert!(vcx.debug_bounds("view-menu-Archive").is_none());
        let heading = vcx.debug_bounds("view-switch").expect("the heading");
        vcx.simulate_click(heading.center(), gpui::Modifiers::default());
        draw(&mut vcx);
        let archive = vcx.debug_bounds("view-menu-Archive").expect("the menu");
        vcx.simulate_click(archive.center(), gpui::Modifiers::default());
        draw(&mut vcx);
        assert_eq!(view(&mut vcx), View::Archive);
        assert!(
            vcx.debug_bounds("view-menu-Archive").is_none(),
            "the menu closed"
        );
        // A press beside the open menu closes it and changes nothing.
        vcx.simulate_click(heading.center(), gpui::Modifiers::default());
        draw(&mut vcx);
        assert!(vcx.debug_bounds("view-menu-Inbox").is_some());
        vcx.simulate_click(gpui::point(px(150.), px(400.)), gpui::Modifiers::default());
        draw(&mut vcx);
        assert!(vcx.debug_bounds("view-menu-Inbox").is_none());
        assert_eq!(view(&mut vcx), View::Archive);
    }
}
