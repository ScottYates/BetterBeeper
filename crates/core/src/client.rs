//! The REST client for Beeper Desktop's local API.
//!
//! Every call returns the JSON Beeper sent, untouched. Callers read it into
//! the typed model where that helps; several of them need the raw object,
//! because a merge has to know which keys an answer carried.
//!
//! The client never consults a system proxy. It talks to a server on this
//! machine, and a proxy lookup for localhost is at best a delay and at worst
//! a request sent somewhere else.

use crate::config::{endpoints, page, timing};
use crate::media::DownloadRequest;
use crate::{Error, Result};
use reqwest::Method;
use reqwest::multipart::{Form, Part};
use serde_json::{Map, Value, json};
use std::path::Path;
use std::time::Duration;

type Getter<T> = Box<dyn Fn() -> T + Send + Sync>;

pub struct Client {
    http: reqwest::Client,
    base_url: Getter<String>,
    token: Getter<Option<String>>,
    timeout: Duration,
}

/// Query parameters. A value that is empty is left out, as the JavaScript
/// client left out `undefined`, `null` and `""`.
#[derive(Clone, Debug, Default)]
pub struct Query(Vec<(&'static str, String)>);

impl Query {
    pub fn new() -> Self {
        Query::default()
    }

    pub fn text(mut self, key: &'static str, value: Option<&str>) -> Self {
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            self.0.push((key, value.to_owned()));
        }
        self
    }

    pub fn number(mut self, key: &'static str, value: Option<u64>) -> Self {
        if let Some(value) = value {
            self.0.push((key, value.to_string()));
        }
        self
    }

    pub fn flag(mut self, key: &'static str, value: Option<bool>) -> Self {
        if let Some(value) = value {
            self.0.push((key, value.to_string()));
        }
        self
    }

    /// A list, sent as one comma-separated value. An empty list is left out.
    pub fn list(mut self, key: &'static str, values: &[String]) -> Self {
        if !values.is_empty() {
            self.0.push((key, values.join(",")));
        }
        self
    }
}

/// Where in a list to continue from.
#[derive(Clone, Debug, Default)]
pub struct Paging {
    pub cursor: Option<String>,
    /// `before` or `after`.
    pub direction: Option<String>,
    pub limit: Option<u32>,
}

impl Paging {
    pub fn before(cursor: impl Into<String>) -> Self {
        Paging {
            cursor: Some(cursor.into()),
            direction: Some("before".into()),
            limit: None,
        }
    }

    fn apply(&self, query: Query, default_limit: u32) -> Query {
        query
            .text("cursor", self.cursor.as_deref())
            .text("direction", self.direction.as_deref())
            .number(
                "limit",
                Some(u64::from(self.limit.unwrap_or(default_limit))),
            )
    }
}

#[derive(Clone, Debug, Default)]
pub struct ChatSearch {
    pub query: Option<String>,
    pub inbox: Option<String>,
    pub unread_only: Option<bool>,
    /// `single`, `group` or `any`. Defaults to `any`.
    pub chat_type: Option<String>,
    /// `titles` or `participants`. Defaults to `titles`.
    pub scope: Option<String>,
    pub account_ids: Vec<String>,
    pub include_muted: Option<bool>,
    pub paging: Paging,
}

#[derive(Clone, Debug, Default)]
pub struct MessageSearch {
    pub query: Option<String>,
    pub chat_ids: Vec<String>,
    pub account_ids: Vec<String>,
    pub chat_type: Option<String>,
    pub media_types: Vec<String>,
    pub sender: Option<String>,
    pub date_after: Option<String>,
    pub date_before: Option<String>,
    pub paging: Paging,
}

#[derive(Clone, Debug, Default)]
pub struct CreateChat {
    pub account_id: String,
    /// `single` or `group`.
    pub chat_type: String,
    pub participant_ids: Vec<String>,
    pub title: Option<String>,
    pub message_text: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SendMessage {
    pub text: Option<String>,
    pub reply_to_message_id: Option<String>,
    /// What an upload returned.
    pub attachment: Option<Value>,
}

/// An object with the absent values left out, as `JSON.stringify` leaves
/// out `undefined`.
fn body_of(pairs: Vec<(&str, Option<Value>)>) -> Value {
    Value::Object(
        pairs
            .into_iter()
            .filter_map(|(key, value)| Some((key.to_owned(), value?)))
            .collect::<Map<_, _>>(),
    )
}

/// The message for a failed request: Beeper's own words when it sent any,
/// and a plain sentence for the status when it did not.
pub fn describe_error(status: u16, parsed: &Value) -> String {
    if let Value::Object(object) = parsed {
        let message = ["message", "error_description", "error"]
            .iter()
            .filter_map(|key| object.get(*key).and_then(Value::as_str))
            .find(|text| !text.is_empty());
        if let Some(message) = message {
            return format!("Beeper error {status}: {message}");
        }
    }
    if let Value::String(text) = parsed
        && !text.trim().is_empty()
    {
        return format!(
            "Beeper error {status}: {}",
            crate::jsstr::utf16_prefix(text, 200)
        );
    }
    match status {
        400 => "Beeper rejected the request as invalid.".to_owned(),
        401 => "The Bearer token was rejected. Please reconnect.".to_owned(),
        403 => "This account or chat does not allow that action.".to_owned(),
        404 => "Not found in Beeper. It may have been deleted or the history not indexed yet."
            .to_owned(),
        409 => "Beeper reported a conflict.".to_owned(),
        422 => "Beeper could not process the request.".to_owned(),
        429 => "Rate limited by Beeper - slow down and retry shortly.".to_owned(),
        500 => "Beeper hit an internal error.".to_owned(),
        502 => "Beeper could not reach the network bridge for this chat.".to_owned(),
        other => format!("Beeper request failed with status {other}."),
    }
}

enum Payload {
    None,
    Json(Value),
    Multipart(Form),
}

impl Client {
    /// `base_url` and `token` are asked on every request, so discovery and
    /// sign-in take effect without rebuilding the client.
    pub fn new(
        base_url: impl Fn() -> String + Send + Sync + 'static,
        token: impl Fn() -> Option<String> + Send + Sync + 'static,
    ) -> Client {
        let http = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("the HTTP client has no configuration that can fail");
        Client {
            http,
            base_url: Box::new(base_url),
            token: Box::new(token),
            timeout: timing::REQUEST_TIMEOUT,
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn base_url(&self) -> String {
        (self.base_url)()
    }

    pub fn is_authenticated(&self) -> bool {
        (self.token)().is_some_and(|token| !token.is_empty())
    }

    async fn request(
        &self,
        method: Method,
        path: &str,
        query: Query,
        payload: Payload,
    ) -> Result<Value> {
        let token = (self.token)().filter(|token| !token.is_empty());
        if token.is_none() && path != endpoints::INFO {
            return Err(Error::Unauthenticated);
        }
        let base_url = self.base_url();
        let unreachable = |cause: String| Error::Unreachable {
            base_url: base_url.clone(),
            cause,
        };
        let url = reqwest::Url::parse(&base_url)
            .and_then(|base| base.join(path))
            .map_err(|err| unreachable(err.to_string()))?;

        let mut request = self
            .http
            .request(method, url)
            .timeout(self.timeout)
            .header("Accept", "application/json")
            .query(&query.0);
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        request = match payload {
            Payload::None => request,
            Payload::Json(body) => request.json(&body),
            Payload::Multipart(form) => request.multipart(form),
        };

        let classify = |err: reqwest::Error| {
            if err.is_timeout() {
                Error::Timeout
            } else {
                unreachable(err.to_string())
            }
        };
        let response = request.send().await.map_err(classify)?;
        let status = response.status();
        if status.as_u16() == 204 {
            return Ok(Value::Null);
        }
        let text = response.text().await.map_err(classify)?;
        let parsed = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::String(text))
        };
        if !status.is_success() {
            return Err(Error::Http {
                status: status.as_u16(),
                message: describe_error(status.as_u16(), &parsed),
                body: (!parsed.is_null()).then_some(parsed),
            });
        }
        Ok(parsed)
    }

    async fn get(&self, path: &str, query: Query) -> Result<Value> {
        self.request(Method::GET, path, query, Payload::None).await
    }

    async fn post(&self, path: &str, body: Option<Value>) -> Result<Value> {
        let payload = body.map_or(Payload::None, Payload::Json);
        self.request(Method::POST, path, Query::new(), payload)
            .await
    }

    // ---- discovery

    /// Unauthenticated. Says where the live base URL, MCP endpoint and event
    /// socket are.
    pub async fn info(&self) -> Result<Value> {
        self.get(endpoints::INFO, Query::new()).await
    }

    // ---- accounts and contacts

    pub async fn list_accounts(&self) -> Result<Value> {
        self.get(endpoints::ACCOUNTS, Query::new()).await
    }

    pub async fn list_contacts(
        &self,
        account_id: &str,
        search: Option<&str>,
        paging: &Paging,
    ) -> Result<Value> {
        let query = paging.apply(Query::new().text("query", search), page::CONTACTS);
        self.get(&endpoints::accounts_contacts(account_id), query)
            .await
    }

    // ---- chats

    pub async fn list_chats(&self, paging: &Paging, account_ids: &[String]) -> Result<Value> {
        let query = paging
            .apply(Query::new(), page::CHATS)
            .list("accountIDs", account_ids);
        self.get(endpoints::CHATS, query).await
    }

    pub async fn search_chats(&self, search: &ChatSearch) -> Result<Value> {
        let query = Query::new()
            .text("query", search.query.as_deref())
            .text("inbox", search.inbox.as_deref())
            .flag("unreadOnly", search.unread_only)
            .number(
                "limit",
                Some(u64::from(search.paging.limit.unwrap_or(page::SEARCH_CHATS))),
            )
            .text("type", Some(search.chat_type.as_deref().unwrap_or("any")))
            .text("scope", Some(search.scope.as_deref().unwrap_or("titles")))
            .list("accountIDs", &search.account_ids)
            .flag("includeMuted", search.include_muted)
            .text("cursor", search.paging.cursor.as_deref())
            .text("direction", search.paging.direction.as_deref());
        self.get(endpoints::CHATS_SEARCH, query).await
    }

    pub async fn get_chat(
        &self,
        chat_id: &str,
        max_participant_count: Option<u32>,
    ) -> Result<Value> {
        let query =
            Query::new().number("maxParticipantCount", max_participant_count.map(u64::from));
        self.get(&endpoints::chat(chat_id), query).await
    }

    pub async fn patch_chat(&self, chat_id: &str, patch: &Value) -> Result<Value> {
        self.request(
            Method::PATCH,
            &endpoints::chat(chat_id),
            Query::new(),
            Payload::Json(patch.clone()),
        )
        .await
    }

    pub async fn archive_chat(&self, chat_id: &str, archived: bool) -> Result<Value> {
        self.post(
            &endpoints::chat_archive(chat_id),
            Some(json!({"archived": archived})),
        )
        .await
    }

    /// Marks the chat read, up to a message when one is named.
    pub async fn mark_chat_read(&self, chat_id: &str, message_id: Option<&str>) -> Result<Value> {
        let body = body_of(vec![(
            "messageID",
            message_id.filter(|id| !id.is_empty()).map(Value::from),
        )]);
        self.post(&endpoints::chat_read(chat_id), Some(body)).await
    }

    pub async fn mark_chat_unread(&self, chat_id: &str) -> Result<Value> {
        self.post(&endpoints::chat_unread(chat_id), None).await
    }

    pub async fn create_chat(&self, chat: &CreateChat) -> Result<Value> {
        let body = body_of(vec![
            ("accountID", Some(json!(chat.account_id))),
            ("type", Some(json!(chat.chat_type))),
            ("participantIDs", Some(json!(chat.participant_ids))),
            ("title", chat.title.clone().map(Value::from)),
            ("messageText", chat.message_text.clone().map(Value::from)),
        ]);
        self.post(endpoints::CHATS, Some(body)).await
    }

    // ---- messages

    pub async fn list_messages(&self, chat_id: &str, paging: &Paging) -> Result<Value> {
        let query = paging.apply(Query::new(), page::MESSAGES);
        self.get(&endpoints::messages(chat_id), query).await
    }

    pub async fn send_message(&self, chat_id: &str, message: &SendMessage) -> Result<Value> {
        let text = message.text.clone().filter(|text| !text.is_empty());
        let reply = message
            .reply_to_message_id
            .clone()
            .filter(|id| !id.is_empty());
        let body = body_of(vec![
            ("text", text.map(Value::from)),
            ("replyToMessageID", reply.map(Value::from)),
            (
                "attachment",
                message.attachment.clone().filter(|a| !a.is_null()),
            ),
        ]);
        self.post(&endpoints::messages(chat_id), Some(body)).await
    }

    pub async fn get_message(&self, chat_id: &str, message_id: &str) -> Result<Value> {
        self.get(&endpoints::message(chat_id, message_id), Query::new())
            .await
    }

    pub async fn edit_message(&self, chat_id: &str, message_id: &str, text: &str) -> Result<Value> {
        let payload = Payload::Json(json!({"text": text}));
        self.request(
            Method::PUT,
            &endpoints::message(chat_id, message_id),
            Query::new(),
            payload,
        )
        .await
    }

    pub async fn delete_message(&self, chat_id: &str, message_id: &str) -> Result<Value> {
        self.request(
            Method::DELETE,
            &endpoints::message(chat_id, message_id),
            Query::new(),
            Payload::None,
        )
        .await
    }

    pub async fn add_reaction(
        &self,
        chat_id: &str,
        message_id: &str,
        reaction_key: &str,
        transaction_id: Option<&str>,
    ) -> Result<Value> {
        let body = body_of(vec![
            ("reactionKey", Some(json!(reaction_key))),
            ("transactionID", transaction_id.map(Value::from)),
        ]);
        self.post(
            &endpoints::message_reactions(chat_id, message_id),
            Some(body),
        )
        .await
    }

    pub async fn remove_reaction(
        &self,
        chat_id: &str,
        message_id: &str,
        reaction_key: &str,
    ) -> Result<Value> {
        let path = endpoints::message_reaction(chat_id, message_id, reaction_key);
        self.request(Method::DELETE, &path, Query::new(), Payload::None)
            .await
    }

    /// Searches messages. Beeper refuses a limit above 20.
    pub async fn search_messages(&self, search: &MessageSearch) -> Result<Value> {
        let query = Query::new()
            .text("query", search.query.as_deref())
            .list("chatIDs", &search.chat_ids)
            .list("accountIDs", &search.account_ids)
            .text("chatType", search.chat_type.as_deref())
            .list("mediaTypes", &search.media_types)
            .text("sender", search.sender.as_deref())
            .text("dateAfter", search.date_after.as_deref())
            .text("dateBefore", search.date_before.as_deref())
            .number(
                "limit",
                Some(u64::from(
                    search.paging.limit.unwrap_or(page::SEARCH_MESSAGES),
                )),
            )
            .text("cursor", search.paging.cursor.as_deref())
            .text("direction", search.paging.direction.as_deref());
        self.get(endpoints::MESSAGES_SEARCH, query).await
    }

    // ---- assets

    /// Uploads a file from disk under its own name.
    pub async fn upload_asset(&self, file: &Path) -> Result<Value> {
        let data = tokio::fs::read(file).await?;
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.upload_asset_bytes(data, &name, None).await
    }

    pub async fn upload_asset_bytes(
        &self,
        data: Vec<u8>,
        file_name: &str,
        mime_type: Option<&str>,
    ) -> Result<Value> {
        let mut part = Part::bytes(data).file_name(file_name.to_owned());
        if let Some(mime) = mime_type.filter(|m| !m.is_empty()) {
            part = part
                .mime_str(mime)
                .map_err(|err| Error::other(err.to_string()))?;
        }
        let form = Form::new().part("file", part);
        self.request(
            Method::POST,
            endpoints::ASSETS_UPLOAD,
            Query::new(),
            Payload::Multipart(form),
        )
        .await
    }

    /// Asks Beeper to fetch an attachment and say where it put it.
    pub async fn download_asset(&self, request: &DownloadRequest) -> Result<Value> {
        let body = body_of(vec![
            ("url", request.url.clone().map(Value::from)),
            ("fileName", request.file_name.clone().map(Value::from)),
            ("mimeType", request.mime_type.clone().map(Value::from)),
            ("maxBytes", request.max_bytes.map(Value::from)),
        ]);
        self.post(endpoints::ASSETS_DOWNLOAD, Some(body)).await
    }
}

#[cfg(test)]
#[path = "client_tests.rs"]
mod tests;
