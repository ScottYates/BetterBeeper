//! The one entry point the interface calls.
//!
//! The Electron app had 61 IPC channels between its window and its main
//! process. Here they are methods on `Service`, one per channel that is not
//! window, dialog or clipboard work, each doing what its handler did. Events
//! from Beeper and from the history sync arrive on one receiver.
//!
//! The service owns the network and disk work and the runtime it runs on.
//! The interface calls it from its own tasks and applies the results on its
//! own thread.

use crate::auth;
use crate::chat_titles::remember_chat_titles;
use crate::client::{ChatSearch, Client, CreateChat, MessageSearch, Paging, SendMessage};
use crate::config::DEFAULT_BASE_URL;
use crate::events::{Event, EventStatus, Events};
use crate::history::store::{Around, FilesBefore, OPEN_PAGE, SearchHit, Stats, Store};
use crate::history::sync::{HistorySync, Job, SyncIo, SyncOptions};
use crate::mcp::{Mcp, McpStatus, Tool};
use crate::media::path::safe_file_name;
use crate::media::{DownloadRequest, Located, MediaRoots, MediaStore, locate_attachment};
use crate::model::{Attachment, Message};
use crate::participant_numbers::PhoneNumbers;
use crate::paths::{DataDirs, seed_from_legacy};
use crate::settings::{Settings, SettingsStore};
use crate::token_store::{Protector, TokenStore, os_protector};
use crate::{Error, Result};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::runtime::{Handle, Runtime};
use tokio::sync::mpsc;

/// How long a refused mark-read is remembered before it is tried again.
const MARK_READ_RETRY_AFTER: Duration = Duration::from_secs(60);

/// Something that happened without being asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum ServiceEvent {
    /// The live event stream: its status and Beeper's frames.
    Events(Event),
    /// A history sync job changed.
    Sync(Job),
    /// The history database could not be read and was started afresh.
    HistoryRecovered { reason: String },
    /// Stored attachments are being copied into the media folder.
    Adopting { adopted: u64 },
}

/// Where Beeper said its endpoints are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoints {
    pub base_url: String,
    pub mcp_url: String,
    pub ws_url: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Endpoints {
            base_url: DEFAULT_BASE_URL.to_owned(),
            mcp_url: format!("{DEFAULT_BASE_URL}/v0/mcp"),
            ws_url: format!("{}/v1/ws", auth::to_websocket_url(DEFAULT_BASE_URL)),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Discovery {
    pub reachable: bool,
    pub info: Option<Value>,
    pub error: Option<String>,
    pub endpoints: Endpoints,
}

/// Everything the interface needs to draw its first frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Bootstrap {
    pub discovery: Discovery,
    pub authenticated: bool,
    pub identity: Option<Value>,
    pub settings: Settings,
    pub events_status: EventStatus,
    pub mcp_status: McpStatus,
    pub version: &'static str,
    pub platform: &'static str,
    pub token_encrypted: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthStatus {
    pub authenticated: bool,
    /// False when Beeper rejected the stored token.
    pub valid: bool,
    pub account_count: usize,
    pub error: Option<String>,
}

/// A chat's stored history, as opening it shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Opened {
    pub messages: Vec<Message>,
    pub has_more: bool,
    pub complete: bool,
    pub syncing: bool,
    pub queued: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HistoryStatus {
    pub stats: Stats,
    pub running: usize,
    pub queued: usize,
    pub media_bytes: u64,
    pub media_count: u64,
}

/// Where an attachment can be shown from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    /// A file on this machine.
    pub path: Option<PathBuf>,
    /// An address to fetch, when there is no file.
    pub url: Option<String>,
    /// The file is the app's own copy.
    pub owned_by_us: bool,
    pub error: Option<String>,
}

struct Inner {
    dirs: DataDirs,
    settings: SettingsStore,
    tokens: Arc<TokenStore>,
    endpoints: Arc<Mutex<Endpoints>>,
    client: Arc<Client>,
    events: Events,
    mcp: Mcp,
    history: Arc<Store>,
    media: Arc<MediaStore>,
    roots: MediaRoots,
    sync: HistorySync<Bridge>,
    numbers: PhoneNumbers,
    out: mpsc::UnboundedSender<ServiceEvent>,
    mark_read_refusals: Mutex<HashMap<String, (Instant, String)>>,
    fetcher: reqwest::Client,
    runtime: Handle,
    /// The runtime, when the service made its own. Kept so it lives as long
    /// as the service does.
    owned_runtime: Option<Runtime>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        // The last handle can go away on one of the runtime's own threads,
        // when a background task holding it finishes after the interface has
        // let go. A runtime dropped there would panic, so it is told to stop
        // without being waited for.
        if let Some(runtime) = self.owned_runtime.take() {
            runtime.shutdown_background();
        }
    }
}

