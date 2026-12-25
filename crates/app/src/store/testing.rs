//! What the store tests share: a core service pointed at the fake Beeper,
//! and ways to wait for work that finishes on another thread.

use std::cell::RefCell;
use std::future::Future;
use std::rc::Rc;
use std::time::{Duration, Instant};

use bb_core::paths::data_dirs_under;
use bb_core::service::Endpoints;
use bb_core::testing::FakeBeeper;
use bb_core::token_store::NoProtector;
use bb_core::{Service, ServiceEvent};
use gpui::{Entity, TestAppContext};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;

use super::backend::Backend;

const PATIENCE: Duration = Duration::from_secs(20);

pub struct Fixture {
    pub fake: FakeBeeper,
    pub backend: Backend,
    pub events: Option<UnboundedReceiver<ServiceEvent>>,
    pub root: tempfile::TempDir,
    runtime: Option<tokio::runtime::Runtime>,
}

pub fn message(chat_id: &str, i: usize) -> Value {
    json!({
        "id": format!("m{i:04}"), "chatID": chat_id, "senderID": "@sam:beeper.com", "senderName": "Sam",
        "timestamp": 1_797_000_000_000_i64 + i as i64 * 60_000, "text": format!("message {i}"),
    })
}

impl Fixture {
    /// A service whose Beeper is the fake, not signed in. The fake has one
    /// account, the chats `c1` (2 unread, 240 messages) and `c2`.
    pub fn start(cx: &mut TestAppContext) -> Fixture {
        Self::build(cx, |fake| {
            fake.seed_chat(
                json!({"id": "c1", "title": "Sam", "type": "single", "unreadCount": 2,
                "lastActivity": "2026-12-11T12:00:00Z"}),
            );
            fake.seed_chat(json!({"id": "c2", "title": "Team chat", "type": "group",
                "lastActivity": "2026-12-11T11:00:00Z"}));
            fake.seed_messages("c1", (0..240).map(|i| message("c1", i)).collect());
            fake.seed_messages(
                "c2",
                (0..3)
                    .map(|i| {
                        let mut m = message("c2", i);
                        m["id"] = json!(format!("t{i:04}"));
                        m
                    })
                    .collect(),
            );
        })
    }

    pub fn signed_in(cx: &mut TestAppContext) -> Fixture {
        Self::start(cx).sign_in()
    }

    /// Signed in, with `count` chats named `chat-000` onward, newest first.
    pub fn signed_in_with_chats(cx: &mut TestAppContext, count: usize) -> Fixture {
        Self::build(cx, |fake| {
            for i in 0..count {
                fake.seed_chat(
                    json!({"id": format!("chat-{i:03}"), "title": format!("Chat {i}"),
                    "lastActivity": 1_797_000_000_000_i64 - i as i64 * 60_000}),
                );
            }
        })
        .sign_in()
    }

    /// Not signed in, and pointed at a port nothing listens on.
    pub fn unreachable(cx: &mut TestAppContext) -> Fixture {
        let f = Self::start(cx);
        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        f.backend.service().set_endpoints(Endpoints {
            base_url: format!("http://127.0.0.1:{port}"),
            mcp_url: format!("http://127.0.0.1:{port}/v0/mcp"),
            ws_url: format!("ws://127.0.0.1:{port}/v1/ws"),
        });
        f
    }

