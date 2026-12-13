//! Beeper's live event stream.
//!
//! A WebSocket that pushes chat and message changes for the chats the app
//! subscribes to. Beeper documents it as experimental: it covers subscribed
//! chats only, and not every bridge emits every event.
//!
//! The socket reconnects on its own, with a delay that doubles from the
//! minimum to the maximum and resets once a connection is ready. A
//! reconnect is not the user asking for anything: the app re-reads the open
//! chat in place when it sees one, and does not jump to the newest message.

use crate::config::timing;
use futures::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::runtime::Handle;
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::AUTHORIZATION;

/// The most chats Beeper lets one socket subscribe to.
pub const MAX_SUBSCRIPTIONS: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EventStatus {
    Idle,
    /// There is no token, so there is nothing to connect with.
    Unauthenticated,
    Connecting,
    /// The socket is open and subscriptions have been sent.
    Connected,
    /// Beeper has said it is ready to push events.
    Ready,
    Error,
    Disconnected,
    Reconnecting,
}

impl EventStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            EventStatus::Idle => "idle",
            EventStatus::Unauthenticated => "unauthenticated",
            EventStatus::Connecting => "connecting",
            EventStatus::Connected => "connected",
            EventStatus::Ready => "ready",
            EventStatus::Error => "error",
            EventStatus::Disconnected => "disconnected",
            EventStatus::Reconnecting => "reconnecting",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Status {
        status: EventStatus,
        detail: String,
    },
    /// Beeper's `ready` frame.
    Ready(Value),
    /// Beeper's acknowledgement of a subscription change.
    Subscriptions(Value),
    /// Beeper's `error` frame.
    ProtocolError(Value),
    /// Everything else: `chat.upserted`, `chat.deleted`, `message.upserted`,
    /// `message.deleted`, `app.state.updated`. The kind is the frame's `type`.
    Frame {
        kind: String,
        frame: Value,
    },
}

type Getter<T> = Box<dyn Fn() -> T + Send + Sync>;

struct State {
    status: EventStatus,
    subscribed: Vec<String>,
    recent_frames: VecDeque<Value>,
    ready_chat_ids: Value,
    last_subscription_ack: Value,
    last_protocol_error: Value,
    /// Raised to stop the running task. Replaced on every connect.
    stop: Option<watch::Sender<bool>>,
}

struct Inner {
    ws_url: Getter<Option<String>>,
    token: Getter<Option<String>>,
    out: mpsc::UnboundedSender<Event>,
    state: Mutex<State>,
    subscriptions: watch::Sender<Vec<String>>,
    retry_min: Duration,
    retry_max: Duration,
    runtime: Handle,
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set_status(&self, status: EventStatus, detail: impl Into<String>) {
        {
            let mut state = self.state();
            if state.status == status {
                return;
            }
            state.status = status;
        }
        let _ = self.out.send(Event::Status {
            status,
            detail: detail.into(),
        });
    }
}

/// The event stream. Cloning gives another handle to the same stream.
#[derive(Clone)]
pub struct Events {
    inner: Arc<Inner>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

impl Events {
    /// `ws_url` and `token` are asked on every connection attempt. Events
    /// arrive on the returned receiver.
    pub fn new(
        runtime: Handle,
        ws_url: impl Fn() -> Option<String> + Send + Sync + 'static,
        token: impl Fn() -> Option<String> + Send + Sync + 'static,
    ) -> (Events, mpsc::UnboundedReceiver<Event>) {
        Self::with_retry(
            runtime,
            ws_url,
            token,
            timing::WS_RETRY_MIN,
            timing::WS_RETRY_MAX,
        )
    }

    /// `new`, with the reconnect delays given. Tests use short ones.
    pub fn with_retry(
        runtime: Handle,
        ws_url: impl Fn() -> Option<String> + Send + Sync + 'static,
        token: impl Fn() -> Option<String> + Send + Sync + 'static,
        retry_min: Duration,
        retry_max: Duration,
    ) -> (Events, mpsc::UnboundedReceiver<Event>) {
        let (out, events) = mpsc::unbounded_channel();
        let inner = Inner {
            ws_url: Box::new(ws_url),
            token: Box::new(token),
            out,
            state: Mutex::new(State {
                status: EventStatus::Idle,
                subscribed: Vec::new(),
                recent_frames: VecDeque::new(),
                ready_chat_ids: json!([]),
                last_subscription_ack: Value::Null,
                last_protocol_error: Value::Null,
                stop: None,
            }),
            subscriptions: watch::channel(Vec::new()).0,
            retry_min,
            retry_max,
            runtime,
        };
        (
            Events {
                inner: Arc::new(inner),
            },
            events,
        )
    }

