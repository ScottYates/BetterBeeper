//! The menu bar across the top of the window.

use gpui::{
    Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, deferred, div, px,
};

use crate::model::menu::{Command, Entry, MENUS};
use crate::store::session::Session;
use crate::ui::theme::{color, tokens};

pub struct MenuBar {
    session: Entity<Session>,
    /// Which menu is open.
    open: Option<usize>,
}

impl MenuBar {
    pub fn new(session: Entity<Session>, _cx: &mut Context<Self>) -> Self {
        MenuBar {
            session,
            open: None,
        }
    }

    pub fn open(&self) -> Option<usize> {
        self.open
    }

    pub fn toggle(&mut self, menu: usize, cx: &mut Context<Self>) {
        self.open = if self.open == Some(menu) {
            None
        } else {
            Some(menu)
        };
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.open.take().is_some() {
            cx.notify();
        }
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
        Command::Quit => cx.quit(),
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
            .flex()
            .flex_none()
            .items_center()
            .h(px(t.scaled(28.)))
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
                            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close(cx)))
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
}
