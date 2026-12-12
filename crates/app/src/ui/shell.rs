//! The root view of the main window.

use crate::model::menu::command_for_key;
use crate::store::session::UpdateState;
use crate::ui::button::{Kind, button};
use crate::ui::menu_bar::MenuBar;
use crate::ui::settings::SettingsDialog;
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
    session: Entity<Session>,
    connect: Entity<ConnectScreen>,
    main: Entity<MainLayout>,
    menu: Entity<MenuBar>,
    /// The settings dialog, while it is open.
    settings: Option<Entity<SettingsDialog>>,
    focus: gpui::FocusHandle,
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
        cx.observe(&session, |this, session, cx| {
            let settings = session.read(cx).settings().clone();
            crate::ui::theme::sync(&settings, false, cx);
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
        let menu = cx.new(|cx| MenuBar::new(session.clone(), cx));
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Shell {
            session,
            connect,
            main,
            menu,
            settings: None,
            focus,
        }
    }

    pub fn menu(&self) -> &Entity<MenuBar> {
        &self.menu
    }

    pub fn settings_dialog(&self) -> Option<&Entity<SettingsDialog>> {
        self.settings.as_ref()
    }

    /// Does what a key means: a menu command, or Escape closing whatever
    /// is open on top.
    pub fn key(&mut self, key: &str, ctrl: bool, cx: &mut Context<Self>) -> bool {
        if key == "escape" {
            if self.menu.read(cx).open().is_some() {
                self.menu.update(cx, |menu, cx| menu.close(cx));
                return true;
            }
            if self.session.read(cx).settings_open() {
                self.session
                    .update(cx, |session, cx| session.close_settings(cx));
                return true;
            }
            return false;
        }
        match command_for_key(key, ctrl) {
            Some(command) => {
                crate::ui::menu_bar::run(&self.session, command, cx);
                true
            }
            None => false,
        }
    }

    /// The bar that tells of a newer build, or of what a check found.
    fn update_bar(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let t = tokens(cx);
        let session = self.session.read(cx);
        let text = session.update_banner()?;
        let page = match session.update() {
            UpdateState::Available(release) => Some(release.page_url.clone()),
            _ => None,
        };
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
            .children(page.map(|url| {
                button(
                    "update-open",
                    "Open the download page",
                    Kind::Primary,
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                let keys = &event.keystroke;
                if this.key(
                    &keys.key,
                    keys.modifiers.control || keys.modifiers.platform,
                    cx,
                ) {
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
        // The dialog is drawn over everything, on a dimmed window that
        // takes the clicks meant for what is behind it.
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
                .update(cx, |shell, _, cx| shell.key(",", true, cx))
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
                .update(cx, |shell, _, cx| shell.key("escape", false, cx))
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
                .update(cx, |shell, _, cx| shell.key("escape", false, cx))
                .unwrap()
        );
        assert!(
            window
                .update(cx, |shell, _, cx| shell.key("=", true, cx))
                .unwrap()
        );
        assert_eq!(session.read_with(cx, |s, _| s.text_scale()), 1.15);
        assert!(
            !window
                .update(cx, |shell, _, cx| shell.key("x", false, cx))
                .unwrap()
        );
    }
}