    pub fn status(&self) -> EventStatus {
        self.inner.state().status
    }

    /// Opens the socket and keeps it open. Does nothing when it is already
    /// running, and only reports `Unauthenticated` when there is no token.
    pub fn connect(&self) {
        let token = (self.inner.token)().filter(|token| !token.is_empty());
        let mut state = self.inner.state();
        if state.stop.as_ref().is_some_and(|stop| !stop.is_closed()) {
            return;
        }
        if token.is_none() {
            drop(state);
            self.inner.set_status(
                EventStatus::Unauthenticated,
                "Connect to Beeper to receive live messages.",
            );
            return;
        }
        let (stop, stopped) = watch::channel(false);
        state.stop = Some(stop);
        drop(state);
        let inner = self.inner.clone();
        self.inner.runtime.spawn(run(inner, stopped));
    }

    /// Closes the socket and stops reconnecting.
    pub fn disconnect(&self) {
        if let Some(stop) = self.inner.state().stop.take() {
            let _ = stop.send(true);
        }
        self.inner.set_status(EventStatus::Idle, "");
    }

    /// Replaces the chats events are wanted for. Sent at once when the
    /// socket is open, and again on every reconnect. At most 100 are kept.
    pub fn set_subscriptions(&self, chat_ids: Vec<String>) {
        let mut next: Vec<String> = Vec::new();
        for id in chat_ids.into_iter().filter(|id| !id.is_empty()) {
            if next.len() < MAX_SUBSCRIPTIONS && !next.contains(&id) {
                next.push(id);
            }
        }
        {
            let mut state = self.inner.state();
            let same = next.len() == state.subscribed.len()
                && next.iter().all(|id| state.subscribed.contains(id));
            if same {
                return;
            }
            state.subscribed = next.clone();
        }
        self.inner.subscriptions.send_replace(next);
    }

    /// A snapshot of what the socket is doing, for the diagnostics panel.
    pub fn debug_state(&self) -> Value {
        let state = self.inner.state();
        let recent: Vec<&Value> = state.recent_frames.iter().rev().take(20).rev().collect();
        json!({
            "status": state.status.as_str(),
            "url": (self.inner.ws_url)(),
            "readyChatIDs": state.ready_chat_ids,
            "subscribed": state.subscribed,
            "lastSubscriptionAck": state.last_subscription_ack,
            "lastProtocolError": state.last_protocol_error,
            "recentFrames": recent,
        })
    }
}

fn subscription_frame(chat_ids: &[String]) -> String {
    json!({
        "type": "subscriptions.set",
        "requestID": format!("sub-{}-{:06x}", now_ms(), rand_bits()),
        "chatIDs": chat_ids,
        "app": {"state": true},
    })
    .to_string()
}

/// A few bits that differ between calls, for request ids. Not a secret.
fn rand_bits() -> u32 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    (now_ms() as u32)
        .wrapping_mul(2_654_435_761)
        .wrapping_add(n)
        & 0x00ff_ffff
}

/// Resolves once `disconnect` has been called, or the stream dropped.
async fn until_stopped(stopped: &mut watch::Receiver<bool>) {
    let _ = stopped.wait_for(|stop| *stop).await;
}

/// Why a session ended.
enum Ended {
    /// `disconnect` was called.
    Stopped,
    /// The socket closed or failed. `was_ready` says whether it ever worked.
    Lost { reason: String, was_ready: bool },
}

async fn run(inner: Arc<Inner>, mut stopped: watch::Receiver<bool>) {
    let mut attempt: u32 = 0;
    loop {
        match session(&inner, &mut stopped).await {
            Ended::Stopped => return,
            Ended::Lost { reason, was_ready } => {
                if was_ready {
                    attempt = 0;
                }
                inner.set_status(EventStatus::Disconnected, reason);
            }
        }
        let delay = inner
            .retry_min
            .saturating_mul(2_u32.saturating_pow(attempt))
            .min(inner.retry_max);
        attempt = attempt.saturating_add(1);
        inner.set_status(
            EventStatus::Reconnecting,
            format!("Retrying in {}s", delay.as_secs_f64().round()),
        );
        tokio::select! {
            _ = tokio::time::sleep(delay) => {}
            _ = until_stopped(&mut stopped) => return,
        }
        if stopped.has_changed().is_err() {
            return;
        }
    }
}