#[derive(Clone)]
pub struct Service {
    inner: Arc<Inner>,
}

/// What the history sync asks Beeper for, with attachments copied into the
/// media store as pages arrive.
struct Bridge {
    client: Arc<Client>,
    media: Arc<MediaStore>,
}

/// Copies one message's attachments into the media store and records where
/// each copy is. Returns whether anything changed.
async fn adopt_attachments(client: &Client, media: &MediaStore, message: &mut Value) -> bool {
    let Some(attachments) = message.get_mut("attachments").and_then(Value::as_array_mut) else {
        return false;
    };
    let mut changed = false;
    for raw in attachments.iter_mut().filter(|a| a.is_object()) {
        if raw
            .get("localMediaHash")
            .and_then(Value::as_str)
            .is_some_and(|h| !h.is_empty())
        {
            continue;
        }
        let Ok(attachment) = serde_json::from_value::<Attachment>(raw.clone()) else {
            continue;
        };
        let located = locate_attachment(&attachment, async |request| {
            client.download_asset(&request).await
        })
        .await;
        let Ok(Located::LocalPath(source)) = located else {
            continue;
        };
        // The copy is made before the message is stored, so the path to it
        // goes into the payload the first time and no row is written twice.
        if let Some(adopted) = media.adopt(&source, attachment.file_name.as_deref()) {
            let relative = adopted
                .path
                .parent()
                .and_then(Path::file_name)
                .zip(adopted.path.file_name())
                .map(|(shard, name)| {
                    format!("{}/{}", shard.to_string_lossy(), name.to_string_lossy())
                });
            raw["localMediaPath"] = json!(relative);
            raw["localMediaHash"] = json!(adopted.hash);
            changed = true;
        }
    }
    changed
}

impl SyncIo for Bridge {
    async fn fetch_page(&self, chat_id: &str, paging: Paging) -> Result<Value> {
        self.client.list_messages(chat_id, &paging).await
    }

