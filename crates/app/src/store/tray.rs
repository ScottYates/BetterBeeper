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
        session.update(cx, |s, cx| s.sync_tray(cx));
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
}
