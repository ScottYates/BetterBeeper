# Rust Port Stage 1 (core crate) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A `core` crate, with no UI, that does everything `src/main/` and the pure renderer modules do today, with the existing checks ported as Rust tests.

**Architecture:** A Cargo workspace at the repository root with one crate, `crates/core`. Each JavaScript module becomes one Rust module with the same responsibility. Network and disk work runs on a tokio runtime the crate owns; a `Service` type is the single entry point the GPUI app will call in stage 2. A fake Beeper server inside the test support module stands in for Beeper Desktop.

**Tech Stack:** Rust 1.97 (edition 2024), tokio, reqwest (rustls), tokio-tungstenite, rusqlite (bundled, FTS5), serde and serde_json, html5ever, axum (test support and the OAuth loopback listener), thiserror, sha2, `windows` crate (DPAPI, Windows only), keyring (other platforms).

**Spec:** `specs/2026-12-11-rust-gpui-port-design.md`. Stages 2 to 10 get their own plans, written when the stage before them is done.

## Global Constraints

- No dependency on `gpui` or any UI crate in `crates/core`.
- Package name `better-beeper-core`, library name `bb_core`.
- Side by side: product name `Better Beeper Rust`, data folder `%APPDATA%\Better Beeper Rust` (`dirs::config_dir()/Better Beeper Rust` elsewhere). The Electron folder `Better Beeper` is read, never written.
- `settings.json` keeps the same keys and defaults as `src/main/settings.js`. Unknown keys survive a write. Writes are atomic (temp file, rename).
- `history.db` keeps schema version 1 exactly as in `src/main/message-store.js`, including the FTS5 table and triggers.
- Beeper base URL default `http://localhost:23373`. Page sizes: chats 50, messages 50, search chats 50, search messages 20, contacts 50. Request timeout 30 s. Auth timeout 5 min. WebSocket backoff 1 s to 30 s.
- Every user-facing string is copied verbatim from the JavaScript.
- JavaScript strings are UTF-16. Any length, clip or index rule ported from JavaScript counts UTF-16 code units and never splits a surrogate pair or a Rust `char`.
- Markdown and code comments are ASCII (`tools/ascii-check.js` still runs).
- Commits are authored `Scott Yates <beernutz@gmail.com>`, with no attribution lines and no mention of AI.
- The JavaScript sources and checks are not modified in this stage.

## Review Focus

1. A Beeper payload with a missing, null or wrongly typed field (a `timestamp` as number or ISO string, `participants` absent). Expected: the item still loads and unknown fields round-trip. Pinned in Task 2.
2. Text containing emoji or combining marks passed to a clip or highlight rule. Expected: no panic, no split character, same visible result as the JavaScript. Pinned in Task 4.
3. `history.db` that is corrupt, locked by another process, or written by a newer schema. Expected: the corrupt file is set aside and a fresh one opened, as `onRecover` does today; a locked file is an error the caller can show. Pinned in Task 9.
4. Beeper Desktop not running, or dropping the connection mid-request. Expected: `Error::Unreachable` with the existing message; the WebSocket retries with backoff and never busy-loops. Pinned in Tasks 10 and 11.
5. First launch with no Electron data folder, or one whose `settings.json` is not valid JSON. Expected: defaults, no error, nothing written to the Electron folder. Pinned in Task 18.

---

## File Structure

```
Cargo.toml                      workspace: members = ["crates/core"]
rust-toolchain.toml             channel = "1.97.0"
crates/core/Cargo.toml
crates/core/src/
  lib.rs                        module list, re-exports
  error.rs                      Error, Result
  config.rs                     endpoints, OAuth paths, timing, page sizes
  model.rs                      Chat, Message, Attachment, Participant, Account, Reaction
  jsstr.rs                      UTF-16 length, slice and clip helpers
  settings.rs
  paths.rs                      data folders, side-by-side seeding
  entities.rs  bridge_placeholder.rs  media_kind.rs  search_nav.rs
  unread.rs  thread_window.rs  send_status.rs  chat_filter.rs
  read_receipts.rs  chat_preview.rs  participants.rs  contact_refresh.rs
  mark_all_read.rs  inbox_chats.rs  chat_list_refresh.rs
  composer_edit_rules.rs  share_queue.rs  notify.rs  window_bounds.rs
  focus_read.rs  type_read.rs  chat_titles.rs
  media/{mod.rs, path.rs, store.rs, asset_source.rs}
  history/{mod.rs, store.rs, sync.rs}
  client.rs                     REST
  events.rs                     WebSocket
  auth.rs  token_store.rs
  mcp.rs
  participant_numbers.rs
  state.rs
  rich_text.rs
  service.rs
  testing/{mod.rs, fake_beeper.rs}   behind feature "test-support"
crates/core/tests/              integration tests that need the fake server
```

Every task follows the same cycle: write the tests, run them and see them fail, implement, run them and see them pass, run `cargo clippy -p better-beeper-core --all-targets -- -D warnings`, commit. The steps below name what is specific to the task.

"Port the cases of `tools/X`" means: one `#[test]` per case in that file, same inputs, same expected values, test name taken from the case's description in snake_case. The JavaScript module named in the task is the reference for behaviour the checks do not cover.

---

### Task 1: Workspace, error type, config, UTF-16 helpers

**Files:** Create `Cargo.toml`, `rust-toolchain.toml`, `crates/core/Cargo.toml`, `crates/core/src/{lib.rs,error.rs,config.rs,jsstr.rs}`. Modify `.gitignore` (add `/target`).

**Interfaces (produces):**