    async fn adopt_media(&self, items: &mut [Value]) {
        for message in items {
            adopt_attachments(&self.client, &self.media, message).await;
        }
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Said when an attachment names a file the app does not read.
const OUTSIDE_MEDIA: &str = "That file is not in a folder Beeper keeps media in.";

impl Service {
    /// Starts the service on a runtime of its own, with this system's
    /// protection for the token.
    pub fn start(dirs: DataDirs) -> Result<(Service, mpsc::UnboundedReceiver<ServiceEvent>)> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("better-beeper-core")
            .enable_all()
            .build()?;
        let handle = runtime.handle().clone();
        Self::build(dirs, os_protector(), handle, Some(runtime))
    }

    /// Starts the service on a runtime the caller already has.
    pub fn start_on(
        runtime: Handle,
        dirs: DataDirs,
        protector: Box<dyn Protector>,
    ) -> Result<(Service, mpsc::UnboundedReceiver<ServiceEvent>)> {
        Self::build(dirs, protector, runtime, None)
    }

    fn build(
        dirs: DataDirs,
        protector: Box<dyn Protector>,
        runtime: Handle,
        owned: Option<Runtime>,
    ) -> Result<(Service, mpsc::UnboundedReceiver<ServiceEvent>)> {
        seed_from_legacy(&dirs)?;
        let (out, events_out) = mpsc::unbounded_channel();

        let tokens = Arc::new(TokenStore::new(&dirs.data, protector));
        let endpoints = Arc::new(Mutex::new(Endpoints::default()));
        let read = |pick: fn(&Endpoints) -> String| {
            let endpoints = endpoints.clone();
            move || pick(&endpoints.lock().unwrap_or_else(|e| e.into_inner()))
        };
        let token = || {
            let tokens = tokens.clone();
            move || tokens.access_token()
        };

        let client = Arc::new(Client::new(read(|e| e.base_url.clone()), token()));
        let ws_url = read(|e| e.ws_url.clone());
        let (events, mut event_rx) = Events::new(runtime.clone(), move || Some(ws_url()), token());
        let mcp_url = read(|e| e.mcp_url.clone());
        let mcp = Mcp::new(move || Some(mcp_url()), token());

        let recovered = Mutex::new(None);
        let history = Arc::new(Store::open(&dirs.data, |_, reason| {
            *recovered.lock().unwrap_or_else(|e| e.into_inner()) = Some(reason.to_owned());
        })?);
        if let Some(reason) = recovered.into_inner().unwrap_or_else(|e| e.into_inner()) {
            let _ = out.send(ServiceEvent::HistoryRecovered { reason });
        }

        let legacy_media = dirs
            .legacy
            .as_ref()
            .map(|legacy| legacy.join("history-media"));
        let media = Arc::new(MediaStore::open(&dirs.data, legacy_media.as_deref()));
        // The folder has to exist before it is allowed: the folder a link
        // really points at can only be found for one that is there.
        std::fs::create_dir_all(media.root())?;
        let roots = MediaRoots::new();
        for root in media.roots() {
            roots.allow(root);
        }
        roots.allow(&dirs.beeper_app_data.join("BeeperTexts"));

        let bridge = Arc::new(Bridge {
            client: client.clone(),
            media: media.clone(),
        });
        let (sync, mut job_rx) = HistorySync::new(
            runtime.clone(),
            history.clone(),
            bridge,
            SyncOptions::default(),
        );

        let forward = out.clone();
        runtime.spawn(async move {
            while let Some(event) = event_rx.recv().await {
                if forward.send(ServiceEvent::Events(event)).is_err() {
                    break;
                }
            }
        });
        let forward = out.clone();
        runtime.spawn(async move {
            while let Some(job) = job_rx.recv().await {
                if forward.send(ServiceEvent::Sync(job)).is_err() {
                    break;
                }
            }
        });

        let fetcher = reqwest::Client::builder()
            .no_proxy()
            .build()
            .map_err(|err| Error::other(err.to_string()))?;
        let inner = Inner {
            settings: SettingsStore::new(&dirs.data),
            numbers: PhoneNumbers::new(&dirs.beeper_app_data),
            dirs,
            tokens,
            endpoints,
            client,
            events,
            mcp,
            history,
            media,
            roots,
            sync,
            out,
            mark_read_refusals: Mutex::new(HashMap::new()),
            fetcher,
            runtime,
            owned_runtime: owned,
        };
        Ok((
            Service {
                inner: Arc::new(inner),
            },
            events_out,
        ))
    }

    // ---- the parts, for the interface to use directly

    pub fn dirs(&self) -> &DataDirs {
        &self.inner.dirs
    }

    pub fn settings(&self) -> &SettingsStore {
        &self.inner.settings
    }

    pub fn history(&self) -> &Store {
        &self.inner.history
    }

    pub fn media(&self) -> &MediaStore {
        &self.inner.media
    }

    /// The folders media may be read from.
    pub fn media_roots(&self) -> &MediaRoots {
        &self.inner.roots
    }

    pub fn client(&self) -> &Client {
        &self.inner.client
    }

    pub fn endpoints(&self) -> Endpoints {
        self.inner
            .endpoints
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Points the service at another Beeper, as discovery would. For tests
    /// of code built on the service.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_endpoints(&self, endpoints: Endpoints) {
        *self
            .inner
            .endpoints
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = endpoints;
    }

    /// Runs a future on the service's runtime.
    pub fn spawn<F>(&self, future: F) -> tokio::task::JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.inner.runtime.spawn(future)
    }

    /// Stops the background work. Called when the app closes.
    pub fn shutdown(&self) {
        self.inner.sync.stop();
        self.inner.events.disconnect();
        self.inner.mcp.disconnect();
    }

    // ---- discovery and sign-in

    fn token(&self) -> Option<String> {
        self.inner.tokens.access_token()
    }

    fn start_live(&self) {
        if self.token().is_some() {
            self.inner.events.connect();
            let service = self.clone();
            self.inner.runtime.spawn(async move {
                let _ = service.inner.mcp.connect().await;
            });
        }
    }

    fn stop_live(&self) {
        self.inner.events.disconnect();
        self.inner.mcp.disconnect();
    }

    /// Asks Beeper where its endpoints are and starts the live connections.
    /// An unreachable Beeper is an answer, not an error.
    pub async fn discover(&self) -> Discovery {
        match self.inner.client.info().await {
            Ok(info) => {
                let text = |pointer: &str| {
                    info.pointer(pointer)
                        .and_then(Value::as_str)
                        .filter(|v| !v.is_empty())
                        .map(str::to_owned)
                };
                let endpoints = {
                    let mut endpoints = self
                        .inner
                        .endpoints
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    if let Some(base_url) = text("/server/base_url") {
                        endpoints.base_url = base_url;
                    }
                    endpoints.mcp_url = text("/endpoints/mcp")
                        .unwrap_or_else(|| format!("{}/v0/mcp", endpoints.base_url));
                    endpoints.ws_url = text("/endpoints/ws_events").unwrap_or_else(|| {
                        format!("{}/v1/ws", auth::to_websocket_url(&endpoints.base_url))
                    });
                    endpoints.clone()
                };
                self.start_live();
                if self.token().is_none() {
                    self.inner.events.connect();
                }
                Discovery {
                    reachable: true,
                    info: Some(info),
                    error: None,
                    endpoints,
                }
            }
            Err(err) => {
                self.inner.events.disconnect();
                Discovery {
                    reachable: false,
                    info: None,
                    error: Some(err.to_string()),
                    endpoints: self.endpoints(),
                }
            }
        }
    }

