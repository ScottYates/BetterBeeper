//! The icon in the notification area. Whether it is there and what it
//! counts is decided in the session by `model::tray`; the window system's
//! part is behind `Tray`.

use gpui::App;

/// The app's icon in the notification area.
pub trait Tray {
    /// Shows the icon with this unread count, or takes it away. With the
    /// icon shown, a minimized window is hidden from the taskbar.
    fn set(&self, on: bool, unread: u32, cx: &mut App);
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::TestAppContext;
    use serde_json::json;

    use super::*;
    use crate::store::testing::until;
    use crate::store::thread::tests::opened_app;

    #[derive(Default)]
    struct Seen(RefCell<Vec<(bool, u32)>>);

    impl Tray for Seen {
        fn set(&self, on: bool, unread: u32, _: &mut App) {
            self.0.borrow_mut().push((on, unread));
        }
    }

    #[gpui::test]
    fn the_icon_follows_the_setting_and_the_unread_total(cx: &mut TestAppContext) {
        let (_f, session, _thread) = opened_app(cx);
        let seen = Rc::new(Seen::default());
        session.update(cx, |s, cx| s.set_tray(seen.clone(), cx));
        // The setting is off: the icon is told so once, and counts do not
        // reach it.
        assert_eq!(seen.0.borrow().as_slice(), [(false, 2)]);
        session.update(cx, |s, cx| s.sync_tray(cx));
        assert_eq!(seen.0.borrow().len(), 1);
        // Turned on: the icon shows with the count there is.
        let mut patch = serde_json::Map::new();
        patch.insert("minimizeToTray".to_owned(), json!(true));
        session.update(cx, |s, cx| s.save_settings(patch, cx));
        until(cx, &session, |s| s.settings().minimize_to_tray);
        // As the shell does at every change of the session.
        session.update(cx, |s, cx| s.sync_taskbar(cx));
        assert_eq!(seen.0.borrow().last().copied(), Some((true, 2)));
        // The count changes: once for each change.
        let said = seen.0.borrow().len();
        session.update(cx, |s, cx| {
            s.state_mut(cx)
                .upsert_chat(&json!({"id": "c2", "unreadCount": 5}));
        });
        session.update(cx, |s, cx| {
            s.sync_tray(cx);
            s.sync_tray(cx);
        });
        assert_eq!(seen.0.borrow().len(), said + 1);
        assert!(
            seen.0
                .borrow()
                .last()
                .is_some_and(|(on, unread)| *on && *unread > 2)
        );
    }

    #[gpui::test]
    fn a_window_back_from_the_tray_gets_its_count_again_and_none_flashes_while_hidden(
        cx: &mut TestAppContext,
    ) {
        #[derive(Default)]
        struct Button {
            badges: RefCell<Vec<u32>>,
            flashes: RefCell<Vec<bool>>,
        }
        impl crate::store::taskbar::Taskbar for Button {
            fn badge(&self, count: u32, _: &mut App) {
                self.badges.borrow_mut().push(count);
            }
            fn flash(&self, on: bool, _: &mut App) {
                self.flashes.borrow_mut().push(on);
            }
        }
        let (_f, session, _thread) = opened_app(cx);
        let button = Rc::new(Button::default());
        session.update(cx, |s, cx| s.set_taskbar(button.clone(), cx));
        assert_eq!(button.badges.borrow().as_slice(), [2]);
        let frame = json!({"type": "message.upserted", "chatID": "c2", "ids": ["n1"],
            "entries": [{"id": "n1", "chatID": "c2", "text": "hi"}]});
        // Hidden: a message does not flash a button that is not there.
        session.update(cx, |s, cx| {
            s.set_window_active(false, cx);
            s.window_hidden(true, cx);
            s.flash_for(&frame, cx);
        });
        assert!(button.flashes.borrow().is_empty());
        // Back: the new button is given the count, though it has not
        // changed.
        session.update(cx, |s, cx| s.window_hidden(false, cx));
        assert_eq!(button.badges.borrow().as_slice(), [2, 2]);
        // And a message flashes it, as before.
        session.update(cx, |s, cx| s.flash_for(&frame, cx));
        assert_eq!(button.flashes.borrow().as_slice(), [true]);
    }
}
