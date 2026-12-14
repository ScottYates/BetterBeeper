//! The menu bar across the top of the window.

use gpui::{
    Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, deferred, div, px,
};
use gpui_base::ElementExt as _;

use crate::model::menu::{Command, Entry, MENUS};
use crate::store::session::Session;
use crate::ui::theme::{color, tokens};

pub struct MenuBar {
    session: Entity<Session>,
    /// Which menu is open.
    open: Option<usize>,
    /// The menu a press outside it just closed, and when. The press may
    /// have been on that menu's own label, whose click must not open it
    /// again.
    closed: Option<(usize, std::time::Instant)>,
}

impl MenuBar {
    pub fn new(session: Entity<Session>, _cx: &mut Context<Self>) -> Self {
        MenuBar {
            session,
            open: None,
            closed: None,
        }
    }

    pub fn open(&self) -> Option<usize> {
        self.open
    }

    pub fn toggle(&mut self, menu: usize, cx: &mut Context<Self>) {
        if let Some((closed, at)) = self.closed.take()
            && closed == menu
            && at.elapsed() < std::time::Duration::from_millis(400)
        {
            return;
        }
        self.open = if self.open == Some(menu) {
            None
        } else {
            Some(menu)
        };
        self.tell_session(cx);
        cx.notify();
    }

    /// The session knows whether a menu is open, so the message box
    /// does not send on an Enter meant for the menu.
    fn tell_session(&mut self, cx: &mut Context<Self>) {
        let open = self.open.is_some();
        self.session
            .update(cx, |session, cx| session.set_menu_open(open, cx));
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.open.take().is_some() {
            self.tell_session(cx);
            cx.notify();
        }
    }

    /// A press landed outside the open menu.
    pub fn pressed_outside(&mut self, cx: &mut Context<Self>) {
        self.closed = self.open.map(|menu| (menu, std::time::Instant::now()));
        self.close(cx);
    }

    /// Does a command and closes the menu.
    pub fn choose(&mut self, command: Command, cx: &mut Context<Self>) {
        self.close(cx);
        run(&self.session, command, cx);
    }
}

/// Does a menu command, from the menu or from its key.
pub fn run(session: &Entity<Session>, command: Command, cx: &mut gpui::App) {
    match command {
        Command::Quit => {
            // Quitting does not close the window first, so what closing
            // does is done here.
            session.update(cx, |session, _| session.flush_window());
            session.read(cx).backend().service().shutdown();
            cx.quit();
        }
        Command::Settings => session.update(cx, |session, cx| session.open_settings(cx)),
        other => {
            session.update(cx, |session, cx| session.run_command(other, cx));
        }
    }
}

impl Render for MenuBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let open = self.open;
        div()
            // A press on the menus leaves the keyboard where it is: the
            // Edit menu works on the box it is in.
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .flex()
            .flex_none()
            .items_center()
            .h(px(t.scaled(28.)))
            // Text selected in a message stays selected, so Copy finds it.
            .keep_text_selection("menu-bar")
            .px(px(6.))
            .gap(px(2.))
            .bg(color(t.bg_elev))
            .border_b_1()
            .border_color(color(t.border_soft))
            .text_size(px(t.scaled(12.5)))
            .children(MENUS.iter().enumerate().map(|(ix, menu)| {
                let is_open = open == Some(ix);
                let label = div()
                    .id(("menu", ix))
                    .debug_selector(|| format!("menu-{}", menu.label))
                    .px(px(9.))
                    .py(px(3.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_color(color(if is_open { t.text } else { t.text_dim }))
                    .hover(|style| style.bg(color(t.bg_hover)))
                    .child(menu.label)
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle(ix, cx)));
                let label = if is_open {
                    label.bg(color(t.bg_hover))
                } else {
                    label
                };
                let list = is_open.then(|| {
                    let entries = menu
                        .entries
                        .iter()
                        .enumerate()
                        .map(|(n, entry)| match *entry {
                            Entry::Separator => div()
                                .my(px(4.))
                                .h(px(1.))
                                .bg(color(t.border_soft))
                                .into_any_element(),
                            Entry::Item {
                                label,
                                keys,
                                command,
                            } => div()
                                .id(("menu-item", ix * 100 + n))
                                .debug_selector(|| format!("menu-item-{label}"))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(24.))
                                .px(px(10.))
                                .py(px(5.))
                                .rounded(px(5.))
                                .cursor_pointer()
                                .hover(|style| style.bg(color(t.bg_hover)))
                                .child(label)
                                .child(div().text_color(color(t.text_faint)).child(keys))
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.choose(command, cx)),
                                )
                                .into_any_element(),
                        });
                    deferred(
                        div()
                            .absolute()
                            .top(px(t.scaled(26.)))
                            .left_0()
                            .min_w(px(t.scaled(230.)))
                            .p(px(5.))
                            .rounded(px(8.))
                            .bg(color(t.bg_elev))
                            .border_1()
                            .border_color(color(t.border))
                            .text_color(color(t.text))
                            .occlude()
                            // As on the bar: a press here does not move
                            // the keyboard or drop selected text.
                            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                                window.prevent_default()
                            })
                            .keep_text_selection(("menu-list", ix))
                            .on_mouse_down_out(
                                cx.listener(|this, _, _, cx| this.pressed_outside(cx)),
                            )
                            .children(entries),
                    )
                    .with_priority(2)
                });
                div().relative().child(label).children(list)
            }))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext, TestAppContext};

    use super::*;
    use crate::store::testing::Fixture;

    #[gpui::test]
    fn a_menu_opens_closes_and_does_what_its_entry_says(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let window = cx.add_window({
            let session = session.clone();
            move |_, cx| MenuBar::new(session, cx)
        });
        window
            .update(cx, |bar, _, cx| {
                assert_eq!(bar.open(), None);
                bar.toggle(1, cx);
                assert_eq!(bar.open(), Some(1));
                bar.toggle(0, cx);
                assert_eq!(bar.open(), Some(0));
                bar.toggle(0, cx);
                assert_eq!(bar.open(), None);
                bar.toggle(0, cx);
            })
            .unwrap();
        cx.run_until_parked();
        window
            .update(cx, |bar, _, cx| {
                bar.choose(Command::Settings, cx);
                assert_eq!(bar.open(), None);
            })
            .unwrap();
        assert!(session.read_with(cx, |s, _| s.settings_open()));
        window
            .update(cx, |bar, _, cx| bar.choose(Command::TextLarger, cx))
            .unwrap();
        assert_eq!(session.read_with(cx, |s, _| s.text_scale()), 1.15);
    }

    #[gpui::test]
    fn pressing_an_open_menus_label_closes_it_and_does_not_reopen_it(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let window = cx.add_window(move |_, cx| MenuBar::new(session, cx));
        window
            .update(cx, |bar, _, cx| {
                bar.toggle(1, cx);
                // The press closes it; the click that follows is on its label.
                bar.pressed_outside(cx);
                bar.toggle(1, cx);
                assert_eq!(bar.open(), None);
                // The next click opens it as usual.
                bar.toggle(1, cx);
                assert_eq!(bar.open(), Some(1));
                // A press outside and then a click on another label opens that one.
                bar.pressed_outside(cx);
                bar.toggle(2, cx);
                assert_eq!(bar.open(), Some(2));
            })
            .unwrap();
    }
}
