//! A stand-in for Beeper Desktop's local server.
//!
//! It answers the REST paths the client calls, the OAuth paths, and the
//! event WebSocket, from data a test seeds. It records every request, so a
//! test can assert on exactly what was sent, and it can be told to fail or
//! hang the next request. Like Beeper, it never serves more than 20
//! messages in a page, whatever limit is asked for.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use futures::{SinkExt, StreamExt};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use tokio::sync::{broadcast, oneshot};

/// The page clamp Beeper applies to message lists.
pub const MESSAGE_PAGE_CLAMP: usize = 20;

#[derive(Clone, Debug)]
pub struct RecordedRequest {
    pub method: String,
    pub path: String,
    /// Query parameters, decoded, in the order sent.
    pub query: Vec<(String, String)>,
    /// The body as JSON, or null when it was empty or not JSON.
    pub body: Value,
    pub authorization: Option<String>,
    pub content_type: Option<String>,
    /// The raw body, for multipart uploads.
    pub raw: Vec<u8>,
}

impl RecordedRequest {
    pub fn query_value(&self, key: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

enum Next {
    Fail(u16, Value),
    Hang,
}

#[derive(Default)]
struct Data {
    /// Paths that are answered with a fixed body, for anything a test needs
    /// served that is not part of Beeper.
    fixed: HashMap<String, Value>,
    /// As `fixed`, for bodies that are not JSON.
    files: HashMap<String, Vec<u8>>,
    token: String,
    base_url: String,
    accounts: Vec<Value>,
    chats: Vec<Value>,
    messages: HashMap<String, Vec<Value>>,
    contacts: Vec<Value>,
    requests: Vec<RecordedRequest>,
    next: Vec<Next>,
    fail_sends: Vec<(u16, Value)>,
    uploads: u64,
    ignore_archive: bool,
    fail_on: Vec<(String, String, u16, Value)>,
    refuse_mark_read: bool,
    sent: u64,
    oauth_codes: HashMap<String, String>,
    ws_connections: Vec<Instant>,
    ws_subscriptions: Vec<Value>,
    mcp_tools: Vec<Value>,
    mcp_sse: bool,
    mcp_unauthorized: bool,
}

#[derive(Clone)]
struct Shared {
    data: Arc<Mutex<Data>>,
    events: broadcast::Sender<Value>,
    /// Dropping the sender closes every open WebSocket.
    closing: broadcast::Sender<()>,
}

impl Shared {
    fn data(&self) -> MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub struct FakeBeeper {
    shared: Shared,
    addr: SocketAddr,
    shutdown: Option<oneshot::Sender<()>>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl FakeBeeper {
    /// Starts a server on a free loopback port.
    pub async fn start() -> FakeBeeper {
        Self::start_on(None).await
    }

    /// Starts a server on a given port, for a test that stops one and starts
    /// another in its place.
    pub async fn start_on(port: Option<u16>) -> FakeBeeper {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port.unwrap_or(0)))
            .await
            .expect("bind a loopback port");
        let addr = listener.local_addr().expect("local address");
        let shared = Shared {
            data: Arc::new(Mutex::new(Data {
                token: "test-token".into(),
                base_url: format!("http://{addr}"),
                ..Data::default()
            })),
            events: broadcast::channel(256).0,
            closing: broadcast::channel(1).0,
        };
        let app = Router::new()
            .route("/v1/ws", any(ws_upgrade))
            .fallback(handle)
            .with_state(shared.clone());
        let (shutdown, stopped) = oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = stopped.await;
                })
                .await;
        });
        FakeBeeper {
            shared,
            addr,
            shutdown: Some(shutdown),
            task: Some(task),
        }
    }

    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn ws_url(&self) -> String {
        format!("ws://{}/v1/ws", self.addr)
    }

    pub fn mcp_url(&self) -> String {
        format!("http://{}/v0/mcp", self.addr)
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// The Bearer token the server accepts.
    pub fn token(&self) -> String {
        self.shared.data().token.clone()
    }

    pub fn seed_account(&self, account: Value) {
        self.shared.data().accounts.push(account);
    }

    pub fn seed_contact(&self, contact: Value) {
        self.shared.data().contacts.push(contact);
    }

    /// Adds a chat, or replaces the chat that has the same id.
    pub fn seed_chat(&self, chat: Value) {
        let mut data = self.shared.data();
        let id = chat.get("id").cloned();
        match data
            .chats
            .iter_mut()
            .find(|c| id.is_some() && c.get("id") == id.as_ref())
        {
            Some(existing) => *existing = chat,
            None => data.chats.push(chat),
        }
    }

    /// Adds messages to a chat. They are served newest first.
    pub fn seed_messages(&self, chat_id: &str, messages: Vec<Value>) {
        let mut data = self.shared.data();
        let list = data.messages.entry(chat_id.to_owned()).or_default();
        list.extend(messages);
        list.sort_by_key(|m| crate::model::to_millis(&m["timestamp"]).unwrap_or(0));
    }

    /// Gives a sender a new name on every message of a chat, as when a
    /// person takes a new name and Beeper reports it everywhere.
    pub fn rename_sender(&self, chat_id: &str, sender_id: &str, name: &str) {
        if let Some(list) = self.shared.data().messages.get_mut(chat_id) {
            for message in list.iter_mut() {
                if message["senderID"] == sender_id {
                    message["senderName"] = Value::from(name);
                }
            }
        }
    }

    /// Removes a message, as when Beeper drops one.
    pub fn drop_message(&self, chat_id: &str, message_id: &str) {
        if let Some(list) = self.shared.data().messages.get_mut(chat_id) {
            list.retain(|m| m["id"] != message_id);
        }
    }

    /// Sends an event frame to every open WebSocket.
    pub fn push_event(&self, frame: Value) {
        let _ = self.shared.events.send(frame);
    }

    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.shared.data().requests.clone()
    }

    /// The requests made to one path, oldest first.
    pub fn requests_to(&self, path: &str) -> Vec<RecordedRequest> {
        self.requests()
            .into_iter()
            .filter(|r| r.path == path)
            .collect()
    }

    pub fn clear_requests(&self) {
        self.shared.data().requests.clear();
    }

    /// Answers the next request with this status and body.
    pub fn fail_next(&self, status: u16, body: Value) {
        self.shared.data().next.push(Next::Fail(status, body));
    }

    /// Accepts archive requests and changes nothing, as Beeper does for
    /// some chats.
    pub fn ignore_archive(&self, ignore: bool) {
        self.shared.data().ignore_archive = ignore;
    }

    /// Fails the next message send, and only that: other requests are
    /// answered as usual.
    pub fn fail_next_send(&self, status: u16, body: Value) {
        self.shared.data().fail_sends.push((status, body));
    }

    /// Fails the next request with this method whose path contains
    /// `path_part`, and only that one.
    pub fn fail_next_on(&self, method: &str, path_part: &str, status: u16, body: Value) {
        self.shared
            .data()
            .fail_on
            .push((method.to_owned(), path_part.to_owned(), status, body));
    }

    /// Never answers the next request.
    pub fn hang_next(&self) {
        self.shared.data().next.push(Next::Hang);
    }

    /// Refuses every mark-read from now on, with a 400.
    pub fn refuse_mark_read(&self, refuse: bool) {
        self.shared.data().refuse_mark_read = refuse;
    }

    /// When each WebSocket connection was accepted.
    pub fn ws_connections(&self) -> Vec<Instant> {
        self.shared.data().ws_connections.clone()
    }

    /// Every `subscriptions.set` frame received, oldest first.
    pub fn ws_subscriptions(&self) -> Vec<Value> {
        self.shared.data().ws_subscriptions.clone()
    }

    /// Answers GET `path` with `body` from now on, without a token.
    pub fn serve_json(&self, path: &str, body: Value) {
        self.shared.data().fixed.insert(path.to_owned(), body);
    }

    /// Answers GET `path` with these bytes from now on, without a token.
    pub fn serve_bytes(&self, path: &str, body: Vec<u8>) {
        self.shared.data().files.insert(path.to_owned(), body);
    }

    /// The chats the newest `subscriptions.set` frame asked for.
    pub fn subscribed(&self) -> Vec<String> {
        self.ws_subscriptions()
            .last()
            .and_then(|frame| frame.get("chatIDs"))
            .and_then(Value::as_array)
            .map(|ids| {
                ids.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn seed_mcp_tool(&self, tool: Value) {
        self.shared.data().mcp_tools.push(tool);
    }

    /// Answers MCP requests as server-sent events instead of plain JSON.
    pub fn mcp_answers_as_sse(&self, sse: bool) {
        self.shared.data().mcp_sse = sse;
    }

    pub fn mcp_rejects_the_token(&self, reject: bool) {
        self.shared.data().mcp_unauthorized = reject;
    }

    /// Stops the server and closes every connection.
    pub async fn stop(mut self) {
        self.close();
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }

    /// Stops answering and drops every connection, without waiting for the
    /// server to finish. For a test that keeps the fake in a struct.
    pub fn shut(&mut self) {
        self.close();
    }

    fn close(&mut self) {
        let _ = self.shared.closing.send(());
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
    }
}

impl Drop for FakeBeeper {
    fn drop(&mut self) {
        self.close();
    }
}

fn reply(status: u16, body: Value) -> Response {
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (
        status,
        [(header::CONTENT_TYPE, "application/json")],
        body.to_string(),
    )
        .into_response()
}

fn ok(body: Value) -> Response {
    reply(200, body)
}

fn not_found() -> Response {
    reply(404, json!({"message": "No such thing"}))
}

fn decode(text: &str) -> String {
    percent_encoding::percent_decode_str(&text.replace('+', " "))
        .decode_utf8_lossy()
        .into_owned()
}

fn parse_query(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(key), decode(value))
        })
        .collect()
}

