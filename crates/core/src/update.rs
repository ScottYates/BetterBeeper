//! Finding a newer build of the Rust version.
//!
//! Builds are published as GitHub pre-releases tagged `rust-v<version>`,
//! beside the Electron app's releases (`v<version>`) in the same repository.
//! A check reads the list of releases and picks the newest Rust build that
//! is newer than this one.
//!
//! A release carries an installer and the bare program, each with a
//! `.sha256` file. An installed copy updates itself with the installer and
//! a portable copy with the program. A download is kept only when it
//! matches its checksum.

use std::path::{Path, PathBuf};
use std::time::Duration;

use futures::StreamExt;
use semver::Version;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::{Error, Result};

pub const RELEASES_API: &str =
    "https://api.github.com/repos/ScottYates/BetterBeeper/releases?per_page=50";
/// Where a person can see every build.
pub const RELEASES_PAGE: &str = "https://github.com/ScottYates/BetterBeeper/releases";
/// Where this project's release files are served from. A file from any
/// other address is not downloaded.
pub const DOWNLOADS: &str = "https://github.com/ScottYates/BetterBeeper/releases/download/";
pub const TAG_PREFIX: &str = "rust-v";
/// The file the installer leaves beside the program.
pub const UNINSTALLER: &str = "Uninstall Better Beeper Rust.exe";
/// How long a download may take.
pub const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// No release file is near this size.
const LARGEST_DOWNLOAD: u64 = 500 * 1024 * 1024;
/// How long a check may take.
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
/// How often the automatic check runs.
pub const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// A published build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub tag: String,
    /// The release's page on GitHub.
    pub page_url: String,
    /// The installer, when the release has one with its checksum.
    pub setup: Option<Download>,
    /// The bare program, when the release has one with its checksum.
    pub program: Option<Download>,
}

impl Release {
    /// The file that updates a copy of this kind.
    pub fn download(&self, copy: Copy) -> Option<&Download> {
        match copy {
            Copy::Installed => self.setup.as_ref(),
            Copy::Portable => self.program.as_ref(),
        }
    }
}

/// A release file and where its checksum is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Download {
    pub name: String,
    pub url: String,
    pub checksum_url: String,
    /// In bytes, as the release says. 0 when it does not say.
    pub size: u64,
}

/// How this copy of the app got onto the machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Copy {
    /// Put there by the installer, which is also what updates it.
    Installed,
    /// Unzipped somewhere. The program file itself is replaced.
    Portable,
}

impl Copy {
    /// The kind of copy the program at `exe` is.
    pub fn of(exe: &Path) -> Copy {
        match exe.parent() {
            Some(dir) if dir.join(UNINSTALLER).is_file() => Copy::Installed,
            _ => Copy::Portable,
        }
    }
}

