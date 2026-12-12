//! The root view of the main window.

use gpui::{AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Window, div};

use crate::store::avatars::Avatars;
use crate::store::session::{Phase, Session};
use crate::ui::connect::ConnectScreen;
use crate::ui::main_layout::MainLayout;
use crate::ui::theme::{color, tokens};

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
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let connect = cx.new(|cx| ConnectScreen::new(session.clone(), window, cx));
        let avatars = cx.new(|cx| Avatars::new(session.read(cx).backend().clone(), cx));
        let main = cx.new(|cx| MainLayout::new(session.clone(), avatars, cx));
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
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
        let root = div().size_full().bg(color(t.bg)).text_color(color(t.text));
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
        let window = cx.add_window(|window, cx| Shell::new(session.clone(), window, cx));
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