async fn session(inner: &Arc<Inner>, stopped: &mut watch::Receiver<bool>) -> Ended {
    let lost = |reason: String| Ended::Lost {
        reason,
        was_ready: false,
    };
    let Some(token) = (inner.token)().filter(|token| !token.is_empty()) else {
        return lost("No token".into());
    };
    let Some(url) = (inner.ws_url)().filter(|url| !url.is_empty()) else {
        return lost("No event stream address".into());
    };
    inner.set_status(EventStatus::Connecting, "");
    // Beeper may name the stream with the http scheme. The Node client
    // the Electron app uses accepts that; this one needs ws.
    let url = crate::auth::to_websocket_url(&url);

    let request = url.as_str().into_client_request().and_then(|mut request| {
        let value = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|err| {
            tokio_tungstenite::tungstenite::Error::Http(Box::new(http_error(&err.to_string())))
        })?;
        request.headers_mut().insert(AUTHORIZATION, value);
        Ok(request)
    });
    let request = match request {
        Ok(request) => request,
        Err(err) => {
            inner.set_status(EventStatus::Error, err.to_string());
            return lost(err.to_string());
        }
    };
    let connected = tokio::select! {
        connected = tokio_tungstenite::connect_async(request) => connected,
        _ = until_stopped(stopped) => return Ended::Stopped,
    };
    let (socket, _) = match connected {
        Ok(connected) => connected,
        Err(err) => {
            inner.set_status(EventStatus::Error, err.to_string());
            return lost(err.to_string());
        }
    };
    let (mut sink, mut stream) = socket.split();
    inner.set_status(EventStatus::Connected, "");

    // Subscriptions go out as soon as the socket is open, and again whenever
    // they change.
    let mut subscriptions = inner.subscriptions.subscribe();
    let current = subscriptions.borrow_and_update().clone();
    if let Err(err) = sink
        .send(WsMessage::text(subscription_frame(&current)))
        .await
    {
        return lost(err.to_string());
    }

    let mut was_ready = false;
    loop {
        tokio::select! {
            _ = until_stopped(stopped) => {
                let _ = sink.close().await;
                return Ended::Stopped;
            }
            changed = subscriptions.changed() => {
                if changed.is_err() {
                    return Ended::Stopped;
                }
                let current = subscriptions.borrow_and_update().clone();
                if let Err(err) = sink.send(WsMessage::text(subscription_frame(&current))).await {
                    return Ended::Lost { reason: err.to_string(), was_ready };
                }
            }
            incoming = stream.next() => {
                let message = match incoming {
                    Some(Ok(message)) => message,
                    Some(Err(err)) => {
                        inner.set_status(EventStatus::Error, err.to_string());
                        return Ended::Lost { reason: err.to_string(), was_ready };
                    }
                    None => return Ended::Lost { reason: "socket closed".into(), was_ready },
                };
                match message {
                    WsMessage::Text(text) => {
                        if let Ok(frame) = serde_json::from_str::<Value>(text.as_str()) {
                            was_ready |= handle_frame(inner, frame);
                        }
                    }
                    WsMessage::Close(close) => {
                        let reason = close
                            .map(|c| if c.reason.is_empty() { format!("socket closed ({})", u16::from(c.code)) } else { c.reason.to_string() })
                            .unwrap_or_else(|| "socket closed".into());
                        return Ended::Lost { reason, was_ready };
                    }
                    _ => {}
                }
            }
        }
    }
}

fn http_error(message: &str) -> tokio_tungstenite::tungstenite::http::Response<Option<Vec<u8>>> {
    tokio_tungstenite::tungstenite::http::Response::new(Some(message.as_bytes().to_vec()))
}

/// Records and forwards one frame. Returns whether it was `ready`.
fn handle_frame(inner: &Inner, frame: Value) -> bool {
    let kind = frame
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    {
        // A small ring buffer, so the UI can show what the socket is doing.
        let mut state = inner.state();
        state.recent_frames.push_back(json!({
            "type": kind,
            "chatID": frame.get("chatID"),
            "ids": frame.get("ids").and_then(Value::as_array).map(Vec::len),
            "at": now_ms(),
        }));
        while state.recent_frames.len() > 50 {
            state.recent_frames.pop_front();
        }
        match kind.as_str() {
            "ready" => state.ready_chat_ids = frame.get("chatIDs").cloned().unwrap_or(json!([])),
            "subscriptions.updated" => state.last_subscription_ack = frame.clone(),
            "error" => state.last_protocol_error = frame.clone(),
            _ => {}
        }
    }
    match kind.as_str() {
        "ready" => {
            inner.set_status(EventStatus::Ready, "");
            let _ = inner.out.send(Event::Ready(frame));
            true
        }
        "subscriptions.updated" => {
            let _ = inner.out.send(Event::Subscriptions(frame));
            false
        }
        "error" => {
            let _ = inner.out.send(Event::ProtocolError(frame));
            false
        }
        _ => {
            let _ = inner.out.send(Event::Frame { kind, frame });
            false
        }
    }
}

#[cfg(test)]
#[path = "events_tests.rs"]
mod tests;
