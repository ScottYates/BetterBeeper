//! Finding a newer build of the Rust version.
//!
//! Builds are published as GitHub pre-releases tagged `rust-v<version>`,
//! beside the Electron app's releases (`v<version>`) in the same repository.
//! A check reads the list of releases and picks the newest Rust build that
//! is newer than this one. Nothing is downloaded: the user is shown the
//! release page.

use std::time::Duration;

use semver::Version;
use serde_json::Value;

use crate::{Error, Result};

pub const RELEASES_API: &str =
    "https://api.github.com/repos/ScottYates/BetterBeeper/releases?per_page=50";
/// Where a person can see every build.
pub const RELEASES_PAGE: &str = "https://github.com/ScottYates/BetterBeeper/releases";
pub const TAG_PREFIX: &str = "rust-v";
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
    /// The zip or installer, when the release has one.
    pub asset_url: Option<String>,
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
            let asset_url = release
                .get("assets")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|asset| {
                    text(asset, "name")
                        .is_some_and(|name| name.ends_with(".zip") || name.ends_with(".exe"))
                })
                .find_map(|asset| text(asset, "browser_download_url"))
                .map(str::to_owned);
            Release {
                version: version.to_string(),
                tag: tag.to_owned(),
                // Only this project's own release pages are handed on
                // to be opened, whatever the list says.
                page_url: text(release, "html_url")
                    .filter(|url| url.starts_with(&format!("{RELEASES_PAGE}/")))
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("{RELEASES_PAGE}/tag/{tag}")),
                asset_url,
            }
        })
}

/// Asks GitHub whether there is a newer Rust build than `current`.
pub async fn check(current: &str) -> Result<Option<Release>> {
    check_at(RELEASES_API, current).await
}

/// As `check`, reading the list of releases from `url`.
pub async fn check_at(url: &str, current: &str) -> Result<Option<Release>> {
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
    Ok(newest_rust_release(&releases, current))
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
        assert_eq!(found.asset_url, None);
    }

    #[test]
    fn a_build_that_is_current_or_newer_finds_nothing() {
        assert_eq!(newest_rust_release(&list(), "2.0.0-rc.10"), None);
        assert_eq!(newest_rust_release(&list(), "2.0.0"), None);
        assert_eq!(newest_rust_release(&list(), "3.1.0"), None);
    }

    #[test]
    fn a_release_is_newer_than_its_candidates_and_brings_its_download() {
        let releases = json!([
            {"tag_name": "rust-v2.0.0-rc.3", "html_url": "https://example.test/rc3"},
            {"tag_name": "rust-v2.0.0", "assets": [
                {"name": "Better.Beeper.Rust-2.0.0-x64-setup.exe", "browser_download_url": "https://example.test/setup.exe"}]},
        ]);
        let found = newest_rust_release(&releases, "2.0.0-rc.3").unwrap();
        assert_eq!(found.version, "2.0.0");
        assert_eq!(
            found.asset_url.as_deref(),
            Some("https://example.test/setup.exe")
        );
        assert_eq!(found.page_url, format!("{RELEASES_PAGE}/tag/rust-v2.0.0"));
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
