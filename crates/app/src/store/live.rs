//! Applies what the core service reports: the state of the live stream,
//! Beeper's frames, and the progress of history catch-ups. Ported from
//! `wireEvents` in `main.js`.

use bb_core::ServiceEvent;
use bb_core::chat_preview::newest_preview_entry;
use bb_core::events::Event;
use gpui::{App, Entity};
use serde_json::Value;
use tokio::sync::mpsc::UnboundedReceiver;

use super::session::Session;
use super::thread::ThreadStore;

/// Starts applying the service's events for as long as the session lives.
pub fn pump(
    mut events: UnboundedReceiver<ServiceEvent>,
    session: Entity<Session>,
    thread: Entity<ThreadStore>,
    cx: &mut App,
) {
    let (session, thread) = (session.downgrade(), thread.downgrade());
    cx.spawn(async move |cx| {
        while let Some(event) = events.recv().await {
            let (Some(session), Some(thread)) = (session.upgrade(), thread.upgrade()) else {
                break;
            };
            cx.update(|cx| apply(event, &session, &thread, cx));
        }
    })
    .detach();
}

/// Applies one event.
pub fn apply(
    event: ServiceEvent,
    session: &Entity<Session>,
    thread: &Entity<ThreadStore>,
    cx: &mut App,
) {
    match event {
        ServiceEvent::Events(Event::Status { status, detail }) => {
            session.update(cx, |session, cx| session.set_live(status, &detail, cx));
        }
        ServiceEvent::Events(Event::Ready(_)) => {
            // A reconnect may have missed messages. The open chat is read
            // again in place, and the list is read again.
            thread.update(cx, |thread, cx| thread.refresh(cx));
            session.update(cx, |session, cx| session.load_chats(cx));
        }
        ServiceEvent::Events(Event::Frame { kind, frame }) => {
            apply_frame(&kind, &frame, session, thread, cx)
        }
        ServiceEvent::Sync(job) => {
            thread.update(cx, |thread, cx| thread.on_sync(&job, cx));
            // The panel in the sidebar shows every job.
            session.update(cx, |session, cx| session.on_sync(job, cx));
        }
        ServiceEvent::Events(_)
        | ServiceEvent::HistoryRecovered { .. }
        | ServiceEvent::Adopting { .. } => {}
    }
}