```rust
// error.rs
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Not connected to Beeper yet.")] Unauthenticated,
    #[error("Beeper did not respond in time.")] Timeout,
    #[error("Could not reach Beeper Desktop at {base_url}. Is it running with the Desktop API enabled?")]
    Unreachable { base_url: String, cause: String },
    #[error("{message}")] Http { status: u16, message: String, body: Option<serde_json::Value> },
    #[error("{message}")] Auth { code: String, message: String },
    #[error(transparent)] Io(#[from] std::io::Error),
    #[error(transparent)] Sqlite(#[from] rusqlite::Error),
    #[error(transparent)] Json(#[from] serde_json::Error),
    #[error("{0}")] Other(String),
}
impl Error { pub fn code(&self) -> String }   // "unauthenticated", "timeout", "unreachable", "http_404", ...
pub type Result<T> = std::result::Result<T, Error>;

// config.rs
pub const DEFAULT_BASE_URL: &str = "http://localhost:23373";
pub mod endpoints { pub fn chat(chat_id: &str) -> String; /* one fn or const per ENDPOINTS key */ }
pub mod oauth { pub const SCOPE: &str = "read write"; /* register, authorize, token, revoke, userinfo, introspect paths */ }
pub mod timing { pub const AUTH_TIMEOUT: Duration; pub const REQUEST_TIMEOUT: Duration; pub const WS_RETRY_MIN: Duration; pub const WS_RETRY_MAX: Duration; }
pub mod page { pub const CHATS: u32 = 50; pub const MESSAGES: u32 = 50; pub const SEARCH_CHATS: u32 = 50; pub const SEARCH_MESSAGES: u32 = 20; pub const CONTACTS: u32 = 50; }

// jsstr.rs
pub fn utf16_len(s: &str) -> usize;
pub fn utf16_prefix(s: &str, max_units: usize) -> &str;   // longest prefix of at most max_units code units, on a char boundary
pub fn utf16_slice(s: &str, start: usize, end: usize) -> &str;
```

- [ ] Tests in `config.rs`: `endpoints::chat("!a b:x")` equals `/v1/chats/!a%20b%3Ax` (same output as `encodeURIComponent`); `endpoints::message_reaction("c","m","\u{1F44D}")` percent-encodes the emoji as UTF-8.
- [ ] Tests in `jsstr.rs`: `utf16_len("a\u{1F600}") == 3`; `utf16_prefix("a\u{1F600}b", 2) == "a"`; `utf16_prefix("abc", 10) == "abc"`.
- [ ] Tests in `error.rs`: `Error::Http{status:404,..}.code() == "http_404"`; the `Unreachable` message matches the JavaScript text exactly.
- [ ] Implement. `encodeURIComponent` leaves `A-Z a-z 0-9 - _ . ! ~ * ' ( )` unescaped; build the `percent-encoding` set to match.
- [ ] Run: `cargo test -p better-beeper-core`. Expected: all pass.
- [ ] Commit: `build: add the Cargo workspace and the core crate skeleton`.

### Task 2: Model types

**Files:** Create `crates/core/src/model.rs`.

**Interfaces (produces):** `Chat`, `Message`, `Attachment`, `Participant`, `Account`, `Reaction`, each `#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]` with `#[serde(rename_all = "camelCase", default)]` and a final field `#[serde(flatten)] pub extra: serde_json::Map<String, Value>`.

- `Chat`: `id, account_id ("accountID"), network, title, type_ ("type"), unread_count: u32, is_muted, is_archived, is_read_only: bool, draft: Option<Value>, participants: Option<ParticipantList>, last_activity: Option<Timestamp>, merged_into_chat_id ("mergedIntoChatID"): Option<String>, message_expiry_seconds: Option<u64>`.
- `ParticipantList { items: Vec<Participant>, has_more: bool, total: Option<u32> }`.
- `Message`: `id, chat_id ("chatID"), account_id ("accountID"), sender_id ("senderID"), sender_name, text: Option<String>, timestamp: Option<Timestamp>, edited_timestamp: Option<Timestamp>, type_ ("type"), is_sender, is_deleted, is_hidden: bool, attachments: Vec<Attachment>, reactions: Vec<Reaction>, links: Vec<Value>, linked_message_id ("linkedMessageID"): Option<String>, send_status: Option<String>, seen: Option<Value>`.
- `Attachment`: `id, type_, file_name, mime_type, src_url ("srcURL"), size: Option<u64>, is_gif, is_voice_note: bool, local_media_hash, local_media_path: Option<String>`.
- `Participant`: `id, full_name, img_url ("imgURL"), phone_number: Option<String>, cannot_message, is_admin, is_pending, is_network_bot, is_self: bool`.
- `Reaction`: the fields `thread.js` and `state.js` read (`key`, `reactionKey`, `userIDs` among them); take the full list from the source.
- `Account`: `account_id ("accountID"), network: Option<String>, user: Option<Participant>`.
- `pub struct Timestamp(pub i64)` in milliseconds, deserialised from a number (ms) or an ISO 8601 string, serialised as it arrived. `pub fn to_millis(v: &Value) -> Option<i64>` ports `toMillis` from `message-store.js`.

Before writing the structs, read the field use in `src/renderer/js/state.js`, `thread.js` and `sidebar.js` and add any field read there that is missing above. A field read by the app must be a named field, not left in `extra`.

- [ ] Tests: a message JSON with an unknown key `"zzz": {"a":1}` deserialises and re-serialises with `zzz` intact; `{"id":"m","chatID":"c"}` (everything else missing) deserialises; `"timestamp": 1700000000000` and `"timestamp": "2023-11-14T22:13:20.000Z"` give the same `Timestamp`; `"participants": null` gives `None`; `"unreadCount": "3"` (wrong type) deserialises with `unread_count == 0` and does not fail the whole chat. (Review Focus 1.)
- [ ] Implement, with a lenient deserialiser helper for the wrong-type case.
- [ ] Run: `cargo test -p better-beeper-core model::`. Commit: `feat(core): Beeper payload types that keep unknown fields`.

### Task 3: Settings

**Files:** Create `crates/core/src/settings.rs`. Reference: `src/main/settings.js`, `tools/settings-check.js`.

**Interfaces (produces):**