    fn build(cx: &mut TestAppContext, seed: impl FnOnce(&FakeBeeper)) -> Fixture {
        // Answers arrive from the core runtime's threads, which the test
        // scheduler refuses unless it is told to expect them.
        cx.executor().allow_parking();
        cx.update(gpui_component::init);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let fake = runtime.block_on(FakeBeeper::start());
        // Checks for updates are answered here, never by GitHub.
        fake.serve_json("/no-releases", json!([]));
        let fake_url = fake.base_url();
        fake.seed_account(json!({"accountID": "signal-1", "network": "Signal",
            "user": {"id": "@me:beeper.com", "fullName": "Me Myself"}, "status": "connected"}));
        seed(&fake);
        let root = tempfile::tempdir().unwrap();
        let (service, events) = Service::start_on(
            runtime.handle().clone(),
            data_dirs_under(root.path()),
            Box::new(NoProtector),
        )
        .unwrap();
        service.set_endpoints(Endpoints {
            base_url: fake.base_url(),
            mcp_url: fake.mcp_url(),
            ws_url: fake.ws_url(),
        });
        // Most tests wait for a chat to show and then count on all of
        // its history being stored. With the history fetched in two
        // parts the chat shows first. The tests of the two parts turn
        // them on again.
        service.history_recent_first(false);
        Fixture {
            fake,
            backend: Backend::from_service(service)
                .with_update_url(format!("{}/no-releases", fake_url)),
            events: Some(events),
            root,
            runtime: Some(runtime),
        }
    }

    fn sign_in(self) -> Fixture {
        let service = self.backend.service().clone();
        let token = self.fake.token();
        self.block_on(async move { service.auth_manual(&token).await })
            .unwrap();
        self
    }

    /// Whether Beeper was told that a chat has been read.
    pub fn marked_read(&self, chat_id: &str) -> bool {
        let path = format!("/v1/chats/{chat_id}/read");
        !self.fake.requests_to(&path).is_empty()
    }

    /// Stores a message at the fake and pushes the frame Beeper would push.
    pub fn deliver(&self, chat_id: &str, mut message: Value) {
        message["chatID"] = json!(chat_id);
        self.fake.seed_messages(chat_id, vec![message.clone()]);
        self.fake.push_event(json!({
            "type": "message.upserted", "chatID": chat_id,
            "ids": [message["id"].clone()], "entries": [message],
        }));
    }

    /// Runs a future to its end on the fixture's runtime.
    pub fn block_on<T>(&self, future: impl Future<Output = T>) -> T {
        self.runtime.as_ref().unwrap().block_on(future)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.backend.service().shutdown();
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

/// Runs the window's tasks until `done` says so. Work on the core runtime
/// finishes on its own threads, so this looks again every few milliseconds.
pub fn until<T: 'static>(cx: &mut TestAppContext, entity: &Entity<T>, done: impl Fn(&T) -> bool) {
    cx.executor().allow_parking();
    let deadline = Instant::now() + PATIENCE;
    loop {
        cx.run_until_parked();
        if entity.read_with(cx, |entity, _| done(entity)) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the state waited for was not reached in {PATIENCE:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Waits for something outside the window, such as what the fake recorded.
pub fn until_true(cx: &mut TestAppContext, what: &str, done: impl Fn() -> bool) {
    cx.executor().allow_parking();
    let deadline = Instant::now() + PATIENCE;
    loop {
        cx.run_until_parked();
        if done() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what}: not reached in {PATIENCE:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Lets `time` pass while the window's tasks keep running.
pub fn settle(cx: &mut TestAppContext, time: Duration) {
    cx.executor().allow_parking();
    let end = Instant::now() + time;
    while Instant::now() < end {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
    }
    cx.run_until_parked();
}

/// Awaits a future from the window's side and returns its answer.
pub fn wait<T: 'static>(cx: &mut TestAppContext, future: impl Future<Output = T> + 'static) -> T {
    cx.executor().allow_parking();
    let slot = Rc::new(RefCell::new(None));
    let task = cx.spawn({
        let slot = slot.clone();
        async move |_| {
            *slot.borrow_mut() = Some(future.await);
        }
    });
    let deadline = Instant::now() + PATIENCE;
    loop {
        cx.run_until_parked();
        if let Some(value) = slot.borrow_mut().take() {
            drop(task);
            return value;
        }
        assert!(
            Instant::now() < deadline,
            "the future did not finish in {PATIENCE:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