fn parse_form(body: &[u8]) -> HashMap<String, String> {
    parse_query(&String::from_utf8_lossy(body))
        .into_iter()
        .collect()
}

async fn handle(State(shared): State<Shared>, request: Request) -> Response {
    let method = request.method().clone();
    let path = decode(request.uri().path());
    let raw_path = request.uri().path().to_owned();
    let query = parse_query(request.uri().query().unwrap_or(""));
    let (authorization, content_type) = {
        let header_text = |name: header::HeaderName| {
            request
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
        };
        (
            header_text(header::AUTHORIZATION),
            header_text(header::CONTENT_TYPE),
        )
    };
    let raw = to_bytes(request.into_body(), 64 * 1024 * 1024)
        .await
        .map(|b| b.to_vec())
        .unwrap_or_default();
    let body: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);

    let recorded = RecordedRequest {
        method: method.to_string(),
        path: path.clone(),
        query: query.clone(),
        body: body.clone(),
        authorization: authorization.clone(),
        content_type,
        raw: raw.clone(),
    };
    // The lock is let go before the next statement takes it again.
    let fixed = shared.data().fixed.get(&path).cloned();
    if let Some(fixed) = fixed {
        shared.data().requests.push(recorded);
        return reply(200, fixed);
    }
    let file = shared.data().files.get(&path).cloned();
    if let Some(file) = file {
        shared.data().requests.push(recorded);
        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/octet-stream")],
            file,
        )
            .into_response();
    }
    let aimed = {
        let mut data = shared.data();
        let found = data
            .fail_on
            .iter()
            .position(|(m, part, _, _)| *m == recorded.method && path.contains(part.as_str()));
        found.map(|ix| data.fail_on.remove(ix))
    };
    if let Some((_, _, status, body)) = aimed {
        shared.data().requests.push(recorded);
        return reply(status, body);
    }
    let next = {
        let mut data = shared.data();
        data.requests.push(recorded);
        if data.next.is_empty() {
            None
        } else {
            Some(data.next.remove(0))
        }
    };
    match next {
        Some(Next::Fail(status, Value::Null)) => {
            return StatusCode::from_u16(status)
                .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
                .into_response();
        }
        Some(Next::Fail(status, Value::String(text))) => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            return (status, text).into_response();
        }
        Some(Next::Fail(status, body)) => return reply(status, body),
        Some(Next::Hang) => {
            std::future::pending::<()>().await;
        }
        None => {}
    }

    let segments: Vec<&str> = raw_path.trim_matches('/').split('/').collect();
    let segments: Vec<String> = segments.iter().map(|s| decode(s)).collect();
    let parts: Vec<&str> = segments.iter().map(String::as_str).collect();

    if parts.first() == Some(&"oauth") {
        return oauth(
            &shared,
            &method,
            &parts,
            &query,
            &raw,
            &body,
            authorization.as_deref(),
        );
    }
    if parts == ["v0", "mcp"] {
        return mcp(&shared, &body, authorization.as_deref());
    }
    if parts == ["v1", "info"] {
        let base = shared.data().base_url.clone();
        return ok(json!({
            "app": {"name": "Beeper", "version": "4.2.0"},
            "server": {"base_url": base, "status": "running"},
            "endpoints": {
                "mcp": format!("{base}/v0/mcp"),
                "ws_events": format!("{}/v1/ws", base.replacen("http", "ws", 1)),
                "oauth": {"authorization_endpoint": format!("{base}/oauth/authorize")}
            }
        }));
    }

    let expected = format!("Bearer {}", shared.data().token);
    if authorization.as_deref() != Some(expected.as_str()) {
        return reply(401, json!({"message": "Invalid token"}));
    }
    rest(&shared, &method, &parts, &query, &body)
}

