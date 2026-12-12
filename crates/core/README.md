# better-beeper-core

Better Beeper without the interface. This crate is stage 1 of the Rust port
described in `specs/2026-12-11-rust-gpui-port-design.md`. It holds the Beeper
REST and WebSocket clients, sign-in, the token store, the local message
history and its sync, the media store, settings, application state, and the
rules the interface applies. It has no dependency on a UI crate.

The interface calls one type, `bb_core::Service`. Its methods replace the IPC
channels of the Electron app. Events from Beeper and from the history sync
arrive on the receiver `Service::start` returns.

## Build and test

```
cargo test -p better-beeper-core
cargo clippy -p better-beeper-core --all-targets -- -D warnings
```

The tests need no Beeper Desktop. `bb_core::testing::FakeBeeper` is a server
that runs inside the test process and answers the REST, OAuth, WebSocket and
MCP paths from data a test seeds. Another crate can use it by enabling the
`test-support` feature.

`tests/fixtures/history-js.db` is a history database written by the Electron
app's own `src/main/message-store.js`. A test opens a copy of it, to prove
that a database written by either app reads in the other.

## Data folders

While the Rust app runs beside the Electron app it keeps its files in
`%APPDATA%\Better Beeper Rust`. On first launch it copies `settings.json` and
`history.db` from `%APPDATA%\Better Beeper`, once, and from then on reads
stored media from the Electron app's `history-media` folder without writing
to it. Nothing in the Electron app's folder is created, changed or removed.
The token is not copied: the Electron app's `auth.json` is encrypted to that
program.

## What has not been run

- Nothing has been run on Windows. The crate and its tests compile and pass
  clippy for `x86_64-pc-windows-gnu`. The release target is
  `x86_64-pc-windows-msvc`, which has not been compiled.
- The DPAPI code in `src/token_store.rs` is behind `#[cfg(windows)]` and has
  only been compiled. Its test, `the_systems_own_protection_round_trips_when_there_is_any`,
  exercises it when the suite is run on Windows.
- Nothing has been run against a real Beeper Desktop. Every network test
  talks to the fake server, which was written from the JavaScript client and
  not from Beeper's own behaviour.

## Checking the Windows build from Linux

`cargo check` does not link, so it needs only a C compiler for the build
scripts of the bundled SQLite and of `ring`. Zig serves as one:

```
pip install ziglang
rustup target add x86_64-pc-windows-gnu
CC_x86_64_pc_windows_gnu=<wrapper around "python3 -m ziglang cc -target x86_64-windows-gnu"> \
AR_x86_64_pc_windows_gnu=<wrapper around "python3 -m ziglang ar"> \
cargo clippy -p better-beeper-core --all-targets --target x86_64-pc-windows-gnu -- -D warnings
```

The C compiler wrapper has to drop any `--target=` argument the build scripts
pass, because zig does not accept Rust's target names.
