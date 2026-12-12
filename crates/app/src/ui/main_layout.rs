//! The signed-in window: the chat list, a splitter, and the thread.

use gpui::{
    AnyView, AppContext, Context, CursorStyle, Entity, FontWeight, InteractiveElement, IntoElement,
    MouseButton, MouseMoveEvent, ParentElement, Render, Styled, Window, div, px,
};

use crate::model::layout;
use crate::store::avatars::Avatars;
use crate::store::session::Session;
use crate::ui::sidebar::Sidebar;
use crate::ui::theme::{color, tokens};

pub const SPLITTER_WIDTH: f32 = 5.0;

pub struct MainLayout {
    session: Entity<Session>,
    sidebar: Entity<Sidebar>,
    /// What is drawn right of the splitter once a chat is open.
    thread: Option<AnyView>,
    dragging: bool,
}

impl MainLayout {
    pub fn new(session: Entity<Session>, avatars: Entity<Avatars>, cx: &mut Context<Self>) -> Self {
        let sidebar = cx.new(|cx| Sidebar::new(session.clone(), avatars, cx));
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        MainLayout {
            session,
            sidebar,
            thread: None,
            dragging: false,
        }
    }

    pub fn sidebar(&self) -> &Entity<Sidebar> {
        &self.sidebar
    }

    /// Sets the view that shows the open chat.
    pub fn set_thread(&mut self, thread: AnyView, cx: &mut Context<Self>) {
        self.thread = Some(thread);
        cx.notify();
    }

    pub fn dragging(&self) -> bool {
        self.dragging
    }

    pub fn start_drag(&mut self, cx: &mut Context<Self>) {
        self.dragging = true;
        cx.notify();
    }

    /// Moves the splitter to `x` pixels from the window's left edge.
    pub fn drag_to(&mut self, x: f32, cx: &mut Context<Self>) {
        if self.dragging {
            self.session
                .update(cx, |session, cx| session.set_sidebar_width(x, cx));
        }
    }

    pub fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.dragging {
            self.dragging = false;
            cx.notify();
        }
    }
}

/// What the thread area shows while no chat is open.
fn empty_thread(cx: &gpui::App) -> impl IntoElement {
    let t = tokens(cx);
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .child(
            div()
                .size(px(56.))
                .rounded(px(16.))
                .bg(color(t.bg_elev_2))
                .text_color(color(t.text_faint))
                .text_size(px(t.scaled(26.)))
                .font_weight(FontWeight::BOLD)
                .flex()
                .items_center()
                .justify_center()
                .child("B"),
        )
        .child(
            div()
                .text_size(px(t.scaled(17.)))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Select a chat"),
        )
        .child(
            div()
                .text_color(color(t.text_dim))
                .child("Your Beeper conversations show up here, live."),
        )
}

impl Render for MainLayout {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let session = self.session.read(cx);
        let window_width = f32::from(window.viewport_size().width);
        let width = layout::sidebar_width(session.sidebar_width(), window_width);
        let has_chat = session.active_chat().is_some();

        let splitter = div()
            .id("splitter-sidebar")
            .w(px(SPLITTER_WIDTH))
            .h_full()
            .flex_none()
            .cursor(CursorStyle::ResizeLeftRight)
            .bg(color(if self.dragging { t.accent } else { t.bg }))
            .hover(|style| style.bg(color(t.accent)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.start_drag(cx)),
            );

        let thread_area = div().flex_1().min_w_0().h_full().bg(color(t.bg));
        let thread_area = match (&self.thread, has_chat) {
            (Some(thread), true) => thread_area.child(thread.clone()),
            _ => thread_area.child(empty_thread(cx)),
        };

        div()
            .size_full()
            .flex()
            .bg(color(t.bg))
            .text_color(color(t.text))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if this.dragging {
                    if event.pressed_button == Some(MouseButton::Left) {
                        this.drag_to(f32::from(event.position.x), cx);
                    } else {
                        // The button was let go outside the window.
                        this.end_drag(cx);
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_drag(cx)),
            )
            .child(
                div()
                    .w(px(width))
                    .h_full()
                    .flex_none()
                    .child(self.sidebar.clone()),
            )
            .child(splitter)
            .child(thread_area)
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::store::testing::Fixture;

    #[gpui::test]
    fn the_splitter_moves_the_sidebar_only_while_it_is_held(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        let window = cx.add_window({
            let session = session.clone();
            move |_, cx| MainLayout::new(session, avatars, cx)
        });
        cx.run_until_parked();
        window
            .update(cx, |layout, _, cx| layout.drag_to(420.0, cx))
            .unwrap();
        assert_eq!(session.read_with(cx, |s, _| s.sidebar_width()), 300.0);
        window
            .update(cx, |layout, _, cx| {
                layout.start_drag(cx);
                layout.drag_to(420.0, cx);
                layout.drag_to(90.0, cx);
            })
            .unwrap();
        assert_eq!(session.read_with(cx, |s, _| s.sidebar_width()), 200.0);
        window
            .update(cx, |layout, _, cx| {
                layout.end_drag(cx);
                layout.drag_to(500.0, cx);
            })
            .unwrap();
        assert_eq!(session.read_with(cx, |s, _| s.sidebar_width()), 200.0);
        cx.run_until_parked();
    }
}
