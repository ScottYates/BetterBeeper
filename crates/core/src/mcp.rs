//! A client for Beeper's built-in MCP server.
//!
//! The app does not drive a model. It connects so the tools Beeper publishes
//! can be listed in Settings, and a tool can be called from there.
//!
//! MCP over streamable HTTP is JSON-RPC 2.0 posted to one address. The
//! server answers each request with plain JSON or with a short event stream
//! carrying the same JSON, and names a session in a header that every later
//! request repeats. That is all this client needs, so it speaks it directly
//! over the HTTP client the rest of the crate uses.

use crate::config::timing;
use crate::{Error, Result};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use tokio::sync::watch;

const PROTOCOL_VERSION: &str = "2025-06-18";
const CLIENT_NAME: &str = "better-beeper";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum McpStatus {
    Idle,
    Unauthenticated,
    Connecting,
    Connected,
    Error,
    Disconnected,
}

impl McpStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            McpStatus::Idle => "idle",
            McpStatus::Unauthenticated => "unauthenticated",
            McpStatus::Connecting => "connecting",
            McpStatus::Connected => "connected",
            McpStatus::Error => "error",
            McpStatus::Disconnected => "disconnected",
        }
    }
}

/// A tool the server publishes.
#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    pub name: String,
    pub title: String,
    pub description: String,
    pub input_schema: Value,
}

/// What a tool call returned, as text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolResult {
    pub is_error: bool,
    pub text: String,
}

/// A tool result as one block of text: structured content as indented JSON,
/// then each text block; images and resources are named, not shown.
pub fn normalize_tool_result(result: &Value) -> ToolResult {
    let mut parts: Vec<String> = Vec::new();
    if let Some(structured) = result.get("structuredContent").filter(|v| !v.is_null()) {
        parts.push(serde_json::to_string_pretty(structured).unwrap_or_default());
    }
    for block in result
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => parts.push(
                block
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            ),
            Some("image") => parts.push("[image omitted]".to_owned()),
            Some("resource") => {
                let field = |key: &str| {
                    block["resource"]
                        .get(key)
                        .and_then(Value::as_str)
                        .unwrap_or("")
                };
                parts.push(format!("[resource] {}\n{}", field("uri"), field("text")));
            }
            _ => {}
        }
    }
    if parts.is_empty() {
        let shown = if result.is_null() {
            json!({})
        } else {
            result.clone()
        };
        parts.push(serde_json::to_string_pretty(&shown).unwrap_or_default());
    }
    ToolResult {
        is_error: result
            .get("isError")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        text: parts.join("\n\n"),
    }
}

type Getter<T> = Box<dyn Fn() -> T + Send + Sync>;

#[derive(Default)]
struct Session {
    connected: bool,
    id: Option<String>,
    tools: Vec<Tool>,
}

pub struct Mcp {
    http: reqwest::Client,
    mcp_url: Getter<Option<String>>,
    token: Getter<Option<String>>,
    session: Mutex<Session>,
    status: watch::Sender<(McpStatus, String)>,
    next_id: AtomicU64,
}

/// The JSON-RPC message in a response body that answers request `id`. The
/// body is either the message itself or an event stream whose `data:` lines
/// carry messages.
fn message_for(body: &str, event_stream: bool, id: u64) -> Option<Value> {
    if !event_stream {
        return serde_json::from_str(body).ok();
    }
    let mut data = String::new();
    let mut found = None;
    let mut flush = |data: &mut String| {
        if let Ok(message) = serde_json::from_str::<Value>(data)
            && message.get("id").and_then(Value::as_u64) == Some(id)
        {
            found = Some(message);
        }
        data.clear();
    };
    for line in body.lines() {
        if let Some(rest) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(rest.strip_prefix(' ').unwrap_or(rest));
        } else if line.trim().is_empty() && !data.is_empty() {
            flush(&mut data);
        }
    }
    if !data.is_empty() {
        flush(&mut data);
    }
    found
}

impl Mcp {
    /// `mcp_url` and `token` are asked on every request.
    pub fn new(
        mcp_url: impl Fn() -> Option<String> + Send + Sync + 'static,
        token: impl Fn() -> Option<String> + Send + Sync + 'static,
    ) -> Mcp {
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(timing::REQUEST_TIMEOUT)
            .build()
            .expect("the HTTP client has no configuration that can fail");
        Mcp {
            http,
            mcp_url: Box::new(mcp_url),
            token: Box::new(token),
            session: Mutex::new(Session::default()),
            status: watch::channel((McpStatus::Idle, String::new())).0,
            next_id: AtomicU64::new(1),
        }
    }

