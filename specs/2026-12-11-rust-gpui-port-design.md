# Rust and GPUI port: design

Date: 2026-12-11. Baseline: Better Beeper 1.39.3 (commit 49bf57b).

## Intent

Better Beeper is an Electron app. Scott wants it rebuilt in Rust for a much
smaller memory footprint and faster execution. The interface is drawn with
GPUI (https://gpui.rs). No web engine is used anywhere: no Chromium, no
system webview.

The Rust app does everything 1.39.3 does. A user who updates from 1.39.3
keeps their settings, pins, message history and stored media.

## Goals

- Every feature in the README "Features" section works in the Rust app.
- Every behaviour in the README sections "Matching Beeper's behaviour" and
  "Behaviours that are easy to break" holds, and has a test.
- The Rust app reads the existing data folder in place.
- Until Scott says the port is feature complete, the Rust app installs
  beside the Electron app and neither disturbs the other.
- After that, an installed 1.39.x updates to the Rust build through its own
  updater.
- Memory use and start time are measured against 1.39.3 on the same machine
  and account, and the numbers are recorded in the README.

## Non-goals

- New features. Anything not in 1.39.3 waits until parity is reached.
- Pixel-identical rendering. Layout, colours, sizes and behaviour match.
  Glyph rasterisation and font hinting are GPUI's and will differ slightly
  from Chromium's.
- Video and audio playback inside the app. Scott decided these open in the
  system player.
- Keeping the Chrome DevTools helpers in `tools/` (cdp.js, click.js,
  wheel.js, drag.js, hover.js, press-key.js). There is no Chromium to drive.

## Anti-goals

- A webview for any part of the interface, including sign-in.
- A decoder stack (ffmpeg, GStreamer) pulled in for media. It would cost
  much of the memory this port is for.
- A change to the stored data that 1.39.3 cannot read, made before the
  Electron app is retired.
- A rebuild of the thread on every incoming event. This was the largest
  class of bug in the Electron app and the Rust app must not repeat it.

## Constraints

- GPUI is the official `gpui` crate, 0.3.0, published by Zed Industries on
  2026-12-09, with `gpui_platform` 0.3.0.
- The component library is Longbridge's gpui-component. Its published
  release, 0.13.0, builds on `gpui-pre`, which is the library author's own
  snapshot of GPUI. Its `main` branch builds on the official `gpui` 0.3.0.
  The port depends on the git repository pinned to a commit (1bc793c or
  later) and moves to the first published release that targets official
  GPUI. No fork of GPUI is used.
- Beeper Desktop's API is unchanged: REST and WebSocket on
  `http://localhost:23373`, MCP at `/v0/mcp`, OAuth 2.0 with PKCE and
  dynamic client registration.
- Windows x64 is the primary target. It is the platform the installer,
  updater, badge and flash code exist for. The code also builds on Linux
  and macOS, with the Windows-only features compiled out, as today.
- The development workspace for this port is Linux with no Beeper Desktop.
  Windows-specific behaviour can be compiled there but only run on Scott's
  machine.
- Repository rules stay: ASCII in markdown and comments, no screenshots
  with real data, commits authored by Scott with no attribution lines.

## Approaches

Three were considered. Scott picked the first.

1. **GPUI with gpui-component (picked).** GPUI does windows, layout, text
   and rendering. gpui-component supplies text inputs, virtualised lists,
   menus, dialogs and tooltips. Custom elements are written only for what
   is specific to this app. Cost: one more dependency that must be pinned
   to the GPUI version. Reason: the multi-line composer (IME, selection,
   undo, clipboard) is the hardest control in the app, and the library has
   one in production use.
2. **GPUI alone.** Every control built from `div` and text primitives.
   Smallest binary. Rejected because it means writing a text editor,
   scrollbars and menus before any Beeper feature exists.
3. **A GPUI fork** (gpui-ce, gpui-fast and others). Rejected because Scott
   named gpui.rs and upstream now publishes its own releases.

Decided by Scott:

- Video and audio attachments open in the system player.
- No web content of any kind.
- The Rust app runs side by side with the Electron app until Scott says it
  is feature complete.

## Structure

A Cargo workspace at the repository root, on a `rust-port` branch. The
Electron sources stay in `src/` until parity is signed off, then are removed
in one commit.

```
Cargo.toml                workspace
crates/
  core/                   no UI, no GPUI. Unit-tested on any platform.
  app/                    the GPUI application (binary: Better Beeper.exe)
  update-helper/          the update handoff helper (replaces the .NET one)
  xtask/                  build, icon, installer, release, prune
installer/                NSIS script and includes
```

### core

`core` holds everything that is in `src/main/` today plus the pure logic
that lives in the renderer. It has no dependency on GPUI, so it is tested
without a window.

| Today | In `core` |
| --- | --- |
| config.js | `config`: endpoints, OAuth constants, page sizes, timeouts |
| beeper-client.js | `client`: REST client (reqwest) |
| beeper-ws.js | `events`: WebSocket stream with backoff (tokio-tungstenite) |
| mcp-client.js | `mcp`: MCP client over streamable HTTP, tool listing |
| auth.js | `auth`: PKCE, client registration, loopback redirect |
| token-store.js | `token_store`: token at rest, DPAPI on Windows |
| settings.js | `settings`: same file, same keys, same retired-key list |
| message-store.js | `history::store`: SQLite with FTS5 (rusqlite, bundled) |
| history-sync.js | `history::sync`: background walk and job queue |
| media-store.js, media-path.js, asset-source.js | `media` |
| participant-numbers.js | `participants::numbers`: read-only on Beeper's store |
| chat-titles.js, notify.js, proxy-config.js, window-bounds.js | same names |
| updater.js | `updater`: release check, version compare, download, handoff |
| renderer state.js | `state`: chats, messages, optimistic sends, pins, archive |
| renderer pure modules | `chat_filter`, `chat_preview`, `read_receipts`, `send_status`, `share_queue`, `composer_edit_rules`, `entities`, `bridge_placeholder`, `mark_all_read`, `media_kind`, `participants`, `search_nav`, `unread`, `thread_window` |
| message HTML sanitizer | `rich_text`: parse message HTML into a styled-run model |

The 61 IPC channels disappear. `core` exposes a `Service` type with one
async method per former channel, returning `Result<T, Error>`. Events from
the WebSocket and the history jobs arrive on a channel the app subscribes
to.

`core` runs its network and disk work on a tokio runtime that it owns. The
app calls into it from GPUI tasks and applies results on the main thread.

### app

One GPUI application with three window types: the main window, the image
viewer, and the search results window.

| Today | In `app` |
| --- | --- |
| index.html, styles.css | `theme` (tokens, dark and light, text scale) and view layout |
| sidebar.js, inbox-chats.js, chat-list-refresh.js | `sidebar` view on a virtualised list |
| thread.js, thread-search.js, search-highlight.js | `thread` view |
| composer-edit.js, share.js, download.js | `composer`, `share`, `download` |
| modals.js | `modals`: settings, new chat, people, share picker, about |
| jobs.js, updates.js | `jobs` panel, `updates` prompt and progress |
| gif-player.js | `gif`: decode with the `image` crate, draw frames, three plays then stop |
| network-icons.js | `network_icons`: the same SVG paths, drawn by GPUI |
| viewer.html, viewer.js | `viewer` window: zoom, pan, fit, always on top |
| search-results.html, search-results.js | `search_results` window |
| context-menu.js, spell-context.js | `context_menu`, `spell` |
| badge.js, flash.js, main.js notifications | `platform::windows` |

## What replaces Chromium

- **Message HTML.** Today a DOM allowlist sanitizer. In Rust, `rich_text`
  parses with html5ever and keeps only the allowed constructs (emphasis,
  links, lists, code, quotes, line breaks). The thread draws the result as
  styled text. Nothing is ever executed, so injection is not possible by
  construction. The existing rich-text check cases become unit tests.
- **GIF playback.** Frames are decoded once and cached per image. A thread
  redraw does not restart playback because playback state lives in the
  model. Three plays, then the first frame. Play and pause in the
  right-click menu. The viewer loops while open.
- **Local media.** No `beeper-file://` protocol. Images load from disk
  through `media`, which keeps the same allowed-roots check.
- **Spellcheck.** The Windows spellcheck API (`ISpellChecker`) supplies
  squiggles and suggestions for the composer. Other platforms get none
  until a later release.
- **Token encryption.** DPAPI directly on Windows; the OS keyring
  elsewhere. Electron's `safeStorage` blob cannot be read by another
  program, so the user approves the connection in Beeper once after the
  switch. This is the same thing that happened at the rename.
- **Sign-in.** The consent page opens in the default browser and returns
  to the loopback listener. "Use a token instead" stays.
- **Video and audio.** Shown as a file row with a play button that opens
  the system player on the stored copy.
- **Notifications, badge, flash.** Windows toast notifications under the
  same AppUserModelID (`com.yates.better-beeper`), `ITaskbarList3` overlay
  for the badge, `FlashWindowEx` for the flash.
- **Clipboard images.** Copy and paste of real bitmaps through GPUI's
  clipboard, with a Windows fallback if GPUI's image support falls short.
- **Text scale.** GPUI's rem size, set before the first frame.

## Side by side, then in place

Until Scott says the port is feature complete, the Rust app is a separate
program:

- Product name `Better Beeper Rust`, executable `Better Beeper Rust.exe`,
  AppUserModelID `com.yates.better-beeper-rust`, its own install folder,
  shortcuts and taskbar identity.
- Its own data folder, `%APPDATA%\Better Beeper Rust`. On first launch it
  copies `settings.json` and `history.db` from `%APPDATA%\Better Beeper` if
  they exist, and reads stored media from the Electron app's
  `history-media` folder without writing to it. New media goes in its own
  folder. The Electron app's files are never modified.
- Its own OAuth client registration and token, so signing in to one app
  does not sign the other out.
- Its builds are published as GitHub pre-releases with the asset name
  `Better Beeper Rust-<version>-x64-setup.exe`. The Electron updater reads
  `releases/latest`, which skips pre-releases, and matches on its own asset
  name, so 1.39.x is never offered a Rust build. The Rust updater reads the
  release list and takes only its own assets.
- Versions are 2.0.0-rc.N.

When Scott says it is feature complete, one release switches the names,
the app id and the data folder to the Electron app's, as described in the
two sections below. That switch is its own piece of work with its own
check on Windows.

## Data

After the switch, the data folder is `%APPDATA%\Better Beeper`.

- `settings.json`: same keys and defaults, atomic write, unknown keys kept.
- `history.db`: same schema (version 1), same FTS5 table and triggers.
- `history-media/`: same content-addressed layout.
- `auth.json`: rewritten in a new format on first sign-in.
- Update marker, result and trace files: same names.

## Installer and updates

- NSIS stays. The script is written by hand, because electron-builder
  generated the old one. It keeps the install location, shortcut name,
  AppUserModelID and install-over-the-top behaviour so the taskbar pin
  survives.
- After the switch, the release asset takes the name
  `Better Beeper-<version>-x64-setup.exe` so an installed 1.39.x finds it.
  That release is 2.0.0.
- The update helper is rewritten in Rust as a windowless executable with
  the same result codes, job-object handling, status window and Stop
  button. .NET is no longer needed to build or run.
- `xtask` replaces `tools/release.js`, `dist.js`, `build-icon.js`,
  `prune.js` and `install-update.js`.

## Testing

- Every plain-node check (`*.mjs` and the node-only `*.js` checks) becomes
  a `core` unit test with the same cases.
- Every Electron-driven check becomes a GPUI test using GPUI's test
  support, which runs views without a real window. Where a check measures
  layout, the test reads element bounds.
- A fake Beeper server (REST, WebSocket, OAuth) runs in-process for
  integration tests of `core`.
- The redproof scripts prove a check fails when the code is broken. Each
  is kept only where the test it guards is not obviously sensitive to the
  rule. This is a call made per check during planning.
- Windows-only code is compile-checked in the Linux workspace and run on
  Scott's machine against a written checklist.

## Order of work

Each stage ends with something that runs.

1. `core`: config, settings, client, events, auth, token store, history
   store and sync, media, state and the pure modules, with their tests.
2. Main window: connect screen, sidebar, thread (read-only), live updates.
3. Composer: send, edit, delete, react, reply, attach, paste, share.
4. Search: sidebar search, chat filter, thread search, results window.
5. Media: images, GIF player, viewer, download, video and audio rows.
6. Settings, people, new chat, jobs panel, MCP tools, tooltips, menus.
7. Windows integration: notifications, badge, flash, spellcheck, bounds.
8. Updater, helper, installer, xtask, release.
9. Parity audit against the README and the check list, and the
   measurements. Side-by-side release candidates go to Scott from stage 2
   onward.
10. On Scott's word: the switch to in place, then removal of the Electron
   sources.

## Calls made here, for Scott to check

- Same repository, `rust-port` branch, Electron sources kept until sign-off.
- Side-by-side builds are 2.0.0-rc.N pre-releases; the in-place release is 2.0.0.
- Side-by-side name is `Better Beeper Rust`, with its own data folder seeded by copy.
- gpui-component from git, pinned, until a release targets official GPUI.
- Spellcheck on Windows only at first.
- Redproof scripts ported selectively.
- The DevTools-based dev helpers are dropped.
- Linux and macOS keep building but are not release targets, as today.

## Approved changes to this design

Scott approved these on 2026-12-11, after stage 1:

- Off Windows the sign-in token is kept in an owner-only file, not in the OS
  keyring. Windows uses DPAPI.
- Message HTML is read by a small reader written for the app, not html5ever.
- Receipt times are formatted en-US and people sort by lowercased name.
- The work is on `main`. Rust releases are tagged `rust-v<version>` and built
  by GitHub Actions. See `RUST-RELEASE.md`.

## Risks

- GPUI 0.3.0 is two days old. An API gap may need a workaround or an
  upstream fix. The first task of stage 2 is a small window that exercises
  the list, the multi-line input, an image and a second always-on-top
  window, to find such gaps early.
- GPUI has no built-in text selection across separate elements. Selecting
  text within one bubble is needed for parity; this needs a custom
  element if the library's text view does not cover it.
- The hand-written NSIS script must match what electron-builder produced
  closely enough that the over-the-top install keeps the pin. This can
  only be verified on Windows.
- Nothing Windows-specific can be run in the development workspace.

## Left to the builder

Crate choices inside `core` where this document names none, internal
module boundaries inside `app`, and the test layout.