```rust
pub struct SettingsStore { /* file path */ }
impl SettingsStore {
    pub fn new(dir: &Path) -> Self;                      // <dir>/settings.json
    pub fn raw(&self) -> serde_json::Map<String, Value>; // {} on any read or parse failure
    pub fn read(&self) -> Settings;
    pub fn write(&self, patch: serde_json::Map<String, Value>) -> Result<Settings>;
}
pub struct Settings { /* typed fields for every DEFAULTS key */ pub extra: Map<String, Value> }
pub const RETIRED: [&str; 8] = ["apiKeyEnc","apiKey","hasApiKey","model","provider","baseUrl","baseUrlOverride","maxTokens"];
```

Defaults: `markReadOnOpen true, sendOnEnter true, theme "system", textScale 1, sidebarWidth 300, windowBounds null, windowMaximized false, searchResultsBounds null, pinnedChats {}, archivedChats [], hiddenMessages [], deletedMessages [], notifyEnabled true, notifyPreview "full", notifyMutedChats false, notifySound true, notifyWhenFocused false, autoUpdates true`.

- [ ] Port the cases of `tools/settings-check.js`. Add: a key not in the defaults and not retired survives `write`; a file containing `not json` reads as defaults; `write` leaves no `.tmp` file behind.
- [ ] Implement. Output is `serde_json::to_string_pretty` with two-space indent, as today.
- [ ] Run: `cargo test -p better-beeper-core settings::`. Commit: `feat(core): settings store with the same file and keys`.

### Task 4: Pure modules, group A

**Files:** Create `entities.rs`, `bridge_placeholder.rs`, `media_kind.rs`, `search_nav.rs`, `unread.rs`, `thread_window.rs`, `send_status.rs`, `chat_filter.rs`.

**Interfaces (produces):** one public function per JavaScript export, snake_case, taking `&Chat`, `&Message`, `&Attachment` or `&str`:

```rust
entities::{decode_entities(&str) -> String, encode_entities(&str) -> String, clip_text(&str, max: usize) -> String}
bridge_placeholder::{PLACEHOLDER, split_bridge_placeholder(&str) -> BridgeSplit { failed: bool, text: String }}
media_kind::{MediaKind {Image, Gif, Video, Audio, File}, media_extension(&Attachment) -> String, media_kind(&Attachment) -> MediaKind, is_playable(&Attachment) -> bool, is_gif_attachment(&Attachment) -> bool}
search_nav::next_index(current: usize, total: usize, step: i32) -> usize
unread::{chat_is_unread(&Chat) -> bool, total_unread(chats, is_archived: impl Fn(&Chat) -> bool) -> u32}
thread_window::{WINDOW_ABOVE = 250, WINDOW_BELOW = 150, WINDOW_MARGIN = 60, window_range(total, first, last, above, below) -> Range<usize>, should_move_window(current: &Range<usize>, wanted: &Range<usize>, first, last, margin) -> bool}
send_status::{SendState {Pending, Sent, Failed}, send_state(&Message) -> SendState, confirmed_by_beeper(&Message) -> bool}
chat_filter::{filter_name(&Chat) -> String, matches_filter(&Chat, needle: &str) -> bool, filter_chats<'a>(&'a [Chat], needle) -> Vec<&'a Chat>, is_filterable_key(key: &str, ctrl: bool, alt: bool, meta: bool) -> bool}
```

The return shapes above are the starting point. Where a JavaScript function returns a differently shaped object, match the JavaScript and keep the name.

- [ ] Port the cases of `tools/entity-check.mjs`, `bridge-placeholder-check.mjs`, `send-status-check.mjs`, `chat-filter-check.mjs`, and the thread-window cases in `tools/thread-window-check.js` that call `windowRange` and `shouldMoveWindow` directly.
- [ ] Add tests (Review Focus 2): `clip_text("ab\u{1F600}cd", 3)` does not panic and does not end in half a surrogate pair; `matches_filter` with needle `"e\u{301}"` against a title containing `"\u{e9}"` behaves as the JavaScript does (run the JavaScript function under node once to record the expected value, and put that value in the test).
- [ ] Implement each module from its JavaScript source.
- [ ] Run: `cargo test -p better-beeper-core`. Commit: `feat(core): port the first group of pure rules`.

### Task 5: Pure modules, group B

**Files:** Create `read_receipts.rs`, `chat_preview.rs`, `participants.rs`, `contact_refresh.rs`, `mark_all_read.rs`, `inbox_chats.rs`, `chat_list_refresh.rs`, `composer_edit_rules.rs`, `focus_read.rs`, `type_read.rs`.

**Interfaces (produces):** one function per JavaScript export, same rule as Task 4. Names later tasks rely on:

```rust
read_receipts::{self_reader_ids(&Chat, &Message) -> HashSet<String>, delivery_time(&Message, &HashSet<String>) -> Option<i64>, delivery_text(delivery_ms: Option<i64>, sent_ms: Option<i64>, tz: &impl TimeZone) -> String}
chat_preview::{message_order_key(&Message) -> (i64, String), newest_preview_entry(frame: &Value) -> Option<Message>, merge_chat_summary(existing: Option<&Chat>, fresh: &Chat, preview: Option<&Message>, chat_id: &str) -> Chat}
inbox_chats::{last_activity_of(&Chat) -> i64, inbox_order(&Chat, &Chat) -> Ordering, inbox_chats<'a>(&'a [Chat], exclude_chat_id: &str) -> Vec<&'a Chat>}
composer_edit_rules::{chat_allows_edit, edit_max_age_seconds, message_edit_refusal, is_editable_message, own_messages, chat_edit_refusal, edit_window_label, editable_messages}   // every fn that reads the clock takes now_ms: i64
mark_all_read::{mark_all_targets(&[Chat]) -> Vec<String>, in_batches<T, F, Fut>(items: Vec<T>, size: usize, work: F) -> impl Future}
focus_read::should_mark_on_return(FocusReadInput) -> bool
type_read::should_mark_on_typing(TypeReadInput) -> bool
```

Time formatting uses `chrono` with an explicit time zone parameter so tests are fixed to UTC.