fn page_of(items: Vec<Value>, has_more: bool) -> Value {
    let cursor = |item: Option<&Value>| {
        item.and_then(|i| i.get("id"))
            .cloned()
            .unwrap_or(Value::Null)
    };
    json!({
        "oldestCursor": cursor(items.last()),
        "newestCursor": cursor(items.first()),
        "hasMore": has_more,
        "items": items,
    })
}

fn find<'a>(query: &'a [(String, String)], key: &str) -> Option<&'a str> {
    query
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

fn rest(
    shared: &Shared,
    method: &Method,
    parts: &[&str],
    query: &[(String, String)],
    body: &Value,
) -> Response {
    let mut data = shared.data();
    let limit = |fallback: usize| {
        find(query, "limit")
            .and_then(|l| l.parse().ok())
            .unwrap_or(fallback)
    };
    match (method.as_str(), parts) {
        ("GET", ["v1", "accounts"]) => ok(Value::Array(data.accounts.clone())),
        ("GET", ["v1", "accounts", _account, "contacts", "list"]) => {
            let needle = find(query, "query").unwrap_or("").to_lowercase();
            let items: Vec<Value> = data
                .contacts
                .iter()
                .filter(|c| {
                    c["fullName"]
                        .as_str()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(&needle)
                })
                .cloned()
                .collect();
            ok(page_of(items, false))
        }
        ("GET", ["v1", "chats"]) => {
            let take = limit(50);
            let start = find(query, "cursor")
                .and_then(|cursor| data.chats.iter().position(|c| c["id"] == cursor))
                .map_or(0, |at| at + 1);
            let items: Vec<Value> = data.chats.iter().skip(start).take(take).cloned().collect();
            let has_more = start + items.len() < data.chats.len();
            ok(page_of(items, has_more))
        }
        ("POST", ["v1", "chats"]) => {
            let id = format!("!created-{}", data.chats.len() + 1);
            let chat = json!({
                "id": id, "accountID": body["accountID"], "type": body["type"],
                "title": body.get("title").cloned().unwrap_or(json!("New chat")),
            });
            data.chats.push(chat);
            ok(json!({"chatID": id}))
        }
        ("GET", ["v1", "chats", "search"]) => {
            let needle = find(query, "query").unwrap_or("").to_lowercase();
            let items: Vec<Value> = data
                .chats
                .iter()
                .filter(|c| {
                    c["title"]
                        .as_str()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(&needle)
                })
                .take(limit(50))
                .cloned()
                .collect();
            ok(page_of(items, false))
        }
        ("GET", ["v1", "messages", "search"]) => {
            let needle = find(query, "query").unwrap_or("").to_lowercase();
            let take = limit(20);
            if take > 20 {
                return reply(400, json!({"message": "limit must be at most 20"}));
            }
            let mut items: Vec<Value> = data
                .messages
                .values()
                .flatten()
                .filter(|m| {
                    m["text"]
                        .as_str()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(&needle)
                })
                .cloned()
                .collect();
            items.truncate(take);
            ok(page_of(items, false))
        }
        ("GET", ["v1", "chats", chat_id]) => {
            match data.chats.iter().find(|c| c["id"] == *chat_id) {
                Some(chat) => ok(chat.clone()),
                None => not_found(),
            }
        }
        ("PATCH", ["v1", "chats", chat_id]) => {
            match data.chats.iter_mut().find(|c| c["id"] == *chat_id) {
                Some(chat) => {
                    if let (Some(chat), Some(patch)) = (chat.as_object_mut(), body.as_object()) {
                        // Beeper accepts isPinned and drops it.
                        for (key, value) in patch.iter().filter(|(key, _)| *key != "isPinned") {
                            chat.insert(key.clone(), value.clone());
                        }
                    }
                    ok(chat.clone())
                }
                None => not_found(),
            }
        }
        ("POST", ["v1", "chats", chat_id, "archive"]) => {
            let archived = body["archived"].as_bool().unwrap_or(true);
            let ignore = data.ignore_archive;
            match data.chats.iter_mut().find(|c| c["id"] == *chat_id) {
                Some(chat) => {
                    if !ignore {
                        chat["isArchived"] = json!(archived);
                    }
                    ok(json!({"success": true}))
                }
                None => not_found(),
            }
        }
        ("POST", ["v1", "chats", chat_id, "read"]) => {
            if data.refuse_mark_read {
                return reply(400, json!({"message": "Cannot mark this chat read"}));
            }
            if let Some(chat) = data.chats.iter_mut().find(|c| c["id"] == *chat_id) {
                chat["unreadCount"] = json!(0);
            }
            ok(json!({"success": true}))
        }
        ("POST", ["v1", "chats", chat_id, "unread"]) => {
            if let Some(chat) = data.chats.iter_mut().find(|c| c["id"] == *chat_id) {
                chat["unreadCount"] = json!(1);
            }
            ok(json!({"success": true}))
        }
        ("GET", ["v1", "chats", chat_id, "messages"]) => {
            let all = data.messages.get(*chat_id).cloned().unwrap_or_default();
            let take = limit(MESSAGE_PAGE_CLAMP).clamp(1, MESSAGE_PAGE_CLAMP);
            // Newest first. `cursor` with direction "before" continues into
            // older messages.
            let newest_first: Vec<Value> = all.into_iter().rev().collect();
            let start = find(query, "cursor")
                .and_then(|cursor| newest_first.iter().position(|m| m["id"] == cursor))
                .map_or(0, |at| at + 1);
            let items: Vec<Value> = newest_first
                .iter()
                .skip(start)
                .take(take)
                .cloned()
                .collect();
            let has_more = start + items.len() < newest_first.len();
            ok(page_of(items, has_more))
        }
        ("POST", ["v1", "chats", chat_id, "messages"]) => {
            if !data.fail_sends.is_empty() {
                let (status, body) = data.fail_sends.remove(0);
                return reply(status, body);
            }
            data.sent += 1;
            let id = format!("sent-{}", data.sent);
            let message = json!({
                "id": id, "chatID": chat_id, "isSender": true, "text": body["text"],
                "timestamp": 1_800_000_000_000_i64 + data.sent as i64,
            });
            data.messages
                .entry(chat_id.to_string())
                .or_default()
                .push(message);
            ok(json!({"chatID": chat_id, "pendingMessageID": id}))
        }
        ("GET", ["v1", "chats", chat_id, "messages", message_id]) => {
            let found = data
                .messages
                .get(*chat_id)
                .and_then(|l| l.iter().find(|m| m["id"] == *message_id));
            found.map_or_else(not_found, |m| ok(m.clone()))
        }
        ("PUT", ["v1", "chats", chat_id, "messages", message_id]) => {
            let found = data
                .messages
                .get_mut(*chat_id)
                .and_then(|l| l.iter_mut().find(|m| m["id"] == *message_id));
            match found {
                Some(message) => {
                    message["text"] = body["text"].clone();
                    ok(message.clone())
                }
                None => not_found(),
            }
        }
        ("DELETE", ["v1", "chats", chat_id, "messages", message_id]) => {
            if let Some(list) = data.messages.get_mut(*chat_id) {
                list.retain(|m| m["id"] != *message_id);
            }
            StatusCode::NO_CONTENT.into_response()
        }
        ("POST", ["v1", "chats", _chat, "messages", _message, "reactions"]) => {
            ok(json!({"success": true}))
        }
        (
            "DELETE",
            [
                "v1",
                "chats",
                _chat,
                "messages",
                _message,
                "reactions",
                _key,
            ],
        ) => StatusCode::NO_CONTENT.into_response(),
        ("POST", ["v1", "assets", "upload"]) => {
            data.uploads += 1;
            let id = format!("upload-{}", data.uploads);
            ok(json!({"uploadID": id, "srcURL": format!("mxc://local/{id}")}))
        }
        ("POST", ["v1", "assets", "download"]) => ok(json!({"srcURL": body["url"]})),
        _ => not_found(),
    }
}

