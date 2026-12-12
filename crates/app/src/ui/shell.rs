//! The root view of the main window.

use gpui::{AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Window, div};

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
    session: Entity<Session>,
    connect: Entity<ConnectScreen>,
    main: Entity<MainLayout>,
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
        let thread_view =
            cx.new(|cx| ThreadView::new(thread, session.clone(), avatars, window, cx));
        main.update(cx, |main, cx| main.set_thread(thread_view.into(), cx));
        // The theme follows the settings and the system. It is applied here
        // as well as at start-up because building the window's root sets the
        // component library's own colours.
        crate::ui::theme::sync(&session.read(cx).settings().clone(), true, cx);
        cx.observe(&session, |_, session, cx| {
            let settings = session.read(cx).settings().clone();
            crate::ui::theme::sync(&settings, false, cx);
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
        Shell {
            session,
            connect,
            main,
        }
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let root = div()
            .size_full()
            .bg(color(t.bg))
            .text_color(color(t.text))
            .text_size(gpui::px(t.scaled(14.0)));
        match self.showing(cx) {
            Showing::Starting => root
                .flex()
                .items_center()
                .justify_center()
                .text_color(color(t.text_dim))
                .child("Starting\u{2026}"),
            Showing::Connect => root.child(self.connect.clone()),
            Showing::Main => root.child(self.main.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::store::testing::{Fixture, until};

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
}