- [ ] Port the cases of `tools/read-receipts-check.mjs`, `chat-preview-check.mjs`, `participants-check.mjs`, `contact-refresh-check.mjs`, `mark-all-read-check.mjs`, `refresh-chats-check.mjs`, `composer-edit-rules-check.mjs`, and the pure-function cases of `tools/focusread-check.js` and `tools/typeread-check.js`.
- [ ] Implement. Run: `cargo test -p better-beeper-core`. Commit: `feat(core): port the second group of pure rules`.

### Task 6: Share queue

**Files:** Create `share_queue.rs`. Reference: `src/renderer/js/share-queue.js`, `tools/share-queue-check.mjs`.

**Interfaces (produces):**

```rust
pub enum Outcome { Sent, Failed(String), Stopped }
pub struct Target { pub key: String, pub label: String, pub kind: TargetKind }   // Chat { chat_id } | Contact { account_id, participant_id }
pub struct Plan { pub steps: Vec<PlanStep> }
#[async_trait] pub trait ShareIo { async fn resolve_chat(&self, t: &Target) -> Result<String>; async fn send(&self, chat_id: &str, payload: &Payload) -> Result<()>; fn stopped(&self) -> bool; }
pub fn target_key, chat_target, contact_target, toggle_selection, ordered_targets, build_plan, retryable_targets, unsent_targets, plan_send_count, plan_target_count, selection_summary, sent_summary, run_summary;
pub async fn deliver_plan(plan: &Plan, io: &impl ShareIo) -> Vec<(Target, Vec<Outcome>)>;
```

- [ ] Port the cases of `tools/share-queue-check.mjs`, with a recording `ShareIo` fake. Pinned behaviours: a refusal for one target does not stop the others; a retry sends only what did not arrive; summary strings match the JavaScript exactly.
- [ ] Implement. Run: `cargo test -p better-beeper-core share_queue::`. Commit: `feat(core): share queue`.

### Task 7: Notify rules, window bounds, chat titles

**Files:** Create `notify.rs`, `window_bounds.rs`, `chat_titles.rs`.

**Interfaces (produces):**

```rust
notify::{NotifyInput { prefs: &Settings, window_focused: bool, window_visible: bool, chat: Option<&Chat>, message_is_own: bool }, should_notify(NotifyInput) -> bool, notification_body(entry: &Message, preview_mode: &str) -> String}
window_bounds::{Rect { x: i32, y: i32, width: u32, height: u32 }, Display { bounds: Rect, work_area: Rect, primary: bool }, MIN_WIDTH, MIN_HEIGHT, overlap(&Rect, &Rect) -> u64, resolve_window_bounds(saved: Option<&Rect>, displays: &[Display], opts: ResolveOptions) -> Option<Rect>}
chat_titles::TitleRecorder::new(store: Arc<history::Store>) ; fn record(&self, chat: &Chat)
```

`MIN_WIDTH` and `MIN_HEIGHT` take the values in `src/main/window-bounds.js`. `chat_titles` is implemented in Task 9's commit if the store is not there yet; its tests go with Task 9.

- [ ] Port the 18 cases of `tools/notify-check.js` and the pure cases of `tools/window-bounds-check.js`. Pinned: a window closed over a screen edge comes back at exactly the saved rectangle; the clamp applies only when no display touches the saved rectangle.
- [ ] Implement. Run: `cargo test -p better-beeper-core`. Commit: `feat(core): notification rules and window bounds`.

### Task 8: Media paths, media store, asset source

**Files:** Create `media/mod.rs`, `media/path.rs`, `media/store.rs`, `media/asset_source.rs`. Reference: `src/main/media-path.js`, `media-store.js`, `asset-source.js`, `tools/media-folder-check.js`, `tools/media-check.js`.

**Interfaces (produces):**

```rust
path::{MediaRoots::new() ; allow(&self, root: &Path); is_allowed(&self, p: &Path) -> bool; local_path_from(src_url: &str) -> Option<PathBuf>; data_url_bytes(src_url: &str) -> Option<(String /*mime*/, Vec<u8>)>; safe_file_name(raw: &str, fallback: &str) -> String; is_copyable_url(&str) -> bool}
store::{MediaStore::open(data_dir: &Path, read_only_fallback: Option<&Path>) -> Result<MediaStore>; adopt(&self, file: &Path, att: &Attachment) -> Result<Option<String /*hash*/>>; has(&self, hash: &str) -> bool; path_for(&self, hash: &str) -> Option<PathBuf>; count(&self) -> u64; total_bytes(&self) -> u64; should_store(&Attachment) -> bool; safe_ext(file_name: &str) -> String}
asset_source::{is_readable_file(&Path) -> bool; locate_attachment(att: &Attachment, download: impl AsyncFn(&Attachment) -> Result<PathBuf>) -> Result<PathBuf>}
```

`MediaStore` writes under `<data_dir>/history-media` with the same content-addressed layout (SHA-256, same sharding and extension rule as `media-store.js`). `read_only_fallback` is the Electron app's `history-media`; `has` and `path_for` look there second and nothing is ever written there. `parseRange`, `beeperFilePath`, `localMediaUrl` and `toRendererUrl` are not ported: they serve the `beeper-file://` protocol, which no longer exists.

- [ ] Port the cases of `tools/media-folder-check.js` and the path cases of `tools/media-check.js`. Add: a path outside every allowed root is refused, including one that reaches outside through `..`; a hash present only in the fallback is found; `adopt` on a file in the fallback root does not modify the fallback folder (compare a directory listing before and after).
- [ ] Implement. Run: `cargo test -p better-beeper-core media::`. Commit: `feat(core): media store and path rules`.

### Task 9: History store

**Files:** Create `history/mod.rs`, `history/store.rs`; finish `chat_titles.rs`. Reference: `src/main/message-store.js`, `tools/history-check.js` (the store cases).

**Interfaces (produces):**

