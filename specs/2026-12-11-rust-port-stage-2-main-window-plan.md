# Rust Port Stage 2: Main Window Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A `Better Beeper Rust` window that signs in to Beeper Desktop, lists chats, shows a chat's messages read-only, and follows live updates.

**Architecture:** A new `crates/app` package holds a library and a small binary. The library has three layers: `model` (plain Rust, no GPUI, turns core state into rows and labels), `store` (GPUI entities that call the core `Service` and hold the state), and `ui` (GPUI views that draw the models). The core crate does the network and disk work on its own tokio runtime; the app awaits its results from GPUI tasks.

**Tech Stack:** Rust 1.100.1, `gpui` =0.3.0, `gpui_platform` =0.3.0, `gpui-component` from git (rev `1bc793c775fe7be41c5c796076630fc7ee3aae85`), `better-beeper-core`, tokio, chrono.

**Spec:** `specs/2026-12-11-rust-gpui-port-design.md`. The behaviour to match is the Electron renderer in `src/renderer/` (`js/main.js`, `js/sidebar.js`, `js/thread.js`, `js/util.js`, `js/layout.js`, `styles.css`, `index.html`).

## Global Constraints

- Toolchain: `rust-toolchain.toml` channel `1.100.1`. `gpui-macros` 0.3.0 does not compile on 1.97.
- Dependencies are pinned exactly: `gpui = "=0.3.0"`, `gpui_platform = "=0.3.0"`, `gpui-component` by the full git rev above. One GPUI in the tree: `cargo tree -i gpui-pre` must find nothing.
- Package name `better-beeper-app`. Library name `better_beeper_app`. Binary name `better-beeper-rust`.
- Product name `Better Beeper Rust`. Data folder `Better Beeper Rust`. The Electron folder is read, never written. These come from `better_beeper_core::paths`; the app defines no path of its own.
- No web view, no HTML rendering, no JavaScript.
- `model` modules do not import `gpui`. Every rule about what a row or label says lives in `model` and has a unit test.
- Core behaviour changes only where a task says so. A core change gets a core test first.
- User-visible strings are copied from the Electron source. Characters outside ASCII are written as `\u{...}` escapes in Rust source.
- Markdown and code comments are ASCII (`node tools/ascii-check.js`).
- Times are en-US, in the machine's local zone (approved design change).
- Commits are authored by Scott Yates <beernutz@gmail.com>. No attribution lines. Plain commit messages.
- Checks for every task: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`.
- The Linux workspace used for development has no X11 or Wayland libraries, so it cannot link the binary. There, use `cargo test -p better-beeper-app --lib` and `cargo clippy -p better-beeper-app --lib --tests`. The binary is built by CI on Windows and Linux.
- Not in this stage: sending, editing, reacting, replying, attaching (stage 3); search and filters (stage 4); images, GIFs, video, the viewer and downloads (stage 5); settings, people, new chat, the jobs panel, menus and tooltips (stage 6); notifications, badge, flash, spellcheck and window bounds (stage 7).

## Facts checked before writing this plan

- `gpui` 0.3.0 with `features = ["test-support"]` builds on Linux with Rust 1.100.1 without system GUI libraries, and `#[gpui::test]` runs entities and test windows headless.
- A `#[gpui::test] async fn` can await work done on a tokio runtime after `cx.executor().allow_parking()`.
- `gpui-component` at the pinned rev resolves with cargo 1.100.1 and depends on official `gpui` 0.3.0 only. `cargo check` of `gpui` plus `gpui-component` passes on Linux.
- The published `gpui-component` 0.13.0 on crates.io depends on `gpui-pre` 0.3.16, a different GPUI. It must not be used.
- `better-beeper-core` passes its tests and clippy on Rust 1.100.1.
- Not checked: building `gpui_platform` for Windows, and anything on a real display.

## Review Focus

1. A chat list of several hundred chats: scrolling must draw only visible rows, and a live event must not rebuild rows whose content did not change.
2. A message whose text is thousands of characters, or has no spaces: it must wrap inside the bubble and not widen the thread.
3. Beeper Desktop not running at launch, or stopping while the window is open: the connect screen or the live status must say so, and the window must not hang or close.
4. A live event for a chat that is not in the list, or with fields missing: it must be applied or ignored without a panic.
5. Opening a second chat while the first is still loading: the late answer for the first chat must not be drawn into the second.

---

### Task 1: Toolchain, app package and a first window

**Files:**
- Modify: `rust-toolchain.toml`, `Cargo.toml`, `Cargo.lock`
- Create: `crates/app/Cargo.toml`, `crates/app/src/lib.rs`, `crates/app/src/main.rs`, `crates/app/src/ui/mod.rs`, `crates/app/src/ui/shell.rs`
- Modify: `.github/workflows/rust-build.yml`, `.github/workflows/rust-release.yml`, `RUST-RELEASE.md`

**Interfaces:**
- Produces: `better_beeper_app::ui::shell::Shell` (a `Render` entity, constructed with `Shell::new(cx: &mut Context<Shell>) -> Shell`), `better_beeper_app::PRODUCT: &str = "Better Beeper Rust"`, `better_beeper_app::run()` (opens the main window; called by `main.rs`).

- [ ] **Step 1: Set the toolchain and add the package**

`rust-toolchain.toml`: `channel = "1.100.1"`, components unchanged. Workspace `Cargo.toml`: add `crates/app` to `members`, set `rust-version = "1.100"`.

`crates/app/Cargo.toml`:

```toml
[package]
name = "better-beeper-app"
version.workspace = true
edition.workspace = true
license.workspace = true

[lib]
name = "better_beeper_app"

[[bin]]
name = "better-beeper-rust"
path = "src/main.rs"

[dependencies]
better-beeper-core = { path = "../core" }
gpui = "=0.3.0"
gpui_platform = "=0.3.0"
gpui-component = { git = "https://github.com/longbridge/gpui-kit", rev = "1bc793c775fe7be41c5c796076630fc7ee3aae85" }
chrono = "0.4"
serde_json = { version = "1", features = ["preserve_order"] }
tokio = { version = "1", features = ["rt-multi-thread", "sync", "time"] }

[dev-dependencies]
better-beeper-core = { path = "../core", features = ["test-support"] }
gpui = { version = "=0.3.0", features = ["test-support"] }
tempfile = "3"
```

- [ ] **Step 2: Write the failing test** in `crates/app/src/ui/shell.rs`

```rust
#[gpui::test]
fn the_first_window_names_the_product_and_its_version(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, cx| Shell::new(cx));
    cx.run_until_parked();
    let title = window.read_with(cx, |shell, _| shell.title()).unwrap();
    assert_eq!(title, format!("Better Beeper Rust {}", env!("CARGO_PKG_VERSION")));
}
```

- [ ] **Step 3: Run it.** `cargo test -p better-beeper-app --lib`. Expected: does not compile, `Shell` is not defined.

- [ ] **Step 4: Implement `Shell`** with `pub fn title(&self) -> String` and a `Render` that draws the title centred on the window background. Implement `run()` in `lib.rs`: `gpui_platform::application().run(|cx| { gpui_component::init(cx); ... })`, opening one window whose root is `gpui_component::Root` wrapping `Shell`, with window title `PRODUCT` and a minimum size of 720 by 480. `main.rs` is `fn main() { better_beeper_app::run() }` with `#![cfg_attr(windows, windows_subsystem = "windows")]`.

- [ ] **Step 5: Run the test.** Expected: PASS. Run `cargo tree -p better-beeper-app -i gpui-pre`. Expected: an error that the package is not found.

- [ ] **Step 6: Make CI build the binary**

In `rust-build.yml`, before the lints, add for Linux only:

```yaml
      - name: Install the Linux GUI libraries
        if: runner.os == 'Linux'
        run: |
          sudo apt-get update
          sudo apt-get install -y libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libxcb1-dev libfontconfig-dev libfreetype-dev libasound2-dev libssl-dev
```

If the Linux link step names a missing library, add its `-dev` package to this list and note it in the commit. In `rust-release.yml`, the Package step copies `target/release/better-beeper-rust.exe` to `dist/app/Better Beeper Rust.exe` and zips that file. Update `RUST-RELEASE.md`: remove the "no app package yet" limit.

