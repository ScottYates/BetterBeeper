# Rust version: build and release

The Rust version (Better Beeper Rust) is built and released apart from the
Electron app. The two share the repository and the `main` branch. They do not
share tags, releases or tooling.

| | Electron app | Rust version |
|---|---|---|
| Version | `package.json` | `Cargo.toml` (`workspace.package.version`) |
| Tag | `v1.39.3` | `rust-v2.0.0-rc.1` |
| Built by | `npm run release` on a Windows machine | GitHub Actions |
| Release | normal release, marked latest | pre-release, never latest |
| Asset | `Better Beeper-<version>-x64-setup.exe` | `Better Beeper Rust-<version>-x64-portable.zip` |

## Build

`.github/workflows/rust-build.yml` runs on every push to `main` and every
pull request that touches `crates/`, `Cargo.toml`, `Cargo.lock` or
`rust-toolchain.toml`. It can also be started by hand from the Actions tab.

It runs on Windows and on Linux:

- `cargo fmt --all --check` (Linux only)
- `cargo clippy --workspace --all-targets --locked -- -D warnings`
- `cargo test --workspace --locked`

The same commands work on a local machine. The toolchain version and its
components come from `rust-toolchain.toml`.

## Release

`.github/workflows/rust-release.yml` runs when a tag named `rust-v<version>`
is pushed. To cut one:

1. Set `version` under `[workspace.package]` in `Cargo.toml`, for example
   `2.0.0-rc.1`.
2. Run `cargo check` so `Cargo.lock` picks up the version, then commit both
   files and push.
3. Tag that commit and push the tag:

   ```
   git tag rust-v2.0.0-rc.1
   git push origin rust-v2.0.0-rc.1
   ```

The workflow then:

1. Stops if the tag and the `Cargo.toml` version differ, or if the version is
   not a pre-release version.
2. Runs the lints and the tests on Windows.
3. Builds the `better-beeper-app` package in release mode.
4. Zips the exe as `Better Beeper Rust.exe` and writes a `.sha256` file beside the zip.
5. Publishes a GitHub pre-release named `Better Beeper Rust <version>` with
   both files attached.

Starting the workflow by hand from the Actions tab does steps 1 to 4 and
keeps the zip with the run. It publishes nothing unless "Publish" is ticked.

With "Publish" ticked, and only when started from `main`, the workflow also
creates the tag `rust-v<version>` on the commit it built and publishes the
pre-release. No tag has to be pushed. It stops if that tag already exists,
so the version in `Cargo.toml` has to be raised for each release.

## What the current build does

Stage 2 of the port: sign-in, the chat list, a read-only thread, and live
updates. `specs/2026-12-11-rust-port-stage-2-checklist.md` lists what to
check on Windows and what is not built yet.

`cargo run -p better-beeper-app --example demo` runs the window on made-up
data with no Beeper Desktop. The "Rust screenshots" workflow runs that demo
on a Windows runner and keeps pictures of the window.

## Current limits

- The asset is a portable zip. The installer
  (`Better Beeper Rust-<version>-x64-setup.exe`) comes with stage 8.
- Rust pre-releases are not pruned. Delete old ones by hand on the Releases
  page when they are no longer wanted.

## What keeps the two apart

- A Rust release is always a pre-release and is never marked latest. The
  Electron updater reads `releases/latest`, so it is never offered one.
- `tools/release.js` and `tools/released-check.js` read only tags that match
  `v[0-9]*`, so a `rust-v` tag does not change the Electron version history.
- `tools/prune.js` and the release count in `tools/released-check.js` look
  only at `v` releases. Pruning never deletes a Rust pre-release.
- `check:released` still counts every commit on `main`, including commits
  that only touch Rust files. Those pushes need an Electron release like any
  other push.