```rust
pub const SCHEMA_VERSION: u32 = 1;  pub const OPEN_PAGE: usize = 200;
pub fn fts_query(raw: &str) -> String;
pub struct Store;   // Send + Sync, one connection behind a Mutex
impl Store {
    pub fn open(data_dir: &Path, on_recover: impl FnOnce(&Path /*set aside*/, &str /*reason*/)) -> Result<Store>;  // <data_dir>/history.db
    pub fn upsert_messages(&self, chat_id: &str, messages: &[Message], oldest_ts: Option<i64>) -> Result<UpsertReport>;
    pub fn rename_senders(&self, chat_id: &str, names: &HashMap<String, String>) -> Result<u64>;
    pub fn page(&self, chat_id: &str, before: Option<i64>, limit: usize) -> Result<Vec<Message>>;
    pub fn page_with_more(&self, chat_id: &str, before: Option<i64>, limit: usize) -> Result<Page>;   // Page { items, has_more }
    pub fn around(&self, chat_id: &str, ts: i64, before: usize, after: usize) -> Result<Vec<Message>>;
    pub fn newest(&self, chat_id: &str, limit: usize) -> Result<Vec<Message>>;
    pub fn reconcile(&self, chat_id: &str, seen_ids: &HashSet<String>, complete: bool, oldest_ts: Option<i64>) -> Result<u64>;
    pub fn set_complete, set_last_synced, set_title, chat_title, chat_status, is_complete, after_rowid, known_ids, oldest_message, stats;
    pub fn search(&self, raw_query: &str, limit: usize, chat_ids: Option<&[String]>) -> Result<Vec<SearchHit>>;
    pub fn search_in_chat(&self, chat_id: &str, query: &str, limit: usize) -> Result<Vec<SearchHit>>;
}
```

The schema SQL is copied verbatim from `message-store.js`. `payload` stores the message JSON as received, so a row written by the Electron app loads through `model::Message` and a row written here loads in the Electron app.

- [ ] Port every store case in `tools/history-check.js`. Pinned: fragment search ("batt" finds "battery"); composite key `(chatID, id)`; `gone` handling in `reconcile`.
- [ ] Add tests (Review Focus 3): a `history.db` of random bytes is set aside under a new name, `on_recover` is called once, and a fresh store opens; a database with `user_version` higher than 1 returns an error and is not modified; a copy of a database produced by the JavaScript store (commit a small fixture built by running `message-store.js` under node, at `crates/core/tests/fixtures/history-js.db`) pages and searches correctly.
- [ ] Implement with `rusqlite` features `bundled` and FTS5 enabled.
- [ ] Run: `cargo test -p better-beeper-core history::store`. Commit: `feat(core): local message history store`.

### Task 10: Fake Beeper server and REST client

**Files:** Create `testing/mod.rs`, `testing/fake_beeper.rs`, `client.rs`, `tests/client.rs`. Reference: `src/main/beeper-client.js`, `tools/api-surface-check.js`.

**Interfaces (produces):**

```rust
// testing (feature "test-support")
pub struct FakeBeeper;  impl FakeBeeper {
    pub async fn start() -> FakeBeeper;  pub fn base_url(&self) -> String;  pub fn token(&self) -> String;
    pub fn seed_chat(&self, chat: Value);  pub fn seed_messages(&self, chat_id: &str, messages: Vec<Value>);
    pub fn push_event(&self, frame: Value);               // delivered to open WebSocket clients
    pub fn requests(&self) -> Vec<RecordedRequest>;        // method, path, query, body
    pub fn fail_next(&self, status: u16, body: Value);  pub fn hang_next(&self);  pub async fn stop(self);
}
// client.rs
pub struct Client;  impl Client {
    pub fn new(base_url: impl Fn() -> String + Send + Sync + 'static, token: impl Fn() -> Option<String> + Send + Sync + 'static) -> Client;
    pub async fn info(&self) -> Result<Value>;
    pub async fn list_accounts(&self) -> Result<Vec<Account>>;
    pub async fn list_contacts(&self, account_id: &str, opts: ContactQuery) -> Result<Paged<Participant>>;
    pub async fn list_chats(&self, opts: ChatQuery) -> Result<Paged<Chat>>;
    pub async fn get_chat, patch_chat, archive_chat, mark_chat_read, mark_chat_unread, create_chat;
    pub async fn list_messages(&self, chat_id: &str, opts: MessageQuery) -> Result<Paged<Message>>;
    pub async fn send_message, get_message, edit_message, delete_message, add_reaction, remove_reaction;
    pub async fn search_chats, search_messages, search;
    pub async fn upload_asset(&self, file: &Path) -> Result<Value>;  pub async fn upload_asset_bytes(&self, data: Vec<u8>, file_name: &str, mime: &str) -> Result<Value>;
    pub async fn download_asset(&self, req: DownloadRequest) -> Result<Value>;
}
pub struct Paged<T> { pub items: Vec<T>, pub has_more: bool, pub oldest_cursor: Option<String>, pub newest_cursor: Option<String> }
```

The fake serves the paths in `config::endpoints`, the OAuth paths, and the WebSocket. It clamps a message page to 20 items, as Beeper does.

- [ ] Tests in `tests/client.rs`: each client method sends the method, path, query and body that `beeper-client.js` sends (assert on `requests()`); a 204 returns `Ok(null)`; a 400 with a JSON body gives `Error::Http` whose message equals `describeError`'s output for that body; no token gives `Error::Unauthenticated` for every path except `info`. (Review Focus 4) `hang_next` gives `Error::Timeout` when the client is built with a 200 ms timeout; a base URL nobody listens on gives `Error::Unreachable` with the exact message.
- [ ] Implement. `reqwest` with `default-features = false, features = ["json", "multipart", "rustls-tls", "stream"]` and `no_proxy()`: the app talks to localhost and must not consult a system proxy (this replaces `proxy-config.js`).
- [ ] Run: `cargo test -p better-beeper-core --features test-support --test client`. Commit: `feat(core): REST client and a fake Beeper server for tests`.

### Task 11: WebSocket events

**Files:** Create `events.rs`, `tests/events.rs`. Reference: `src/main/beeper-ws.js`.

**Interfaces (produces):**