    fn session(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set_status(&self, status: McpStatus, detail: impl Into<String>) {
        let detail = detail.into();
        self.status.send_if_modified(|current| {
            let changed = current.0 != status || current.1 != detail;
            *current = (status, detail.clone());
            changed
        });
    }

    /// The status and its detail line.
    pub fn status(&self) -> (McpStatus, String) {
        self.status.borrow().clone()
    }

    /// A receiver that sees every status change.
    pub fn watch_status(&self) -> watch::Receiver<(McpStatus, String)> {
        self.status.subscribe()
    }

    /// The tools listed at the last refresh.
    pub fn tools(&self) -> Vec<Tool> {
        self.session().tools.clone()
    }

    /// Posts one JSON-RPC message. A request (`id` given) returns its
    /// result; a notification returns null.
    async fn post(&self, method: &str, params: Value, id: Option<u64>) -> Result<Value> {
        let token = (self.token)()
            .filter(|t| !t.is_empty())
            .ok_or(Error::Unauthenticated)?;
        let url = (self.mcp_url)()
            .filter(|u| !u.is_empty())
            .ok_or_else(|| Error::other("Beeper did not say where its MCP server is."))?;
        let mut message = json!({"jsonrpc": "2.0", "method": method, "params": params});
        if let Some(id) = id {
            message["id"] = json!(id);
        }
        let mut request = self
            .http
            .post(&url)
            .bearer_auth(token)
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", PROTOCOL_VERSION)
            .json(&message);
        if let Some(session) = self.session().id.clone() {
            request = request.header("Mcp-Session-Id", session);
        }
        let response = request.send().await.map_err(|err| {
            if err.is_timeout() {
                Error::Timeout
            } else {
                Error::Unreachable {
                    base_url: url.clone(),
                    cause: err.to_string(),
                }
            }
        })?;
        let status = response.status();
        if let Some(session) = response
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
        {
            self.session().id = Some(session.to_owned());
        }
        let event_stream = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|kind| kind.starts_with("text/event-stream"));
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(Error::Http {
                status: status.as_u16(),
                message: format!("Beeper's MCP server answered {}.", status.as_u16()),
                body: serde_json::from_str(&body).ok(),
            });
        }
        let Some(id) = id else {
            return Ok(Value::Null);
        };
        let answer = message_for(&body, event_stream, id).ok_or_else(|| {
            Error::other("Beeper's MCP server sent an answer that could not be read.")
        })?;
        if let Some(error) = answer.get("error") {
            let text = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("MCP request failed");
            return Err(Error::other(text));
        }
        Ok(answer.get("result").cloned().unwrap_or(Value::Null))
    }

    async fn request(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.post(method, params, Some(id)).await
    }

    /// Opens a session and lists the tools. Does nothing but return the
    /// tools when a session is already open.
    pub async fn connect(&self) -> Result<Vec<Tool>> {
        if (self.token)().filter(|t| !t.is_empty()).is_none() {
            self.set_status(
                McpStatus::Unauthenticated,
                "Connect to Beeper to reach its MCP server.",
            );
            return Err(Error::other("Not connected to Beeper."));
        }
        if self.session().connected {
            // A listing that fails is the answer. An empty list would
            // say that Beeper has no tools.
            if self.tools().is_empty() {
                self.refresh_tools().await?;
            }
            return Ok(self.tools());
        }
        self.set_status(McpStatus::Connecting, "");
        let opened = async {
            self.request(
                "initialize",
                json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {},
                    "clientInfo": {"name": CLIENT_NAME, "version": env!("CARGO_PKG_VERSION")},
                }),
            )
            .await?;
            self.post("notifications/initialized", json!({}), None)
                .await?;
            self.session().connected = true;
            self.refresh_tools().await
        }
        .await;
        if let Err(err) = &opened {
            *self.session() = Session::default();
            self.set_status(McpStatus::Error, err.to_string());
        }
        opened
    }

    /// Lists the tools again. Nothing when there is no session.
    pub async fn refresh_tools(&self) -> Result<Vec<Tool>> {
        if !self.session().connected {
            return Ok(Vec::new());
        }
        let listed = self.request("tools/list", json!({})).await?;
        let tools: Vec<Tool> = listed
            .get("tools")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|tool| {
                let text = |key: &str| {
                    tool.get(key)
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned()
                };
                let name = text("name");
                Tool {
                    title: Some(text("title"))
                        .filter(|t| !t.is_empty())
                        .unwrap_or_else(|| name.clone()),
                    description: text("description"),
                    input_schema: tool
                        .get("inputSchema")
                        .filter(|schema| schema.is_object())
                        .cloned()
                        .unwrap_or_else(|| json!({"type": "object", "properties": {}})),
                    name,
                }
            })
            .collect();
        self.session().tools = tools.clone();
        self.set_status(
            McpStatus::Connected,
            format!("{} tools available", tools.len()),
        );
        Ok(tools)
    }

    /// Calls a tool, connecting first if need be.
    pub async fn call_tool(&self, name: &str, arguments: Value) -> Result<ToolResult> {
        if !self.session().connected {
            self.connect().await?;
        }
        let arguments = if arguments.is_null() {
            json!({})
        } else {
            arguments
        };
        let result = self
            .request("tools/call", json!({"name": name, "arguments": arguments}))
            .await?;
        Ok(normalize_tool_result(&result))
    }

    pub fn disconnect(&self) {
        *self.session() = Session::default();
        self.set_status(McpStatus::Idle, "");
    }
}

#[cfg(test)]
#[path = "mcp_tests.rs"]
mod tests;
