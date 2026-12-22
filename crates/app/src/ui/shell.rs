//! The root view of the main window.

use crate::model::menu::{Mods, chat_step_for_keystroke, command_for_keystroke};
use crate::store::session::UpdateState;
use crate::ui::button::{Kind, button};
use crate::ui::menu_bar::MenuBar;
use crate::ui::settings::SettingsDialog;
use crate::ui::share::ShareDialog;
use bb_core::chat_filter::{KeyPress, is_filterable_key};
use gpui::{AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Window, div};
use gpui::{InteractiveElement, StatefulInteractiveElement, deferred, px};

use crate::store::avatars::Avatars;
use crate::store::session::{Phase, Session};
use crate::store::thread::ThreadStore;
use crate::ui::connect::ConnectScreen;
use crate::ui::main_layout::MainLayout;
use crate::ui::theme::{color, tokens};
use crate::ui::thread::ThreadView;

/// Which screen the window is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Showing {
    Starting,
    Connect,
    Main,
}

pub struct Shell {
    /// The scroll state of the two panels the shell draws itself.
    tools_scroll: crate::ui::scroll::Scrolled,
    members_scroll: crate::ui::scroll::Scrolled,
    shortcuts_scroll: crate::ui::scroll::Scrolled,
    session: Entity<Session>,
    connect: Entity<ConnectScreen>,
    main: Entity<MainLayout>,
    was_covered: bool,
    /// The filter box had the keyboard when a menu opened over it.
    filter_box_held: bool,
    /// The message box had the keyboard when a dialog or a menu opened
    /// over it, and gets it back when that closes.
    message_box_held: bool,
    menu: Entity<MenuBar>,
    /// The settings dialog, while it is open.
    settings: Option<Entity<SettingsDialog>>,
    /// The share dialog, while a message is being shared.
    share: Option<Entity<ShareDialog>>,
    /// The New chat dialog, while it is open.
    new_chat: Option<Entity<crate::ui::new_chat::NewChatDialog>>,
    go_to_date: Option<Entity<crate::ui::go_to_date::GoToDateDialog>>,
    insert: Option<Entity<crate::ui::insert::InsertDialog>>,
    starred: Option<Entity<crate::ui::starred::StarredDialog>>,
    focus: gpui::FocusHandle,
    thread: Entity<ThreadStore>,
    thread_view: Entity<ThreadView>,
    avatars: Entity<Avatars>,
}

impl Shell {
    pub fn new(
        session: Entity<Session>,
        thread: Entity<ThreadStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let connect = cx.new(|cx| ConnectScreen::new(session.clone(), window, cx));
        let avatars = cx.new(|cx| Avatars::new(session.read(cx).backend().clone(), cx));
        let main = cx.new(|cx| MainLayout::new(session.clone(), avatars.clone(), cx));
        let thread_view = cx.new(|cx| {
            ThreadView::new(thread.clone(), session.clone(), avatars.clone(), window, cx)
        });
        main.update(cx, |main, cx| {
            main.set_thread(thread_view.clone().into(), cx)
        });
        // The theme follows the settings and the system. It is applied here
        // as well as at start-up because building the window's root sets the
        // component library's own colours.
        crate::ui::theme::sync(&session.read(cx).settings().clone(), true, cx);
        crate::ui::scroll::sync(&session.read(cx).settings().clone(), cx);
        cx.observe_in(&session, window, |this, session, window, cx| {
            // The unread count on the taskbar button follows the chats.
            session.update(cx, |session, cx| session.sync_taskbar(cx));
            // A clicked notification asks for the message box.
            // Not under an open dialog: the keyboard stays in it.
            if session.update(cx, |session, _| session.take_composer_focus())
                && !session.read(cx).covered()
            {
                this.thread_view
                    .update(cx, |view, cx| view.focus_box(window, cx));
            }
            // The New chat dialog lives as long as the session says it is
            // open.
            match (session.read(cx).new_chat_open(), this.new_chat.is_some()) {
                (true, false) => {
                    let (session, avatars) = (session.clone(), this.avatars.clone());
                    this.new_chat = Some(cx.new(|cx| {
                        crate::ui::new_chat::NewChatDialog::new(session, avatars, window, cx)
                    }));
                }
                (false, true) => {
                    this.new_chat = None;
                    window.focus(&this.focus, cx);
                }
                _ => {}
            }
            // So does the dialog that asks for a day.
            match (session.read(cx).date_open(), this.go_to_date.is_some()) {
                (true, false) => {
                    let (session, thread) = (session.clone(), this.thread.clone());
                    this.go_to_date = Some(cx.new(|cx| {
                        crate::ui::go_to_date::GoToDateDialog::new(session, thread, window, cx)
                    }));
                }
                (false, true) => {
                    this.go_to_date = None;
                    this.thread_view
                        .update(cx, |view, cx| view.focus_box(window, cx));
                }
                _ => {}
            }
            // So does the list of starred messages.
            match (session.read(cx).starred_open(), this.starred.is_some()) {
                (true, false) => {
                    let session = session.clone();
                    this.starred = Some(
                        cx.new(|cx| crate::ui::starred::StarredDialog::new(session, window, cx)),
                    );
                }
                (false, true) => {
                    this.starred = None;
                    this.thread_view
                        .update(cx, |view, cx| view.focus_box(window, cx));
                }
                _ => {}
            }
            // A list asked for a chat to be opened at a message.
            if let Some((chat_id, message_id)) =
                session.update(cx, |session, _| session.take_jump())
            {
                this.thread.update(cx, |thread, cx| {
                    thread.open(&chat_id, cx);
                    thread.go_to(&message_id, cx);
                });
            }
            // So does the dialog that puts something in the message box.
            match (session.read(cx).insert_open(), this.insert.is_some()) {
                (Some(kind), false) => {
                    let session = session.clone();
                    let box_text = this.thread_view.read(cx).composer_text(cx);
                    this.insert = Some(cx.new(|cx| {
                        crate::ui::insert::InsertDialog::new(session, kind, box_text, window, cx)
                    }));
                }
                (None, true) => {
                    this.insert = None;
                    // What was chosen goes in where the caret is.
                    match session.update(cx, |session, _| session.take_insert()) {
                        Some(text) => this
                            .thread_view
                            .update(cx, |view, cx| view.insert_emoji(&text, window, cx)),
                        None => this
                            .thread_view
                            .update(cx, |view, cx| view.focus_box(window, cx)),
                    }
                }
                _ => {}
            }
            // The share dialog lives as long as the session says a
            // message is being shared.
            match (session.read(cx).share().cloned(), this.share.is_some()) {
                (Some((message, source)), false) => {
                    let session = session.clone();
                    this.share =
                        Some(cx.new(|cx| ShareDialog::new(session, message, source, window, cx)));
                }
                (None, true) => {
                    this.share = None;
                    window.focus(&this.focus, cx);
                }
                _ => {}
            }
            // A dialog or a menu opened over the filter box: the keyboard
            // leaves the box, or typing would change the list behind it.
            let covered = session.read(cx).covered();
            if covered && !this.was_covered {
                let sidebar = this.main.read(cx).sidebar().clone();
                // The menu of views does not stay open under a dialog.
                sidebar.update(cx, |sidebar, cx| {
                    sidebar.close_view_menu(cx);
                });
                if sidebar.read(cx).filter_box_focused(window, cx) {
                    // Under a menu the box gets the keyboard back when
                    // the menu closes; under a dialog it does not.
                    this.filter_box_held = session.read(cx).menu_open();
                    window.focus(&this.focus, cx);
                }
                // The same for the message box, or what is typed with a
                // dialog open would go into the message behind it. It gets
                // the keyboard back after a dialog too: the message is
                // what the person was writing.
                if this.thread_view.read(cx).composer_focused(window, cx) {
                    this.message_box_held = true;
                    window.focus(&this.focus, cx);
                }
                // The search box of the conversation gives the keyboard up
                // too. It does not get it back by itself.
                if this.thread_view.read(cx).search_box_focused(window, cx) {
                    window.focus(&this.focus, cx);
                }
            }
            // Given back only while the shell still has the keyboard. A
            // press that closed the menu may have put it somewhere else,
            // and there it stays.
            let free = this.focus.is_focused(window);
            if !covered && std::mem::take(&mut this.message_box_held) && free {
                let view = this.thread_view.clone();
                view.update(cx, |view, cx| view.focus_box(window, cx));
            }
            if !covered && std::mem::take(&mut this.filter_box_held) && free {
                let sidebar = this.main.read(cx).sidebar().clone();
                sidebar.update(cx, |sidebar, cx| sidebar.focus_filter_box(window, cx));
            }
            this.was_covered = covered;
            // A menu command that needs the window. After the keyboard is
            // back where it was: the Edit menu works on the box it is in.
            if let Some(command) = session.update(cx, |session, _| session.take_window_command()) {
                this.window_command(command, window, cx);
            }
            // The helper has the update and waits for the app to go.
            if session.update(cx, |session, _| session.take_quit()) {
                crate::ui::menu_bar::run(&session, crate::model::menu::Command::Quit, cx);
            }
            let settings = session.read(cx).settings().clone();
            crate::ui::theme::sync(&settings, false, cx);
            crate::ui::scroll::sync(&settings, cx);
            // The dialog is built when it opens, so it starts from the
            // settings as they are then.
            match (session.read(cx).settings_open(), this.settings.is_some()) {
                (true, false) => {
                    let session = session.clone();
                    this.settings = Some(cx.new(|cx| SettingsDialog::new(session, cx)));
                }
                (false, true) => this.settings = None,
                _ => {}
            }
            cx.notify();
        })
        .detach();
        cx.observe_window_appearance(window, |this, _, cx| {
            let settings = this.session.read(cx).settings().clone();
            crate::ui::theme::sync(&settings, true, cx);
        })
        .detach();
        // Coming back to the window marks the open chat read and reads a
        // stale chat list again.
        // The window may open without coming to the front; activation is
        // only reported when it changes.
        let active = window.is_window_active();
        session.update(cx, |session, cx| session.set_window_active(active, cx));
        cx.observe_window_activation(window, |this, window, cx| {
            let active = window.is_window_active();
            this.session.update(cx, |session, cx| {
                session.set_window_active(active, cx);
                if active {
                    session.refresh_inbox_if_stale(chrono::Utc::now().timestamp_millis(), cx);
                }
            });
        })
        .detach();
        // Where the window is, kept for the next run.
        cx.observe_window_bounds(window, |this, window, cx| {
            let state = crate::ui::window::state_of(window);
            this.session
                .update(cx, |session, cx| session.window_moved(state, cx));
            // A docked results window goes along.
            crate::ui::results::main_moved(crate::ui::window::rect_of(window.bounds()), cx);
        })
        .detach();
        let menu = cx.new(|cx| MenuBar::new(session.clone(), cx));
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // When the focused view goes away (a chat closes, the sign-in
        // box is replaced), the keys come back here.
        cx.on_focus_lost(window, |this, window, cx| window.focus(&this.focus, cx))
            .detach();
        Shell {
            session,
            connect,
            main,
            was_covered: false,
            filter_box_held: false,
            message_box_held: false,
            menu,
            settings: None,
            share: None,
            new_chat: None,
            go_to_date: None,
            insert: None,
            starred: None,
            tools_scroll: crate::ui::scroll::Scrolled::default(),
            members_scroll: crate::ui::scroll::Scrolled::default(),
            shortcuts_scroll: crate::ui::scroll::Scrolled::default(),
            avatars,
            focus,
            thread,
            thread_view,
        }
    }

    pub fn thread_view(&self) -> &Entity<ThreadView> {
        &self.thread_view
    }

    pub fn menu(&self) -> &Entity<MenuBar> {
        &self.menu
    }

    pub fn starred_dialog(&self) -> Option<&Entity<crate::ui::starred::StarredDialog>> {
        self.starred.as_ref()
    }

    pub fn insert_dialog(&self) -> Option<&Entity<crate::ui::insert::InsertDialog>> {
        self.insert.as_ref()
    }

    pub fn go_to_date_dialog(&self) -> Option<&Entity<crate::ui::go_to_date::GoToDateDialog>> {
        self.go_to_date.as_ref()
    }

