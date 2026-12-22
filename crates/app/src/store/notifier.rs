//! Desktop notifications: showing one for a message that arrived, and
//! what a click on one does. What is shown is decided in `model::notify`;
//! the window system's part is behind `Toaster`.

use gpui::{App, Entity};

use super::session::Session;
use super::thread::ThreadStore;
use crate::model::notify::Toast;

/// The id the window system knows the app by. Not the Electron app's: the
/// two run side by side, and a notification says which one it came from.
pub const APP_ID: &str = "com.yates.better-beeper.rust";

/// Shows notifications.
pub trait Toaster {
    fn show(&self, toast: &Toast, cx: &mut App);
}

/// The window system's own notifications. The chat is the notification's
/// tag: a click gives it back, and a newer message in the same chat takes
/// the place of the one before.
pub struct SystemToaster;

impl Toaster for SystemToaster {
    fn show(&self, toast: &Toast, cx: &mut App) {
        cx.show_system_notification(system_notification(toast));
        // gpui's notification makes no sound of its own.
        if !toast.silent {
            crate::platform::sound::notification();
        }
    }
}

fn system_notification(toast: &Toast) -> gpui::SystemNotification {
    gpui::SystemNotification {
        tag: toast.chat_id.clone().into(),
        title: toast.title.clone().into(),
        body: toast.body.clone().into(),
        actions: Vec::new(),
    }
}