- [ ] **Step 7: Commit, push, and read the CI result.** Expected: "Rust build" green on Windows and Linux. Then start "Rust release" by hand with `dry_run` true. Expected: green, with a `Better Beeper Rust-<version>-x64-portable.zip` artifact on the run. This is the first Windows executable.

If `gpui_platform` or `gpui-component` fails to build on Windows, stop and report the error. Every later task depends on this one.

---

### Task 2: Theme tokens

**Files:**
- Create: `crates/app/src/model/mod.rs`, `crates/app/src/model/theme.rs`, `crates/app/src/ui/theme.rs`

**Interfaces:**
- Produces: `model::theme::{Rgba, Tokens, Appearance, ThemeSetting}`; `Tokens::for_appearance(Appearance) -> Tokens`; `ThemeSetting::from_setting(&str) -> ThemeSetting` (`System`, `Dark`, `Light`); `ThemeSetting::resolve(self, system_is_dark: bool) -> Appearance`; `ui::theme::apply(&Tokens, &mut gpui::App)`; `ui::theme::tokens(&gpui::App) -> &Tokens` (a GPUI global).

`Tokens` fields, each an `Rgba { r: u8, g: u8, b: u8, a: f32 }`: `bg`, `bg_elev`, `bg_hover`, `border`, `border_soft`, `text`, `text_dim`, `text_faint`, `accent`, `accent_hover`, `accent_soft`, `danger`, `danger_soft`, `success`, `warn`, `bubble_in`, `bubble_out`. Plus `radius: f32 = 10.0`, `radius_lg: f32 = 16.0`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn dark_tokens_are_the_electron_values() {
    let t = Tokens::for_appearance(Appearance::Dark);
    assert_eq!(t.bg.hex(), "#0d0d0f");
    assert_eq!(t.bg_elev.hex(), "#141417");
    assert_eq!(t.bg_hover.hex(), "#232329");
    assert_eq!(t.border.hex(), "#2a2a30");
    assert_eq!(t.text.hex(), "#ececee");
    assert_eq!(t.text_dim.hex(), "#9b9ba4");
    assert_eq!(t.text_faint.hex(), "#6a6a74");
    assert_eq!(t.accent.hex(), "#0b6cf0");
    assert_eq!(t.bubble_in.hex(), "#26262b");
    assert_eq!(t.bubble_out.hex(), "#0b6cf0");
    assert_eq!((t.accent_soft.hex(), t.accent_soft.a), ("#0b6cf0".to_owned(), 0.16));
    assert_eq!(t.success.hex(), "#3ecf8e");
    assert_eq!(t.warn.hex(), "#f5b445");
    assert_eq!(t.danger.hex(), "#ff5f56");
}

#[test]
fn light_tokens_override_only_what_the_stylesheet_overrides() {
    let (d, l) = (Tokens::for_appearance(Appearance::Dark), Tokens::for_appearance(Appearance::Light));
    assert_eq!(l.bg.hex(), "#f4f6fa");
    assert_eq!(l.bg_elev.hex(), "#ffffff");
    assert_eq!(l.bg_hover.hex(), "#eaeef5");
    assert_eq!(l.text.hex(), "#161a22");
    assert_eq!(l.accent.hex(), "#2f6bff");
    assert_eq!(l.bubble_in.hex(), "#ffffff");
    assert_eq!(l.bubble_out.hex(), "#d9e5ff");
    assert_eq!((l.danger, l.success, l.warn), (d.danger, d.success, d.warn));
}

#[test]
fn the_theme_setting_follows_the_system_unless_told_otherwise() {
    assert_eq!(ThemeSetting::from_setting("light"), ThemeSetting::Light);
    assert_eq!(ThemeSetting::from_setting("dark"), ThemeSetting::Dark);
    assert_eq!(ThemeSetting::from_setting("system"), ThemeSetting::System);
    // The default setting is "system", so anything unknown is treated as that.
    assert_eq!(ThemeSetting::from_setting(""), ThemeSetting::System);
    assert_eq!(ThemeSetting::from_setting("solarized"), ThemeSetting::System);
    assert_eq!(ThemeSetting::System.resolve(true), Appearance::Dark);
    assert_eq!(ThemeSetting::System.resolve(false), Appearance::Light);
    assert_eq!(ThemeSetting::Light.resolve(true), Appearance::Light);
    assert_eq!(ThemeSetting::Dark.resolve(false), Appearance::Dark);
}
```

Read the remaining values (`border_soft`, `accent_hover`, `danger_soft`, light `border`, `text_dim`, `text_faint`, `accent_hover`, `accent_soft`) from `src/renderer/styles.css` lines 4 to 57 and assert them the same way. Check how `src/renderer/js/main.js` or `ui.js` applies the `theme` setting and match what it does with an unknown value. `ui::theme` resolves `System` from `window.appearance()` and follows a change of the system theme.

- [ ] **Step 2: Run.** Expected: FAIL to compile.
- [ ] **Step 3: Implement** `model/theme.rs`, then `ui/theme.rs`, which stores `Tokens` as a GPUI global and sets the matching `gpui_component::Theme` colours (background, foreground, border, primary, muted, radius) so library components match.
- [ ] **Step 4: Run.** Expected: PASS. `Shell` now reads its colours from `ui::theme::tokens`.
- [ ] **Step 5: Commit.**

---

### Task 3: Time, initials and colour helpers

**Files:**
- Create: `crates/app/src/model/format.rs`

**Interfaces:**
- Produces, all pure:
  - `list_time(ts_ms: Option<i64>, now: DateTime<FixedOffset>) -> String`
  - `message_time(ts_ms: Option<i64>, zone: FixedOffset) -> String`
  - `full_time(ts_ms: Option<i64>, zone: FixedOffset) -> String`
  - `day_label(ts_ms: Option<i64>, now: DateTime<FixedOffset>) -> String`
  - `day_key(ts_ms: i64, zone: FixedOffset) -> NaiveDate`
  - `initials(text: &str) -> String`
  - `hue_for(seed: &str) -> u16`
  - `file_size(bytes: Option<u64>) -> String`

These port `listTime`, `messageTime`, `fullTime`, `dayLabel`, `initials`, `hueFor` and `fileSize` from `src/renderer/js/util.js`.

- [ ] **Step 1: Write the failing tests.** `now` is Friday 2026-12-11 18:00 UTC, zone UTC. `ms(s)` parses an RFC 3339 string to milliseconds.

```rust
#[test]
fn list_time_shortens_with_age() {
    assert_eq!(list_time(Some(ms("2026-12-11T12:17:00Z")), now()), "12:17 PM");
    assert_eq!(list_time(Some(ms("2026-12-11T00:05:00Z")), now()), "12:05 AM");
    assert_eq!(list_time(Some(ms("2026-12-08T09:00:00Z")), now()), "Tue");
    assert_eq!(list_time(Some(ms("2026-11-10T08:03:00Z")), now()), "Nov 10");
    assert_eq!(list_time(Some(ms("2025-11-10T08:03:00Z")), now()), "Nov 10, 25");
    assert_eq!(list_time(None, now()), "");
}

#[test]
fn a_week_is_measured_in_hours_not_days() {
    // Exactly seven days ago is not "after a week ago", so it shows the date.
    assert_eq!(list_time(Some(ms("2026-12-04T18:00:00Z")), now()), "Dec 4");
    assert_eq!(list_time(Some(ms("2026-12-04T18:00:01Z")), now()), "Fri");
}

#[test]
fn day_label_names_recent_days() {
    assert_eq!(day_label(Some(ms("2026-12-11T01:00:00Z")), now()), "Today");
    assert_eq!(day_label(Some(ms("2026-12-10T23:59:00Z")), now()), "Yesterday");
    assert_eq!(day_label(Some(ms("2026-12-08T09:00:00Z")), now()), "Tuesday");
    assert_eq!(day_label(Some(ms("2026-12-04T09:00:00Z")), now()), "Dec 4");
    assert_eq!(day_label(Some(ms("2025-11-10T08:03:00Z")), now()), "Nov 10, 2025");
}