```rust
pub enum EventStatus { Idle, Connecting, Ready, Disconnected { detail: String } }
pub enum Event { Status(EventStatus), Ready(Value), Subscriptions(Value), ProtocolError(Value), Frame { kind: String, frame: Value } }
pub struct Events;  impl Events {
    pub fn new(ws_url: impl Fn() -> Option<String> + Send + Sync + 'static, token: impl Fn() -> Option<String> + Send + Sync + 'static) -> (Events, tokio::sync::mpsc::UnboundedReceiver<Event>);
    pub fn connect(&self);  pub fn disconnect(&self);
    pub fn set_subscriptions(&self, chat_ids: Vec<String>);   // sent on connect and on every change
    pub fn debug_state(&self) -> Value;                        // same fields as debugState(); last 50 frames
    pub fn with_retry(self, min: Duration, max: Duration) -> Self;
}
```

- [ ] Tests: a pushed `message.upserted` frame arrives as `Event::Frame`; subscriptions set before connect are sent after `ready`; `debug_state` keeps at most 50 frames. (Review Focus 4) when the fake stops, status becomes `Disconnected` and reconnect attempts are spaced at least `min` apart and double up to `max` (use `with_retry(20ms, 80ms)` and assert on the fake's connection timestamps); after the fake restarts, status returns to `Ready` and the subscriptions are sent again; `disconnect()` stops retries.
- [ ] Implement with `tokio-tungstenite`. Run: `cargo test -p better-beeper-core --features test-support --test events`. Commit: `feat(core): live event stream with backoff`.

### Task 12: Token store and sign-in

**Files:** Create `token_store.rs`, `auth.rs`, `tests/auth.rs`. Reference: `src/main/token-store.js`, `auth.js`.

**Interfaces (produces):**

```rust
pub struct StoredAuth { pub client_id: Option<String>, pub access_token: String, pub base_url: String, pub encrypted: bool, pub extra: Map<String, Value> }
pub trait Protector: Send + Sync { fn protect(&self, plain: &[u8]) -> Result<Vec<u8>>; fn unprotect(&self, cipher: &[u8]) -> Result<Vec<u8>>; fn available(&self) -> bool; }
pub fn os_protector() -> Box<dyn Protector>;   // DPAPI (CryptProtectData, current user) on Windows; keyring-held key elsewhere
pub struct TokenStore;  impl TokenStore { pub fn new(dir: &Path, p: Box<dyn Protector>) -> Self; pub fn read(&self) -> Option<StoredAuth>; pub fn write(&self, a: &StoredAuth) -> Result<()>; pub fn clear(&self); }

pub const CLIENT_NAME: &str = "Better Beeper Rust";
pub fn create_code_verifier() -> String;  pub fn create_code_challenge(verifier: &str) -> String;  pub fn to_websocket_url(http_url: &str) -> String;
pub async fn authorize(base_url: &str, open_browser: impl FnOnce(&str) -> Result<()>) -> Result<StoredAuth>;
pub async fn verify_manual_token(base_url: &str, access_token: &str) -> Result<StoredAuth>;
pub async fn revoke(base_url: &str, access_token: &str) -> Result<()>;
```

File: `<dir>/auth.json`, shape `{ "v": 2, "protected": <bool>, "data": "<base64>" }`. `authorize` registers a client, starts a loopback listener on `127.0.0.1:0`, calls `open_browser` with the authorize URL, waits up to `timing::AUTH_TIMEOUT`, checks `state`, exchanges the code. The loopback page shows the same success and failure text as `auth.js`.

- [ ] Tests: `create_code_challenge` of the RFC 7636 appendix B verifier `dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk` is `E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM`; verifier length is 43; `to_websocket_url("http://localhost:23373/v1/ws")` is `ws://localhost:23373/v1/ws` and https gives wss. Token store with a test `Protector`: round trip; a file that fails to unprotect is deleted and `read` returns `None`; when `available()` is false the file is written with `protected: false` and `StoredAuth.encrypted == false`. In `tests/auth.rs` against the fake: full `authorize` flow where `open_browser` plays the user by requesting the URL; a wrong `state` on the callback gives `Error::Auth`; `verify_manual_token` with a bad token gives `Error::Auth`.
- [ ] Implement. The DPAPI path is `#[cfg(windows)]` and is compile-checked only in this stage.
- [ ] Run: `cargo test -p better-beeper-core --features test-support`. Commit: `feat(core): sign-in and the token store`.

### Task 13: History sync

**Files:** Create `history/sync.rs`, `tests/history_sync.rs`. Reference: `src/main/history-sync.js`, the sync cases of `tools/history-check.js`.

**Interfaces (produces):**

```rust
pub const PAGE_LIMIT: u32;   // value from history-sync.js
pub struct JobStatus { pub chat_id: String, pub title: String, pub state: JobState /* Waiting | Running | Done | Failed(String) */, pub pages: u32, pub messages: u64 }
pub enum SyncEvent { Progress(JobStatus), Finished(JobStatus) }
pub struct HistorySync;  impl HistorySync {
    pub fn new(client: Arc<Client>, store: Arc<Store>, media: Arc<MediaStore>) -> (HistorySync, mpsc::UnboundedReceiver<SyncEvent>);
    pub fn request(&self, chat_id: &str);   // catch up if not complete
    pub fn refresh(&self, chat_id: &str);   // full re-walk
    pub async fn drain(&self);  pub fn status(&self) -> Vec<JobStatus>;  pub fn stop(&self);
}
```

- [ ] Port the sync cases of `tools/history-check.js` against the fake. Pinned: with 240 seeded messages and a page clamp of 20 the walk stores 240 unique messages and marks the chat complete; a second `request` on a complete chat makes no message-list call; progress events arrive at most a few times per second (assert fewer events than pages for a 60-page walk); one job at a time, others reported as `Waiting`; `stop()` ends the running walk and leaves the store consistent.
- [ ] Implement. Run: `cargo test -p better-beeper-core --features test-support --test history_sync`. Commit: `feat(core): background history sync and job queue`.

### Task 14: MCP client

**Files:** Create `mcp.rs`, `tests/mcp.rs`. Reference: `src/main/mcp-client.js`.

**Interfaces (produces):**

```rust
pub struct Tool { pub name: String, pub description: String, pub input_schema: Value }
pub enum McpStatus { Idle, Connecting, Ready { tools: usize }, Failed { detail: String } }
pub struct Mcp;  impl Mcp {
    pub fn new(mcp_url: impl Fn() -> Option<String> + Send + Sync + 'static, token: impl Fn() -> Option<String> + Send + Sync + 'static) -> Mcp;
    pub async fn connect(&self) -> Result<()>;  pub async fn refresh_tools(&self) -> Result<Vec<Tool>>;
    pub async fn call_tool(&self, name: &str, args: Value) -> Result<Value>;  pub async fn disconnect(&self);
    pub fn status(&self) -> McpStatus;  pub fn tools(&self) -> Vec<Tool>;
}
pub fn normalize_tool_result(res: &Value) -> Value;
```

The client speaks MCP over streamable HTTP with JSON-RPC 2.0 directly on `reqwest`: `initialize`, `notifications/initialized`, `tools/list`, `tools/call`, with the `Mcp-Session-Id` header and both `application/json` and `text/event-stream` response bodies handled. No MCP SDK dependency.

- [ ] Add an MCP endpoint to `FakeBeeper` at `/v0/mcp` that answers those four methods and can answer `tools/list` as an SSE body.
- [ ] Tests: connect lists the seeded tools; an SSE-framed response parses; a 401 gives `McpStatus::Failed` and does not panic; `normalize_tool_result` matches the JavaScript for a text result, a structured result and an `isError` result.
- [ ] Implement. Run: `cargo test -p better-beeper-core --features test-support --test mcp`. Commit: `feat(core): MCP client for the tool list`.

### Task 15: Participant phone numbers

**Files:** Create `participant_numbers.rs`. Reference: `src/main/participant-numbers.js`, `tools/participant-numbers-check.js`.

**Interfaces (produces):**

```rust
pub fn read_phone_numbers(app_data: &Path, now_ms: i64) -> HashMap<String, String>;   // <app_data>/BeeperTexts/index.db, read-only; empty map on any failure
pub fn numbers_for(ids: &[String], app_data: &Path, now_ms: i64) -> HashMap<String, String>;
pub fn clear_cache();
```

- [ ] Port the cases of `tools/participant-numbers-check.js`, building the fixture database in a temp folder with `rusqlite`. Pinned: the file is opened read-only and its modification time is unchanged afterwards; a missing file, a locked file and a changed schema each give an empty map; the cache lifetime equals the JavaScript value.
- [ ] Implement. Run: `cargo test -p better-beeper-core participant_numbers::`. Commit: `feat(core): read phone numbers from Beeper's store`.

### Task 16: State

**Files:** Create `state.rs`. Reference: `src/renderer/js/state.js`, `tools/send-check.js`, `pin-check.js`, `archive-check.js`, `unread-check.js` (the state cases of each).

**Interfaces (produces):**

```rust
pub struct State;   // plain data, no interior mutability; the app owns one inside a GPUI entity
impl State {
    pub fn new() -> State;
    pub fn version(&self) -> u64;                       // bumps on every change that can alter what is drawn
    pub fn set_accounts(&mut self, a: Vec<Account>);  pub fn account_for_chat(&self, c: &Chat) -> Option<&Account>;  pub fn self_user_id_for(&self, account_id: &str) -> Option<&str>;
    pub fn chat_list(&self) -> Vec<&Chat>;              // pinned first, notes count as pinned, then recency
    pub fn upsert_chat(&mut self, c: Chat);  pub fn remove_chat(&mut self, chat_id: &str);
    pub fn messages(&self, chat_id: &str) -> &[Message];
    pub fn upsert_message(&mut self, chat_id: &str, m: Message);  pub fn upsert_messages(&mut self, chat_id: &str, ms: Vec<Message>);
    pub fn rekey_message(&mut self, chat_id: &str, from_id: &str, to_id: &str);  pub fn mark_send_failed(&mut self, chat_id: &str, message_id: &str);  pub fn remove_message(&mut self, chat_id: &str, message_id: &str);
    pub fn load_pins, pin_map, is_pinned, set_pinned;  pub fn load_archived, archived_list, is_archived, set_archived_override;
    pub fn load_hidden_messages, load_deleted_messages, hidden_list, deleted_list, clear_deleted_messages, is_message_hidden, is_message_deleted, set_message_hidden, set_message_deleted;
    pub fn note_chat_page(&mut self, cursor: Option<String>, has_more: bool);  pub fn chat_page_state(&self) -> ChatPageState;
}
pub const CHAT_PAGE: u32 = 100;
pub fn is_note_to_self(c: &Chat) -> bool;  pub fn note_label(c: &Chat) -> String;  pub fn chat_title(c: &Chat) -> String;  pub fn chat_preview_text(c: &Chat) -> String;
pub fn network_name_for(source: &str) -> String;  pub fn network_meta(source: &str) -> NetworkMeta;
```

The JavaScript `bus` emitter is replaced by `version()`: views redraw when it changes.

- [ ] Port the state cases of the four checks named above. Pinned: an optimistic bubble is absorbed by the confirmed message and never shows twice; note to self is detected by every participant having `isSelf`; a pin on a note can be removed; an archive that Beeper ignored stays archived locally; `version()` does not change when an upsert changes nothing drawn (this is the rule `check:gifrebuild` guards).
- [ ] Implement. Run: `cargo test -p better-beeper-core state::`. Commit: `feat(core): application state`.

### Task 17: Rich text

**Files:** Create `rich_text.rs`. Reference: the sanitizer and message-body code in `src/renderer/js/thread.js` and `util.js`, `tools/rich-text-check.js`.

**Interfaces (produces):**

```rust
pub struct RichText { pub blocks: Vec<Block> }
pub enum Block { Paragraph(Vec<Span>), Quote(Vec<Block>), Code(String), List { ordered: bool, items: Vec<Vec<Block>> } }
pub struct Span { pub text: String, pub bold: bool, pub italic: bool, pub strike: bool, pub code: bool, pub link: Option<String> }
pub fn from_html(html: &str) -> RichText;
pub fn from_plain(text: &str) -> RichText;     // linkifies URLs as the JavaScript does
pub fn plain_text(rt: &RichText) -> String;    // what copy and search use
```

Allowed link schemes are the ones the JavaScript sanitizer allows. Everything outside the allowlist is dropped with its text kept, except `script` and `style`, whose text is dropped too.

- [ ] Port the cases of `tools/rich-text-check.js`, asserting on the `RichText` value instead of on DOM. Add: `<img src=x onerror=...>` produces no span and no link; `<a href="javascript:alert(1)">x</a>` gives a span `x` with `link == None`; 10,000 nested `<b>` tags do not overflow the stack.
- [ ] Implement with `html5ever`. Run: `cargo test -p better-beeper-core rich_text::`. Commit: `feat(core): message HTML to a styled-text model`.

### Task 18: Data folders and the Service

**Files:** Create `paths.rs`, `service.rs`, `tests/service.rs`. Reference: `src/main/ipc.js` (every `handle('...')`), `src/preload/preload.js`.

**Interfaces (produces):**

```rust
// paths.rs
pub const PRODUCT_NAME: &str = "Better Beeper Rust";  pub const LEGACY_PRODUCT_NAME: &str = "Better Beeper";
pub struct DataDirs { pub data: PathBuf, pub legacy: Option<PathBuf>, pub beeper_app_data: PathBuf }
pub fn data_dirs() -> DataDirs;
pub fn seed_from_legacy(dirs: &DataDirs) -> Result<SeedReport>;   // copies settings.json and history.db once; marker file "seeded-from-electron" in data

// service.rs
pub struct Service;   // owns the tokio runtime; Clone + Send + Sync
pub enum ServiceEvent { Events(Event), Sync(SyncEvent), Mcp(McpStatus), AuthChanged }
impl Service {
    pub fn start(dirs: DataDirs) -> Result<(Service, mpsc::UnboundedReceiver<ServiceEvent>)>;
    pub fn settings(&self) -> &SettingsStore;  pub fn history(&self) -> &Store;  pub fn media(&self) -> &MediaStore;
    pub fn spawn<F: Future + Send + 'static>(&self, f: F) -> tokio::task::JoinHandle<F::Output>;
    // one async method per former IPC channel; the name is the channel in snake_case with ':' as '_':
    pub async fn app_bootstrap(&self) -> Result<Bootstrap>;  pub async fn app_refresh_discovery(&self) -> Result<Value>;
    pub async fn auth_status, auth_connect(open_browser), auth_manual(token), auth_disconnect;
    pub async fn accounts_list, contacts_list, chats_list, chats_get, chats_search, chats_create, chats_patch, chats_archive, chats_mark_read, chats_mark_unread;
    pub async fn messages_list, messages_get, messages_send, messages_edit, messages_delete, messages_react, messages_unreact, messages_search;
    pub async fn assets_upload, assets_upload_bytes, assets_reupload, assets_download, assets_resolve, assets_save_as;
    pub async fn history_open, history_page, history_around, history_search, history_search_in_chat, history_refresh, history_status, history_jobs, history_upsert, history_rename_senders;
    pub fn events_subscribe(&self, chat_ids: Vec<String>);  pub fn events_status(&self) -> EventStatus;  pub fn events_debug(&self) -> Value;
    pub fn mcp_tools(&self) -> Vec<Tool>;  pub fn participants_numbers(&self, ids: &[String]) -> HashMap<String, String>;
}
```

Channels that are window, dialog, clipboard, shell or updater work (`app:badge`, `dialog:pickAttachment`, `images:*`, `search:results:*`, `shell:*`, `updater:*`) belong to later stages and get no method here. Each method does what its `ipc.js` handler does, including the side effects the handler has (recording chat titles, adopting media, queueing a sync on open). One rule moves here from the renderer: a `markRead` that Beeper refuses is remembered per `chat/message` for one minute and not retried in that time.

- [ ] Tests (Review Focus 5) in `paths.rs`: with no legacy folder, `seed_from_legacy` copies nothing and returns `Ok`; with a legacy `settings.json` containing `{{{`, the seed skips it and the app reads defaults; after a seed, a directory listing with sizes and modification times of the legacy folder is unchanged; a second call copies nothing (marker present), even if the legacy files have changed since.
- [ ] Tests in `tests/service.rs` against the fake: `app_bootstrap` with no token reports "not connected" and the discovery result; after `auth_manual`, `chats_list` returns the seeded chats; `messages_send` followed by the fake's `message.upserted` event arrives on the event receiver; `history_open` on a chat with 240 seeded messages returns the newest 200 once the sync has drained; a `chats_mark_read` that the fake refuses is not retried within one minute for the same chat and message.
- [ ] Implement.
- [ ] Run the whole suite: `cargo test -p better-beeper-core --features test-support` and `cargo clippy -p better-beeper-core --all-targets --features test-support -- -D warnings`. Expected: all pass, no warnings.
- [ ] Compile check for Windows: `rustup target add x86_64-pc-windows-gnu && cargo check -p better-beeper-core --target x86_64-pc-windows-gnu`. Expected: success. This checks the `#[cfg(windows)]` code builds; it does not run it.
- [ ] Commit: `feat(core): data folders and the service entry point`.

---

## Not in this stage

The updater (`updater.js`, `tools/update-check.js`, `bump-check.js`) is planned with the installer in stage 8. Network glyph data (`network-icons.js`, `icon-check.mjs`) is planned with the views that draw it in stage 2.

## Self-review notes

- Spec coverage: every row of the design's `core` table has a task, except `updater` (stage 8, above) and `proxy-config` (replaced by `no_proxy()` in Task 10).
- The side-by-side rules that touch `core` (own data folder, seeding by copy, read-only use of the Electron media folder, own OAuth client name) are in Tasks 8, 12 and 18.