fn oauth(
    shared: &Shared,
    method: &Method,
    parts: &[&str],
    query: &[(String, String)],
    raw: &[u8],
    body: &Value,
    authorization: Option<&str>,
) -> Response {
    let mut data = shared.data();
    match (method.as_str(), parts) {
        ("POST", ["oauth", "register"]) => reply(
            201,
            json!({"client_id": "client-1", "client_name": body["client_name"], "redirect_uris": body["redirect_uris"]}),
        ),
        // The consent page. The fake approves at once and redirects.
        ("GET", ["oauth", "authorize"]) => {
            let (Some(redirect), Some(state)) = (find(query, "redirect_uri"), find(query, "state"))
            else {
                return reply(400, json!({"error": "invalid_request"}));
            };
            let code = format!("code-{}", data.oauth_codes.len() + 1);
            data.oauth_codes.insert(
                code.clone(),
                find(query, "code_challenge").unwrap_or("").to_owned(),
            );
            let location = format!(
                "{redirect}?code={code}&state={}",
                crate::config::encode_component(state)
            );
            Response::builder()
                .status(StatusCode::FOUND)
                .header(header::LOCATION, location)
                .body(Body::empty())
                .unwrap_or_default()
        }
        ("POST", ["oauth", "token"]) => {
            let form = match body {
                Value::Object(map) => map
                    .iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_owned()))
                    .collect(),
                _ => parse_form(raw),
            };
            let field = |key: &str| form.get(key).map(String::as_str).unwrap_or("");
            let Some(challenge) = data.oauth_codes.remove(field("code")) else {
                return reply(
                    400,
                    json!({"error": "invalid_grant", "error_description": "Unknown code"}),
                );
            };
            use base64::Engine;
            use sha2::Digest;
            let expected = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .encode(sha2::Sha256::digest(field("code_verifier").as_bytes()));
            if expected != challenge {
                return reply(
                    400,
                    json!({"error": "invalid_grant", "error_description": "PKCE check failed"}),
                );
            }
            ok(json!({"access_token": data.token, "token_type": "Bearer", "scope": "read write"}))
        }
        ("GET" | "POST", ["oauth", "userinfo"]) => {
            if authorization == Some(format!("Bearer {}", data.token).as_str()) {
                ok(json!({"sub": "user-1", "name": "Test User"}))
            } else {
                reply(401, json!({"error": "invalid_token"}))
            }
        }
        ("POST", ["oauth", "revoke"]) => ok(json!({})),
        _ => not_found(),
    }
}