#[test]
fn message_and_full_time() {
    assert_eq!(message_time(Some(ms("2026-11-10T08:03:00Z")), utc()), "8:03 AM");
    assert_eq!(full_time(Some(ms("2026-11-10T08:03:00Z")), utc()), "Tue, Nov 10, 8:03 AM");
    assert_eq!(message_time(None, utc()), "");
}

#[test]
fn the_zone_decides_the_day() {
    let plus9 = FixedOffset::east_opt(9 * 3600).unwrap();
    assert_eq!(message_time(Some(ms("2026-11-10T23:30:00Z")), plus9), "8:30 AM");
    assert_eq!(day_key(ms("2026-11-10T23:30:00Z"), plus9), NaiveDate::from_ymd_opt(2026, 11, 11).unwrap());
}

#[test]
fn initials_and_hue_match_the_electron_app() {
    assert_eq!(initials("Sam Lee"), "SL");
    assert_eq!(initials("sam"), "SA");
    assert_eq!(initials("Ana Maria de Souza"), "AS");
    assert_eq!(initials(""), "?");
    assert_eq!(initials("   "), "?");
    assert_eq!(hue_for("abc"), 234);
    assert_eq!(hue_for("!room:beeper.com"), 28);
    assert_eq!(hue_for(""), 0);
    // Counted in UTF-16 units, as charCodeAt does.
    assert_eq!(hue_for("\u{1F600}"), 259);
}
```

Add `file_size` cases after reading `fileSize` in `util.js` lines 326 to 336: one case per unit boundary it has, and `None`.

- [ ] **Step 2: Run.** Expected: FAIL to compile.
- [ ] **Step 3: Implement.** `initials` takes the first two UTF-16 units of a single word and the first unit of the first and last words otherwise; use `better_beeper_core::jsstr` for the UTF-16 slicing.
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Commit.**

---

### Task 4: Backend bridge

**Files:**
- Create: `crates/app/src/store/mod.rs`, `crates/app/src/store/backend.rs`, `crates/app/src/store/testing.rs` (`#[cfg(test)]`)

**Interfaces:**
- Consumes: `better_beeper_core::service::{Service, ServiceEvent}`, `Service::spawn`, `Service::start(dirs)`.
- Produces:
  - `Backend` (Clone): `Backend::start(dirs: DataDirs) -> Result<(Backend, mpsc::UnboundedReceiver<ServiceEvent>)>`, `Backend::from_service(Service) -> Backend`, `backend.service() -> &Service`.
  - `backend.run<T: Send + 'static>(&self, f: impl AsyncFnOnce(Service) -> T + Send + 'static) -> impl Future<Output = Option<T>>`. The work runs on the core runtime. The result is `None` if the work panicked or the service shut down.
  - `store::testing::Fixture { fake: FakeBeeper, backend: Backend, events: UnboundedReceiver<ServiceEvent>, root: TempDir }`, `Fixture::start() -> Fixture` (service pointed at the fake, not signed in), `Fixture::signed_in() -> Fixture`, and `async fn until<T>(cx: &mut TestAppContext, entity: &Entity<T>, done: impl Fn(&T) -> bool)` which waits, at most five seconds, for an entity to reach a state.

- [ ] **Step 1: Write the failing tests**

```rust
#[gpui::test]
async fn work_runs_on_the_core_runtime_and_its_result_comes_back(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let f = Fixture::signed_in().await;
    let chats = f.backend.run(async |s| s.chats_list(&Paging::default(), &[]).await).await;
    let chats = chats.expect("the work was lost").expect("the call failed");
    assert_eq!(chats["items"].as_array().unwrap().len(), 2);
}

#[gpui::test]
async fn work_that_panics_is_an_empty_answer_not_a_crash(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let f = Fixture::start().await;
    let lost: Option<u32> = f.backend.run(async |_| panic!("on purpose")).await;
    assert_eq!(lost, None);
}
```

- [ ] **Step 2: Run.** Expected: FAIL to compile.
- [ ] **Step 3: Implement.** `run` calls `service.spawn(...)` and awaits the `JoinHandle`. `Fixture` seeds the fake with one account (`signal-1`, network `Signal`), chats `c1` ("Sam", 2 unread) and `c2` ("Team chat"), and 240 messages in `c1`, the same seed the core service tests use.
- [ ] **Step 4: Run.** Expected: PASS, three runs in a row.
- [ ] **Step 5: Commit.**

---

### Task 5: Session store: start-up, sign-in and the chat list

**Files:**
- Create: `crates/app/src/store/session.rs`

**Interfaces:**
- Consumes: Task 4; `Service::{app_bootstrap, discover, auth_status, auth_connect, auth_manual, auth_disconnect, accounts_list, chats_list, events_subscribe, settings_get}`; `better_beeper_core::state::State`.
- Produces: `Session` (a GPUI entity, not a view):
  - `Session::new(backend: Backend, cx: &mut Context<Session>) -> Session`
  - `pub enum Phase { Starting, Connect, Main }`
  - `pub struct Pill { pub ok: bool, pub label: String }`
  - `phase() -> Phase`, `pill() -> &Pill`, `connect_error() -> Option<&str>`, `busy() -> bool`
  - `state() -> &State`, `state_mut(&mut self, cx) -> &mut State` (notifies), `active_chat() -> Option<&str>`, `settings() -> &Settings`
  - `start(&mut self, cx)`, `refresh_discovery(&mut self, cx)`, `connect(&mut self, cx)`, `connect_with_token(&mut self, token: String, cx)`, `sign_out(&mut self, cx)`, `load_chats(&mut self, cx)`, `subscribe_visible(&mut self, cx)`
  - `set_active_chat(&mut self, chat_id: Option<String>, cx)`
  - constants `CHAT_PAGE: usize = 100`, `SUBSCRIBE_LIMIT: usize = 50`

Behaviour, from `main.js` (`boot`, `refreshConnectionStatus`, `wireConnectScreen`, `enterApp`, `loadChats`, `subscribeVisibleChats`):
- `start`: run `app_bootstrap`. Signed in: phase `Main`, load accounts, then chats. Not signed in: phase `Connect` and refresh discovery. No chat is opened at start.
- Pill labels: reachable: `Beeper {version} detected`, with ` \u{b7} MCP on` appended when `info.server.mcp_enabled` is true. Not reachable: the discovery error, or `Beeper Desktop is not reachable` when there is none. Discovery call lost: `Could not reach Beeper Desktop`.
- `load_chats`: one page of 100. If it says `hasMore` with an `oldestCursor`, fetch one more page `before` that cursor. Each page is upserted, the paging state noted with `State::note_chat_page`, and `subscribe_visible` called.
- `subscribe_visible`: the first 50 ids of the inbox order, with the active chat put first when it is not among them.
- `connect` opens the system browser through `Service::auth_connect`. `connect_with_token` trims the token; an empty token sets the error `Paste an access token first.` and makes no call. Copy the remaining error strings from `wireConnectScreen`.

- [ ] **Step 1: Write the failing tests**

