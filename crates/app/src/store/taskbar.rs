//! The taskbar button: the unread count on it and its flashing. What is
//! shown and when is decided in the session by `model::taskbar`; the
//! window system's part is behind `Taskbar`.

use gpui::App;

/// The app's button on the taskbar.
pub trait Taskbar {
    /// Puts the unread count on the button; none takes the badge away.
    fn badge(&self, count: u32, cx: &mut App);
    /// Starts or stops the button's flashing.
    fn flash(&self, on: bool, cx: &mut App);
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{Entity, TestAppContext};
    use serde_json::{Value, json};

    use super::*;
    use crate::store::session::Session;
    use crate::store::thread::tests::opened_app;

    #[derive(Default)]
    struct Seen {
        badges: RefCell<Vec<u32>>,
        flashes: RefCell<Vec<bool>>,
    }

    impl Taskbar for Seen {
        fn badge(&self, count: u32, _: &mut App) {
            self.badges.borrow_mut().push(count);
        }
        fn flash(&self, on: bool, _: &mut App) {
            self.flashes.borrow_mut().push(on);
        }
    }

    fn with_taskbar(session: &Entity<Session>, cx: &mut TestAppContext) -> Rc<Seen> {
        let seen = Rc::new(Seen::default());
        session.update(cx, |s, cx| s.set_taskbar(seen.clone(), cx));
        seen
    }

    fn frame(chat_id: &str, entry: Value) -> Value {
        json!({
            "type": "message.upserted", "chatID": chat_id,
            "ids": [entry["id"].clone()], "entries": [entry],
        })
    }

    #[gpui::test]
    fn the_badge_follows_the_unread_total_and_is_set_once_for_each_change(cx: &mut TestAppContext) {
        let (_f, session, _thread) = opened_app(cx);
        let seen = with_taskbar(&session, cx);
        // The count goes out as soon as there is a button to put it on.
        assert_eq!(seen.badges.borrow().as_slice(), [2]);
        let set = |cx: &mut TestAppContext, chat: Value| {
            session.update(cx, |s, cx| {
                s.state_mut(cx).upsert_chat(&chat);
                s.sync_taskbar(cx);
                // Asked again with nothing changed.
                s.sync_taskbar(cx);
            });
        };
        set(cx, json!({"id": "c1", "unreadCount": 0}));
        set(cx, json!({"id": "c2", "unreadCount": 0}));
        assert_eq!(seen.badges.borrow().last(), Some(&0));
        seen.badges.borrow_mut().clear();
        seen.badges.borrow_mut().push(0);
        set(cx, json!({"id": "c1", "unreadCount": 3}));
        set(cx, json!({"id": "c2", "unreadCount": 4}));
        assert_eq!(seen.badges.borrow().as_slice(), [0, 3, 7]);
        // An archived chat and one merged into another do not count.
        set(
            cx,
            json!({"id": "c2", "unreadCount": 4, "isArchived": true}),
        );
        set(
            cx,
            json!({"id": "c1", "unreadCount": 3, "mergedIntoChatID": "c2"}),
        );
        assert_eq!(seen.badges.borrow().as_slice(), [0, 3, 7, 3, 0]);
    }

    #[gpui::test]
    fn the_button_flashes_for_a_message_in_the_background_until_the_window_is_back(
        cx: &mut TestAppContext,
    ) {
        let (_f, session, _thread) = opened_app(cx);
        let seen = with_taskbar(&session, cx);
        let from_sam = || frame("c1", json!({"id": "n1", "text": "hi"}));
        let own = frame("c1", json!({"id": "n2", "text": "hi", "isSender": true}));
        session.update(cx, |s, cx| {
            // In front: nothing.
            s.flash_for(&from_sam(), cx);
            s.set_window_active(false, cx);
            // The user's own message, and a frame for no chat: nothing.
            s.flash_for(&own, cx);
            s.flash_for(&frame("", json!({"id": "n3"})), cx);
        });
        assert!(seen.flashes.borrow().is_empty());
        session.update(cx, |s, cx| {
            s.flash_for(&from_sam(), cx);
            // Flashing already: not started again.
            s.flash_for(&from_sam(), cx);
        });
        assert_eq!(seen.flashes.borrow().as_slice(), [true]);
        session.update(cx, |s, cx| s.set_window_active(true, cx));
        assert_eq!(seen.flashes.borrow().as_slice(), [true, false]);
        // Coming back again stops nothing.
        session.update(cx, |s, cx| {
            s.set_window_active(false, cx);
            s.set_window_active(true, cx);
        });
        assert_eq!(seen.flashes.borrow().as_slice(), [true, false]);
    }

    #[gpui::test]
    fn the_flash_does_not_wait_for_the_notification_settings(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        let seen = with_taskbar(&session, cx);
        let mut patch = serde_json::Map::new();
        patch.insert("notifyEnabled".into(), json!(false));
        session.update(cx, |s, cx| {
            s.save_settings(patch, cx);
            s.set_window_active(false, cx);
        });
        // By the way Beeper's frames come in.
        f.deliver("c1", json!({"id": "n9", "text": "hi", "senderName": "Sam"}));
        let _ = &thread;
        crate::store::testing::until_true(cx, "the flash", || {
            seen.flashes.borrow().as_slice() == [true]
        });
    }
}