/// MCP over streamable HTTP: JSON-RPC in, JSON or one SSE event out.
fn mcp(shared: &Shared, body: &Value, authorization: Option<&str>) -> Response {
    let data = shared.data();
    if data.mcp_unauthorized || authorization != Some(format!("Bearer {}", data.token).as_str()) {
        return reply(401, json!({"error": "invalid_token"}));
    }
    let method = body["method"].as_str().unwrap_or("");
    let result = match method {
        "initialize" => json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "beeper-fake", "version": "0"}
        }),
        "notifications/initialized" => return StatusCode::ACCEPTED.into_response(),
        "tools/list" => json!({"tools": data.mcp_tools}),
        "tools/call" => {
            let name = body["params"]["name"].as_str().unwrap_or("");
            if data.mcp_tools.iter().any(|tool| tool["name"] == name) {
                json!({"content": [{"type": "text", "text": format!("called {name}")}]})
            } else {
                json!({"isError": true, "content": [{"type": "text", "text": format!("Unknown tool: {name}")}]})
            }
        }
        _ => {
            let error = json!({"jsonrpc": "2.0", "id": body["id"], "error": {"code": -32601, "message": "Method not found"}});
            return ok(error);
        }
    };
    let envelope = json!({"jsonrpc": "2.0", "id": body["id"], "result": result});
    let mut response = if data.mcp_sse {
        let text = format!("event: message\ndata: {envelope}\n\n");
        (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/event-stream")],
            text,
        )
            .into_response()
    } else {
        ok(envelope)
    };
    if let Ok(session) = "session-1".parse() {
        response.headers_mut().insert("mcp-session-id", session);
    }
    response
}