```rust
#[gpui::test]
async fn a_fresh_install_starts_on_the_connect_screen_with_beeper_detected(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let f = Fixture::start().await;
    let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
    session.update(cx, |s, cx| s.start(cx));
    until(cx, &session, |s| s.phase() == Phase::Connect && !s.pill().label.is_empty()).await;
    session.read_with(cx, |s, _| {
        assert!(s.pill().ok);
        assert!(s.pill().label.starts_with("Beeper "), "{}", s.pill().label);
        assert!(s.pill().label.contains(" detected"));
        assert!(s.state().chat_list().is_empty());
    });
}

#[gpui::test]
async fn beeper_not_running_is_said_on_the_connect_screen(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let f = Fixture::unreachable().await;
    let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
    session.update(cx, |s, cx| s.start(cx));
    until(cx, &session, |s| s.phase() == Phase::Connect && !s.pill().label.is_empty()).await;
    session.read_with(cx, |s, _| {
        assert!(!s.pill().ok);
        assert!(s.pill().label.starts_with("Could not reach Beeper Desktop at "), "{}", s.pill().label);
    });
}

#[gpui::test]
async fn a_token_signs_in_and_fills_the_chat_list(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let f = Fixture::start().await;
    let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
    session.update(cx, |s, cx| s.start(cx));
    until(cx, &session, |s| s.phase() == Phase::Connect).await;
    let token = f.fake.token();
    session.update(cx, |s, cx| s.connect_with_token(format!("  {token}\n"), cx));
    until(cx, &session, |s| s.phase() == Phase::Main && s.state().chat_list().len() == 2).await;
    session.read_with(cx, |s, _| {
        assert_eq!(s.state().accounts().len(), 1);
        assert_eq!(s.active_chat(), None);
    });
    assert_eq!(f.fake.subscribed(), vec!["c1".to_owned(), "c2".to_owned()]);
}

#[gpui::test]
async fn an_empty_or_wrong_token_stays_on_the_connect_screen_with_a_reason(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let f = Fixture::start().await;
    let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
    session.update(cx, |s, cx| s.connect_with_token("   ".into(), cx));
    session.read_with(cx, |s, _| assert_eq!(s.connect_error(), Some("Paste an access token first.")));
    session.update(cx, |s, cx| s.connect_with_token("wrong".into(), cx));
    until(cx, &session, |s| !s.busy()).await;
    session.read_with(cx, |s, _| {
        assert_eq!(s.phase(), Phase::Connect);
        assert!(s.connect_error().is_some_and(|e| !e.is_empty()));
    });
}

#[gpui::test]
async fn a_long_chat_list_is_read_in_two_pages_and_the_first_fifty_are_followed(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let f = Fixture::signed_in_with_chats(150).await;
    let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
    session.update(cx, |s, cx| s.start(cx));
    until(cx, &session, |s| s.state().chat_list().len() == 150).await;
    assert_eq!(f.fake.subscribed().len(), 50);
    session.update(cx, |s, cx| s.set_active_chat(Some("chat-149".into()), cx));
    until(cx, &session, |_| f.fake.subscribed().first().is_some_and(|id| id == "chat-149")).await;
    assert_eq!(f.fake.subscribed().len(), 51);
}
```

`Fixture::unreachable` and `Fixture::signed_in_with_chats(n)` are added in this task. `FakeBeeper::subscribed() -> Vec<String>` is a new helper in `crates/core/src/testing/fake_beeper.rs` that returns the chat ids of the newest entry of `ws_subscriptions()`; it gets a core test first.

- [ ] **Step 2: Run.** Expected: FAIL to compile.
- [ ] **Step 3: Implement.** Every call goes through `Backend::run` inside `cx.spawn`. A call that answers after the session moved on (signed out, or another call of the same kind started) is dropped: keep a counter per kind of call and compare it when the answer arrives.
- [ ] **Step 4: Run.** Expected: PASS, three runs in a row.
- [ ] **Step 5: Commit.**

---

### Task 6: Connect screen

**Files:**
- Create: `crates/app/src/ui/connect.rs`
- Modify: `crates/app/src/ui/shell.rs`

**Interfaces:**
- Consumes: `Session` (Task 5), `ui::theme` (Task 2).
- Produces: `ConnectScreen::new(session: Entity<Session>, window, cx) -> ConnectScreen` (a `Render` entity). `Shell::new(session: Entity<Session>, cx)` now draws `ConnectScreen` in phase `Connect`, a centred `Starting...` line in phase `Starting`, and the main layout (Task 8 onward) in phase `Main`.

Layout and text follow `index.html` lines 28 to 80: the product name, a status pill (green dot when `pill.ok`, red otherwise), a primary `Connect to Beeper` button, a `Use a token instead` toggle that reveals a token field and its button, and an error line. The pill reads `Checking Beeper Desktop\u{2026}` until discovery answers. The heading is `Better Beeper Rust`. Copy every other string from `index.html` as written. The token field is `gpui_component::input::Input` in password mode. Buttons are disabled while `session.busy()`.

- [ ] **Step 1: Write the failing tests**

```rust
#[gpui::test]
async fn the_shell_shows_the_connect_screen_until_signed_in(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let f = Fixture::start().await;
    let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
    let window = cx.add_window(|_, cx| Shell::new(session.clone(), cx));
    session.update(cx, |s, cx| s.start(cx));
    until(cx, &session, |s| s.phase() == Phase::Connect).await;
    cx.run_until_parked();
    assert_eq!(window.read_with(cx, |shell, _| shell.showing()).unwrap(), Showing::Connect);
    let token = f.fake.token();
    session.update(cx, |s, cx| s.connect_with_token(token, cx));
    until(cx, &session, |s| s.phase() == Phase::Main).await;
    cx.run_until_parked();
    assert_eq!(window.read_with(cx, |shell, _| shell.showing()).unwrap(), Showing::Main);
}

#[gpui::test]
fn the_token_box_is_hidden_until_asked_for(cx: &mut TestAppContext) { /* toggle_manual() flips manual_open() */ }
```

Write the second test in full: construct `ConnectScreen` in a test window, assert `manual_open()` is false, call `toggle_manual(cx)`, assert true.

- [ ] **Step 2: Run.** Expected: FAIL to compile.
- [ ] **Step 3: Implement.** `Shell` observes the session and re-renders on change.
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Commit, push, read CI.** Expected: green on both systems.

---

### Task 7: Sidebar row model

**Files:**
- Create: `crates/app/src/model/sidebar.rs`

**Interfaces:**
- Consumes: `State`, `state::{chat_title, is_note_to_self, note_label}`, `inbox_chats::inbox_chats`, `unread::chat_is_unread`, `State::chat_preview_text`, `entities::decode_entities`, `model::format::{list_time, initials, hue_for}`.
- Produces:
  - `pub enum View { Inbox, Unread, Archive }`, `View::label() -> &'static str` ("Inbox", "Unread", "Archive").
  - `pub struct ChatRow { id, title, time, preview, flags: Vec<&'static str>, unread: Option<String>, is_unread: bool, is_active: bool, initials, hue: u16, avatar_url: Option<String>, network: String }`
  - `rows(state: &State, view: View, active: Option<&str>, now: DateTime<FixedOffset>) -> Vec<ChatRow>`
  - `live_label(status: EventStatus) -> &'static str`
  - `account_badges(state: &State) -> Vec<Badge>` with `Badge { text, title }`

Rules, from `sidebar.js` (`chatItem`, `rowFlags`, `unreadBadge`, `renderChats`, `setLiveStatus`, `renderAccountBadges`):
- Order and membership per view come from `inbox_chats` in core. Read `renderChats` for how the three views pass their filter, and match it.
- `title` is `chat_title`, or `Untitled chat` when that is empty.
- `preview` is `Draft: {decoded draft text}` when the chat has draft text, else `State::chat_preview_text`.
- `flags`, in order: pinned `\u{1F4CC}`, muted `\u{1F515}`, has draft `\u{270F}\u{FE0F}`.
- `unread` is `None` when the chat is not unread, `99+` above 99, else the count.
- `live_label`: ready and connected `live`; connecting `connecting\u{2026}`; reconnecting `reconnecting\u{2026}`; disconnected and idle `offline`; error `connection error`; unauthenticated `signed out`.
- Badge text is the first 10 UTF-16 units of `network`, else the bridge id, else the account id. Badge title is `{full name or account id} \u{b7} {status}`.

- [ ] **Step 1: Write the failing tests.** A helper `state_with(chats: Value)` builds a `State` from JSON.