    pub async fn app_bootstrap(&self) -> Bootstrap {
        let discovery = self.discover().await;
        let stored = self.inner.tokens.read();
        Bootstrap {
            discovery,
            authenticated: self.token().is_some(),
            identity: stored
                .as_ref()
                .and_then(|t| t.get("identity"))
                .filter(|i| !i.is_null())
                .cloned(),
            settings: self.inner.settings.read(),
            events_status: self.inner.events.status(),
            mcp_status: self.inner.mcp.status().0,
            version: env!("CARGO_PKG_VERSION"),
            platform: std::env::consts::OS,
            token_encrypted: self.inner.tokens.is_encrypted(),
        }
    }

    pub async fn auth_status(&self) -> AuthStatus {
        if self.token().is_none() {
            return AuthStatus::default();
        }
        match self.inner.client.list_accounts().await {
            Ok(accounts) => AuthStatus {
                authenticated: true,
                valid: true,
                account_count: accounts.as_array().map_or(0, Vec::len),
                error: None,
            },
            Err(err) => AuthStatus {
                authenticated: true,
                valid: !matches!(
                    err,
                    Error::Http {
                        status: 401 | 403,
                        ..
                    }
                ),
                account_count: 0,
                error: Some(err.to_string()),
            },
        }
    }

    async fn sign_in_base_url(&self) -> String {
        if self.discover().await.reachable {
            self.endpoints().base_url
        } else {
            DEFAULT_BASE_URL.to_owned()
        }
    }

    async fn signed_in(&self, credentials: Value) -> Result<Value> {
        self.inner.tokens.write(&credentials)?;
        self.start_live();
        self.inner.client.list_accounts().await
    }

    /// Runs the approval in the user's browser and returns the accounts.
    pub async fn auth_connect(
        &self,
        open_browser: impl FnOnce(&str) -> Result<()>,
    ) -> Result<Value> {
        let base_url = self.sign_in_base_url().await;
        let credentials = auth::authorize(&base_url, open_browser).await?;
        self.signed_in(credentials).await
    }

    /// Signs in with a token the user pasted.
    pub async fn auth_manual(&self, access_token: &str) -> Result<Value> {
        let base_url = self.sign_in_base_url().await;
        let credentials = auth::verify_manual_token(&base_url, access_token.trim()).await?;
        self.signed_in(credentials).await
    }

    /// Revokes the token at Beeper and deletes the local copy.
    pub async fn auth_disconnect(&self) {
        if let Some(token) = self.token() {
            auth::revoke(&self.endpoints().base_url, &token).await;
        }
        self.stop_live();
        self.inner.tokens.clear();
    }

    // ---- accounts, contacts, people

    pub async fn accounts_list(&self) -> Result<Value> {
        self.inner.client.list_accounts().await
    }

    pub async fn contacts_list(
        &self,
        account_id: &str,
        search: Option<&str>,
        paging: &Paging,
    ) -> Result<Value> {
        self.inner
            .client
            .list_contacts(account_id, search, paging)
            .await
    }

    /// The phone numbers of these participants, from Beeper Desktop's store.
    pub fn participants_numbers(&self, ids: &[String]) -> HashMap<String, String> {
        self.inner.numbers.numbers_for(ids, now_ms())
    }

    // ---- chats

    fn remember(&self, payload: &Value) {
        remember_chat_titles(Some(&self.inner.history), payload);
    }

    pub async fn chats_list(&self, paging: &Paging, account_ids: &[String]) -> Result<Value> {
        let page = self.inner.client.list_chats(paging, account_ids).await?;
        self.remember(&page);
        Ok(page)
    }

    pub async fn chats_search(&self, search: &ChatSearch) -> Result<Value> {
        let page = self.inner.client.search_chats(search).await?;
        self.remember(&page);
        Ok(page)
    }

    pub async fn chats_get(
        &self,
        chat_id: &str,
        max_participant_count: Option<u32>,
    ) -> Result<Value> {
        let chat = self
            .inner
            .client
            .get_chat(chat_id, max_participant_count)
            .await?;
        self.remember(&chat);
        Ok(chat)
    }

    pub async fn chats_patch(&self, chat_id: &str, patch: &Value) -> Result<Value> {
        self.inner.client.patch_chat(chat_id, patch).await
    }

    pub async fn chats_archive(&self, chat_id: &str, archived: bool) -> Result<Value> {
        self.inner.client.archive_chat(chat_id, archived).await
    }