fn apply_frame(
    kind: &str,
    frame: &Value,
    session: &Entity<Session>,
    thread: &Entity<ThreadStore>,
    cx: &mut App,
) {
    let chat_id = frame
        .get("chatID")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    let Some(chat_id) = chat_id else {
        return;
    };
    match kind {
        "message.upserted" => {
            thread.update(cx, |thread, cx| thread.apply_message_frame(frame, cx));
            session.update(cx, |session, cx| {
                session.wake_for_frame(frame, cx);
                session.notify_frame(frame, cx);
                session.flash_for(frame, cx);
            });
            let preview = newest_preview_entry(frame);
            session.update(cx, |session, cx| {
                session.refresh_chat_summary(&chat_id, preview, cx)
            });
        }
        "message.deleted" => {
            thread.update(cx, |thread, cx| {
                if thread.chat_id() == Some(chat_id.as_str()) {
                    thread.refresh(cx);
                }
            });
        }
        "chat.upserted" | "chat.deleted" => {
            session.update(cx, |session, cx| {
                session.refresh_chat_summary(&chat_id, None, cx)
            });
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bb_core::events::EventStatus;
    use gpui::TestAppContext;
    use serde_json::json;

    use super::*;
    use crate::model::sidebar::live_label;
    use crate::model::thread::ThreadItem;
    use crate::store::session::INBOX_REFRESH_AGE_MS;
    use crate::store::testing::{settle, until};
    use crate::store::thread::ThreadStatus;
    use crate::store::thread::tests::opened_app;

    fn has_message(thread: &ThreadStore, id: &str) -> bool {
        thread
            .items()
            .iter()
            .any(|item| matches!(item, ThreadItem::Message(m) if m.id == id))
    }

    #[gpui::test]
    fn a_new_message_appears_in_the_open_thread_and_moves_its_chat_up(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        until(cx, &session, |s| s.live_status() == EventStatus::Ready);
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        f.fake.seed_chat(json!({"id": "c2", "title": "Team chat", "type": "group", "lastActivity": "2026-12-11T17:59:00Z"}));
        f.deliver(
            "c2",
            json!({"id": "new-1", "senderID": "x", "senderName": "Xan", "text": "fresh", "timestamp": "2026-12-11T17:59:00Z"}),
        );
        until(cx, &thread, |t| has_message(t, "new-1"));
        until(cx, &session, |s| {
            let state = s.state();
            state
                .chat("c2")
                .is_some_and(|c| state.chat_preview_text(c).contains("fresh"))
        });
        let top = session.read_with(cx, |s, _| {
            crate::model::sidebar::rows(
                s.state(),
                Default::default(),
                None,
                chrono::Local::now().fixed_offset(),
            )[0]
            .id
            .clone()
        });
        assert_eq!(top, "c2");
    }

    #[gpui::test]
    fn a_message_arriving_in_the_open_chat_does_not_leave_it_unread(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        until(cx, &session, |s| s.live_status() == EventStatus::Ready);
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        assert!(!f.marked_read("c2"), "nothing was unread yet");
        // Beeper counts the new message as unread and says so in its
        // answer about the chat, after the message itself has arrived.
        f.fake.seed_chat(
            json!({"id": "c2", "title": "Team chat", "type": "group", "unreadCount": 1,
            "lastActivity": "2026-12-11T17:59:00Z"}),
        );
        f.deliver("c2", json!({"id": "new-2", "senderID": "x", "text": "ping", "timestamp": "2026-12-11T17:59:00Z"}));
        until(cx, &thread, |t| has_message(t, "new-2"));
        crate::store::testing::until_true(cx, "the open chat marked read", || f.marked_read("c2"));
        until(cx, &session, |s| {
            s.state().chat("c2").is_some_and(|c| c.unread() == 0)
        });
    }

    #[gpui::test]
    fn a_message_for_a_chat_that_is_not_open_changes_only_its_row(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        until(cx, &session, |s| s.live_status() == EventStatus::Ready);
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        f.deliver("c1", json!({"id": "other-1", "senderID": "x", "text": "elsewhere", "timestamp": "2026-12-11T17:59:00Z"}));
        until(cx, &session, |s| {
            let state = s.state();
            state
                .chat("c1")
                .is_some_and(|c| state.chat_preview_text(c).contains("elsewhere"))
        });
        assert!(!thread.read_with(cx, |t, _| has_message(t, "other-1")));
    }

    #[gpui::test]
    fn a_message_for_a_chat_that_is_not_listed_adds_the_chat(cx: &mut TestAppContext) {
        let (f, session, _thread) = opened_app(cx);
        until(cx, &session, |s| s.live_status() == EventStatus::Ready);
        f.fake.seed_chat(json!({"id": "c9", "title": "Newcomer"}));
        f.deliver("c9", json!({"id": "n-1", "senderID": "x", "text": "hello", "timestamp": "2026-12-11T17:59:00Z"}));
        until(cx, &session, |s| s.state().chat("c9").is_some());
    }

    #[gpui::test]
    fn malformed_frames_are_ignored(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        until(cx, &session, |s| s.live_status() == EventStatus::Ready);
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        for frame in [
            json!({"type": "message.upserted"}),
            json!({"type": "message.upserted", "chatID": ""}),
            json!({"type": "message.upserted", "chatID": "c2", "entries": [null, 5, "x", {}, {"id": ""}]}),
            json!({"type": "message.upserted", "chatID": "c2", "entries": "nonsense"}),
            json!({"type": "message.deleted"}),
            json!({"type": "chat.upserted", "chatID": 7}),
            json!({"type": "mystery", "chatID": "c2"}),
        ] {
            f.fake.push_event(frame);
        }
        f.deliver("c2", json!({"id": "good-1", "senderID": "x", "text": "fine", "timestamp": "2026-12-11T17:59:00Z"}));
        until(cx, &thread, |t| has_message(t, "good-1"));
        assert_eq!(
            thread.read_with(cx, |t, _| t
                .items()
                .iter()
                .filter(|i| matches!(i, ThreadItem::Message(_)))
                .count()),
            4
        );
    }

    #[gpui::test]
    fn the_status_line_follows_the_connection(cx: &mut TestAppContext) {
        let (mut f, session, _thread) = opened_app(cx);
        until(cx, &session, |s| s.live_status() == EventStatus::Ready);
        assert_eq!(
            live_label(session.read_with(cx, |s, _| s.live_status())),
            "live"
        );
        f.fake.shut();
        until(cx, &session, |s| live_label(s.live_status()) != "live");
    }

    #[gpui::test]
    fn coming_back_to_the_window_rereads_a_stale_inbox(cx: &mut TestAppContext) {
        let (f, session, _thread) = opened_app(cx);
        let start = 1_800_000_000_000_i64;
        session.update(cx, |s, cx| s.refresh_inbox_if_stale(start, cx));
        settle(cx, Duration::from_millis(200));
        f.fake.seed_chat(
            json!({"id": "c1", "title": "Samuel", "type": "single", "unreadCount": 2,
            "lastActivity": "2026-12-11T12:00:00Z"}),
        );
        session.update(cx, |s, cx| s.refresh_inbox_if_stale(start + 10_000, cx));
        settle(cx, Duration::from_millis(250));
        assert_eq!(
            session.read_with(cx, |s, _| s
                .state()
                .chat("c1")
                .and_then(|c| c.title.clone())),
            Some("Sam".into())
        );
        session.update(cx, |s, cx| {
            s.refresh_inbox_if_stale(start + INBOX_REFRESH_AGE_MS + 1, cx)
        });
        until(cx, &session, |s| {
            s.state()
                .chat("c1")
                .and_then(|c| c.title.clone())
                .as_deref()
                == Some("Samuel")
        });
    }
}