```rust
#[test]
fn a_row_carries_what_the_electron_row_shows() {
    let state = state_with(json!([
        {"id": "c1", "title": "Sam Lee", "unreadCount": 3, "lastActivity": "2026-12-11T12:17:00Z",
         "preview": {"text": "see you &amp; Ana at 5", "senderName": "Sam"}, "network": "Signal"},
    ]));
    let row = &rows(&state, View::Inbox, Some("c1"), now())[0];
    assert_eq!((row.title.as_str(), row.time.as_str()), ("Sam Lee", "12:17 PM"));
    assert_eq!(row.unread.as_deref(), Some("3"));
    assert!(row.is_unread && row.is_active);
    assert_eq!((row.initials.as_str(), row.hue), ("SL", hue_for("c1")));
    assert!(row.preview.contains("see you & Ana at 5"), "{}", row.preview);
    assert!(row.flags.is_empty());
}

#[test]
fn flags_drafts_and_large_counts() {
    let mut state = state_with(json!([
        {"id": "c1", "title": "", "unreadCount": 250, "isMuted": true, "draft": {"text": "half a &lt;thought&gt;"}},
    ]));
    state.set_pinned("c1", true);
    let row = &rows(&state, View::Inbox, None, now())[0];
    assert_eq!(row.title, "Untitled chat");
    assert_eq!(row.unread.as_deref(), Some("99+"));
    assert_eq!(row.preview, "Draft: half a <thought>");
    assert_eq!(row.flags, vec!["\u{1F4CC}", "\u{1F515}", "\u{270F}\u{FE0F}"]);
}

#[test]
fn each_view_lists_its_own_chats() {
    let mut state = state_with(json!([
        {"id": "read", "title": "Read", "lastActivity": "2026-12-11T10:00:00Z"},
        {"id": "new", "title": "New", "unreadCount": 1, "lastActivity": "2026-12-11T09:00:00Z"},
        {"id": "old", "title": "Old", "isArchived": true, "lastActivity": "2026-12-01T09:00:00Z"},
    ]));
    let ids = |view| rows(&state, view, None, now()).into_iter().map(|r| r.id).collect::<Vec<_>>();
    assert_eq!(ids(View::Inbox), ["read", "new"]);
    assert_eq!(ids(View::Unread), ["new"]);
    assert_eq!(ids(View::Archive), ["old"]);
    state.set_pinned("new", true);
    assert_eq!(ids(View::Inbox), ["new", "read"]);
}

#[test]
fn live_status_labels() {
    assert_eq!(live_label(EventStatus::Ready), "live");
    assert_eq!(live_label(EventStatus::Connected), "live");
    assert_eq!(live_label(EventStatus::Connecting), "connecting\u{2026}");
    assert_eq!(live_label(EventStatus::Reconnecting), "reconnecting\u{2026}");
    assert_eq!(live_label(EventStatus::Disconnected), "offline");
    assert_eq!(live_label(EventStatus::Idle), "offline");
    assert_eq!(live_label(EventStatus::Error), "connection error");
    assert_eq!(live_label(EventStatus::Unauthenticated), "signed out");
}
```

Add one test for `account_badges` with a ten-plus-character network name and a missing full name. Add one test that a note-to-self chat's title is `note_label`.

- [ ] **Step 2: Run.** Expected: FAIL to compile.
- [ ] **Step 3: Implement.** If a view's expected membership in the test above disagrees with what `renderChats` does, the JavaScript wins: correct the test and say so in the commit.
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Commit.**

---

### Task 8: Sidebar view and the main layout

**Files:**
- Create: `crates/app/src/ui/sidebar.rs`, `crates/app/src/ui/avatar.rs`, `crates/app/src/ui/main_layout.rs`, `crates/app/src/model/layout.rs`, `crates/app/src/store/avatars.rs`
- Modify: `crates/app/src/ui/shell.rs`, `crates/app/src/store/session.rs`

**Interfaces:**
- Consumes: Tasks 5 and 7; `Service::{assets_resolve, read_media, settings_set}`.
- Produces:
  - `model::layout::{MIN: f32 = 200.0, MAX: f32 = 620.0, MIN_THREAD: f32 = 360.0, DEFAULT: f32 = 300.0}`, `sidebar_width(preferred: f32, window_width: f32) -> f32`, `preferred_from_setting(Option<f64>) -> f32`.
  - `store::avatars::Avatars`: `Avatars::new(backend, cx)`, `get(&mut self, src_url: &str, cx) -> Option<Arc<gpui::Image>>` (starts a resolve on a miss and notifies when it lands), `CAPACITY: usize = 200`, least recently used dropped first.
  - `Sidebar::new(session, avatars, window, cx)`, `Sidebar::view() -> View`, `set_view(View, cx)`, `select(chat_id: &str, cx)` (calls `session.set_active_chat`).
  - `MainLayout::new(session, window, cx)`: sidebar, a 5 px splitter, and the thread area, which in this task shows the empty state from `index.html` (`#thread-empty`) with its exact text.
  - `Session::set_sidebar_width(px: f32, cx)`: stores the preferred width and saves `sidebarWidth` through `settings_set` 320 ms after the last change.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn the_sidebar_width_is_clamped_and_leaves_room_for_the_thread() {
    assert_eq!(sidebar_width(300.0, 1200.0), 300.0);
    assert_eq!(sidebar_width(50.0, 1200.0), 200.0);
    assert_eq!(sidebar_width(900.0, 1200.0), 620.0);
    assert_eq!(sidebar_width(500.0, 760.0), 400.0);
    assert_eq!(sidebar_width(500.0, 400.0), 200.0);
    assert_eq!(preferred_from_setting(None), 300.0);
    assert_eq!(preferred_from_setting(Some(10.0)), 200.0);
    assert_eq!(preferred_from_setting(Some(f64::NAN)), 300.0);
}

#[gpui::test]
async fn choosing_a_row_makes_it_the_active_chat(cx: &mut TestAppContext) {
    /* signed-in fixture; window with MainLayout; sidebar.select("c2"); session.active_chat() == Some("c2");
       sidebar rows: exactly one is_active, and it is c2 */
}

#[gpui::test]
async fn switching_view_changes_the_rows_and_closes_the_open_chat(cx: &mut TestAppContext) {
    /* active chat c1; set_view(View::Unread); active_chat() == None; row ids == ["c1"] (the one with unread) */
}

#[gpui::test]
async fn a_picture_is_fetched_once_and_then_served_from_memory(cx: &mut TestAppContext) {
    /* a PNG under <root>/BeeperTexts; get(url) is None, then Some after until(); a second get is Some at once;
       the fake saw at most one download request for it */
}

#[gpui::test]
async fn the_avatar_cache_keeps_the_two_hundred_most_recently_used(cx: &mut TestAppContext) {
    /* insert 201 decoded images directly; the first inserted is gone, the second remains; touching an entry saves it */
}