    pub fn new_chat_dialog(&self) -> Option<&Entity<crate::ui::new_chat::NewChatDialog>> {
        self.new_chat.as_ref()
    }

    pub fn share_dialog(&self) -> Option<&Entity<ShareDialog>> {
        self.share.as_ref()
    }

    pub fn settings_dialog(&self) -> Option<&Entity<SettingsDialog>> {
        self.settings.as_ref()
    }

    /// Does what a key means: a menu command, or Escape closing whatever
    /// is open on top.
    pub fn key(&mut self, key: &str, mods: Mods, cx: &mut Context<Self>) -> bool {
        // Any key closes the menu of views, as in the Electron app. Escape
        // does only that; another key goes on to do what it does.
        let sidebar = self.main.read(cx).sidebar().clone();
        if sidebar.update(cx, |sidebar, cx| sidebar.close_view_menu(cx)) && key == "escape" {
            return true;
        }
        if key == "escape" {
            if self.menu.read(cx).open().is_some() {
                self.menu.update(cx, |menu, cx| menu.close(cx));
                return true;
            }
            if let Some(share) = self.share.clone() {
                share.update(cx, |share, cx| share.cancel(cx));
                return true;
            }
            if self.session.read(cx).tools().is_some() {
                self.session
                    .update(cx, |session, cx| session.close_tools(cx));
                return true;
            }
            if self.session.read(cx).new_chat_open() {
                self.session
                    .update(cx, |session, cx| session.close_new_chat(cx));
                return true;
            }
            if self.session.read(cx).date_open() {
                self.session
                    .update(cx, |session, cx| session.close_go_to_date(cx));
                return true;
            }
            if self.session.read(cx).insert_open().is_some() {
                self.session
                    .update(cx, |session, cx| session.close_insert(cx));
                return true;
            }
            if self.session.read(cx).starred_open() {
                self.session
                    .update(cx, |session, cx| session.close_starred(cx));
                return true;
            }
            if self.session.read(cx).gallery().is_some() {
                self.session
                    .update(cx, |session, cx| session.close_gallery(cx));
                return true;
            }
            if self.session.read(cx).members().is_some() {
                self.session
                    .update(cx, |session, cx| session.close_members(cx));
                return true;
            }
            if self.session.read(cx).settings_open() {
                self.session
                    .update(cx, |session, cx| session.close_settings(cx));
                return true;
            }
            if self.session.read(cx).shortcuts_open() {
                self.session
                    .update(cx, |session, cx| session.close_shortcuts(cx));
                return true;
            }
            if sidebar.update(cx, |sidebar, cx| sidebar.close_row_menu(cx)) {
                return true;
            }
            // A search is taken back first, then a filter, then the chat.
            let sidebar = self.main.read(cx).sidebar().clone();
            if sidebar.read(cx).search().read(cx).active() {
                sidebar.update(cx, |sidebar, cx| sidebar.cancel_search(cx));
                return true;
            }
            if sidebar.read(cx).filter_box_open() {
                sidebar.update(cx, |sidebar, cx| sidebar.clear_filter(cx));
                return true;
            }
            // The conversation's search closes before the conversation,
            // wherever the keyboard is.
            if self
                .thread_view
                .update(cx, |view, cx| view.dismiss_search(cx))
            {
                return true;
            }
            if self.thread.read(cx).chat_id().is_some() {
                self.thread.update(cx, |thread, cx| thread.close(cx));
                return true;
            }
            return false;
        }
        // Alt with a digit gives a favourite reaction to the newest
        // message of the open chat, when nothing is open over it.
        if let Some(slot) = crate::model::quick_reactions::slot_for_keystroke(key, mods) {
            let session = self.session.read(cx);
            if session.phase() == crate::store::session::Phase::Main
                && !session.covered()
                && self.thread.read(cx).chat_id().is_some()
            {
                self.thread
                    .update(cx, |thread, cx| thread.react_quick(slot, cx));
                return true;
            }
            return false;
        }
        // Alt with an arrow goes through the chats, when they are what is
        // on screen and nothing is open over them.
        if let Some((back, unread_only)) = chat_step_for_keystroke(key, mods) {
            let session = self.session.read(cx);
            // Not while the search shows its results in the list's place.
            let listed = !sidebar.read(cx).search().read(cx).active();
            if session.phase() == crate::store::session::Phase::Main && !session.covered() && listed
            {
                sidebar.update(cx, |sidebar, cx| sidebar.step(back, unread_only, cx));
            }
            return true;
        }
        match command_for_keystroke(key, mods, cfg!(target_os = "macos")) {
            Some(command) => {
                crate::ui::menu_bar::run(&self.session, command, cx);
                true
            }
            None => false,
        }
    }

    pub fn sidebar(&self, cx: &gpui::App) -> Entity<crate::ui::sidebar::Sidebar> {
        self.main.read(cx).sidebar().clone()
    }

    /// Ctrl+K opens the search over chats and messages. Ctrl+F opens the
    /// search of the open conversation, or the same search when no chat is
    /// open.
    pub fn find_key(
        &mut self,
        key: &str,
        mods: Mods,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let primary = if cfg!(target_os = "macos") {
            mods.platform && !mods.control
        } else {
            mods.control && !mods.platform
        };
        let wanted = matches!(key, "k" | "f");
        if !wanted
            || !primary
            || mods.alt
            || mods.shift
            || self.showing(cx) != Showing::Main
            || self.session.read(cx).covered()
        {
            return false;
        }
        self.find(key == "f", window, cx);
        true
    }

    /// Does a menu command that needs the window.
    fn window_command(
        &mut self,
        command: crate::model::menu::Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::model::menu::Command;
        use gpui_component::input as text;
        match command {
            Command::FullScreen => window.toggle_fullscreen(),
            Command::Find | Command::Search => self.find(command == Command::Find, window, cx),
            Command::GoToChat => self.go_to_chat(window, cx),
            Command::GoToDate => self
                .session
                .update(cx, |session, cx| session.open_go_to_date(cx)),
            Command::QuickReplies => self.session.update(cx, |session, cx| {
                session.open_insert(crate::store::session::InsertKind::Replies, cx)
            }),
            Command::FindEmoji => self.session.update(cx, |session, cx| {
                session.open_insert(crate::store::session::InsertKind::Emoji, cx)
            }),
            Command::Starred => self
                .session
                .update(cx, |session, cx| session.open_starred(cx)),
            Command::Gallery => self
                .session
                .update(cx, |session, cx| session.open_gallery(None, cx)),
            // To the box the keyboard is in. With the keyboard anywhere
            // else these do nothing, as in any other app.
            Command::Undo => window.dispatch_action(Box::new(text::Undo), cx),
            Command::Redo => window.dispatch_action(Box::new(text::Redo), cx),
            Command::Cut => window.dispatch_action(Box::new(text::Cut), cx),
            Command::Copy => window.dispatch_action(Box::new(text::Copy), cx),
            Command::Paste => window.dispatch_action(Box::new(text::Paste), cx),
            Command::SelectAll => window.dispatch_action(Box::new(text::SelectAll), cx),
            _ => {}
        }
    }

    /// Opens a search: of the open chat when `on_screen` and a chat is
    /// open, else of chats and messages, in the list's box.
    fn find(&mut self, on_screen: bool, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        if self.showing(cx) != Showing::Main || session.covered() {
            return;
        }
        if on_screen && session.active_chat().is_some() {
            // With a chat open, Ctrl+F searches that conversation.
            self.thread_view
                .update(cx, |view, cx| view.open_search(window, cx));
            return;
        }
        let sidebar = self.main.read(cx).sidebar().clone();
        sidebar.update(cx, |sidebar, cx| sidebar.open_search(window, cx));
    }