/// A notification was clicked: its chat opens and the keyboard goes to
/// the message box, as when the chat is clicked in the list. Bringing the
/// window to the front is the caller's part.
pub fn clicked(
    chat_id: &str,
    session: &Entity<Session>,
    thread: &Entity<ThreadStore>,
    cx: &mut App,
) {
    let chat_id = chat_id.trim();
    if chat_id.is_empty() {
        return;
    }
    thread.update(cx, |thread, cx| thread.open(chat_id, cx));
    // A reminder's notification goes to the message it is about.
    let reminded = session.update(cx, |session, _| session.take_reminded(chat_id));
    if let Some(message_id) = reminded {
        thread.update(cx, |thread, cx| thread.go_to(&message_id, cx));
    }
    session.update(cx, |session, cx| session.ask_composer_focus(cx));
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use bb_core::ServiceEvent;
    use bb_core::events::Event;
    use gpui::TestAppContext;
    use serde_json::{Value, json};

    use super::*;
    use crate::store::live;
    use crate::store::testing::{settle, until_true};
    use crate::store::thread::tests::opened_app;

    #[cfg(not(windows))]
    #[gpui::test]
    fn the_sound_goes_with_a_notification_unless_it_is_silent(cx: &mut TestAppContext) {
        use std::sync::atomic::Ordering::Relaxed;
        let toast = |silent| Toast {
            chat_id: "c1".to_owned(),
            title: "Ana".to_owned(),
            body: "hello".to_owned(),
            silent,
        };
        // No other test shows a notification through the system.
        let before = crate::platform::sound::ASKED.load(Relaxed);
        cx.update(|cx| SystemToaster.show(&toast(true), cx));
        assert_eq!(crate::platform::sound::ASKED.load(Relaxed), before);
        cx.update(|cx| SystemToaster.show(&toast(false), cx));
        assert_eq!(crate::platform::sound::ASKED.load(Relaxed), before + 1);
    }

    #[derive(Default)]
    struct Shown(RefCell<Vec<Toast>>);

    impl Toaster for Shown {
        fn show(&self, toast: &Toast, _: &mut App) {
            self.0.borrow_mut().push(toast.clone());
        }
    }

    fn frame(chat_id: &str, entry: Value) -> Value {
        json!({
            "type": "message.upserted", "chatID": chat_id,
            "ids": [entry["id"].clone()], "entries": [entry],
        })
    }

    fn from_sam() -> Value {
        json!({"id": "n1", "senderName": "Sam", "text": "on my way"})
    }

    fn with_toaster(session: &Entity<Session>, cx: &mut TestAppContext) -> Rc<Shown> {
        let shown = Rc::new(Shown::default());
        session.update(cx, |s, _| s.set_toaster(shown.clone()));
        shown
    }

    #[gpui::test]
    fn a_message_that_arrives_in_the_background_is_shown(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_app(cx);
        let shown = with_toaster(&session, cx);
        session.update(cx, |s, cx| s.set_window_active(false, cx));
        // By the same way Beeper's frames come in.
        cx.update(|cx| {
            let event = ServiceEvent::Events(Event::Frame {
                kind: "message.upserted".into(),
                frame: frame("c1", from_sam()),
            });
            live::apply(event, &session, &thread, cx);
        });
        until_true(cx, "the notification shown", || {
            !shown.0.borrow().is_empty()
        });
        assert_eq!(
            shown.0.borrow().as_slice(),
            [Toast {
                chat_id: "c1".into(),
                title: "Sam".into(),
                body: "Sam: on my way".into(),
                silent: false,
            }]
        );
    }

    #[gpui::test]
    fn nothing_is_shown_during_a_pause_and_a_snoozed_chat_comes_back(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_app(cx);
        let shown = with_toaster(&session, cx);
        let arrive = |cx: &mut TestAppContext, id: &str| {
            cx.update(|cx| {
                let event = ServiceEvent::Events(Event::Frame {
                    kind: "message.upserted".into(),
                    frame: frame("c1", json!({"id": id, "senderName": "Sam", "text": "hi"})),
                });
                live::apply(event, &session, &thread, cx);
            });
        };
        session.update(cx, |s, cx| {
            s.set_window_active(false, cx);
            s.toggle_notification_pause(cx);
            s.snooze("c1", crate::model::snooze::For::AWeek, cx);
        });
        assert!(
            session.read_with(cx, |s, _| s.state().is_snoozed("c1")),
            "phase {:?}, kept {:?}, paused {}",
            session.read_with(cx, |s, _| s.phase()),
            session.read_with(cx, |s, _| s.settings().snoozed_until.clone()),
            session.read_with(cx, |s, _| s.notifications_paused()),
        );
        arrive(cx, "p1");
        // The message brings the chat back, and is not shown.
        crate::store::testing::until(cx, &session, |s| !s.state().is_snoozed("c1"));
        crate::store::testing::settle(cx, std::time::Duration::from_millis(150));
        assert!(shown.0.borrow().is_empty());
        // The pause ended: the next one is shown.
        session.update(cx, |s, cx| s.toggle_notification_pause(cx));
        arrive(cx, "p2");
        until_true(cx, "the notification shown", || {
            !shown.0.borrow().is_empty()
        });
    }

    #[gpui::test]
    fn a_snoozed_chat_comes_back_when_someone_writes_while_the_window_is_in_front(
        cx: &mut TestAppContext,
    ) {
        let (_f, session, thread) = opened_app(cx);
        let arrive = |cx: &mut TestAppContext, entry: Value| {
            cx.update(|cx| {
                let event = ServiceEvent::Events(Event::Frame {
                    kind: "message.upserted".into(),
                    frame: frame("c1", entry),
                });
                live::apply(event, &session, &thread, cx);
            });
        };
        // No notifications at all here: the window is in front and none
        // can be shown.
        session.update(cx, |s, cx| {
            s.set_window_active(true, cx);
            s.snooze("c1", crate::model::snooze::For::AWeek, cx);
        });
        assert!(session.read_with(cx, |s, _| s.state().is_snoozed("c1")));
        // Our own message does not bring it back.
        arrive(cx, json!({"id": "o1", "isSender": true, "text": "note"}));
        assert!(session.read_with(cx, |s, _| s.state().is_snoozed("c1")));
        arrive(cx, json!({"id": "p1", "senderName": "Sam", "text": "hi"}));
        assert!(!session.read_with(cx, |s, _| s.state().is_snoozed("c1")));
    }

    #[gpui::test]
    fn a_click_on_a_later_notification_does_not_go_to_an_old_reminder(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_app(cx);
        let shown = with_toaster(&session, cx);
        session.update(cx, |s, cx| {
            s.set_window_active(false, cx);
            s.remember_reminded_for_test("c1", "m0001");
            s.notify_frame(&frame("c1", from_sam()), cx);
        });
        until_true(cx, "the notification shown", || {
            !shown.0.borrow().is_empty()
        });
        // The newer notification took the reminder's place.
        assert_eq!(session.update(cx, |s, _| s.take_reminded("c1")), None);
        let _ = thread;
    }

    #[test]
    fn the_system_notification_carries_the_chat_as_its_tag() {
        let shown = system_notification(&Toast {
            chat_id: "c1".into(),
            title: "Sam".into(),
            body: "hi".into(),
            silent: false,
        });
        assert_eq!(
            (
                shown.tag.as_ref(),
                shown.title.as_ref(),
                shown.body.as_ref()
            ),
            ("c1", "Sam", "hi")
        );
        assert!(shown.actions.is_empty());
    }

    #[gpui::test]
    fn a_chat_beeper_gives_no_usable_answer_for_shows_nothing(cx: &mut TestAppContext) {
        let (f, session, _thread) = opened_app(cx);
        let shown = with_toaster(&session, cx);
        f.fake
            .fail_next_on("GET", "/v1/chats/c1", 200, json!("not a chat"));
        session.update(cx, |s, cx| {
            s.set_window_active(false, cx);
            s.notify_frame(&frame("c1", from_sam()), cx);
        });
        settle(cx, std::time::Duration::from_millis(500));
        assert!(shown.0.borrow().is_empty());
    }

    #[gpui::test]
    fn signing_out_while_beeper_is_asked_stops_the_notification(cx: &mut TestAppContext) {
        let (_f, session, _thread) = opened_app(cx);
        let shown = with_toaster(&session, cx);
        session.update(cx, |s, cx| {
            s.set_window_active(false, cx);
            s.notify_frame(&frame("c1", from_sam()), cx);
            s.sign_out(cx);
        });
        settle(cx, std::time::Duration::from_millis(500));
        assert!(shown.0.borrow().is_empty());
    }

    #[gpui::test]
    fn nothing_is_shown_or_asked_while_the_window_is_in_front(cx: &mut TestAppContext) {
        let (f, session, _thread) = opened_app(cx);
        let shown = with_toaster(&session, cx);
        let asked = |f: &crate::store::testing::Fixture| f.fake.requests_to("/v1/chats/c1").len();
        let before = asked(&f);
        session.update(cx, |s, cx| s.notify_frame(&frame("c1", from_sam()), cx));
        settle(cx, std::time::Duration::from_millis(300));
        assert!(shown.0.borrow().is_empty());
        assert_eq!(asked(&f), before, "Beeper was asked about the chat");
    }

    #[gpui::test]
    fn coming_back_while_beeper_is_asked_stops_the_notification(cx: &mut TestAppContext) {
        let (_f, session, _thread) = opened_app(cx);
        let shown = with_toaster(&session, cx);
        session.update(cx, |s, cx| {
            s.set_window_active(false, cx);
            s.notify_frame(&frame("c1", from_sam()), cx);
            s.set_window_active(true, cx);
        });
        settle(cx, std::time::Duration::from_millis(500));
        assert!(shown.0.borrow().is_empty());
    }

    #[gpui::test]
    fn the_users_own_message_and_a_frame_without_a_chat_show_nothing(cx: &mut TestAppContext) {
        let (_f, session, _thread) = opened_app(cx);
        let shown = with_toaster(&session, cx);
        session.update(cx, |s, cx| {
            s.set_window_active(false, cx);
            let own = json!({"id": "n2", "text": "hi", "isSender": true});
            s.notify_frame(&frame("c1", own), cx);
            s.notify_frame(&frame("", from_sam()), cx);
            s.notify_frame(&json!({"chatID": "c1", "entries": []}), cx);
        });
        settle(cx, std::time::Duration::from_millis(500));
        assert!(shown.0.borrow().is_empty());
    }

    #[gpui::test]
    fn a_click_opens_the_chat_and_asks_for_the_message_box(cx: &mut TestAppContext) {
        let (_f, session, thread) = opened_app(cx);
        // The window is in the background, as it mostly is for a click.
        session.update(cx, |s, cx| s.set_window_active(false, cx));
        cx.update(|cx| clicked("c2", &session, &thread, cx));
        assert_eq!(
            session.read_with(cx, |s, _| s.active_chat().map(str::to_owned)),
            Some("c2".to_owned())
        );
        // Once now, and once more when the window does come to the front:
        // the first may be lost while it is still in the background.
        assert!(session.update(cx, |s, _| s.take_composer_focus()));
        assert!(!session.update(cx, |s, _| s.take_composer_focus()));
        session.update(cx, |s, cx| s.set_window_active(true, cx));
        assert!(session.update(cx, |s, _| s.take_composer_focus()));
        // Only once: coming back later leaves the keyboard where it is.
        session.update(cx, |s, cx| s.set_window_active(false, cx));
        session.update(cx, |s, cx| s.set_window_active(true, cx));
        assert!(!session.update(cx, |s, _| s.take_composer_focus()));
    }

    #[gpui::test]
    fn a_click_with_the_window_in_front_asks_once_and_an_empty_one_does_nothing(
        cx: &mut TestAppContext,
    ) {
        let (_f, session, thread) = opened_app(cx);
        cx.update(|cx| clicked("  ", &session, &thread, cx));
        assert!(session.read_with(cx, |s, _| s.active_chat().is_none()));
        assert!(!session.update(cx, |s, _| s.take_composer_focus()));
        cx.update(|cx| clicked("c2", &session, &thread, cx));
        assert!(session.update(cx, |s, _| s.take_composer_focus()));
        session.update(cx, |s, cx| s.set_window_active(false, cx));
        session.update(cx, |s, cx| s.set_window_active(true, cx));
        assert!(!session.update(cx, |s, _| s.take_composer_focus()));
    }
}