async fn ws_upgrade(State(shared): State<Shared>, upgrade: WebSocketUpgrade) -> Response {
    upgrade.on_upgrade(move |socket| ws_session(shared, socket))
}

async fn ws_session(shared: Shared, socket: WebSocket) {
    shared.data().ws_connections.push(Instant::now());
    let mut events = shared.events.subscribe();
    let mut closing = shared.closing.subscribe();
    let (mut sink, mut stream) = socket.split();
    let ready = json!({"type": "ready", "version": 1, "chatIDs": []});
    if sink
        .send(WsMessage::Text(ready.to_string().into()))
        .await
        .is_err()
    {
        return;
    }
    loop {
        tokio::select! {
            _ = closing.recv() => break,
            event = events.recv() => {
                let Ok(frame) = event else { continue };
                if sink.send(WsMessage::Text(frame.to_string().into())).await.is_err() {
                    break;
                }
            }
            incoming = stream.next() => {
                let Some(Ok(message)) = incoming else { break };
                let WsMessage::Text(text) = message else { continue };
                let Ok(frame) = serde_json::from_str::<Value>(&text) else { continue };
                if frame["type"] == "subscriptions.set" {
                    shared.data().ws_subscriptions.push(frame.clone());
                    let ack = json!({
                        "type": "subscriptions.updated",
                        "requestID": frame["requestID"],
                        "chatIDs": frame["chatIDs"],
                    });
                    if sink.send(WsMessage::Text(ack.to_string().into())).await.is_err() {
                        break;
                    }
                }
            }
        }
    }
    let _ = sink.close().await;
}

/// A convenience for tests that build objects key by key.
pub fn object(pairs: &[(&str, Value)]) -> Value {
    Value::Object(
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect::<Map<_, _>>(),
    )
}