    /// Opens the box that narrows the chat list by name, with the
    /// keyboard in it. Enter there opens the first chat left.
    fn go_to_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.showing(cx) != Showing::Main || self.session.read(cx).covered() {
            return;
        }
        let sidebar = self.main.read(cx).sidebar().clone();
        sidebar.update(cx, |sidebar, cx| {
            // The search owns the pane while it is open.
            sidebar.cancel_search(cx);
            sidebar.start_filter("", window, cx);
        });
    }

    /// A character typed with no chat open and the keyboard in no text
    /// box: it starts the quick filter over the chat list. True when the
    /// key was used.
    pub fn type_key(
        &mut self,
        typed: &str,
        mods: Mods,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Typing closes the menu of views first, like any key.
        let sidebar = self.main.read(cx).sidebar().clone();
        sidebar.update(cx, |sidebar, cx| {
            sidebar.close_view_menu(cx);
        });
        let press = KeyPress {
            key: typed,
            ctrl: mods.control,
            meta: mods.platform,
            alt: mods.alt,
            // A text box keeps its own keys: only keys that reach the
            // window itself start the filter.
            // The divider is no text box either.
            in_text_field: !(self.focus.is_focused(window)
                || self.main.read(cx).splitter_focused(window)),
        };
        let session = self.session.read(cx);
        // Space and Enter are not the start of a name.
        if typed.trim().is_empty()
            || !is_filterable_key(&press)
            || self.showing(cx) != Showing::Main
            || session.covered()
            || session.active_chat().is_some()
            // The search owns the pane while it has a question.
            || !self.main.read(cx).sidebar().read(cx).search().read(cx).query().is_empty()
        {
            return false;
        }
        let sidebar = self.main.read(cx).sidebar().clone();
        sidebar.update(cx, |sidebar, cx| sidebar.start_filter(typed, window, cx));
        true
    }

    /// The bar that tells of a newer build, or of what a check found.
    fn update_bar(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let t = tokens(cx);
        let session = self.session.read(cx);
        let mut text = session.update_banner()?;
        if let Some(percent) = session.update_percent() {
            text = format!("{text} {percent}%");
        }
        let page = match session.update() {
            UpdateState::Available(release) => Some(release.page_url.clone()),
            _ => None,
        };
        let (can_download, ready) = (session.can_install_update(), session.update_ready());
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .px(px(14.))
            .py(px(6.))
            .bg(color(t.accent_soft))
            .border_b_1()
            .border_color(color(t.border_soft))
            .text_size(px(t.scaled(12.5)))
            .child(div().flex_1().min_w_0().child(text))
            .children(can_download.then(|| {
                button(
                    "update-download",
                    "Download and install",
                    Kind::Primary,
                    false,
                    &t,
                )
                .debug_selector(|| "update-download".to_owned())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.session
                        .update(cx, |session, cx| session.download_update(cx));
                }))
            }))
            .children(ready.then(|| {
                button(
                    "update-install",
                    "Restart and install",
                    Kind::Primary,
                    false,
                    &t,
                )
                .debug_selector(|| "update-install".to_owned())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.session
                        .update(cx, |session, cx| session.install_update(cx));
                }))
            }))
            .children(page.map(|url| {
                button(
                    "update-open",
                    "Open the download page",
                    // The way to the update when this copy cannot fetch
                    // it, and a second way when it can.
                    if can_download {
                        Kind::Ghost
                    } else {
                        Kind::Primary
                    },
                    false,
                    &t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.session
                        .update(cx, |session, cx| session.open_external(&url, cx));
                }))
            }))
            .child(
                button("update-dismiss", "Dismiss", Kind::Ghost, false, &t).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.session
                            .update(cx, |session, cx| session.dismiss_update(cx));
                    },
                )),
            );
        Some(bar)
    }

    pub fn main(&self) -> &Entity<MainLayout> {
        &self.main
    }

    pub fn showing(&self, cx: &gpui::App) -> Showing {
        match self.session.read(cx).phase() {
            Phase::Starting => Showing::Starting,
            Phase::Connect => Showing::Connect,
            Phase::Main => Showing::Main,
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let root = div()
            .size_full()
            .bg(color(t.bg))
            .text_color(color(t.text))
            .text_size(gpui::px(t.scaled(14.0)));
        let root = root
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                let keys = &event.keystroke;
                let mods = Mods {
                    control: keys.modifiers.control,
                    alt: keys.modifiers.alt,
                    shift: keys.modifiers.shift,
                    platform: keys.modifiers.platform,
                };
                if this.key(&keys.key, mods, cx) {
                    cx.stop_propagation();
                    return;
                }
                if this.find_key(&keys.key, mods, window, cx) {
                    cx.stop_propagation();
                    return;
                }
                // What the key types, so that Shift+a starts with "A". A
                // key that types nothing by itself (a dead key, a key of
                // an input method) is left alone.
                if let Some(typed) = keys.key_char.clone()
                    && this.type_key(&typed, mods, window, cx)
                {
                    cx.stop_propagation();
                }
            }));
        let content = div().flex_1().min_h_0();
        let root = match self.showing(cx) {
            Showing::Starting => root.child(
                content
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(color(t.text_dim))
                    .child("Starting\u{2026}"),
            ),
            Showing::Connect => root
                .child(self.menu.clone())
                .children(self.update_bar(cx))
                .child(content.child(self.connect.clone())),
            Showing::Main => root
                .child(self.menu.clone())
                .children(self.update_bar(cx))
                .child(content.child(self.main.clone())),
        };
        // A toast sits over the bottom of the window until its time is up
        // or it is clicked.
        let toast = self.session.read(cx).toast().cloned();
        let root = root.children(toast.map(|toast| {
            deferred(
                div()
                    .absolute()
                    .bottom(px(26.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .id("toast")
                            .max_w(gpui::relative(0.8))
                            .px(px(14.))
                            .py(px(8.))
                            .rounded(px(8.))
                            .bg(color(t.bg_elev_2))
                            .border_1()
                            .border_color(color(if toast.error { t.danger } else { t.border }))
                            .text_color(color(t.text))
                            .text_size(px(t.scaled(13.)))
                            // It takes no clicks: what is under it, the
                            // message box for one, stays usable.
                            .child(toast.text),
                    ),
            )
            .with_priority(3)
        }));
        // The dialog is drawn over the window's content, on a dimmed
        // layer that takes the clicks meant for what is behind it.
        let root = root.children(self.share.clone().map(|dialog| {
            deferred(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::black().opacity(0.55))
                    .occlude()
                    .child(dialog),
            )
            .with_priority(1)
        }));
        let root = root.children(self.new_chat.clone().map(|dialog| {
            deferred(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::black().opacity(0.55))
                    .occlude()
                    // A click beside the dialog closes it.
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.session
                                .update(cx, |session, cx| session.close_new_chat(cx));
                        }),
                    )
                    .child(
                        div()
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation()
                            })
                            .child(dialog),
                    ),
            )
            .with_priority(1)
        }));
        let gallery = self
            .thread_view
            .update(cx, |view, cx| view.gallery_panel(cx));
        let root = root.children(gallery.map(|panel| {
            deferred(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::black().opacity(0.55))
                    .occlude()
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.session
                                .update(cx, |session, cx| session.close_gallery(cx));
                        }),
                    )
                    .child(
                        div()
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation()
                            })
                            .child(panel),
                    ),
            )
            .with_priority(1)
        }));
        let root = root.children(self.starred.clone().map(|dialog| {
            deferred(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::black().opacity(0.55))
                    .occlude()
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.session
                                .update(cx, |session, cx| session.close_starred(cx));
                        }),
                    )
                    .child(
                        div()
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation()
                            })
                            .child(dialog),
                    ),
            )
            .with_priority(1)
        }));
        let root = root.children(self.insert.clone().map(|dialog| {
            deferred(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::black().opacity(0.55))
                    .occlude()
                    // A click beside the dialog closes it.
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.session
                                .update(cx, |session, cx| session.close_insert(cx));
                        }),
                    )
                    .child(
                        div()
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation()
                            })
                            .child(dialog),
                    ),
            )
            .with_priority(1)
        }));
        let root = root.children(self.go_to_date.clone().map(|dialog| {
            deferred(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::black().opacity(0.55))
                    .occlude()
                    // A click beside the dialog closes it.
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.session
                                .update(cx, |session, cx| session.close_go_to_date(cx));
                        }),
                    )
                    .child(
                        div()
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation()
                            })
                            .child(dialog),
                    ),
            )
            .with_priority(1)
        }));
        // The list of MCP tools.
        let tools = crate::ui::mcp_tools::panel(&self.session, &self.tools_scroll, cx);
        let root = root.children(tools.map(|panel| {
            deferred(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::black().opacity(0.55))
                    .occlude()
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.session
                                .update(cx, |session, cx| session.close_tools(cx));
                        }),
                    )
                    .child(
                        div()
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation()
                            })
                            .child(panel),
                    ),
            )
            .with_priority(1)
        }));
        // The list of people, on the same kind of layer.
        let members =
            crate::ui::members::panel(&self.session, &self.avatars, &self.members_scroll, cx);
        let root = root.children(members.map(|panel| {
            deferred(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::black().opacity(0.55))
                    .occlude()
                    // A click beside the list closes it.
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.session
                                .update(cx, |session, cx| session.close_members(cx));
                        }),
                    )
                    .child(
                        div()
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation()
                            })
                            .child(panel),
                    ),
            )
            .with_priority(1)
        }));
        // The list of keys.
        let shortcuts = self.session.read(cx).shortcuts_open().then(|| {
            let session = self.session.clone();
            deferred(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::black().opacity(0.55))
                    .occlude()
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.session
                                .update(cx, |session, cx| session.close_shortcuts(cx));
                        }),
                    )
                    .child(
                        div()
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation()
                            })
                            .child(crate::ui::shortcuts::panel(
                                &session,
                                &self.shortcuts_scroll,
                                window.viewport_size().height * 0.86,
                                cx,
                            )),
                    ),
            )
            .with_priority(1)
        });
        let root = root.children(shortcuts);
        root.children(self.settings.clone().map(|dialog| {
            deferred(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::black().opacity(0.55))
                    .occlude()
                    .child(dialog),
            )
            .with_priority(1)
        }))
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::store::testing::{Fixture, until, until_true};

    #[gpui::test]
    fn the_shell_shows_the_connect_screen_until_signed_in(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window =
            cx.add_window(|window, cx| Shell::new(session.clone(), thread.clone(), window, cx));
        assert_eq!(
            window.read_with(cx, |shell, cx| shell.showing(cx)).unwrap(),
            Showing::Starting
        );
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.phase() == Phase::Connect);
        assert_eq!(
            window.read_with(cx, |shell, cx| shell.showing(cx)).unwrap(),
            Showing::Connect
        );
        let token = f.fake.token();
        session.update(cx, |s, cx| s.connect_with_token(token, cx));
        until(cx, &session, |s| s.phase() == Phase::Main);
        assert_eq!(
            window.read_with(cx, |shell, cx| shell.showing(cx)).unwrap(),
            Showing::Main
        );
    }

    #[gpui::test]
    fn a_clicked_notification_puts_the_keyboard_in_the_message_box(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window =
            cx.add_window(|window, cx| Shell::new(session.clone(), thread.clone(), window, cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        let in_box = |cx: &mut TestAppContext| {
            window
                .update(cx, |shell, window, cx| {
                    shell.thread_view().read(cx).composer_focused(window, cx)
                })
                .unwrap()
        };
        assert!(!in_box(cx));
        cx.update(|cx| crate::store::notifier::clicked("c2", &session, &thread, cx));
        cx.run_until_parked();
        assert!(in_box(cx));
        // The chat is open already and the keyboard is somewhere else: a
        // click still brings it to the box.
        window
            .update(cx, |shell, window, cx| window.focus(&shell.focus, cx))
            .unwrap();
        cx.run_until_parked();
        assert!(!in_box(cx));
        cx.update(|cx| crate::store::notifier::clicked("c2", &session, &thread, cx));
        cx.run_until_parked();
        assert!(in_box(cx));
        // The window was in the background at the click: once more when
        // it comes to the front.
        session.update(cx, |s, cx| s.set_window_active(false, cx));
        cx.update(|cx| crate::store::notifier::clicked("c2", &session, &thread, cx));
        cx.run_until_parked();
        window
            .update(cx, |shell, window, cx| window.focus(&shell.focus, cx))
            .unwrap();
        cx.run_until_parked();
        assert!(!in_box(cx));
        session.update(cx, |s, cx| s.set_window_active(true, cx));
        cx.run_until_parked();
        assert!(in_box(cx));
        assert_eq!(
            session.read_with(cx, |s, _| s.active_chat().map(str::to_owned)),
            Some("c2".to_owned())
        );
    }

    #[gpui::test]
    fn the_taskbar_badge_follows_the_chats(cx: &mut TestAppContext) {
        use std::cell::RefCell;
        use std::rc::Rc;
        struct Seen(RefCell<Vec<u32>>);
        impl crate::store::taskbar::Taskbar for Seen {
            fn badge(&self, count: u32, _: &mut gpui::App) {
                self.0.borrow_mut().push(count);
            }
            fn flash(&self, _: bool, _: &mut gpui::App) {}
        }
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let _window =
            cx.add_window(|window, cx| Shell::new(session.clone(), thread.clone(), window, cx));
        let seen = Rc::new(Seen(RefCell::new(Vec::new())));
        session.update(cx, |s, cx| s.set_taskbar(seen.clone(), cx));
        // Before the chats are read: nothing unread.
        assert_eq!(seen.0.borrow().as_slice(), [0]);
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        cx.run_until_parked();
        assert_eq!(seen.0.borrow().last(), Some(&2));
        session.update(cx, |s, cx| {
            s.state_mut(cx)
                .upsert_chat(&serde_json::json!({"id": "c1", "unreadCount": 9}));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(seen.0.borrow().last().is_some_and(|count| *count >= 9));
    }

    #[gpui::test]
    fn the_update_bar_downloads_then_restarts_at_a_click(cx: &mut TestAppContext) {
        use crate::store::updater::tests::FakeUpdater;
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window =
            cx.add_window(|window, cx| Shell::new(session.clone(), thread.clone(), window, cx));
        cx.update(gpui_component::init);
        let updater = FakeUpdater::new(Some(bb_core::update::Copy::Installed));
        let base = format!("{}/dl/", f.fake.base_url());
        let asset = |name: &str| serde_json::json!({"name": name, "browser_download_url": format!("{base}{name}")});
        f.fake.serve_json(
            "/releases",
            serde_json::json!([{"tag_name": "rust-v99.0.0", "assets": [
                asset("App-x64-setup.exe"), asset("App-x64-setup.exe.sha256")]}]),
        );
        // The checksum of "setup".
        f.fake
            .serve_bytes("/dl/App-x64-setup.exe", b"setup".to_vec());
        f.fake.serve_bytes(
            "/dl/App-x64-setup.exe.sha256",
            b"782d2c6ed0e7c9d1cb7aaba5e1f9ba9e1c0fe2ad4bb4de9a2a2fc4a1bbf6a2a3".to_vec(),
        );
        session.update(cx, |s, cx| {
            s.set_updater(updater.clone());
            s.set_update_source(format!("{}/releases", f.fake.base_url()), base.clone());
            s.start(cx);
        });
        until(cx, &session, |s| s.can_install_update());
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        assert!(vcx.debug_bounds("update-install").is_none());
        let download = vcx
            .debug_bounds("update-download")
            .expect("a download button");
        vcx.simulate_click(download.center(), gpui::Modifiers::default());
        until(&mut vcx, &session, |s| {
            !matches!(
                s.update(),
                crate::store::session::UpdateState::Downloading(_)
            )
        });
        draw(&mut vcx);
        // A wrong checksum was served: nothing to install, it says so, and
        // the download is offered again.
        assert!(vcx.debug_bounds("update-install").is_none());
        assert!(vcx.debug_bounds("update-download").is_some());
        assert!(
            session
                .read_with(&vcx, |s, _| s.toast().map(|toast| toast.text.clone()))
                .is_some_and(|text| text.contains("checksum"))
        );

        // Served right, checked again and downloaded.
        f.fake.serve_bytes(
            "/dl/App-x64-setup.exe.sha256",
            b"8fb6d5f37e8055ce720bd0b1d56587f88c0071f285966ba17e72b2b12672aa73".to_vec(),
        );
        session.update(&mut vcx, |s, cx| s.check_for_updates(cx));
        until(&mut vcx, &session, |s| s.can_install_update());
        draw(&mut vcx);
        let download = vcx
            .debug_bounds("update-download")
            .expect("a download button");
        vcx.simulate_click(download.center(), gpui::Modifiers::default());
        until(&mut vcx, &session, |s| s.update_ready());
        draw(&mut vcx);
        assert!(vcx.debug_bounds("update-download").is_none());
        assert!(updater.handed.borrow().is_empty());
        let install = vcx
            .debug_bounds("update-install")
            .expect("a restart button");
        vcx.simulate_click(install.center(), gpui::Modifiers::default());
        vcx.run_until_parked();
        assert_eq!(updater.handed.borrow().len(), 1);
        // The shell took the wish to quit and passed it on.
        assert!(!session.update(&mut vcx, |s, _| s.take_quit()));
    }

    #[gpui::test]
    fn the_refresh_button_in_the_heading_refreshes_the_chat(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window =
            cx.add_window(|window, cx| Shell::new(session.clone(), thread.clone(), window, cx));
        cx.update(gpui_component::init);
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        thread.update(cx, |t, cx| t.open("c1", cx));
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.run_until_parked();
        vcx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        let asked = f.fake.requests_to("/v1/chats/c1").len();
        let button = vcx
            .debug_bounds("header-refresh")
            .expect("a refresh button");
        vcx.simulate_click(button.center(), gpui::Modifiers::default());
        // The people in the chat are asked about, and what came of it is
        // said.
        until_true(&mut vcx, "the chat asked about", || {
            f.fake.requests_to("/v1/chats/c1").len() > asked
        });
        until(&mut vcx, &session, |s| s.toast().is_some());
    }

    #[gpui::test]
    fn the_divider_is_reset_by_a_double_click_moved_by_the_arrows_and_keeps_no_keys(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window =
            cx.add_window(|window, cx| Shell::new(session.clone(), thread.clone(), window, cx));
        cx.update(gpui_component::init);
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        session.update(cx, |s, cx| s.set_sidebar_width(420.0, cx));
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        let width =
            |vcx: &mut gpui::VisualTestContext| session.read_with(vcx, |s, _| s.sidebar_width());
        let filter = |vcx: &mut gpui::VisualTestContext| {
            window
                .read_with(vcx, |shell, cx| {
                    shell.main().read(cx).sidebar().read(cx).filter().to_owned()
                })
                .unwrap()
        };
        let none = gpui::Modifiers::default();
        // A press and release on the divider moves nothing and takes the
        // keyboard nowhere: with no chat open, typing still narrows the list.
        let at = vcx.debug_bounds("splitter").expect("the divider").center();
        vcx.simulate_click(at, none);
        draw(&mut vcx);
        assert_eq!(width(&mut vcx), 420.0);
        vcx.simulate_keystrokes("s");
        draw(&mut vcx);
        assert_eq!(filter(&mut vcx), "s");
        vcx.simulate_keystrokes("escape");
        draw(&mut vcx);
        assert_eq!(filter(&mut vcx), "");
        // The second press of a double click puts the list back.
        let at = vcx.debug_bounds("splitter").expect("the divider").center();
        vcx.simulate_event(gpui::MouseDownEvent {
            button: gpui::MouseButton::Left,
            position: at,
            modifiers: none,
            click_count: 2,
            first_mouse: false,
        });
        vcx.simulate_event(gpui::MouseUpEvent {
            button: gpui::MouseButton::Left,
            position: at,
            modifiers: none,
            click_count: 2,
        });
        draw(&mut vcx);
        assert_eq!(width(&mut vcx), crate::model::layout::DEFAULT);
        // Reached with the keyboard, the arrows move it; other keys go on
        // to the window as before.
        window
            .update(&mut vcx, |shell, window, cx| {
                shell
                    .main()
                    .clone()
                    .update(cx, |main, cx| main.focus_splitter(window, cx))
            })
            .unwrap();
        vcx.simulate_keystrokes("right shift-right left");
        draw(&mut vcx);
        assert_eq!(width(&mut vcx), crate::model::layout::DEFAULT + 40.0);
        vcx.simulate_keystrokes("t");
        draw(&mut vcx);
        assert_eq!(filter(&mut vcx), "t");
        vcx.simulate_keystrokes("escape");
        // Under an open dialog the arrows move nothing.
        window
            .update(&mut vcx, |shell, window, cx| {
                shell
                    .main()
                    .clone()
                    .update(cx, |main, cx| main.focus_splitter(window, cx))
            })
            .unwrap();
        session.update(&mut vcx, |s, cx| s.open_settings(cx));
        draw(&mut vcx);
        vcx.simulate_keystrokes("right");
        draw(&mut vcx);
        assert_eq!(width(&mut vcx), crate::model::layout::DEFAULT + 40.0);
    }

    #[gpui::test]
    fn the_menus_commands_that_need_the_window_are_done_by_the_views(cx: &mut TestAppContext) {
        use crate::model::menu::Command;
        let mut f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let events = f.events.take().unwrap();
        cx.update(|cx| crate::store::live::pump(events, session.clone(), thread.clone(), cx));
        cx.update(gpui_component::init);
        let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let window = cx.add_window({
            let (session, thread, slot) = (session.clone(), thread.clone(), slot.clone());
            move |window, cx| {
                let shell = cx.new(|cx| Shell::new(session, thread, window, cx));
                *slot.borrow_mut() = Some(shell.clone());
                gpui_component::Root::new(shell, window, cx)
            }
        });
        let shell: Entity<Shell> = slot.borrow().clone().unwrap();
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == crate::store::thread::ThreadStatus::Ready
        });
        crate::store::testing::settle(cx, std::time::Duration::from_millis(400));
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        let view = shell.read_with(&vcx, |shell, _| shell.thread_view().clone());
        let choose = |vcx: &mut gpui::VisualTestContext, command: Command| {
            vcx.update(|_, cx| crate::ui::menu_bar::run(&session, command, cx));
            vcx.run_until_parked();
        };
        let text = |vcx: &mut gpui::VisualTestContext| {
            view.read_with(vcx, |view, cx| view.composer_text(cx))
        };
        // The Edit menu works on the box the keyboard is in.
        view.update_in(&mut vcx, |view, window, cx| {
            view.set_composer_text("hello", window, cx);
            view.focus_box(window, cx);
        });
        vcx.run_until_parked();
        choose(&mut vcx, Command::SelectAll);
        choose(&mut vcx, Command::Cut);
        assert_eq!(text(&mut vcx), "");
        choose(&mut vcx, Command::Paste);
        assert_eq!(text(&mut vcx), "hello");
        choose(&mut vcx, Command::Undo);
        assert_eq!(text(&mut vcx), "");
        choose(&mut vcx, Command::Redo);
        assert_eq!(text(&mut vcx), "hello");
        // Search: the open chat. Search Chats and Messages: the list's box.
        let search = view.read_with(&vcx, |view, _| view.search().clone());
        let sidebar = shell.read_with(&vcx, |shell, cx| shell.main().read(cx).sidebar().clone());
        choose(&mut vcx, Command::Find);
        assert!(search.read_with(&vcx, |s, _| s.is_open()));
        assert!(!sidebar.read_with(&vcx, |s, cx| s.search().read(cx).active()));
        choose(&mut vcx, Command::Search);
        assert!(sidebar.read_with(&vcx, |s, cx| s.search().read(cx).active()));
        // Full screen, and back.
        let full =
            |vcx: &mut gpui::VisualTestContext| vcx.update(|window, _| window.is_fullscreen());
        assert!(!full(&mut vcx));
        choose(&mut vcx, Command::FullScreen);
        assert!(full(&mut vcx));
        vcx.simulate_keystrokes("f11");
        vcx.run_until_parked();
        assert!(!full(&mut vcx));
    }

    #[gpui::test]
    fn alt_with_an_arrow_changes_the_chat_and_f1_lists_the_keys(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        cx.update(gpui_component::init);
        let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let window = cx.add_window({
            let (session, thread, slot) = (session.clone(), thread.clone(), slot.clone());
            move |window, cx| {
                let shell = cx.new(|cx| Shell::new(session, thread, window, cx));
                *slot.borrow_mut() = Some(shell.clone());
                gpui_component::Root::new(shell, window, cx)
            }
        });
        let shell: Entity<Shell> = slot.borrow().clone().unwrap();
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        cx.run_until_parked();
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        let sidebar = shell.read_with(&vcx, |shell, cx| shell.sidebar(cx));
        let listed: Vec<String> = sidebar.read_with(&vcx, |sidebar, _| {
            sidebar.rows().iter().map(|row| row.id.clone()).collect()
        });
        assert_eq!(listed.len(), 2);
        let open = |vcx: &mut gpui::VisualTestContext| {
            session.read_with(vcx, |s, _| s.active_chat().map(str::to_owned))
        };
        // With no chat open the arrow goes to the first one.
        vcx.simulate_keystrokes("alt-down");
        draw(&mut vcx);
        assert_eq!(open(&mut vcx).as_ref(), Some(&listed[0]));
        // From the message box too, where the keyboard is after that.
        let view = shell.read_with(&vcx, |shell, _| shell.thread_view().clone());
        vcx.update(|window, cx| view.update(cx, |view, cx| view.focus_box(window, cx)));
        draw(&mut vcx);
        vcx.simulate_keystrokes("alt-down");
        draw(&mut vcx);
        assert_eq!(open(&mut vcx).as_ref(), Some(&listed[1]));
        // The end of the list is where it stops.
        vcx.simulate_keystrokes("alt-down");
        draw(&mut vcx);
        assert_eq!(open(&mut vcx).as_ref(), Some(&listed[1]));
        vcx.simulate_keystrokes("alt-up");
        draw(&mut vcx);
        assert_eq!(open(&mut vcx).as_ref(), Some(&listed[0]));

        // After the menu of a chat's row the keyboard is in the message
        // box again.
        vcx.update(|window, cx| view.update(cx, |view, cx| view.focus_box(window, cx)));
        draw(&mut vcx);
        let row = vcx.debug_bounds("chat-row-c2").expect("a chat's row");
        let (none, right) = (gpui::Modifiers::default(), gpui::MouseButton::Right);
        vcx.simulate_mouse_down(row.center(), right, none);
        vcx.simulate_mouse_up(row.center(), right, none);
        draw(&mut vcx);
        let entry = vcx.debug_bounds("row-menu-0").expect("the menu");
        vcx.simulate_click(entry.center(), none);
        draw(&mut vcx);
        draw(&mut vcx);
        vcx.simulate_input("hi");
        draw(&mut vcx);
        assert_eq!(
            view.read_with(&vcx, |view, cx| view.composer_text(cx)),
            "hi"
        );

        // While the search shows its results the arrows are not for the
        // chat list, which is not on screen.
        sidebar.update_in(&mut vcx, |sidebar, window, cx| {
            sidebar.open_search(window, cx);
            sidebar.search_for("team", window, cx);
        });
        draw(&mut vcx);
        assert!(sidebar.read_with(&vcx, |sidebar, cx| sidebar.search().read(cx).active()));
        vcx.update(|window, cx| shell.update(cx, |shell, cx| window.focus(&shell.focus, cx)));
        // (The chat that was pinned a moment ago is above the open one.)
        vcx.simulate_keystrokes("alt-up");
        draw(&mut vcx);
        assert_eq!(open(&mut vcx).as_ref(), Some(&listed[0]));
        sidebar.update(&mut vcx, |sidebar, cx| sidebar.cancel_search(cx));
        draw(&mut vcx);

        // F1 lists the keys, and Escape closes the list before the chat.
        vcx.simulate_keystrokes("f1");
        draw(&mut vcx);
        assert!(session.read_with(&vcx, |s, _| s.shortcuts_open()));
        let panel = vcx.debug_bounds("shortcuts-panel").expect("the list");
        // The list fits the window, with its heading and button in view.
        let whole = vcx.update(|window, _| window.viewport_size());
        assert!(
            panel.top() >= gpui::px(0.) && panel.bottom() <= whole.height,
            "{panel:?} in {whole:?}"
        );
        assert!(vcx.debug_bounds("shortcuts-panel").is_some());
        // Under the list the arrows change nothing.
        vcx.simulate_keystrokes("alt-down");
        draw(&mut vcx);
        assert_eq!(open(&mut vcx).as_ref(), Some(&listed[0]));
        vcx.simulate_keystrokes("escape");
        draw(&mut vcx);
        assert!(!session.read_with(&vcx, |s, _| s.shortcuts_open()));
        assert!(vcx.debug_bounds("shortcuts-panel").is_none());
        assert_eq!(open(&mut vcx).as_ref(), Some(&listed[0]));
    }

    #[gpui::test]
    fn typing_under_a_dialog_does_not_reach_the_message_box(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        cx.update(gpui_component::init);
        let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let window = cx.add_window({
            let (session, thread, slot) = (session.clone(), thread.clone(), slot.clone());
            move |window, cx| {
                let shell = cx.new(|cx| Shell::new(session, thread, window, cx));
                *slot.borrow_mut() = Some(shell.clone());
                gpui_component::Root::new(shell, window, cx)
            }
        });
        let shell: Entity<Shell> = slot.borrow().clone().unwrap();
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        thread.update(cx, |t, cx| t.open("c2", cx));
        cx.run_until_parked();
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        let view = shell.read_with(&vcx, |shell, _| shell.thread_view().clone());
        vcx.update(|window, cx| view.update(cx, |view, cx| view.focus_box(window, cx)));
        draw(&mut vcx);
        vcx.simulate_input("one");
        draw(&mut vcx);
        let text = |vcx: &mut gpui::VisualTestContext| {
            view.read_with(vcx, |view, cx| view.composer_text(cx))
        };
        assert_eq!(text(&mut vcx), "one");

        // Settings open over the chat: what is typed is not for the box.
        session.update(&mut vcx, |s, cx| s.open_settings(cx));
        draw(&mut vcx);
        vcx.simulate_input("two");
        draw(&mut vcx);
        assert_eq!(text(&mut vcx), "one");

        // Not either when the box is given the keyboard under the dialog,
        // as Tab does and a chat that opens does.
        vcx.update(|window, cx| view.update(cx, |view, cx| view.focus_box(window, cx)));
        draw(&mut vcx);
        assert!(!vcx.update(|window, cx| view.read(cx).composer_focused(window, cx)));
        vcx.simulate_input("tab");
        draw(&mut vcx);
        assert_eq!(text(&mut vcx), "one");

        // Closed again: the keyboard is back in the box.
        session.update(&mut vcx, |s, cx| s.close_settings(cx));
        draw(&mut vcx);
        vcx.simulate_input("three");
        draw(&mut vcx);
        assert_eq!(text(&mut vcx), "onethree");

        // A menu closed by a press that puts the keyboard somewhere else:
        // it stays there.
        vcx.update(|window, cx| view.update(cx, |view, cx| view.focus_box(window, cx)));
        draw(&mut vcx);
        session.update(&mut vcx, |s, cx| s.set_menu_open(true, cx));
        draw(&mut vcx);
        assert!(!vcx.update(|window, cx| view.read(cx).composer_focused(window, cx)));
        let main = shell.read_with(&vcx, |shell, _| shell.main.clone());
        vcx.update(|window, cx| {
            main.update(cx, |main, cx| main.focus_splitter(window, cx));
            session.update(cx, |s, cx| s.set_menu_open(false, cx));
        });
        draw(&mut vcx);
        assert!(vcx.update(|window, cx| main.read(cx).splitter_focused(window)));
        assert!(!vcx.update(|window, cx| view.read(cx).composer_focused(window, cx)));
    }

    #[gpui::test]
    fn the_edit_menu_used_with_the_mouse_works_on_the_box_the_keyboard_was_in(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        cx.update(gpui_component::init);
        let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let window = cx.add_window({
            let (session, thread, slot) = (session.clone(), thread.clone(), slot.clone());
            move |window, cx| {
                let shell = cx.new(|cx| Shell::new(session, thread, window, cx));
                *slot.borrow_mut() = Some(shell.clone());
                gpui_component::Root::new(shell, window, cx)
            }
        });
        let shell: Entity<Shell> = slot.borrow().clone().unwrap();
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        let pick = |vcx: &mut gpui::VisualTestContext, menu: &'static str, entry: &'static str| {
            for name in [menu, entry] {
                vcx.run_until_parked();
                vcx.update(|window, cx| {
                    let _ = window.draw(cx);
                });
                let at = vcx
                    .debug_bounds(name)
                    .unwrap_or_else(|| panic!("no {name}"));
                vcx.simulate_click(at.center(), gpui::Modifiers::default());
            }
            vcx.run_until_parked();
        };
        // The box that narrows the chat list, which a menu opening takes
        // the keyboard out of.
        let sidebar = shell.read_with(&vcx, |shell, cx| shell.main().read(cx).sidebar().clone());
        sidebar.update_in(&mut vcx, |sidebar, window, cx| {
            sidebar.start_filter("sam", window, cx)
        });
        vcx.run_until_parked();
        pick(&mut vcx, "menu-Edit", "menu-item-Select All");
        pick(&mut vcx, "menu-Edit", "menu-item-Cut");
        assert_eq!(sidebar.read_with(&vcx, |s, _| s.filter().to_owned()), "");
        assert_eq!(
            vcx.read_from_clipboard().and_then(|item| item.text()),
            Some("sam".to_owned())
        );
        // The message box.
        thread.update(&mut vcx, |t, cx| t.open("c1", cx));
        vcx.run_until_parked();
        let view = shell.read_with(&vcx, |shell, _| shell.thread_view().clone());
        view.update_in(&mut vcx, |view, window, cx| {
            view.set_composer_text("hello ", window, cx);
            view.focus_box(window, cx);
        });
        vcx.run_until_parked();
        pick(&mut vcx, "menu-Edit", "menu-item-Paste");
        assert_eq!(
            view.read_with(&vcx, |view, cx| view.composer_text(cx)),
            "hello sam"
        );
    }

    #[gpui::test]
    fn resizing_the_window_saves_its_place(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window =
            cx.add_window(|window, cx| Shell::new(session.clone(), thread.clone(), window, cx));
        cx.run_until_parked();
        let vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.simulate_resize(gpui::size(gpui::px(910.), gpui::px(640.)));
        vcx.run_until_parked();
        vcx.executor()
            .advance_clock(std::time::Duration::from_millis(400));
        let service = f.backend.service().clone();
        until_true(cx, "the size saved", || {
            service
                .settings_get()
                .window_bounds
                .is_some_and(|bounds| bounds["width"] == 910 && bounds["height"] == 640)
        });
    }

    #[gpui::test]
    fn every_emoji_that_can_be_made_a_favourite_is_shown(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window =
            cx.add_window(|window, cx| Shell::new(session.clone(), thread.clone(), window, cx));
        cx.run_until_parked();
        window
            .update(cx, |shell, _, cx| shell.key(",", CTRL, cx))
            .unwrap();
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.run_until_parked();
        vcx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        // The list is not a small box that cuts its rows off: all of it
        // is laid out, and the dialog scrolls.
        let list = vcx.debug_bounds("favourite-choices").expect("the list");
        let last = crate::model::emoji_catalog::CATALOG.len() - 1;
        let tile = vcx
            .debug_bounds(Box::leak(format!("favourite-add-{last}").into_boxed_str()))
            .expect("the last emoji");
        assert!(
            tile.bottom() <= list.bottom() + gpui::px(0.5),
            "the last emoji ends at {:?}, the list at {:?}",
            tile.bottom(),
            list.bottom()
        );
    }

    #[gpui::test]
    fn keys_and_the_gear_open_settings_and_escape_closes_it(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window =
            cx.add_window(|window, cx| Shell::new(session.clone(), thread.clone(), window, cx));
        cx.run_until_parked();
        assert!(
            window
                .read_with(cx, |shell, _| shell.settings_dialog().is_none())
                .unwrap()
        );
        assert!(
            window
                .update(cx, |shell, _, cx| shell.key(",", CTRL, cx))
                .unwrap()
        );
        cx.run_until_parked();
        assert!(
            window
                .read_with(cx, |shell, _| shell.settings_dialog().is_some())
                .unwrap()
        );
        assert!(
            window
                .update(cx, |shell, _, cx| shell.key("escape", Mods::default(), cx))
                .unwrap()
        );
        cx.run_until_parked();
        assert!(
            window
                .read_with(cx, |shell, _| shell.settings_dialog().is_none())
                .unwrap()
        );
        // Nothing is open: Escape is left for the thread to use.
        assert!(
            !window
                .update(cx, |shell, _, cx| shell.key("escape", Mods::default(), cx))
                .unwrap()
        );
        assert!(
            window
                .update(cx, |shell, _, cx| shell.key("=", CTRL, cx))
                .unwrap()
        );
        assert_eq!(session.read_with(cx, |s, _| s.text_scale()), 1.15);
        assert!(
            !window
                .update(cx, |shell, _, cx| shell.key("x", Mods::default(), cx))
                .unwrap()
        );
    }

    const CTRL: Mods = Mods {
        control: true,
        alt: false,
        shift: false,
        platform: false,
    };

    #[gpui::test]
    fn escape_closes_one_thing_at_a_time_and_the_chat_last(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window =
            cx.add_window(|window, cx| Shell::new(session.clone(), thread.clone(), window, cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        let chat = session.read_with(cx, |s, _| s.state().chat_list()[0].id.clone());
        thread.update(cx, |t, cx| t.open(&chat, cx));
        window
            .update(cx, |shell, _, cx| {
                shell.key(",", CTRL, cx);
                shell
                    .menu()
                    .clone()
                    .update(cx, |menu, cx| menu.toggle(0, cx));
            })
            .unwrap();
        let escape = |cx: &mut TestAppContext| {
            window
                .update(cx, |shell, _, cx| shell.key("escape", Mods::default(), cx))
                .unwrap()
        };
        assert!(escape(cx));
        assert!(
            window
                .read_with(cx, |shell, cx| shell.menu().read(cx).open().is_none())
                .unwrap()
        );
        assert!(session.read_with(cx, |s, _| s.settings_open()));
        assert!(escape(cx));
        assert!(!session.read_with(cx, |s, _| s.settings_open()));
        assert!(thread.read_with(cx, |t, _| t.chat_id().is_some()));
        assert!(escape(cx));
        assert!(thread.read_with(cx, |t, _| t.chat_id().is_none()));
        assert!(!escape(cx));
    }

    #[gpui::test]
    fn alt_gr_and_the_windows_key_are_not_shortcuts(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window =
            cx.add_window(|window, cx| Shell::new(session.clone(), thread.clone(), window, cx));
        let alt_gr = Mods { alt: true, ..CTRL };
        let win = Mods {
            platform: true,
            ..Mods::default()
        };
        for mods in [alt_gr, win] {
            assert!(
                !window
                    .update(cx, |shell, _, cx| shell.key(",", mods, cx))
                    .unwrap()
            );
            assert!(
                !window
                    .update(cx, |shell, _, cx| shell.key("=", mods, cx))
                    .unwrap()
            );
        }
        assert!(!session.read_with(cx, |s, _| s.settings_open()));
        assert_eq!(session.read_with(cx, |s, _| s.text_scale()), 1.0);
    }

    #[gpui::test]
    fn a_text_size_changed_by_key_while_settings_is_open_survives_save(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window =
            cx.add_window(|window, cx| Shell::new(session.clone(), thread.clone(), window, cx));
        window
            .update(cx, |shell, _, cx| shell.key(",", CTRL, cx))
            .unwrap();
        cx.run_until_parked();
        window
            .update(cx, |shell, _, cx| shell.key("=", CTRL, cx))
            .unwrap();
        until(cx, &session, |s| s.text_scale() == 1.15);
        cx.run_until_parked();
        let dialog = window
            .read_with(cx, |shell, _| shell.settings_dialog().cloned())
            .unwrap()
            .unwrap();
        // The dialog shows the size as it is now.
        assert_eq!(dialog.read_with(cx, |d, _| d.draft().text_scale), 1.15);
        dialog.update(cx, |d, cx| {
            d.draft_mut(cx).theme = "light".into();
            d.save(cx);
        });
        let service = f.backend.service().clone();
        crate::store::testing::until_true(cx, "the theme saved", || {
            service.settings_get().theme == "light"
        });
        cx.run_until_parked();
        assert_eq!(service.settings_get().text_scale, 1.15);
        assert_eq!(session.read_with(cx, |s, _| s.text_scale()), 1.15);
    }

    #[gpui::test]
    fn the_share_dialog_opens_with_the_session_and_escape_closes_it(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window =
            cx.add_window(|window, cx| Shell::new(session.clone(), thread.clone(), window, cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        let message: bb_core::model::Message = serde_json::from_value(
            serde_json::json!({"id": "m1", "chatID": "c2", "text": "hello"}),
        )
        .unwrap();
        session.update(cx, |s, cx| s.open_share(message, None, cx));
        cx.run_until_parked();
        let dialog = window
            .read_with(cx, |shell, _| shell.share_dialog().cloned())
            .unwrap()
            .expect("the dialog opened");
        assert_eq!(
            dialog.read_with(cx, |d, cx| d.store().read(cx).text().to_owned()),
            "hello"
        );
        assert!(session.read_with(cx, |s, _| s.covered()));
        // Escape closes the dialog and leaves the chat alone.
        thread.update(cx, |t, cx| t.open("c1", cx));
        assert!(
            window
                .update(cx, |shell, _, cx| shell.key("escape", Mods::default(), cx))
                .unwrap()
        );
        cx.run_until_parked();
        assert!(
            window
                .read_with(cx, |shell, _| shell.share_dialog().is_none())
                .unwrap()
        );
        assert!(session.read_with(cx, |s, _| s.share().is_none()));
        assert!(thread.read_with(cx, |t, _| t.chat_id().is_some()));
    }

    #[gpui::test]
    fn tab_stays_inside_the_share_dialog(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let window = cx.add_window({
            let (session, thread, slot) = (session.clone(), thread.clone(), slot.clone());
            move |window, cx| {
                let shell = cx.new(|cx| Shell::new(session, thread, window, cx));
                *slot.borrow_mut() = Some(shell.clone());
                gpui_component::Root::new(shell, window, cx)
            }
        });
        let shell: Entity<Shell> = slot.borrow().clone().unwrap();
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        thread.update(cx, |t, cx| t.open("c1", cx));
        cx.run_until_parked();
        let message: bb_core::model::Message = serde_json::from_value(
            serde_json::json!({"id": "m1", "chatID": "c2", "text": "hello"}),
        )
        .unwrap();
        session.update(cx, |s, cx| s.open_share(message, None, cx));
        cx.run_until_parked();
        let dialog = shell
            .read_with(cx, |shell, _| shell.share_dialog().cloned())
            .expect("the dialog opened");
        let view = shell.read_with(cx, |shell, _| shell.thread_view().clone());
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        // Focus events are only told to an active window.
        vcx.update(|window, _| window.activate_window());
        vcx.run_until_parked();
        let inside = |vcx: &mut gpui::VisualTestContext| {
            vcx.update(|window, cx| {
                (
                    dialog.read(cx).has_focus(window, cx),
                    view.read(cx).composer_focused(window, cx),
                )
            })
        };
        assert_eq!(inside(&mut vcx), (true, false));
        // Forward through more stops than the dialog has, then back.
        for key in ["tab", "tab", "tab", "shift-tab", "shift-tab", "shift-tab"] {
            vcx.simulate_keystrokes(key);
            vcx.run_until_parked();
            assert_eq!(inside(&mut vcx), (true, false), "after {key}");
        }
    }

    #[gpui::test]
    fn ctrl_t_narrows_the_list_by_name_and_enter_opens_the_first_chat_left(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window = cx.add_window({
            let (session, thread) = (session.clone(), thread.clone());
            move |window, cx| Shell::new(session, thread, window, cx)
        });
        cx.update(gpui_component::init);
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        let ctrl = Mods {
            control: !cfg!(target_os = "macos"),
            platform: cfg!(target_os = "macos"),
            ..Mods::default()
        };
        // With a chat open too: the box opens with nothing in it.
        session.update(&mut vcx, |s, cx| s.set_active_chat(Some("c1".into()), cx));
        draw(&mut vcx);
        assert!(
            window
                .update(&mut vcx, |shell, _, cx| shell.key("t", ctrl, cx))
                .unwrap()
        );
        draw(&mut vcx);
        let sidebar = window
            .read_with(&vcx, |shell, cx| shell.sidebar(cx))
            .unwrap();
        assert!(sidebar.read_with(&vcx, |sidebar, _| sidebar.filter_box_open()));
        // Typing goes to it and narrows the list to the other chat.
        vcx.simulate_input("team");
        draw(&mut vcx);
        assert_eq!(
            sidebar.read_with(&vcx, |sidebar, _| sidebar.filter().to_owned()),
            "team"
        );
        // Enter opens that chat and the box goes.
        vcx.simulate_keystrokes("enter");
        draw(&mut vcx);
        assert_eq!(
            session.read_with(&vcx, |s, _| s.active_chat().map(str::to_owned)),
            Some("c2".to_owned())
        );
        assert!(!sidebar.read_with(&vcx, |sidebar, _| sidebar.filter_box_open()));
    }

    #[gpui::test]
    fn alt_with_a_digit_reacts_to_the_newest_message_of_the_open_chat(cx: &mut TestAppContext) {
        let mut f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        // The chat's messages arrive through the live stream's pump.
        let events = f.events.take().unwrap();
        cx.update(|cx| crate::store::live::pump(events, session.clone(), thread.clone(), cx));
        cx.update(gpui_component::init);
        let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
        cx.add_window({
            let (session, thread, slot) = (session.clone(), thread.clone(), slot.clone());
            move |window, cx| {
                let shell = cx.new(|cx| Shell::new(session, thread, window, cx));
                *slot.borrow_mut() = Some(shell.clone());
                gpui_component::Root::new(shell, window, cx)
            }
        });
        let shell: Entity<Shell> = slot.borrow().clone().unwrap();
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        let alt = Mods {
            alt: true,
            ..Mods::default()
        };
        let reactions = |f: &Fixture| {
            f.fake
                .requests()
                .into_iter()
                .filter(|r| r.method == "POST" && r.path.ends_with("/reactions"))
                .collect::<Vec<_>>()
        };
        // With no chat open the key is not taken and nothing is asked.
        let taken = shell.update(cx, |shell, cx| shell.key("2", alt, cx));
        assert!(!taken);
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == crate::store::thread::ThreadStatus::Ready && !t.items().is_empty()
        });
        let newest = session.read_with(cx, |s, _| {
            s.state()
                .messages("c1")
                .last()
                .map(|m| m.id.clone())
                .unwrap()
        });
        // The second favourite goes to the newest message.
        let taken = shell.update(cx, |shell, cx| shell.key("2", alt, cx));
        assert!(taken);
        until_true(cx, "the reaction was asked for", || {
            reactions(&f).len() == 1
        });
        let asked = reactions(&f);
        assert_eq!(asked[0].body["reactionKey"], "\u{2764}\u{FE0F}");
        assert!(
            asked[0]
                .path
                .contains(&format!("/v1/chats/c1/messages/{newest}/")),
            "{}",
            asked[0].path
        );
        // A digit alone, or with Ctrl as well, is not this.
        assert!(!shell.update(cx, |shell, cx| shell.key("2", Mods::default(), cx)));
        assert_eq!(reactions(&f).len(), 1);
    }

    #[gpui::test]
    fn a_reply_or_an_emoji_is_found_and_put_in_the_message_box(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window = cx.add_window({
            let (session, thread) = (session.clone(), thread.clone());
            move |window, cx| Shell::new(session, thread, window, cx)
        });
        cx.update(gpui_component::init);
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
            vcx.run_until_parked();
        };
        let ctrl = Mods {
            control: !cfg!(target_os = "macos"),
            platform: cfg!(target_os = "macos"),
            ..Mods::default()
        };
        let box_text = |vcx: &mut gpui::VisualTestContext| {
            window
                .read_with(vcx, |shell, cx| {
                    shell.thread_view().read(cx).composer_text(cx)
                })
                .unwrap()
        };
        session.update(&mut vcx, |s, cx| {
            s.save_reply("Running late, sorry", cx);
            s.set_active_chat(Some("c1".into()), cx);
        });
        until(&mut vcx, &thread, |t| t.chat_id() == Some("c1"));
        draw(&mut vcx);
        // The emoji search: a word, Enter, and it is in the box.
        window
            .update(&mut vcx, |shell, _, cx| shell.key("e", ctrl, cx))
            .unwrap();
        draw(&mut vcx);
        assert!(vcx.debug_bounds("insert-dialog").is_some());
        let dialog = window
            .read_with(&vcx, |shell, _| shell.insert_dialog().cloned())
            .unwrap()
            .expect("the dialog");
        dialog.update_in(&mut vcx, |dialog, window, cx| {
            dialog.set_text("popper", window, cx);
            assert_eq!(dialog.first(cx).as_deref(), Some("\u{1F389}"));
            dialog.go(cx);
        });
        draw(&mut vcx);
        assert!(vcx.debug_bounds("insert-dialog").is_none());
        assert_eq!(box_text(&mut vcx), "\u{1F389}");
        // The quick replies: the saved one is found by a word of it
        // and goes in after what is there. Nothing is sent.
        window
            .update(&mut vcx, |shell, _, cx| shell.key(";", ctrl, cx))
            .unwrap();
        draw(&mut vcx);
        let dialog = window
            .read_with(&vcx, |shell, _| shell.insert_dialog().cloned())
            .unwrap()
            .expect("the dialog");
        dialog.update_in(&mut vcx, |dialog, window, cx| {
            dialog.set_text("late", window, cx);
            assert_eq!(dialog.replies(cx).0, ["Running late, sorry"]);
            dialog.go(cx);
        });
        draw(&mut vcx);
        assert_eq!(box_text(&mut vcx), "\u{1F389}Running late, sorry");
        assert!(
            f.fake
                .requests()
                .iter()
                .all(|r| r.method != "POST" || !r.path.ends_with("/messages"))
        );
        // Escape closes it and puts nothing in.
        window
            .update(&mut vcx, |shell, _, cx| shell.key(";", ctrl, cx))
            .unwrap();
        draw(&mut vcx);
        assert!(session.read_with(&vcx, |s, _| s.insert_open().is_some()));
        window
            .update(&mut vcx, |shell, _, cx| {
                shell.key("escape", Mods::default(), cx)
            })
            .unwrap();
        draw(&mut vcx);
        assert!(session.read_with(&vcx, |s, _| s.insert_open().is_none()));
        assert_eq!(box_text(&mut vcx), "\u{1F389}Running late, sorry");
    }

    #[gpui::test]
    fn the_starred_list_and_the_pictures_open_over_the_window(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window = cx.add_window({
            let (session, thread) = (session.clone(), thread.clone());
            move |window, cx| Shell::new(session, thread, window, cx)
        });
        cx.update(gpui_component::init);
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        f.backend
            .service()
            .history_upsert(
                "c2",
                &serde_json::json!({"id": "pic", "chatID": "c2", "timestamp": 5000,
                    "attachments": [{"id": "pic", "type": "img", "fileName": "cat.jpg"}]}),
            )
            .unwrap();
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        // A starred message is listed, and Enter goes to it in its chat.
        let message: bb_core::model::Message =
            serde_json::from_value(serde_json::json!({"id": "m1", "text": "the wifi password"}))
                .unwrap();
        session.update(&mut vcx, |s, cx| {
            s.toggle_star("c2", &message, cx);
            s.open_starred(cx);
        });
        draw(&mut vcx);
        assert!(vcx.debug_bounds("starred-dialog").is_some());
        assert!(vcx.debug_bounds("starred-0").is_some());
        let dialog = window
            .read_with(&vcx, |shell, _| shell.starred_dialog().cloned())
            .unwrap()
            .expect("the dialog");
        dialog.update_in(&mut vcx, |dialog, window, cx| {
            dialog.set_text("nothing like it", window, cx);
            assert!(dialog.listed(cx).is_empty());
            dialog.set_text("wifi", window, cx);
            assert_eq!(dialog.listed(cx).len(), 1);
            dialog.go(cx);
        });
        draw(&mut vcx);
        assert!(vcx.debug_bounds("starred-dialog").is_none());
        until(&mut vcx, &thread, |t| t.chat_id() == Some("c2"));
        // The pictures of all chats, then held to the open one.
        session.update(&mut vcx, |s, cx| s.open_gallery(None, cx));
        until(&mut vcx, &session, |s| {
            s.gallery()
                .is_some_and(|g| !g.loading && !g.entries.is_empty())
        });
        draw(&mut vcx);
        for name in ["gallery", "gallery-all", "gallery-one", "gallery-tile-0"] {
            assert!(vcx.debug_bounds(name).is_some(), "no {name}");
        }
        let one = vcx.debug_bounds("gallery-one").unwrap().center();
        vcx.simulate_click(one, gpui::Modifiers::none());
        until(&mut vcx, &session, |s| {
            s.gallery()
                .is_some_and(|g| g.chat_id.as_deref() == Some("c2") && !g.loading)
        });
        // Escape closes it.
        window
            .update(&mut vcx, |shell, _, cx| {
                shell.key("escape", Mods::default(), cx)
            })
            .unwrap();
        draw(&mut vcx);
        assert!(session.read_with(&vcx, |s, _| s.gallery().is_none()));
        assert!(vcx.debug_bounds("gallery").is_none());
    }

    #[gpui::test]
    fn ctrl_g_asks_for_a_day_and_goes_to_it(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window = cx.add_window({
            let (session, thread) = (session.clone(), thread.clone());
            move |window, cx| Shell::new(session, thread, window, cx)
        });
        cx.update(gpui_component::init);
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        let ctrl = Mods {
            control: !cfg!(target_os = "macos"),
            platform: cfg!(target_os = "macos"),
            ..Mods::default()
        };
        // With no chat open there is nothing to go through.
        draw(&mut vcx);
        window
            .update(&mut vcx, |shell, _, cx| shell.key("g", ctrl, cx))
            .unwrap();
        draw(&mut vcx);
        assert!(!session.read_with(&vcx, |s, _| s.date_open()));
        session.update(&mut vcx, |s, cx| s.set_active_chat(Some("c1".into()), cx));
        until(&mut vcx, &thread, |t| t.chat_id() == Some("c1"));
        draw(&mut vcx);
        window
            .update(&mut vcx, |shell, _, cx| shell.key("g", ctrl, cx))
            .unwrap();
        draw(&mut vcx);
        assert!(session.read_with(&vcx, |s, _| s.date_open()));
        assert!(vcx.debug_bounds("go-to-date").is_some());
        let dialog = window
            .read_with(&vcx, |shell, _| shell.go_to_date_dialog().cloned())
            .unwrap()
            .expect("the dialog");
        // What is no day is refused, and the dialog stays.
        vcx.simulate_input("soon");
        vcx.simulate_keystrokes("enter");
        draw(&mut vcx);
        assert!(dialog.read_with(&vcx, |dialog, _| dialog.refused()));
        assert!(session.read_with(&vcx, |s, _| s.date_open()));
        // A day far ahead: the dialog closes and it is said that there
        // is nothing that late.
        dialog.update_in(&mut vcx, |dialog, window, cx| {
            dialog.set_text("2099-01-01", window, cx);
            dialog.go(cx);
        });
        draw(&mut vcx);
        assert!(!session.read_with(&vcx, |s, _| s.date_open()));
        assert!(vcx.debug_bounds("go-to-date").is_none());
        assert_eq!(
            session.read_with(&vcx, |s, _| s.toast().map(|toast| toast.text.clone())),
            Some("No stored messages on or after 2099-01-01.".to_owned())
        );
        // Escape closes it too.
        window
            .update(&mut vcx, |shell, _, cx| shell.key("g", ctrl, cx))
            .unwrap();
        draw(&mut vcx);
        assert!(session.read_with(&vcx, |s, _| s.date_open()));
        window
            .update(&mut vcx, |shell, _, cx| {
                shell.key("escape", Mods::default(), cx)
            })
            .unwrap();
        draw(&mut vcx);
        assert!(!session.read_with(&vcx, |s, _| s.date_open()));
    }

    #[gpui::test]
    fn typing_with_no_chat_open_filters_the_list_and_escape_takes_it_back(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window = cx.add_window({
            let (session, thread) = (session.clone(), thread.clone());
            move |window, cx| Shell::new(session, thread, window, cx)
        });
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        cx.run_until_parked();
        let filter = |cx: &mut TestAppContext| {
            window
                .read_with(cx, |shell, cx| {
                    shell.main().read(cx).sidebar().read(cx).filter().to_owned()
                })
                .unwrap()
        };
        let none = Mods::default();
        let ctrl = Mods {
            control: true,
            ..Mods::default()
        };
        window
            .update(cx, |shell, window, cx| {
                // A shortcut and a named key are not text.
                assert!(!shell.type_key("k", ctrl, window, cx));
                assert!(!shell.type_key("enter", none, window, cx));
                assert!(shell.type_key("t", none, window, cx));
            })
            .unwrap();
        assert_eq!(filter(cx), "t");
        // Escape takes the filter back and nothing else.
        window
            .update(cx, |shell, _, cx| assert!(shell.key("escape", none, cx)))
            .unwrap();
        assert_eq!(filter(cx), "");
        // With a chat open the keys belong to the message box.
        thread.update(cx, |t, cx| t.open("c1", cx));
        cx.run_until_parked();
        window
            .update(cx, |shell, window, cx| {
                assert!(!shell.type_key("t", none, window, cx))
            })
            .unwrap();
        assert_eq!(filter(cx), "");
    }

    #[gpui::test]
    fn the_keys_themselves_start_extend_and_clear_the_filter(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        cx.update(gpui_component::init);
        let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let window = cx.add_window({
            let (session, thread, slot) = (session.clone(), thread.clone(), slot.clone());
            move |window, cx| {
                let shell = cx.new(|cx| Shell::new(session, thread, window, cx));
                *slot.borrow_mut() = Some(shell.clone());
                gpui_component::Root::new(shell, window, cx)
            }
        });
        let shell: Entity<Shell> = slot.borrow().clone().unwrap();
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        vcx.run_until_parked();
        let sidebar = shell.read_with(&vcx, |shell, cx| shell.main().read(cx).sidebar().clone());
        let state = |vcx: &mut gpui::VisualTestContext| {
            sidebar.read_with(vcx, |sidebar, _| {
                (
                    sidebar.filter().to_owned(),
                    sidebar
                        .rows()
                        .iter()
                        .map(|r| r.id.clone())
                        .collect::<Vec<_>>(),
                )
            })
        };
        vcx.simulate_keystrokes("t");
        vcx.run_until_parked();
        assert_eq!(state(&mut vcx), ("t".to_owned(), vec!["c2".to_owned()]));
        // The box has the keyboard now: more letters go into it.
        vcx.simulate_input("ea");
        vcx.run_until_parked();
        assert_eq!(state(&mut vcx).0, "tea");
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert_eq!(
            state(&mut vcx),
            (String::new(), vec!["c1".to_owned(), "c2".to_owned()])
        );
        // Space and Enter are not the start of a name: no box opens.
        vcx.simulate_keystrokes("space");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(!sidebar.read_with(&vcx, |sidebar, _| sidebar.filter_box_open()));
        // And typing starts it again.
        vcx.simulate_keystrokes("s");
        vcx.run_until_parked();
        assert_eq!(state(&mut vcx).0, "s");
        // A box emptied down to a space is still closed by Escape.
        vcx.simulate_keystrokes("backspace");
        vcx.simulate_input(" ");
        vcx.run_until_parked();
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(!sidebar.read_with(&vcx, |sidebar, _| sidebar.filter_box_open()));
        // Settings open over a filter: typing does not reach the box behind.
        vcx.simulate_keystrokes("t");
        vcx.run_until_parked();
        session.update(&mut vcx, |s, cx| s.open_settings(cx));
        vcx.run_until_parked();
        vcx.simulate_input("x");
        vcx.run_until_parked();
        assert_eq!(state(&mut vcx).0, "t");
        // Ctrl+K opens the search. While it has a question, typing with the
        // keyboard elsewhere does not start the filter, and Escape takes
        // the search off before the filter.
        f.fake
            .seed_chat(serde_json::json!({"id": "c9", "title": "Team lunch", "type": "group"}));
        f.fake.seed_messages(
            "c2",
            vec![serde_json::json!({"id": "w1", "chatID": "c2", "text": "the team meets at 5"})],
        );
        let search = sidebar.read_with(&vcx, |sidebar, _| sidebar.search().clone());
        session.update(&mut vcx, |s, cx| s.close_settings(cx));
        vcx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-k"
        } else {
            "ctrl-k"
        });
        vcx.run_until_parked();
        assert!(search.read_with(&vcx, |s, _| s.is_open()));
        vcx.simulate_input("team");
        vcx.executor()
            .advance_clock(std::time::Duration::from_millis(400));
        vcx.run_until_parked();
        assert_eq!(search.read_with(&vcx, |s, _| s.query().to_owned()), "team");
        until(&mut vcx, &search, |s| !s.searching());
        let asked = f.fake.requests_to("/v1/chats/search").len();
        let total = search.read_with(&vcx, |s, _| s.rows().len());
        assert!(total >= 3, "{total} results");
        // One Enter is one step, and it does not search again.
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(search.read_with(&vcx, |s, _| s.current()), Some(1));
        vcx.simulate_keystrokes("shift-enter");
        vcx.run_until_parked();
        assert_eq!(search.read_with(&vcx, |s, _| s.current()), Some(0));
        vcx.executor()
            .advance_clock(std::time::Duration::from_millis(400));
        vcx.run_until_parked();
        assert_eq!(f.fake.requests_to("/v1/chats/search").len(), asked);
        assert_eq!(search.read_with(&vcx, |s, _| s.query().to_owned()), "team");
        vcx.update(|window, cx| shell.update(cx, |shell, cx| window.focus(&shell.focus, cx)));
        vcx.simulate_keystrokes("z");
        vcx.run_until_parked();
        assert_eq!(state(&mut vcx).0, "t");
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(!search.read_with(&vcx, |s, _| s.active()));
        assert_eq!(state(&mut vcx).0, "t");
        // A search that is open goes with the account too.
        vcx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-k"
        } else {
            "ctrl-k"
        });
        vcx.run_until_parked();
        assert!(search.read_with(&vcx, |s, _| s.active()));
        // Signing out takes the filter with it.
        session.update(&mut vcx, |s, cx| {
            s.close_settings(cx);
            s.sign_out(cx);
        });
        vcx.run_until_parked();
        assert!(!search.read_with(&vcx, |s, _| s.active()));
        assert_eq!(state(&mut vcx).0, "");
    }

    #[gpui::test]
    fn ctrl_f_searches_the_open_conversation_and_enter_steps_once(cx: &mut TestAppContext) {
        let mut f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let events = f.events.take().unwrap();
        cx.update(|cx| crate::store::live::pump(events, session.clone(), thread.clone(), cx));
        cx.update(gpui_component::init);
        let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let window = cx.add_window({
            let (session, thread, slot) = (session.clone(), thread.clone(), slot.clone());
            move |window, cx| {
                let shell = cx.new(|cx| Shell::new(session, thread, window, cx));
                *slot.borrow_mut() = Some(shell.clone());
                gpui_component::Root::new(shell, window, cx)
            }
        });
        let shell: Entity<Shell> = slot.borrow().clone().unwrap();
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == crate::store::thread::ThreadStatus::Ready
        });
        crate::store::testing::settle(cx, std::time::Duration::from_millis(400));
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        vcx.run_until_parked();
        let search = shell.read_with(&vcx, |shell, cx| {
            shell.thread_view().read(cx).search().clone()
        });
        let find = if cfg!(target_os = "macos") {
            "cmd-f"
        } else {
            "ctrl-f"
        };
        vcx.simulate_keystrokes(find);
        vcx.run_until_parked();
        assert!(search.read_with(&vcx, |s, _| s.is_open()));
        // The sidebar's search did not open with it.
        let sidebar = shell.read_with(&vcx, |shell, cx| shell.main().read(cx).sidebar().clone());
        assert!(!sidebar.read_with(&vcx, |s, cx| s.search().read(cx).active()));
        vcx.simulate_input("message 23");
        vcx.executor()
            .advance_clock(std::time::Duration::from_millis(300));
        vcx.run_until_parked();
        until(&mut vcx, &search, |s| {
            !s.searching() && !s.matches().is_empty()
        });
        assert_eq!(search.read_with(&vcx, |s, _| s.current()), Some(0));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(search.read_with(&vcx, |s, _| s.current()), Some(1));
        vcx.simulate_keystrokes("shift-enter");
        vcx.run_until_parked();
        assert_eq!(search.read_with(&vcx, |s, _| s.current()), Some(0));
        // Escape closes the search; the chat stays open.
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(!search.read_with(&vcx, |s, _| s.is_open()));
        assert!(thread.read_with(&vcx, |t, _| t.chat_id().is_some()));
        // The same with the keyboard on the window and not in the thread.
        vcx.simulate_keystrokes(find);
        vcx.run_until_parked();
        assert!(search.read_with(&vcx, |s, _| s.is_open()));
        vcx.update(|window, cx| shell.update(cx, |shell, cx| window.focus(&shell.focus, cx)));
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(!search.read_with(&vcx, |s, _| s.is_open()));
        assert!(thread.read_with(&vcx, |t, _| t.chat_id().is_some()));
    }

    #[gpui::test]
    fn the_people_list_is_drawn_and_closed_by_its_button_and_by_escape(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window =
            cx.add_window(|window, cx| Shell::new(session.clone(), thread.clone(), window, cx));
        cx.update(gpui_component::init);
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        session.update(cx, |s, cx| {
            s.state_mut(cx)
                .upsert_chat(&serde_json::json!({"id": "c2", "participants": {
                "total": 7, "items": [
                    {"id": "@ana:x", "fullName": "Ana", "isAdmin": true},
                    {"id": "@me:x", "fullName": "Scott", "isSelf": true},
                ]}}));
        });
        thread.update(cx, |t, cx| t.open("c2", cx));
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        // The button in the chat's header opens the list.
        let button = vcx
            .debug_bounds("header-members")
            .expect("a members button");
        vcx.simulate_click(button.center(), gpui::Modifiers::default());
        draw(&mut vcx);
        assert_eq!(
            session.read_with(&vcx, |s, _| s.members().map(|m| m.chat_id.clone())),
            Some("c2".to_owned())
        );
        // Both people have a row, the user first.
        let me = vcx
            .debug_bounds("member-@me:x")
            .expect("a row for the user");
        let ana = vcx.debug_bounds("member-@ana:x").expect("a row for Ana");
        assert!(me.origin.y < ana.origin.y);
        let close = vcx.debug_bounds("members-close").expect("a close button");
        vcx.simulate_click(close.center(), gpui::Modifiers::default());
        draw(&mut vcx);
        assert!(session.read_with(&vcx, |s, _| s.members().is_none()));
        assert!(vcx.debug_bounds("members-close").is_none());

        // A click beside the list closes it. A click on the list does not.
        session.update(&mut vcx, |s, cx| s.open_members("c2", cx));
        draw(&mut vcx);
        let row = vcx.debug_bounds("member-@me:x").unwrap();
        vcx.simulate_click(row.center(), gpui::Modifiers::default());
        draw(&mut vcx);
        assert!(session.read_with(&vcx, |s, _| s.members().is_some()));
        vcx.simulate_click(gpui::point(px(6.), px(300.)), gpui::Modifiers::default());
        draw(&mut vcx);
        assert!(session.read_with(&vcx, |s, _| s.members().is_none()));

        // Escape closes the list and leaves the chat open.
        session.update(&mut vcx, |s, cx| s.open_members("c2", cx));
        assert!(
            window
                .update(&mut vcx, |shell, _, cx| shell.key(
                    "escape",
                    Mods::default(),
                    cx
                ))
                .unwrap()
        );
        assert!(session.read_with(&vcx, |s, _| s.members().is_none()));
        assert!(thread.read_with(&vcx, |t, _| t.chat_id().is_some()));
    }

    #[gpui::test]
    fn the_new_chat_dialog_opens_from_the_sidebar_and_by_key_and_starts_a_chat(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::signed_in(cx);
        f.fake
            .seed_contact(serde_json::json!({"id": "@ana:x", "fullName": "Ana"}));
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window =
            cx.add_window(|window, cx| Shell::new(session.clone(), thread.clone(), window, cx));
        cx.update(gpui_component::init);
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.state().chat_list().len() == 2 && !s.state().accounts().is_empty()
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        // The button in the sidebar opens it; Escape closes it.
        let button = vcx.debug_bounds("new-chat").expect("a New chat button");
        vcx.simulate_click(button.center(), gpui::Modifiers::default());
        draw(&mut vcx);
        assert!(session.read_with(&vcx, |s, _| s.new_chat_open()));
        assert!(
            window
                .update(&mut vcx, |shell, _, cx| shell.key(
                    "escape",
                    Mods::default(),
                    cx
                ))
                .unwrap()
        );
        draw(&mut vcx);
        assert!(!session.read_with(&vcx, |s, _| s.new_chat_open()));
        assert!(vcx.debug_bounds("new-chat-start").is_none());

        // A click beside the dialog closes it too.
        session.update(&mut vcx, |s, cx| s.open_new_chat(cx));
        draw(&mut vcx);
        vcx.simulate_click(gpui::point(px(6.), px(300.)), gpui::Modifiers::default());
        draw(&mut vcx);
        assert!(!session.read_with(&vcx, |s, _| s.new_chat_open()));

        // Ctrl+N opens it, and typing goes to its search box.
        let ctrl = Mods {
            control: !cfg!(target_os = "macos"),
            platform: cfg!(target_os = "macos"),
            ..Mods::default()
        };
        assert!(
            window
                .update(&mut vcx, |shell, _, cx| shell.key("n", ctrl, cx))
                .unwrap()
        );
        draw(&mut vcx);
        let dialog = window
            .read_with(&vcx, |shell, _| shell.new_chat_dialog().cloned())
            .unwrap()
            .expect("the dialog opened");
        vcx.simulate_input("an");
        draw(&mut vcx);
        vcx.executor()
            .advance_clock(std::time::Duration::from_millis(400));
        let store = dialog.read_with(&vcx, |dialog, _| dialog.store().clone());
        until(&mut vcx, &store, |store| store.found().len() == 1);
        draw(&mut vcx);
        // Start chat does nothing until a contact is picked.
        let start = vcx
            .debug_bounds("new-chat-start")
            .expect("a Start chat button");
        vcx.simulate_click(start.center(), gpui::Modifiers::default());
        draw(&mut vcx);
        assert!(session.read_with(&vcx, |s, _| s.new_chat_open()));
        let row = vcx.debug_bounds("contact-@ana:x").expect("a row for Ana");
        vcx.simulate_click(row.center(), gpui::Modifiers::default());
        draw(&mut vcx);
        assert!(store.read_with(&vcx, |store, _| store.is_selected("@ana:x")));
        vcx.simulate_click(start.center(), gpui::Modifiers::default());
        until(&mut vcx, &session, |s| !s.new_chat_open());
        assert!(session.read_with(&vcx, |s, _| {
            s.active_chat()
                .is_some_and(|id| id.starts_with("!created-"))
        }));
        draw(&mut vcx);
        assert!(
            window
                .read_with(&vcx, |shell, _| shell.new_chat_dialog().is_none())
                .unwrap()
        );
    }

    #[gpui::test]
    fn tab_stays_inside_the_new_chat_dialog(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let window = cx.add_window({
            let (session, thread, slot) = (session.clone(), thread.clone(), slot.clone());
            move |window, cx| {
                let shell = cx.new(|cx| Shell::new(session, thread, window, cx));
                *slot.borrow_mut() = Some(shell.clone());
                gpui_component::Root::new(shell, window, cx)
            }
        });
        let shell: Entity<Shell> = slot.borrow().clone().unwrap();
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        thread.update(cx, |t, cx| t.open("c1", cx));
        cx.run_until_parked();
        session.update(cx, |s, cx| s.open_new_chat(cx));
        cx.run_until_parked();
        let dialog = shell
            .read_with(cx, |shell, _| shell.new_chat_dialog().cloned())
            .expect("the dialog opened");
        let view = shell.read_with(cx, |shell, _| shell.thread_view().clone());
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        // Focus events are only told to an active window.
        vcx.update(|window, _| window.activate_window());
        vcx.run_until_parked();
        let inside = |vcx: &mut gpui::VisualTestContext| {
            vcx.update(|window, cx| {
                (
                    dialog.read(cx).has_focus(window, cx),
                    view.read(cx).composer_focused(window, cx),
                )
            })
        };
        assert_eq!(inside(&mut vcx), (true, false));
        for key in ["tab", "tab", "shift-tab", "shift-tab"] {
            vcx.simulate_keystrokes(key);
            vcx.run_until_parked();
            assert_eq!(inside(&mut vcx), (true, false), "after {key}");
        }
        // What is typed goes to the search, not to the message box.
        vcx.simulate_input("x");
        vcx.run_until_parked();
        assert_eq!(view.read_with(&vcx, |view, cx| view.composer_text(cx)), "");
    }

    #[gpui::test]
    fn the_tools_list_opens_from_the_settings_and_closes(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        f.fake.seed_mcp_tool(
            serde_json::json!({"name": "search_messages", "description": "Search every chat.", "inputSchema": {}}),
        );
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window =
            cx.add_window(|window, cx| Shell::new(session.clone(), thread.clone(), window, cx));
        cx.update(gpui_component::init);
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        session.update(&mut vcx, |s, cx| s.open_settings(cx));
        draw(&mut vcx);
        let button = vcx
            .debug_bounds("settings-mcp-tools")
            .expect("a button in the settings");
        vcx.simulate_click(button.center(), gpui::Modifiers::default());
        until(&mut vcx, &session, |s| {
            s.tools().is_some_and(|tools| !tools.loading)
        });
        draw(&mut vcx);
        assert!(!session.read_with(&vcx, |s, _| s.settings_open()));
        assert!(vcx.debug_bounds("tool-search_messages").is_some());
        let close = vcx.debug_bounds("tools-close").expect("a close button");
        vcx.simulate_click(close.center(), gpui::Modifiers::default());
        draw(&mut vcx);
        assert!(session.read_with(&vcx, |s, _| s.tools().is_none()));
        // Escape closes it too.
        session.update(&mut vcx, |s, cx| s.open_tools(cx));
        assert!(
            window
                .update(&mut vcx, |shell, _, cx| shell.key(
                    "escape",
                    Mods::default(),
                    cx
                ))
                .unwrap()
        );
        assert!(session.read_with(&vcx, |s, _| s.tools().is_none()));
    }

    #[gpui::test]
    fn a_key_or_a_dialog_closes_the_menu_of_views(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let window =
            cx.add_window(|window, cx| Shell::new(session.clone(), thread.clone(), window, cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        thread.update(cx, |t, cx| t.open("c1", cx));
        cx.run_until_parked();
        let sidebar = window
            .read_with(cx, |shell, cx| shell.main.read(cx).sidebar().clone())
            .unwrap();
        let open = |cx: &mut TestAppContext| {
            sidebar.update(cx, |sidebar, cx| {
                if !sidebar.view_menu_open() {
                    sidebar.toggle_view_menu(cx);
                }
            });
            cx.run_until_parked();
        };
        let is_open = |cx: &mut TestAppContext| sidebar.read_with(cx, |s, _| s.view_menu_open());
        // Escape closes the menu and nothing else: the chat stays open.
        open(cx);
        assert!(
            window
                .update(cx, |shell, _, cx| shell.key("escape", Mods::default(), cx))
                .unwrap()
        );
        assert!(!is_open(cx));
        assert!(thread.read_with(cx, |t, _| t.chat_id().is_some()));
        // Any other key closes it too, and still does what it does.
        open(cx);
        let ctrl = Mods {
            control: !cfg!(target_os = "macos"),
            platform: cfg!(target_os = "macos"),
            ..Mods::default()
        };
        window
            .update(cx, |shell, _, cx| shell.key("n", ctrl, cx))
            .unwrap();
        cx.run_until_parked();
        assert!(!is_open(cx));
        assert!(session.read_with(cx, |s, _| s.new_chat_open()));
        session.update(cx, |s, cx| s.close_new_chat(cx));
        cx.run_until_parked();
        // A dialog that opens some other way closes it as well.
        open(cx);
        session.update(cx, |s, cx| s.open_settings(cx));
        cx.run_until_parked();
        assert!(!is_open(cx));
    }
}