    /// Marks a chat read. A refusal is remembered for a minute and answered
    /// from memory in that time: the thread asks again on every redraw, and
    /// a message Beeper will not mark read would otherwise be asked about
    /// forever.
    pub async fn chats_mark_read(&self, chat_id: &str, message_id: Option<&str>) -> Result<Value> {
        let key = format!("{chat_id}/{}", message_id.unwrap_or(""));
        {
            let mut refusals = self
                .inner
                .mark_read_refusals
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            refusals.retain(|_, (at, _)| at.elapsed() < MARK_READ_RETRY_AFTER);
            if let Some((_, message)) = refusals.get(&key) {
                return Err(Error::Other(message.clone()));
            }
        }
        let result = self.inner.client.mark_chat_read(chat_id, message_id).await;
        if let Err(err @ Error::Http { .. }) = &result {
            let mut refusals = self
                .inner
                .mark_read_refusals
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            refusals.insert(key, (Instant::now(), err.to_string()));
        }
        result
    }

    /// Marks a chat read on the reader's own asking, as "mark all read"
    /// does. It always asks Beeper: a refusal is neither kept nor answered
    /// from memory, so a second press is a second try.
    pub async fn chats_mark_read_now(&self, chat_id: &str) -> Result<Value> {
        self.inner.client.mark_chat_read(chat_id, None).await
    }

    pub async fn chats_mark_unread(&self, chat_id: &str) -> Result<Value> {
        self.inner.client.mark_chat_unread(chat_id).await
    }

    pub async fn chats_create(&self, chat: &CreateChat) -> Result<Value> {
        self.inner.client.create_chat(chat).await
    }

    // ---- messages

    pub async fn messages_list(&self, chat_id: &str, paging: &Paging) -> Result<Value> {
        self.inner.client.list_messages(chat_id, paging).await
    }

    pub async fn messages_send(&self, chat_id: &str, message: &SendMessage) -> Result<Value> {
        self.inner.client.send_message(chat_id, message).await
    }

    pub async fn messages_edit(
        &self,
        chat_id: &str,
        message_id: &str,
        text: &str,
    ) -> Result<Value> {
        self.inner
            .client
            .edit_message(chat_id, message_id, text)
            .await
    }

    pub async fn messages_delete(&self, chat_id: &str, message_id: &str) -> Result<Value> {
        self.inner.client.delete_message(chat_id, message_id).await
    }

    pub async fn messages_react(
        &self,
        chat_id: &str,
        message_id: &str,
        key: &str,
    ) -> Result<Value> {
        self.inner
            .client
            .add_reaction(chat_id, message_id, key, None)
            .await
    }

    pub async fn messages_unreact(
        &self,
        chat_id: &str,
        message_id: &str,
        key: &str,
    ) -> Result<Value> {
        self.inner
            .client
            .remove_reaction(chat_id, message_id, key)
            .await
    }

    pub async fn messages_search(&self, search: &MessageSearch) -> Result<Value> {
        self.inner.client.search_messages(search).await
    }

    /// One message, or null when either id is missing.
    pub async fn messages_get(&self, chat_id: &str, message_id: &str) -> Result<Value> {
        if chat_id.is_empty() || message_id.is_empty() {
            return Ok(Value::Null);
        }
        self.inner.client.get_message(chat_id, message_id).await
    }

    // ---- assets

    pub async fn assets_upload(&self, file: &Path) -> Result<Value> {
        self.inner.client.upload_asset(file).await
    }

    /// Uploads bytes that are not a file: a pasted image.
    pub async fn assets_upload_bytes(
        &self,
        data: Vec<u8>,
        file_name: Option<&str>,
        mime_type: Option<&str>,
    ) -> Result<Value> {
        if data.is_empty() {
            return Err(Error::other("the pasted image was empty"));
        }
        let name = file_name
            .filter(|n| !n.is_empty())
            .unwrap_or("pasted-image.png");
        self.inner
            .client
            .upload_asset_bytes(data, name, mime_type)
            .await
    }

    pub async fn assets_download(&self, request: &DownloadRequest) -> Result<Value> {
        self.inner.client.download_asset(request).await
    }

    async fn locate(&self, attachment: &Attachment) -> Result<Located> {
        let client = &self.inner.client;
        locate_attachment(attachment, async |request| {
            client.download_asset(&request).await
        })
        .await
    }