#[gpui::test]
async fn dragging_the_splitter_saves_the_width_once(cx: &mut TestAppContext) {
    /* set_sidebar_width three times quickly; after 400 ms settings_get().sidebar_width == the last value */
}
```

Write each sketched test in full, in the style of Task 5's tests.

- [ ] **Step 2: Run.** Expected: FAIL to compile.
- [ ] **Step 3: Implement.**
  - The chat list is `gpui::uniform_list` over the `Vec<ChatRow>` kept by the sidebar. The rows are recomputed when the session notifies. A row is 64 px high (check `.chat-item` in `styles.css` and use its height).
  - A row draws: avatar with network badge, title and time on the first line, flags, preview and unread count on the second. Active and unread rows use the styles of `.chat-item.is-active` and `.is-unread`. Title and preview are single-line with an ellipsis.
  - The avatar is a circle of `hsl(hue, 45%, 40%)` with the initials until a picture is ready. Confirm the saturation and lightness against `.avatar` in `styles.css` and `avatarNode` in `sidebar.js`.
  - The network badge in this stage is a small filled circle with the first letter of the network name. The real glyphs from `network-icons.js` come with stage 6.
  - The header has the view label, account badges and three view chips (Inbox, Unread, Archive). The footer has the live status label and `v{version}`.
  - The splitter drags with the mouse and calls `Session::set_sidebar_width`.
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Commit, push, read CI.**

---

### Task 9: Thread item model

**Files:**
- Create: `crates/app/src/model/thread.rs`

**Interfaces:**
- Consumes: core `Message`, `Chat`, `State::{is_message_hidden, is_message_deleted, self_user_id_for}`, `bridge_placeholder::split_bridge_placeholder`, `rich_text::render`, `send_status::send_state`, `read_receipts::{self_reader_ids, delivery_time, delivery_text}`, `media_kind::media_kind`, `model::format`.
- Produces:
  - `pub enum ThreadItem { Day(String), Message(MessageRow) }`
  - `pub struct MessageRow { id, outgoing: bool, first_of_run: bool, author: Option<String>, initials, hue: u16, reply: Option<ReplyQuote>, body: Body, attachments: Vec<AttachmentRow>, time: String, full_time: String, reactions: Vec<ReactionChip>, meta: Vec<MetaBit>, signature: u64 }`
  - `pub enum Body { Text(RichText), TextWithMissing(RichText), Missing, Deleted, Kind(String), Collapsed(String), None }`
  - `pub struct AttachmentRow { kind: MediaKind, name: String, size: String }`
  - `pub struct ReactionChip { label: String, mine: bool }`
  - `pub enum MetaBit { Edited, Status { state: SendState, label: &'static str }, Seen { text: String, title: String }, Links(String) }`
  - `pub struct ReplyQuote { author: String, text: String }`
  - `items(chat: &Chat, messages: &[Message], state: &State, now: DateTime<FixedOffset>) -> Vec<ThreadItem>`
  - `message_summary(message: &Message) -> String`
  - `subtitle(chat: &Chat) -> String`

Rules, from `thread.js` (`renderAll`, `messageNode`, `collapsedNode`, `messageSummary`, `metaNode`, `reactionsNode`, `attachmentsNode`, `replyQuoteNode`, `chatSubtitle`, `renderableFrom`):
- Messages the user deleted on this device are left out (`renderableFrom`). A `Day` item precedes the first message of each local day, labelled with `day_label`.
- `first_of_run` is true when the previous message has a different sender. `author` is set only for an incoming first-of-run message in a chat that is not `single`: the sender name, else the sender id, else `Unknown`.
- Body, in this order: hidden on this device: `Collapsed(message_summary)`. Deleted by its sender: `Deleted` (drawn as `This message was deleted`). Text after `split_bridge_placeholder` is not empty: `Text`, or `TextWithMissing` when the split says an attachment is missing. No text and missing: `Missing` (drawn as `Attachment could not be downloaded`). No text and no attachments: `Kind("[{type lowercased}]")`, or `Kind("")` when there is no type. Otherwise `None`.
- `message_summary`: trimmed text with runs of whitespace as one space, first 120 UTF-16 units. No text: `Photo` for an image attachment, else the first attachment's file name, else `Attachment`. No attachments: `[{type lowercased}]`, else `Message`.
- Reaction chip label: `{key} {count}` where the key falls back to `reactionKey` then `?`, and the count to the number of user ids then 1. `mine` is `isSelf` when present, else whether the account's own user id is among the user ids.
- Meta bits, in order: `Edited` when there is an edited timestamp. For an outgoing message, a status bit unless there is a seen receipt and the state is sent: pending `\u{23F3} sending\u{2026}`, sent `\u{2713}`, failed `\u{2715} failed`. `Seen` when the receipt text is not empty, with title `Read by them at {full_time of the delivery time}`. `Links` when the message has links, titled with their urls (or titles) joined by `, `.
- `subtitle`: parts joined by ` \u{b7} `: the network, else the account id, else `Beeper`. For a group: `{total} members`, or `Group` when the total is unknown. Otherwise the other participant's phone number when there is one. Then `read-only` when the chat is read-only, and `disappearing ({seconds}s)` when it has a message expiry.
- `signature` is a hash of everything the row draws, so the view can keep a row that did not change.

- [ ] **Step 1: Write the failing tests.** `msg(json)` builds a `Message`. `chat(json)` builds a `Chat`.

```rust
#[test]
fn days_and_runs_are_marked() {
    let c = chat(json!({"id": "g", "type": "group"}));
    let list = [
        msg(json!({"id": "1", "senderID": "a", "senderName": "Ana", "text": "hi", "timestamp": "2026-12-10T22:00:00Z"})),
        msg(json!({"id": "2", "senderID": "a", "senderName": "Ana", "text": "there", "timestamp": "2026-12-10T22:01:00Z"})),
        msg(json!({"id": "3", "senderID": "b", "text": "yo", "timestamp": "2026-12-11T09:00:00Z"})),
        msg(json!({"id": "4", "senderID": "me", "isSender": true, "text": "ok", "timestamp": "2026-12-11T09:01:00Z"})),
    ];
    let got = items(&c, &list, &State::new(), now());
    let shape: Vec<String> = got.iter().map(|i| match i {
        ThreadItem::Day(label) => format!("day:{label}"),
        ThreadItem::Message(m) => format!("{}:{}:{:?}", m.id, m.first_of_run, m.author),
    }).collect();
    assert_eq!(shape, [
        "day:Yesterday", "1:true:Some(\"Ana\")", "2:false:None",
        "day:Today", "3:true:Some(\"b\")", "4:true:None",
    ]);
}

#[test]
fn a_direct_chat_names_nobody() {
    let c = chat(json!({"id": "d", "type": "single"}));
    let list = [msg(json!({"id": "1", "senderID": "a", "senderName": "Ana", "text": "hi", "timestamp": "2026-12-11T09:00:00Z"}))];
    let ThreadItem::Message(row) = &items(&c, &list, &State::new(), now())[1] else { panic!() };
    assert_eq!(row.author, None);
    assert_eq!(row.time, "9:00 AM");
    assert_eq!(row.full_time, "Fri, Dec 11, 9:00 AM");
}

#[test]
fn the_body_follows_the_electron_order() {
    let body = |m: Value, state: &State| {
        let c = chat(json!({"id": "d", "type": "single"}));
        let list = [msg(m)];
        match items(&c, &list, state, now()).pop().unwrap() { ThreadItem::Message(r) => r.body, _ => panic!() }
    };
    let plain = State::new();
    assert!(matches!(body(json!({"id": "1", "text": "hello"}), &plain), Body::Text(_)));
    assert_eq!(body(json!({"id": "1", "text": "gone", "isDeleted": true}), &plain), Body::Deleted);
    assert_eq!(body(json!({"id": "1", "type": "LOCATION"}), &plain), Body::Kind("[location]".into()));
    assert_eq!(body(json!({"id": "1"}), &plain), Body::Kind(String::new()));
    assert_eq!(body(json!({"id": "1", "attachments": [{"id": "a", "fileName": "a.pdf"}]}), &plain), Body::None);
    let mut hidden = State::new();
    hidden.set_message_hidden("1", true);
    assert_eq!(body(json!({"id": "1", "text": "  a\n\n b  "}), &hidden), Body::Collapsed("a b".into()));
}

#[test]
fn a_message_deleted_on_this_device_is_not_listed() {
    let mut state = State::new();
    state.set_message_deleted("1", true);
    let c = chat(json!({"id": "d", "type": "single"}));
    let list = [msg(json!({"id": "1", "text": "x", "timestamp": "2026-12-11T09:00:00Z"}))];
    assert!(items(&c, &list, &state, now()).is_empty());
}

#[test]
fn summaries() {
    assert_eq!(message_summary(&msg(json!({"id": "1", "text": "x".repeat(300)}))).len(), 120);
    assert_eq!(message_summary(&msg(json!({"id": "1", "attachments": [{"id": "a", "type": "img"}]}))), "Photo");
    assert_eq!(message_summary(&msg(json!({"id": "1", "attachments": [{"id": "a", "mimeType": "IMAGE/png"}]}))), "Photo");
    assert_eq!(message_summary(&msg(json!({"id": "1", "attachments": [{"id": "a", "fileName": "a.pdf"}]}))), "a.pdf");
    assert_eq!(message_summary(&msg(json!({"id": "1", "attachments": [{"id": "a"}]}))), "Attachment");
    assert_eq!(message_summary(&msg(json!({"id": "1", "type": "STICKER"}))), "[sticker]");
    assert_eq!(message_summary(&msg(json!({"id": "1"}))), "Message");
}

#[test]
fn meta_bits_for_an_outgoing_message() {
    let bits = |m: Value| {
        let c = chat(json!({"id": "d", "type": "single"}));
        let list = [msg(m)];
        match items(&c, &list, &State::new(), now()).pop().unwrap() { ThreadItem::Message(r) => r.meta, _ => panic!() }
    };
    assert_eq!(bits(json!({"id": "1", "text": "x", "isSender": true})),
        vec![MetaBit::Status { state: SendState::Sent, label: "\u{2713}" }]);
    assert_eq!(bits(json!({"id": "local-1", "text": "x", "isSender": true, "sendStatus": "pending"})),
        vec![MetaBit::Status { state: SendState::Pending, label: "\u{23F3} sending\u{2026}" }]);
    assert_eq!(bits(json!({"id": "local-1", "text": "x", "isSender": true, "sendStatus": "failed"})),
        vec![MetaBit::Status { state: SendState::Failed, label: "\u{2715} failed" }]);
    assert_eq!(bits(json!({"id": "1", "text": "x", "editedTimestamp": "2026-12-11T09:00:00Z"})), vec![MetaBit::Edited]);
    assert!(bits(json!({"id": "1", "text": "x"})).is_empty());
}

#[test]
fn subtitles() {
    assert_eq!(subtitle(&chat(json!({"id": "g", "type": "group", "network": "Signal", "participants": {"total": 7}}))), "Signal \u{b7} 7 members");
    assert_eq!(subtitle(&chat(json!({"id": "g", "type": "group", "accountID": "wa-1"}))), "wa-1 \u{b7} Group");
    assert_eq!(subtitle(&chat(json!({"id": "d", "type": "single", "isReadOnly": true, "messageExpirySeconds": 3600,
        "participants": {"items": [{"id": "me", "isSelf": true}, {"id": "x", "phoneNumber": "+1 555 0100"}]}}))),
        "Beeper \u{b7} +1 555 0100 \u{b7} read-only \u{b7} disappearing (3600s)");
}
```

Add tests, in the same style, for: a seen receipt (build the message the way the core `read_receipts` tests do, and assert the `Seen` bit replaces a sent status); reaction chips (`isSelf`, the user-id fallback, a missing key and count); a reply quote (read `replyQuoteNode` and `quoteIndex` for what text and author it shows, including a quoted message that is not loaded); attachment rows (kind, name `Attachment` when unnamed, size); `TextWithMissing` and `Missing` using a bridge placeholder string from the core `bridge_placeholder` tests; two rows that differ only in a reaction have different signatures.

- [ ] **Step 2: Run.** Expected: FAIL to compile.
- [ ] **Step 3: Implement.** If the message type `sendStatus` values in the tests above are not what `send_status::send_state` reads, use the field and values its own tests use.
- [ ] **Step 4: Run.** Expected: PASS.
- [ ] **Step 5: Commit.**

---

### Task 10: Thread store and view

**Files:**
- Create: `crates/app/src/store/thread.rs`, `crates/app/src/ui/thread.rs`, `crates/app/src/ui/rich_text.rs`
- Modify: `crates/app/src/ui/main_layout.rs`

**Interfaces:**
- Consumes: Tasks 5, 8 and 9; `Service::{history_open, history_page, chats_get, chats_mark_read}`; `focus_read`.
- Produces:
  - `ThreadStore` (entity): `ThreadStore::new(session, backend, cx)`, `open(chat_id: &str, cx)`, `close(cx)`, `load_older(cx)`, `refresh(cx)` (re-reads the open chat in place), `status() -> ThreadStatus`, `items() -> &[ThreadItem]`, `has_more() -> bool`, `chat_id() -> Option<&str>`.
  - `pub enum ThreadStatus { Empty, Loading, Ready, Failed }`
  - `ThreadView::new(store, session, avatars, window, cx)` (a `Render` entity).
  - `ui::rich_text::element(text: &RichText, tokens: &Tokens) -> impl IntoElement`.
  - `Session::open_external(url: &str, cx)`: opens http, https and mailto links with `cx.open_url`; anything else is ignored.

Behaviour, from `openChat`, `loadOlder`, `markRead`, `refreshActiveChat` and `closeThread` in `thread.js`:
- `open`: set the active chat, show cached messages at once if there are any, else status `Loading` (drawn as `Loading messages\u{2026}`). Call `history_open`. On failure with nothing cached: status `Failed`, drawn as `Could not load messages. Beeper may still be indexing this chat.` On success: upsert the messages, status `Ready`, scroll to the newest message, mark the chat read, then call `chats_get` and upsert the chat.
- An answer for a chat that is no longer the open one is dropped.
- Marking read goes through `Service::chats_mark_read` with the newest message id, only when the window is active. Use the core `focus_read` rule for the window-not-active case; read `markRead` for the exact conditions.
- `load_older`: when `has_more` and not already loading, call `history_page` before the oldest loaded message and keep the scroll position on the message that was at the top.
- `close`: no active chat, status `Empty`. Pressing Escape in the thread closes it.

- [ ] **Step 1: Write the failing tests**

```rust
#[gpui::test]
async fn opening_a_chat_loads_its_newest_messages_and_marks_it_read(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (f, session, thread) = opened_app(cx).await; // signed in, chats loaded, stores built
    thread.update(cx, |t, cx| t.open("c1", cx));
    assert_eq!(thread.read_with(cx, |t, _| t.status()), ThreadStatus::Loading);
    until(cx, &thread, |t| t.status() == ThreadStatus::Ready).await;
    thread.read_with(cx, |t, _| {
        let last = t.items().iter().rev().find_map(|i| match i { ThreadItem::Message(m) => Some(m.id.clone()), _ => None });
        assert_eq!(last.as_deref(), Some("m239"));
        assert!(t.has_more());
    });
    until(cx, &session, |_| f.fake.marked_read("c1").is_some()).await;
    assert_eq!(session.read_with(cx, |s, _| s.active_chat().map(str::to_owned)), Some("c1".into()));
}

#[gpui::test]
async fn older_messages_are_added_above_without_losing_the_loaded_ones(cx: &mut TestAppContext) {
    /* open c1; count = message rows; load_older; until count grows; the previously oldest id is still present;
       repeat until has_more() is false; total message rows == 240 */
}

#[gpui::test]
async fn a_slow_answer_for_the_first_chat_is_not_drawn_into_the_second(cx: &mut TestAppContext) {
    /* fake.delay_messages("c1", 300 ms); open c1; open c2 at once; until Ready; wait 500 ms;
       chat_id() == Some("c2") and no item id starts with the c1 message prefix */
}

#[gpui::test]
async fn a_chat_that_cannot_be_read_says_so(cx: &mut TestAppContext) {
    /* fake.fail_messages("c2"); open c2; until status == Failed; items() is empty */
}

#[gpui::test]
async fn closing_the_thread_returns_to_the_empty_state(cx: &mut TestAppContext) {
    /* open c1; until Ready; close; status == Empty; session.active_chat() == None */
}

#[gpui::test]
async fn a_chat_is_not_marked_read_while_the_window_is_in_the_background(cx: &mut TestAppContext) {
    /* session.set_window_active(false); open c1; until Ready; wait 300 ms; fake.marked_read("c1") is None;
       session.set_window_active(true); until marked_read is Some */
}
```

Write the sketched tests in full. The fake already has `requests_to`, `fail_next`, `hang_next` and `refuse_mark_read`. Add `FakeBeeper::marked_read(chat_id) -> Option<String>` (the message id of the newest mark-read request for that chat), `delay_messages(chat_id, Duration)` and `fail_messages(chat_id)` to core, each with a core test first. `Session::set_window_active(bool, cx)` is added here and called by `Shell` from the window's activation observer.

Rich text tests in `ui/rich_text.rs`, on a pure helper `runs(text: &RichText) -> Vec<RunSpec>` with `RunSpec { text, bold, italic, strike, underline, code, link }` and block markers:

```rust
#[test]
fn spans_become_runs_and_blocks_become_lines() {
    let rich = better_beeper_core::rich_text::render("**bold** and https://example.com\n> quoted", None);
    let lines = lines(&rich); // Vec<Line { indent: u8, quote: bool, code: bool, bullet: Option<String>, runs: Vec<RunSpec> }>
    assert!(lines[0].runs.iter().any(|r| r.bold && r.text == "bold"));
    assert!(lines[0].runs.iter().any(|r| r.link.as_deref() == Some("https://example.com")));
    assert!(lines.iter().any(|l| l.quote));
}

#[test]
fn a_very_long_word_is_one_run_that_the_view_may_break_anywhere() {
    let rich = better_beeper_core::rich_text::render(&"x".repeat(5000), None);
    assert_eq!(lines(&rich).len(), 1);
}
```

- [ ] **Step 2: Run.** Expected: FAIL to compile.
- [ ] **Step 3: Implement.**
  - The message list is `gpui::list` with a `ListState` aligned to the bottom. When items change, rows are matched by id and signature and only changed ranges are spliced. Reaching the top calls `load_older`.
  - A message row: incoming on the left with a small avatar on the first row of a run, outgoing on the right. The bubble uses `bubble_in` or `bubble_out`, is at most 72% of the thread width (confirm against `.msg-bubble` in `styles.css`), and wraps long words. The time is inside the bubble. Reactions sit under the text. Meta bits sit under the bubble.
  - An attachment in this stage is a row with a paperclip (`\u{1F4CE}`), the file name and the size, for every kind. Images, GIFs and video are stage 5.
  - `ui::rich_text::element` draws each line as `gpui::StyledText` with runs; links are underlined in the accent colour and open with `Session::open_external`. Code blocks use the monospace font on `bg_elev`.
  - The header shows the avatar, the chat title and `model::thread::subtitle`. The header buttons of the Electron app come with later stages.
- [ ] **Step 4: Run.** Expected: PASS, three runs in a row.
- [ ] **Step 5: Commit, push, read CI.**

---

### Task 11: Live updates

**Files:**
- Create: `crates/app/src/store/live.rs`
- Modify: `crates/app/src/store/session.rs`, `crates/app/src/store/thread.rs`, `crates/app/src/lib.rs`

**Interfaces:**
- Consumes: `ServiceEvent`, `events::{Event, EventStatus}`, `chat_preview::{newest_preview_entry, merge_chat_summary}`, `Service::chats_get`, `State::{upsert_message, upsert_chat, remove_chat, remove_message}`.
- Produces: `live::pump(events: UnboundedReceiver<ServiceEvent>, session: Entity<Session>, thread: Entity<ThreadStore>, cx: &mut App)` (spawns the task that applies events), `Session::live_status() -> EventStatus`, `Session::refresh_chat_summary(chat_id, preview: Option<Message>, cx)`, `Session::refresh_inbox_if_stale(now_ms: i64, cx)` with `INBOX_REFRESH_AGE_MS: i64 = 60_000`.

Behaviour, from `wireEvents`, `refreshChatSummary`, `refreshInboxOnFocus` in `main.js` and `applyMessageEvent`, `onMessageUpserted` in `thread.js`:
- A status event sets `live_status`.
- Ready: re-read the open chat in place (`ThreadStore::refresh`, which keeps the scroll position) and reload the chat list.
- `message.upserted`: apply the frame's entries to the state for that chat, then refresh that chat's summary with the newest entry of the frame as the preview.
- `message.deleted`: re-read that chat's messages if it is the open chat.
- `chat.upserted` and `chat.deleted`: refresh that chat's summary. Read `refreshChatSummary` for what happens when `chats_get` fails for a deleted chat, and match it.
- A frame with no chat id, an unknown type, or entries that are not objects is ignored.
- When the window becomes active and the last inbox refresh is more than 60 seconds old, reload the chat list. Read `refreshInboxOnFocus` for the exact rule.
- A new message in the open chat keeps the view at the bottom only if it was at the bottom. It is marked read only when the window is active.

- [ ] **Step 1: Write the failing tests**

```rust
#[gpui::test]
async fn a_new_message_appears_in_the_open_thread_and_moves_its_chat_up(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (f, session, thread) = live_app(cx).await; // opened_app plus live::pump, live status Ready
    thread.update(cx, |t, cx| t.open("c2", cx));
    until(cx, &thread, |t| t.status() == ThreadStatus::Ready).await;
    f.fake.deliver_message("c2", json!({"id": "new-1", "chatID": "c2", "senderID": "x", "text": "fresh", "timestamp": "2026-12-11T17:59:00Z"}));
    until(cx, &thread, |t| t.items().iter().any(|i| matches!(i, ThreadItem::Message(m) if m.id == "new-1"))).await;
    until(cx, &session, |s| s.state().chat_list().first().is_some_and(|c| c.id == "c2")).await;
    session.read_with(cx, |s, _| {
        let preview = s.state().chat_preview_text(s.state().chat("c2").unwrap());
        assert!(preview.contains("fresh"), "{preview}");
    });
}

#[gpui::test]
async fn a_message_for_a_chat_that_is_not_listed_adds_the_chat(cx: &mut TestAppContext) {
    /* fake.seed_chat c9 after load; deliver_message("c9", ...); until state.chat("c9").is_some() */
}

#[gpui::test]
async fn malformed_frames_are_ignored(cx: &mut TestAppContext) {
    /* push_event for: {"type": "message.upserted"}; {"type": "message.upserted", "chatID": "c1", "entries": [null, 5]};
       {"type": "mystery"}; {}; then deliver a good message and wait for it. The good one arrives; nothing panicked. */
}

#[gpui::test]
async fn the_status_line_follows_the_connection(cx: &mut TestAppContext) {
    /* live_status() == Ready; fake.stop(); until live_status() is Reconnecting or Disconnected;
       model::sidebar::live_label of it is not "live" */
}

#[gpui::test]
async fn coming_back_to_the_window_rereads_a_stale_inbox(cx: &mut TestAppContext) {
    /* rename chat c1 in the fake; refresh_inbox_if_stale(last + 10_000) does nothing (title unchanged after 200 ms);
       refresh_inbox_if_stale(last + 61_000) picks up the new title */
}
```

Write the sketched tests in full. `FakeBeeper::deliver_message` is new: it stores the message with `seed_messages` semantics and pushes the `message.upserted` frame with `push_event`. It gets a core test first.

- [ ] **Step 2: Run.** Expected: FAIL to compile.
- [ ] **Step 3: Implement.** `better_beeper_app::run()` now builds the backend, the session, the thread store and the avatar cache, starts `live::pump`, and calls `session.start`. Closing the last window calls `Service::shutdown` and quits.
- [ ] **Step 4: Run.** Expected: PASS, five runs in a row.
- [ ] **Step 5: Commit, push, read CI.**

---

### Task 12: Checklist, notes and the first release candidate

**Files:**
- Create: `specs/2026-12-11-rust-port-stage-2-checklist.md`
- Modify: `Cargo.toml` (version `2.0.0-rc.1`), `Cargo.lock`, `RUST-RELEASE.md`, `crates/core/README.md`

- [ ] **Step 1: Write the checklist** for Scott to run on Windows with the Electron app installed and Beeper Desktop running. One line per check, each with what to do and what to see:
  1. The app starts beside the Electron app. Its data folder is `%APPDATA%\Better Beeper Rust`. `%APPDATA%\Better Beeper` has no new or changed files.
  2. First launch copies settings and history from the Electron folder (theme and sidebar width carry over).
  3. Connect screen: the pill reports Beeper and its version. "Connect to Beeper" opens the browser and returns signed in.
  4. With Beeper Desktop closed, the app starts on the connect screen and says it cannot reach Beeper.
  5. The chat list matches the Electron app's inbox order, titles, previews, times, unread counts and flags. Unread and Archive views match.
  6. Scrolling a long chat list is smooth.
  7. Opening a chat shows the same messages as the Electron app, newest at the bottom. Scrolling up loads older messages without a jump.
  8. Bold, italic, links, quotes, lists and code draw as in the Electron app. A link opens the browser.
  9. A message sent from a phone appears in the open thread and moves its chat to the top. A message in another chat raises that chat's unread count.
  10. Quitting Beeper Desktop changes the status line from live. Starting it again returns to live and the open chat catches up.
  11. Dragging the splitter resizes the sidebar. The width is kept after a restart.
  12. Memory use after opening five chats, read from Task Manager, beside the Electron app's.

- [ ] **Step 2: Update the notes.** `RUST-RELEASE.md`: the exe name inside the zip and what this build can and cannot do. `crates/core/README.md`: the toolchain version.

- [ ] **Step 3: Set the version to `2.0.0-rc.1`**, run `cargo check`, run all checks, commit, push, read CI. Expected: green. Start "Rust release" by hand with `dry_run` true. Expected: green with the zip attached.

- [ ] **Step 4: Stop and ask Scott** before pushing the tag `rust-v2.0.0-rc.1`. Pushing the tag publishes a pre-release.