/// The release file whose name ends with `ending`, with its checksum.
fn download_named(assets: &[Value], ending: &str, downloads: &str) -> Option<Download> {
    let safe = |name: &str| {
        name.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    let ours = |asset: &Value| {
        text(asset, "browser_download_url")
            // Nothing that could climb out of the folder the address
            // starts in once it is read as an address.
            .filter(|url| {
                url.starts_with(downloads)
                    && !url.contains("..")
                    && !url.contains(['\\', '%', '?', '#', '@'])
            })
            .map(str::to_owned)
    };
    let file = assets
        .iter()
        .find(|asset| text(asset, "name").is_some_and(|name| name.ends_with(ending)))?;
    let name = text(file, "name").filter(|name| safe(name))?;
    let sum_name = format!("{name}.sha256");
    let sum = assets
        .iter()
        .find(|asset| text(asset, "name") == Some(sum_name.as_str()))?;
    Some(Download {
        name: name.to_owned(),
        url: ours(file)?,
        checksum_url: ours(sum)?,
        size: file.get("size").and_then(Value::as_u64).unwrap_or(0),
    })
}

/// The checksum a `.sha256` file holds: its first word, 64 hex digits.
pub fn checksum_in(text: &str) -> Option<String> {
    let word = text.split_whitespace().next()?;
    (word.len() == 64 && word.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| word.to_ascii_lowercase())
}

/// Downloads a release file into `dir` and checks it against its
/// checksum. `progress` is told the bytes written and the bytes expected.
/// A file that does not match is deleted.
pub async fn fetch(
    download: &Download,
    dir: &Path,
    progress: impl Fn(u64, u64),
) -> Result<PathBuf> {
    let failed = |what: String| Error::other(format!("The update was not installed: {what}"));
    let client = reqwest::Client::builder()
        .connect_timeout(CHECK_TIMEOUT)
        .timeout(DOWNLOAD_TIMEOUT)
        // GitHub sends a release file on to another of its hosts. No
        // step of that may leave https.
        .https_only(download.url.starts_with("https://"))
        .user_agent(concat!("better-beeper-rust/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|err| failed(err.to_string()))?;
    let get = |url: String| {
        let client = client.clone();
        async move {
            let response = client
                .get(&url)
                .send()
                .await
                .map_err(|err| failed(err.to_string()))?;
            if !response.status().is_success() {
                return Err(failed(format!(
                    "GitHub answered {}",
                    response.status().as_u16()
                )));
            }
            Ok(response)
        }
    };

    // The checksum first: without one nothing is downloaded.
    let mut sums = Vec::new();
    let mut body = get(download.checksum_url.clone()).await?.bytes_stream();
    while let Some(chunk) = body.next().await {
        sums.extend_from_slice(&chunk.map_err(|err| failed(err.to_string()))?);
        if sums.len() > 4096 {
            break;
        }
    }
    drop(body);
    let wanted = (sums.len() <= 4096)
        .then(|| String::from_utf8_lossy(&sums).into_owned())
        .and_then(|text| checksum_in(&text))
        .ok_or_else(|| failed("its checksum could not be read.".to_owned()))?;

    let response = get(download.url.clone()).await?;
    let total = match download.size {
        0 => response.content_length().unwrap_or(0),
        size => size,
    };
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|err| failed(err.to_string()))?;
    // A name of its own, so that two downloads of one file do not write
    // into each other.
    static PARTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let part = dir.join(format!(
        "{}.{}-{}.part",
        download.name,
        std::process::id(),
        PARTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let written = async {
        let mut file = tokio::fs::File::create(&part)
            .await
            .map_err(|err| failed(err.to_string()))?;
        let mut hash = Sha256::new();
        let mut done = 0u64;
        progress(0, total);
        let mut body = response.bytes_stream();
        while let Some(chunk) = body.next().await {
            let chunk = chunk.map_err(|err| failed(err.to_string()))?;
            done += chunk.len() as u64;
            if done > LARGEST_DOWNLOAD {
                return Err(failed(
                    "the download is larger than any release.".to_owned(),
                ));
            }
            hash.update(&chunk);
            file.write_all(&chunk)
                .await
                .map_err(|err| failed(err.to_string()))?;
            progress(done, total.max(done));
        }
        file.flush().await.map_err(|err| failed(err.to_string()))?;
        let got = hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        if got != wanted {
            return Err(failed(
                "the download does not match its checksum.".to_owned(),
            ));
        }
        Ok(())
    }
    .await;
    if let Err(error) = written {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(error);
    }
    let kept = dir.join(&download.name);
    let _ = tokio::fs::remove_file(&kept).await;
    tokio::fs::rename(&part, &kept)
        .await
        .map_err(|err| failed(err.to_string()))?;
    Ok(kept)
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

/// The newest Rust build in GitHub's list that is newer than `current`.
/// Drafts, the Electron app's releases and tags that are not versions are
/// passed over.
pub fn newest_rust_release(releases: &Value, current: &str) -> Option<Release> {
    newest_rust_release_from(releases, current, DOWNLOADS)
}

/// As `newest_rust_release`, taking release files only from addresses
/// that start with `downloads`.
pub fn newest_rust_release_from(
    releases: &Value,
    current: &str,
    downloads: &str,
) -> Option<Release> {
    let current = Version::parse(current).ok()?;
    releases
        .as_array()?
        .iter()
        .filter(|release| release.get("draft").and_then(Value::as_bool) != Some(true))
        .filter_map(|release| {
            let tag = text(release, "tag_name")?;
            let version = Version::parse(tag.strip_prefix(TAG_PREFIX)?).ok()?;
            Some((version, tag, release))
        })
        .filter(|(version, _, _)| *version > current)
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(version, tag, release)| {
            let assets = release
                .get("assets")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default();
            Release {
                version: version.to_string(),
                tag: tag.to_owned(),
                // Only this project's own release pages are handed on
                // to be opened, whatever the list says.
                page_url: text(release, "html_url")
                    .filter(|url| url.starts_with(&format!("{RELEASES_PAGE}/")))
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("{RELEASES_PAGE}/tag/{tag}")),
                setup: download_named(assets, "-x64-setup.exe", downloads),
                program: download_named(assets, "-x64.exe", downloads),
            }
        })
}

/// Asks GitHub whether there is a newer Rust build than `current`.
pub async fn check(current: &str) -> Result<Option<Release>> {
    check_at(RELEASES_API, current).await
}

/// As `check`, reading the list of releases from `url`.
pub async fn check_at(url: &str, current: &str) -> Result<Option<Release>> {
    check_from(url, DOWNLOADS, current).await
}

/// As `check_at`, taking release files only from addresses that start
/// with `downloads`.
pub async fn check_from(url: &str, downloads: &str, current: &str) -> Result<Option<Release>> {
    let failed = |what: String| Error::other(format!("Could not check for updates: {what}"));
    let client = reqwest::Client::builder()
        .timeout(CHECK_TIMEOUT)
        .user_agent(concat!("better-beeper-rust/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|err| failed(err.to_string()))?;
    let response = client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|err| failed(err.to_string()))?;
    if !response.status().is_success() {
        return Err(failed(format!(
            "GitHub answered {}",
            response.status().as_u16()
        )));
    }
    let releases: Value = response
        .json()
        .await
        .map_err(|err| failed(err.to_string()))?;
    Ok(newest_rust_release_from(&releases, current, downloads))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn list() -> Value {
        json!([
            {"tag_name": "v1.40.0", "html_url": "https://example.test/electron", "prerelease": false},
            {"tag_name": "rust-v2.0.0-rc.2", "html_url": "https://example.test/rc2", "prerelease": true,
             "assets": [
                {"name": "x.zip.sha256", "browser_download_url": "https://example.test/rc2.sha"},
                {"name": "x.zip", "browser_download_url": "https://example.test/rc2.zip"}]},
            {"tag_name": "rust-v2.0.0-rc.10", "html_url": "https://example.test/rc10", "prerelease": true},
            {"tag_name": "rust-v2.0.0-rc.1", "html_url": "https://example.test/rc1", "prerelease": true},
            {"tag_name": "rust-v9.9.9", "draft": true},
            {"tag_name": "rust-vnext"},
            {"tag_name": 7},
            null,
        ])
    }

    #[test]
    fn the_newest_rust_build_is_found_among_the_electron_releases() {
        let found = newest_rust_release(&list(), "2.0.0-rc.1").unwrap();
        // rc.10 is newer than rc.2: the numbers are compared as numbers.
        assert_eq!(found.version, "2.0.0-rc.10");
        assert_eq!(found.tag, "rust-v2.0.0-rc.10");
        assert_eq!(
            found.page_url,
            format!("{RELEASES_PAGE}/tag/rust-v2.0.0-rc.10")
        );
        assert_eq!(found.setup, None);
        assert_eq!(found.program, None);
    }

    #[test]
    fn a_build_that_is_current_or_newer_finds_nothing() {
        assert_eq!(newest_rust_release(&list(), "2.0.0-rc.10"), None);
        assert_eq!(newest_rust_release(&list(), "2.0.0"), None);
        assert_eq!(newest_rust_release(&list(), "3.1.0"), None);
    }

    #[test]
    fn a_release_is_newer_than_its_candidates_and_brings_its_download() {
        let at = |name: &str| format!("{DOWNLOADS}rust-v2.0.0/{name}");
        let asset = |name: &str, size: u64| json!({"name": name, "size": size, "browser_download_url": at(name)});
        let releases = json!([
            {"tag_name": "rust-v2.0.0-rc.3", "html_url": "https://example.test/rc3"},
            {"tag_name": "rust-v2.0.0", "assets": [
                asset("Better.Beeper.Rust-2.0.0-x64-portable.zip", 9),
                asset("Better.Beeper.Rust-2.0.0-x64-portable.zip.sha256", 1),
                asset("Better.Beeper.Rust-2.0.0-x64-setup.exe.sha256", 111),
                asset("Better.Beeper.Rust-2.0.0-x64-setup.exe", 7_800_000),
                asset("Better.Beeper.Rust-2.0.0-x64.exe", 25_000_000),
                asset("Better.Beeper.Rust-2.0.0-x64.exe.sha256", 105)]},
        ]);
        let found = newest_rust_release(&releases, "2.0.0-rc.3").unwrap();
        assert_eq!(found.version, "2.0.0");
        assert_eq!(
            found.setup,
            Some(Download {
                name: "Better.Beeper.Rust-2.0.0-x64-setup.exe".to_owned(),
                url: at("Better.Beeper.Rust-2.0.0-x64-setup.exe"),
                checksum_url: at("Better.Beeper.Rust-2.0.0-x64-setup.exe.sha256"),
                size: 7_800_000,
            })
        );
        let program = found.program.clone().unwrap();
        assert_eq!(program.name, "Better.Beeper.Rust-2.0.0-x64.exe");
        assert_eq!(program.size, 25_000_000);
        assert_eq!(found.page_url, format!("{RELEASES_PAGE}/tag/rust-v2.0.0"));
        assert_eq!(found.download(Copy::Installed), found.setup.as_ref());
        assert_eq!(found.download(Copy::Portable), found.program.as_ref());
    }

    #[test]
    fn a_download_needs_its_checksum_and_this_projects_address() {
        let at = |name: &str| format!("{DOWNLOADS}rust-v2.0.0/{name}");
        // No checksum file beside the installer.
        let bare = json!([{"tag_name": "rust-v2.0.0", "assets": [
            {"name": "A-x64-setup.exe", "browser_download_url": at("A-x64-setup.exe")}]}]);
        assert_eq!(newest_rust_release(&bare, "1.0.0").unwrap().setup, None);
        // Files that are served from somewhere else.
        let elsewhere = json!([{"tag_name": "rust-v2.0.0", "assets": [
            {"name": "A-x64-setup.exe", "browser_download_url": "https://example.test/A-x64-setup.exe"},
            {"name": "A-x64-setup.exe.sha256", "browser_download_url": at("A-x64-setup.exe.sha256")},
            {"name": "A-x64.exe", "browser_download_url": at("A-x64.exe")},
            {"name": "A-x64.exe.sha256", "browser_download_url": "http://github.com/ScottYates/BetterBeeper/releases/download/x"}]}]);
        let found = newest_rust_release(&elsewhere, "1.0.0").unwrap();
        assert_eq!(found.setup, None);
        assert_eq!(found.program, None);
        // An address that starts right and then climbs out of this
        // project's releases.
        for climb in [
            "../../../../evil/repo/releases/download/t/",
            "..%2f",
            "a\\..\\",
            "%2e%2e/",
        ] {
            let url = |name: &str| format!("{DOWNLOADS}{climb}{name}");
            let climbing = json!([{"tag_name": "rust-v2.0.0", "assets": [
                {"name": "A-x64-setup.exe", "browser_download_url": url("A-x64-setup.exe")},
                {"name": "A-x64-setup.exe.sha256", "browser_download_url": at("A-x64-setup.exe.sha256")}]}]);
            assert_eq!(
                newest_rust_release(&climbing, "1.0.0").unwrap().setup,
                None,
                "{climb}"
            );
        }
        // A name that could leave the folder it is saved in.
        let odd = json!([{"tag_name": "rust-v2.0.0", "assets": [
            {"name": "..\\evil-x64-setup.exe", "browser_download_url": at("e-x64-setup.exe")},
            {"name": "..\\evil-x64-setup.exe.sha256", "browser_download_url": at("e-x64-setup.exe.sha256")}]}]);
        assert_eq!(newest_rust_release(&odd, "1.0.0").unwrap().setup, None);
    }

    #[test]
    fn a_checksum_is_the_first_word_of_its_file() {
        let sum = "0123456789abcdef0123456789ABCDEF0123456789abcdef0123456789abcdef";
        assert_eq!(
            checksum_in(&format!("{sum} *Better Beeper Rust-2.0.0-x64-setup.exe\n")),
            Some(sum.to_lowercase())
        );
        assert_eq!(
            checksum_in(&format!("  {sum}\r\n")),
            Some(sum.to_lowercase())
        );
        assert_eq!(checksum_in("not a checksum"), None);
        assert_eq!(checksum_in(&sum[..63]), None);
        assert_eq!(checksum_in(""), None);
    }

    fn served(fake: &crate::testing::FakeBeeper, body: &[u8], sum_of: &[u8]) -> Download {
        use sha2::{Digest, Sha256};
        let sum = Sha256::digest(sum_of)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        fake.serve_bytes("/files/app-x64.exe", body.to_vec());
        fake.serve_bytes(
            "/files/app-x64.exe.sha256",
            format!("{sum} *app-x64.exe\n").into_bytes(),
        );
        Download {
            name: "app-x64.exe".to_owned(),
            url: format!("{}/files/app-x64.exe", fake.base_url()),
            checksum_url: format!("{}/files/app-x64.exe.sha256", fake.base_url()),
            size: body.len() as u64,
        }
    }

    #[tokio::test]
    async fn a_download_that_matches_its_checksum_is_kept() {
        let fake = crate::testing::FakeBeeper::start().await;
        let body = vec![7u8; 300_000];
        let download = served(&fake, &body, &body);
        let dir = tempfile::tempdir().unwrap();
        let seen = std::sync::Mutex::new(Vec::new());
        let file = fetch(&download, dir.path(), |done, total| {
            seen.lock().unwrap().push((done, total));
        })
        .await
        .unwrap();
        assert_eq!(file, dir.path().join("app-x64.exe"));
        assert_eq!(std::fs::read(&file).unwrap(), body);
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.first(), Some(&(0, 300_000)));
        assert_eq!(seen.last(), Some(&(300_000, 300_000)));
        // Nothing else is left in the folder.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn two_downloads_of_one_file_at_once_do_not_spoil_each_other() {
        let fake = crate::testing::FakeBeeper::start().await;
        let body = vec![3u8; 2_000_000];
        let download = served(&fake, &body, &body);
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = tokio::join!(
            fetch(&download, dir.path(), |_, _| {}),
            fetch(&download, dir.path(), |_, _| {})
        );
        assert_eq!(std::fs::read(a.unwrap()).unwrap(), body);
        assert_eq!(std::fs::read(b.unwrap()).unwrap(), body);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn a_checksum_file_that_is_far_too_long_is_not_read_to_its_end() {
        let fake = crate::testing::FakeBeeper::start().await;
        let download = served(&fake, b"body", b"body");
        fake.serve_bytes("/files/app-x64.exe.sha256", vec![b'a'; 3_000_000]);
        let dir = tempfile::tempdir().unwrap();
        let error = fetch(&download, dir.path(), |_, _| {}).await.unwrap_err();
        assert!(error.to_string().contains("checksum"), "{error}");
    }

    #[tokio::test]
    async fn a_download_that_does_not_match_its_checksum_is_thrown_away() {
        let fake = crate::testing::FakeBeeper::start().await;
        let download = served(&fake, b"what arrived", b"what was published");
        let dir = tempfile::tempdir().unwrap();
        let error = fetch(&download, dir.path(), |_, _| {}).await.unwrap_err();
        assert_eq!(
            error.to_string(),
            "The update was not installed: the download does not match its checksum."
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn a_download_without_a_readable_checksum_is_not_fetched() {
        let fake = crate::testing::FakeBeeper::start().await;
        let download = served(&fake, b"body", b"body");
        fake.serve_bytes("/files/app-x64.exe.sha256", b"<html>".to_vec());
        let dir = tempfile::tempdir().unwrap();
        let error = fetch(&download, dir.path(), |_, _| {}).await.unwrap_err();
        assert!(error.to_string().contains("checksum"), "{error}");
        assert!(fake.requests_to("/files/app-x64.exe").is_empty());
        let mut missing = download.clone();
        missing.url = format!("{}/files/none-x64.exe", fake.base_url());
        missing.checksum_url = format!("{}/files/none.sha256", fake.base_url());
        let error = fetch(&missing, dir.path(), |_, _| {}).await.unwrap_err();
        assert!(error.to_string().contains("GitHub answered"), "{error}");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_copy_with_its_uninstaller_beside_it_is_an_installed_one() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Better Beeper Rust.exe");
        std::fs::write(&exe, b"x").unwrap();
        assert_eq!(Copy::of(&exe), Copy::Portable);
        std::fs::write(dir.path().join(UNINSTALLER), b"x").unwrap();
        assert_eq!(Copy::of(&exe), Copy::Installed);
    }

    #[test]
    fn an_answer_that_is_not_a_list_or_a_version_that_cannot_be_read_finds_nothing() {
        assert_eq!(
            newest_rust_release(&json!({"message": "rate limited"}), "2.0.0-rc.1"),
            None
        );
        assert_eq!(newest_rust_release(&json!(null), "2.0.0-rc.1"), None);
        assert_eq!(newest_rust_release(&list(), "not a version"), None);
    }

    #[tokio::test]
    async fn a_check_reads_the_list_from_the_address_it_is_given() {
        let fake = crate::testing::FakeBeeper::start().await;
        fake.serve_json("/releases", list());
        let found = check_at(&format!("{}/releases", fake.base_url()), "2.0.0-rc.1")
            .await
            .unwrap();
        assert_eq!(found.unwrap().version, "2.0.0-rc.10");
        let none = check_at(&format!("{}/releases", fake.base_url()), "2.0.0-rc.10")
            .await
            .unwrap();
        assert_eq!(none, None);
    }

    #[tokio::test]
    async fn a_check_that_cannot_reach_the_list_says_so() {
        let fake = crate::testing::FakeBeeper::start().await;
        let error = check_at(&format!("{}/nothing-here", fake.base_url()), "2.0.0-rc.1")
            .await
            .unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with("Could not check for updates: "),
            "{error}"
        );
        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        let error = check_at(&format!("http://127.0.0.1:{port}/releases"), "2.0.0-rc.1")
            .await
            .unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with("Could not check for updates: "),
            "{error}"
        );
    }

    #[test]
    fn the_page_opened_is_always_this_projects_release_page() {
        let page = |html_url: &str| {
            let list = json!([{"tag_name": "rust-v3.0.0", "html_url": html_url}]);
            newest_rust_release(&list, "2.0.0").unwrap().page_url
        };
        let own = format!("{RELEASES_PAGE}/tag/rust-v3.0.0");
        assert_eq!(page(&own), own);
        for odd in [
            "https://example.test/rc3",
            "http://github.com/ScottYates/BetterBeeper/releases/tag/rust-v3.0.0",
            "https://github.com/ScottYates/BetterBeeper/releases.evil.test/x",
            "https://github.com/Other/BetterBeeper/releases/tag/rust-v3.0.0",
            "mailto:someone@example.test",
            "file:///C:/Windows/System32/calc.exe",
            "",
        ] {
            assert_eq!(page(odd), own, "{odd}");
        }
    }
}