    /// Refuses an attachment that names a local file outside the folders
    /// media is kept in. A message is not trusted to name any file on the
    /// disk, and the path is not touched before this has passed.
    fn refuse_outside(&self, attachment: &Attachment) -> Result<()> {
        let named = attachment
            .src_url
            .as_deref()
            .filter(|src| !src.is_empty())
            .or_else(|| attachment.extra.get("imgURL").and_then(Value::as_str))
            .unwrap_or("");
        let Some(local) = crate::media::path::local_path_from(named) else {
            return Ok(());
        };
        let roots = &self.inner.roots;
        // A path outside the folders is refused unseen. One inside them
        // that is gone is left to Beeper, which is asked by the id; one
        // that is there has to pass the full check, links included.
        let gone = || std::fs::symlink_metadata(&local).is_err();
        if roots.is_allowed(&local) || (roots.is_under(&local) && gone()) {
            Ok(())
        } else {
            Err(Error::other(OUTSIDE_MEDIA))
        }
    }

    /// The bytes of an attachment, from disk or from the bridge's address.
    /// A local file is read only from the folders media is kept in.
    async fn bytes_of(&self, attachment: &Attachment) -> Result<Vec<u8>> {
        self.refuse_outside(attachment)?;
        match self.locate(attachment).await? {
            Located::LocalPath(path) if !self.inner.roots.is_allowed(&path) => {
                Err(Error::other(OUTSIDE_MEDIA))
            }
            Located::LocalPath(path) => Ok(tokio::fs::read(path).await?),
            Located::Url(url) => self.fetch(&url).await,
        }
    }

    /// The bytes at an address the bridge gave.
    async fn fetch(&self, url: &str) -> Result<Vec<u8>> {
        let response = self
            .inner
            .fetcher
            .get(url)
            .send()
            .await
            .map_err(|err| Error::other(err.to_string()))?;
        if !response.status().is_success() {
            return Err(Error::other(format!(
                "Beeper's bridge answered {}.",
                response.status().as_u16()
            )));
        }
        Ok(response
            .bytes()
            .await
            .map_err(|err| Error::other(err.to_string()))?
            .to_vec())
    }

    /// Uploads an attachment again, for sharing it into another chat. Every
    /// destination needs its own upload.
    pub async fn assets_reupload(&self, attachment: &Attachment) -> Result<Value> {
        let bytes = self.bytes_of(attachment).await?;
        if bytes.is_empty() {
            return Err(Error::other("That file came back empty."));
        }
        let name = attachment
            .file_name
            .as_deref()
            .filter(|n| !n.is_empty())
            .unwrap_or("attachment");
        self.inner
            .client
            .upload_asset_bytes(bytes, name, attachment.mime_type.as_deref())
            .await
    }

    /// The name to suggest when saving an attachment.
    pub fn suggested_file_name(&self, attachment: &Attachment) -> String {
        safe_file_name(attachment.file_name.as_deref().unwrap_or(""), "attachment")
    }

    /// Saves an attachment to a file the user chose.
    ///
    /// A local file is only read from the folders media is kept in: a
    /// message is not trusted to name any file on the disk. The file is
    /// written beside the destination and moved into place when it is
    /// whole, so a save that fails leaves the destination as it was.
    pub async fn assets_save_to(&self, attachment: &Attachment, destination: &Path) -> Result<()> {
        let outside = || Error::other(OUTSIDE_MEDIA);
        // Checked before the path is touched at all.
        self.refuse_outside(attachment)?;
        let part = {
            let name = destination
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            destination.with_file_name(format!(".{name}.part"))
        };
        let written = match self.locate(attachment).await? {
            Located::LocalPath(source) => {
                if !self.inner.roots.is_allowed(&source) {
                    return Err(outside());
                }
                // The file itself was chosen as the place to save to.
                // Copying a file onto itself would empty it.
                let same = match (
                    tokio::fs::canonicalize(&source).await,
                    tokio::fs::canonicalize(destination).await,
                ) {
                    (Ok(from), Ok(to)) => from == to,
                    _ => false,
                };
                if same {
                    return Ok(());
                }
                tokio::fs::copy(source, &part).await.map(|_| ())
            }
            Located::Url(url) => {
                let bytes = self.fetch(&url).await?;
                tokio::fs::write(&part, bytes).await
            }
        };
        let moved = match written {
            Ok(()) => tokio::fs::rename(&part, destination).await,
            Err(error) => Err(error),
        };
        if let Err(error) = moved {
            tokio::fs::remove_file(&part).await.ok();
            return Err(error.into());
        }
        Ok(())
    }

    /// Where an attachment can be shown from: the app's own copy, a file
    /// Beeper already has, or whatever Beeper's download returns. A file is
    /// only ever named when it exists inside the folders media is kept in.
    pub async fn assets_resolve(&self, attachment: &Attachment) -> Resolved {
        let found = |path: Option<PathBuf>, url: Option<String>, owned_by_us: bool| Resolved {
            path,
            url,
            owned_by_us,
            error: None,
        };
        let hash = attachment.local_media_hash.as_deref().unwrap_or("");
        if let Some(mine) = self.inner.media.path_for(hash) {
            return found(Some(mine), None, true);
        }
        let named = attachment
            .src_url
            .as_deref()
            .filter(|src| !src.is_empty())
            .or_else(|| attachment.extra.get("imgURL").and_then(Value::as_str))
            .unwrap_or("");
        let allowed = |path: PathBuf| Some(path).filter(|path| self.inner.roots.is_allowed(path));
        if let Some(local) = crate::media::path::local_path_from(named).and_then(allowed) {
            return found(Some(local), None, false);
        }
        if crate::media::path::is_remote_url(named) || named.starts_with("data:") {
            return found(None, Some(named.to_owned()), false);
        }
        let request = DownloadRequest {
            url: attachment.id.clone(),
            file_name: attachment.file_name.clone(),
            mime_type: attachment.mime_type.clone(),
            max_bytes: None,
        };
        match self.inner.client.download_asset(&request).await {
            Ok(answer) => {
                let src = answer.get("srcURL").and_then(Value::as_str).unwrap_or("");
                match crate::media::path::local_path_from(src) {
                    Some(path) => found(allowed(path), None, false),
                    None if !src.is_empty() => found(None, Some(src.to_owned()), false),
                    None => found(None, None, false),
                }
            }
            Err(err) => Resolved {
                path: None,
                url: None,
                owned_by_us: false,
                error: Some(err.to_string()),
            },
        }
    }

    /// Reads a media file for showing. Only a file inside the folders media
    /// is kept in can be read: a path comes from a message, and a message is
    /// not a trusted source of paths.
    pub async fn read_media(&self, path: &Path) -> Result<Vec<u8>> {
        if !self.inner.roots.is_allowed(path) {
            return Err(Error::other(
                "That file is not in a folder Better Beeper reads media from.",
            ));
        }
        Ok(tokio::fs::read(path).await?)
    }

    // ---- history

    /// A chat's stored history, newest page, and a catch-up queued behind it.
    pub fn history_open(&self, chat_id: &str) -> Result<Opened> {
        if chat_id.is_empty() {
            return Ok(Opened::default());
        }
        let status = self.inner.history.chat_status(chat_id)?;
        let page = self
            .inner
            .history
            .page_with_more(chat_id, None, OPEN_PAGE)?;
        self.inner.sync.request(chat_id);
        let sync = self.inner.sync.status()?;
        Ok(Opened {
            messages: page.messages,
            has_more: page.has_more,
            complete: status.complete,
            syncing: sync.running_chats.iter().any(|id| id == chat_id),
            queued: sync.queued.iter().any(|id| id == chat_id),
        })
    }

    /// An older page of a chat's stored history. `limit` defaults to 50.
    pub fn history_page(
        &self,
        chat_id: &str,
        before: Option<&str>,
        limit: Option<usize>,
    ) -> Result<Opened> {
        if chat_id.is_empty() {
            return Ok(Opened::default());
        }
        let page = self
            .inner
            .history
            .page_with_more(chat_id, before, limit.unwrap_or(50))?;
        Ok(Opened {
            messages: page.messages,
            has_more: page.has_more,
            complete: self.inner.history.chat_status(chat_id)?.complete,
            ..Opened::default()
        })
    }

    /// How many stored messages of the chat are newer than this one, or
    /// nothing when it is not stored.
    pub fn history_newer_than(&self, chat_id: &str, message_id: &str) -> Result<Option<u64>> {
        self.inner.history.newer_than(chat_id, message_id)
    }

    /// The stored messages that carry files, the newest first.
    pub fn history_with_files(
        &self,
        chat_id: Option<&str>,
        before: Option<&FilesBefore>,
        limit: usize,
    ) -> Result<Vec<(String, Message)>> {
        self.inner.history.with_files(chat_id, before, limit)
    }

    /// The short texts we sent most often, with how often.
    pub fn history_frequent_replies(&self, limit: usize, least: u64) -> Result<Vec<(String, u64)>> {
        self.inner.history.frequent_own_texts(limit, least)
    }

    /// How many messages of the chat are stored, and the times of the
    /// oldest and the newest.
    pub fn history_span(&self, chat_id: &str) -> Result<(u64, i64, i64)> {
        if chat_id.is_empty() {
            return Ok((0, 0, 0));
        }
        self.inner.history.span(chat_id)
    }

    /// Every stored message of the chat, oldest first.
    pub fn history_all(&self, chat_id: &str) -> Result<Vec<Message>> {
        if chat_id.is_empty() {
            return Ok(Vec::new());
        }
        self.inner.history.all(chat_id)
    }

    /// The oldest stored message of the chat at this moment or after
    /// it.
    pub fn history_first_at_or_after(&self, chat_id: &str, ts: i64) -> Result<Option<String>> {
        self.inner.history.first_at_or_after(chat_id, ts)
    }

    pub fn history_around(
        &self,
        chat_id: &str,
        ts: i64,
        before: usize,
        after: usize,
    ) -> Result<Around> {
        self.inner.history.around(chat_id, ts, before, after)
    }

    /// Stores one message, as when a live event delivers it.
    pub fn history_upsert(&self, chat_id: &str, message: &Value) -> Result<u64> {
        self.inner
            .history
            .upsert_messages(chat_id, std::slice::from_ref(message), None)
    }

    pub fn history_rename_senders(
        &self,
        chat_id: &str,
        names: &HashMap<String, String>,
    ) -> Result<u64> {
        self.inner.history.rename_senders(chat_id, names)
    }

    pub fn history_search(
        &self,
        query: &str,
        limit: usize,
        chat_ids: Option<&[String]>,
    ) -> Result<Vec<SearchHit>> {
        self.inner.history.search(query, limit, chat_ids)
    }

    pub fn history_search_in_chat(
        &self,
        chat_id: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<SearchHit>> {
        self.inner.history.search_in_chat(chat_id, query, limit)
    }

    pub fn history_status(&self) -> Result<HistoryStatus> {
        let sync = self.inner.sync.status()?;
        Ok(HistoryStatus {
            stats: sync.stats,
            running: sync.running,
            queued: sync.queued.len(),
            media_bytes: self.inner.media.total_bytes(),
            media_count: self.inner.media.count(),
        })
    }

    /// Every sync job with the totals of the store, in one reading. It
    /// does not look at the media folder.
    /// See `HistorySync::set_recent_first`.
    pub fn history_recent_first(&self, on: bool) {
        self.inner.sync.set_recent_first(on);
    }

    pub fn history_sync_status(&self) -> Result<crate::history::sync::SyncStatus> {
        self.inner.sync.status()
    }

    /// Every sync job, most recently updated first.
    pub fn history_jobs(&self) -> Result<Vec<Job>> {
        Ok(self.inner.sync.status()?.jobs)
    }

    /// Queues a full refresh of a chat. False when one is already queued.
    pub fn history_refresh(&self, chat_id: &str) -> bool {
        self.inner.sync.refresh(chat_id)
    }

    /// Resolves once no sync is queued or running.
    pub async fn history_drain(&self) {
        self.inner.sync.drain().await;
    }

    /// Copies the attachments of messages already stored into the media
    /// folder. Run once, a few seconds after start, for history that was
    /// stored before its attachments were copied.
    pub async fn adopt_stored_media(&self) -> Result<u64> {
        let (mut cursor, mut adopted) = (0_i64, 0_u64);
        for _ in 0..500 {
            let rows = self.inner.history.after_rowid(cursor, 200)?;
            let Some(last) = rows.last() else {
                break;
            };
            cursor = last.rowid;
            for row in rows {
                if row.message.attachments.is_empty() {
                    continue;
                }
                let mut raw = serde_json::to_value(&row.message)?;
                if adopt_attachments(&self.inner.client, &self.inner.media, &mut raw).await {
                    self.inner
                        .history
                        .upsert_messages(&row.chat_id, &[raw], None)?;
                    adopted += 1;
                }
            }
            let _ = self.inner.out.send(ServiceEvent::Adopting { adopted });
        }
        Ok(adopted)
    }

    // ---- events

    pub fn events_subscribe(&self, chat_ids: Vec<String>) {
        self.inner.events.set_subscriptions(chat_ids);
    }

    /// Asks whether a newer build of this app has been published.
    pub async fn update_check(&self) -> Result<Option<crate::update::Release>> {
        crate::update::check(env!("CARGO_PKG_VERSION")).await
    }

    pub fn events_status(&self) -> EventStatus {
        self.inner.events.status()
    }

    pub fn events_debug(&self) -> Value {
        self.inner.events.debug_state()
    }

    // ---- settings

    pub fn settings_get(&self) -> Settings {
        self.inner.settings.read()
    }

    pub fn settings_set(&self, patch: Map<String, Value>) -> Result<Settings> {
        self.inner.settings.write(patch)
    }

    // ---- MCP

    /// The tools Beeper's MCP server publishes.
    pub async fn mcp_tools(&self) -> Result<Vec<Tool>> {
        self.inner.mcp.connect().await
    }

    pub fn mcp_status(&self) -> (McpStatus, String) {
        self.inner.mcp.status()
    }
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
