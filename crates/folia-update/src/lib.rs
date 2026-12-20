//! Release metadata and GitHub update checks.
//!
//! The public repository normally needs no token. The checker still accepts a token
//! from `FOLIA_GITHUB_TOKEN` first and then the operating-system keyring for
//! rate-limited or private-fork access. The token is only sent to `api.github.com`.

use std::time::Duration;

use semver::Version;
use serde::Deserialize;

/// The repository whose releases the app checks.
pub const REPOSITORY: &str = "pity-zxcv/folia-rune";
/// The human-facing releases page.
pub const RELEASES_PAGE: &str = "https://github.com/pity-zxcv/folia-rune/releases";
/// Optional override for the GitHub API base, used by offline verification.
pub const API_BASE_ENV: &str = "FOLIA_UPDATE_API_BASE";
/// Environment variable read for private-release access. The narrower name keeps a
/// machine-wide `GITHUB_TOKEN`, which often has broader access, from being sent by accident.
pub const TOKEN_ENV: &str = "FOLIA_GITHUB_TOKEN";
/// Keyring service and account documented for private-release access.
pub const KEYRING_SERVICE: &str = "Folia-rune";
pub const KEYRING_ACCOUNT: &str = "github-release-token";

/// Version facts stamped into the desktop executable by its build script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildInfo {
    pub version: String,
    pub git_sha: Option<String>,
    pub git_describe: Option<String>,
    pub target: String,
}

impl BuildInfo {
    pub fn new(
        version: impl Into<String>,
        git_sha: Option<impl Into<String>>,
        git_describe: Option<impl Into<String>>,
        target: impl Into<String>,
    ) -> Self {
        Self {
            version: version.into(),
            git_sha: git_sha.map(Into::into),
            git_describe: git_describe.map(Into::into),
            target: target.into(),
        }
    }

    pub fn short_sha(&self) -> Option<&str> {
        self.git_sha.as_deref().map(|sha| sha.get(..7).unwrap_or(sha))
    }
}

/// The release channel. Stable releases are ordinary GitHub releases; nightly also
/// accepts prereleases whose tags parse as semver prereleases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Nightly,
}

/// A GitHub release as the releases API returns it. Unknown fields are ignored.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Release {
    #[serde(default)]
    pub tag_name: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub assets: Vec<ReleaseAsset>,
}

impl Release {
    pub fn version(&self) -> Option<Version> {
        parse_version(&self.tag_name)
    }

    pub fn title(&self) -> &str {
        self.name.as_deref().filter(|name| !name.trim().is_empty()).unwrap_or(&self.tag_name)
    }

    /// The release page in Folia's repository. The API-supplied URL is display-only;
    /// this constructed URL avoids opening an unexpected host if a feed is malformed.
    pub fn page_url(&self) -> String {
        format!("{RELEASES_PAGE}/tag/{}", self.tag_name)
    }

    pub fn notes(&self) -> Option<&str> {
        self.body.as_deref().filter(|body| !body.trim().is_empty())
    }
}

/// A file attached to a GitHub release.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct ReleaseAsset {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub browser_download_url: Option<String>,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub digest: Option<String>,
}

/// Parses a release tag as semantic versioning, accepting one leading `v`.
pub fn parse_version(tag: &str) -> Option<Version> {
    let text = tag.strip_prefix('v').or_else(|| tag.strip_prefix('V')).unwrap_or(tag);
    Version::parse(text).ok()
}

/// Whether `candidate` is newer than `current`; invalid versions are never newer.
pub fn version_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(candidate), Some(current)) => candidate > current,
        _ => false,
    }
}

/// Picks the newest release acceptable on `channel`. Drafts and malformed tags are
/// ignored. The stable channel ignores prereleases even when the GitHub prerelease
/// flag is missing; the nightly channel accepts them.
pub fn select_release(releases: &[Release], channel: Channel) -> Option<Release> {
    releases
        .iter()
        .filter(|release| !release.draft)
        .filter_map(|release| release.version().map(|version| (release, version)))
        .filter(|(release, version)| match channel {
            Channel::Stable => !release.prerelease && version.pre.is_empty(),
            Channel::Nightly => true,
        })
        .max_by(|(_, left), (_, right)| left.cmp(right))
        .map(|(release, _)| release.clone())
}

/// The release a copy running `current` should be offered, if any. As in ytm-rs,
/// the stable channel also offers the newest stable release to a prerelease build so
/// switching back from a nightly is possible even when its base version is higher.
pub fn update_for(releases: &[Release], current: &str, channel: Channel) -> Option<Release> {
    let candidate = select_release(releases, channel)?;
    let candidate_version = candidate.version()?;
    let current_version = parse_version(current)?;
    let newer = candidate_version > current_version;
    let back_to_stable = channel == Channel::Stable
        && !current_version.pre.is_empty()
        && candidate_version.pre.is_empty()
        && candidate_version != current_version;
    (newer || back_to_stable).then_some(candidate)
}

/// The result of a release check that reached GitHub successfully.
#[derive(Clone, Debug, PartialEq)]
pub enum CheckOutcome {
    UpToDate,
    Available(Release),
}

/// Failures of the network check, in UI-displayable form.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the GitHub request failed: {0}")]
    Network(#[from] reqwest::Error),
    #[error("GitHub rejected the configured token")]
    TokenRejected,
    #[error("GitHub's rate limit is in effect for about {seconds} seconds")]
    RateLimited { seconds: u64 },
    #[error("GitHub returned 404; the release repository was not found or needs a token with release access")]
    PrivateOrMissing,
    #[error("GitHub returned HTTP {status}")]
    Status { status: u16 },
    #[error("GitHub returned a malformed release feed")]
    MalformedFeed,
}

/// A small async GitHub releases client.
pub struct Client {
    http: reqwest::Client,
    repository: String,
    token: Option<String>,
    api_base: String,
}

const PAGE_SIZE: usize = 30;

impl Client {
    pub fn new(repository: impl Into<String>, token: Option<String>) -> Result<Self, Error> {
        Self::with_api_base(repository, token, "https://api.github.com")
    }

    /// A client against a non-default API base, used by offline tests.
    pub(crate) fn with_api_base(
        repository: impl Into<String>,
        token: Option<String>,
        api_base: impl Into<String>,
    ) -> Result<Self, Error> {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = folia_store::apply_active_proxy(reqwest::Client::builder())
            .user_agent(concat!("Folia/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            // The API base is canonical, so redirects are never followed: following
            // them could leak the bearer token or loop on same-host redirect chains.
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self {
            http,
            repository: repository.into(),
            token: token.filter(|token| !token.trim().is_empty()),
            api_base: api_base.into().trim_end_matches('/').to_owned(),
        })
    }

    pub fn for_default_repository(token: Option<String>) -> Result<Self, Error> {
        Self::new(REPOSITORY, token)
    }

    /// Fetches every page of releases. GitHub paginates at `per_page` entries, so a
    /// full page means another page may follow; a short or empty page ends the scan.
    pub async fn releases(&self) -> Result<Vec<Release>, Error> {
        let mut releases = Vec::new();
        let mut page = 1u32;
        loop {
            let batch = self.releases_page(page).await?;
            let full = batch.len() == PAGE_SIZE;
            releases.extend(batch);
            if !full {
                return Ok(releases);
            }
            page += 1;
        }
    }

    async fn releases_page(&self, page: u32) -> Result<Vec<Release>, Error> {
        let url = format!("{}/repos/{}/releases?per_page={PAGE_SIZE}&page={page}", self.api_base, self.repository);
        let mut request = self
            .http
            .get(url)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28");
        if let Some(token) = &self.token {
            request = request.bearer_auth(token.trim());
        }
        let response = request.send().await?;
        let status = response.status();
        if status == reqwest::StatusCode::UNAUTHORIZED && self.token.is_some() {
            return Err(Error::TokenRejected);
        }
        if let Some(seconds) = rate_limit_wait(status, response.headers()) {
            return Err(Error::RateLimited { seconds });
        }
        if status == reqwest::StatusCode::NOT_FOUND {
            return Err(Error::PrivateOrMissing);
        }
        if !status.is_success() {
            return Err(Error::Status { status: status.as_u16() });
        }
        response.json::<Vec<Release>>().await.map_err(|_| Error::MalformedFeed)
    }

    pub async fn check(&self, current: &str, channel: Channel) -> Result<CheckOutcome, Error> {
        let releases = self.releases().await?;
        Ok(update_for(&releases, current, channel).map_or(CheckOutcome::UpToDate, CheckOutcome::Available))
    }
}

/// Reads `FOLIA_GITHUB_TOKEN`, trimmed. Empty values count as absent.
pub fn env_token() -> Option<String> {
    std::env::var(TOKEN_ENV).ok().map(|token| token.trim().to_owned()).filter(|token| !token.is_empty())
}

/// Reads the documented keyring token, if one exists. Keyring absence or denial is
/// treated like a missing token because an unauthenticated check is still useful for
/// public mirrors and produces the private-repository explanation.
pub fn keyring_token(service: &str) -> Option<String> {
    let entry = keyring::Entry::new(service, KEYRING_ACCOUNT).ok()?;
    entry.get_password().ok().map(|token| token.trim().to_owned()).filter(|token| !token.is_empty())
}

/// Resolves the environment token first, then the operating-system keyring without
/// blocking the async executor.
pub async fn configured_token(service: &str) -> Option<String> {
    if let Some(token) = env_token() {
        return Some(token);
    }
    let service = service.to_owned();
    tokio::task::spawn_blocking(move || keyring_token(&service)).await.ok().flatten()
}

/// Only a loopback API base may override github.com: the override exists for
/// offline verification and must never redirect a configured release token or
/// release traffic to an arbitrary host.
fn loopback_api_base(raw: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let host = url.host_str()?.trim_start_matches('[').trim_end_matches(']');
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback());
    loopback.then(|| raw.trim().trim_end_matches('/').to_owned())
}

/// Checks Folia's release repository using the documented token sources.
pub async fn check_github(current: &str, channel: Channel) -> Result<CheckOutcome, Error> {
    let token = configured_token(KEYRING_SERVICE).await;
    let base = std::env::var(API_BASE_ENV).ok().and_then(|value| loopback_api_base(&value));
    let client = match base {
        Some(base) => Client::with_api_base(REPOSITORY, token, base)?,
        None => Client::for_default_repository(token)?,
    };
    client.check(current, channel).await
}

/// Rate-limit responses use `retry-after` when present, otherwise GitHub's reset
/// timestamp, clamped to a minute so the UI does not suggest an immediate retry loop.
fn rate_limit_wait(status: reqwest::StatusCode, headers: &reqwest::header::HeaderMap) -> Option<u64> {
    if status != reqwest::StatusCode::TOO_MANY_REQUESTS
        && !(status == reqwest::StatusCode::FORBIDDEN
            && headers.get("x-ratelimit-remaining").and_then(|value| value.to_str().ok()) == Some("0"))
    {
        return None;
    }
    let seconds = headers
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(60);
    Some(seconds.clamp(60, 3600))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::{Channel, Release, parse_version, select_release, update_for, version_newer};

    fn release(tag: &str, prerelease: bool, draft: bool) -> Release {
        serde_json::from_value(json!({
            "tag_name": tag,
            "name": format!("Folia {tag}"),
            "body": "notes",
            "draft": draft,
            "prerelease": prerelease,
            "html_url": format!("https://example.invalid/{tag}"),
            "assets": [{
                "name": "folia-windows-x64.zip",
                "browser_download_url": "https://example.invalid/download",
                "size": 42,
                "digest": "sha256:00"
            }]
        }))
        .unwrap()
    }

    #[test]
    fn parses_semver_tags() {
        assert!(parse_version("v1.2.3").is_some());
        assert!(parse_version("1.2.3-nightly.20261203").is_some());
        assert!(parse_version("release-1.2.3").is_none());
        assert!(version_newer("v1.3.0", "1.2.9"));
        assert!(!version_newer("v1.2.3-nightly.1", "1.2.3"));
        assert!(version_newer("1.2.3", "1.2.3-nightly.1"));
    }

    #[test]
    fn update_api_base_override_is_loopback_only() {
        assert_eq!(super::loopback_api_base("http://127.0.0.1:8080/"), Some("http://127.0.0.1:8080".to_owned()));
        assert_eq!(super::loopback_api_base("https://localhost:8443"), Some("https://localhost:8443".to_owned()));
        assert_eq!(super::loopback_api_base("http://[::1]:8080"), Some("http://[::1]:8080".to_owned()));
        assert_eq!(super::loopback_api_base("https://attacker.example"), None);
        assert_eq!(super::loopback_api_base("http://user:pass@127.0.0.1:8080"), None);
        assert_eq!(super::loopback_api_base("ftp://127.0.0.1"), None);
    }

    #[test]
    fn parses_release_assets_and_notes() {
        let parsed = release("v0.2.0", false, false);
        assert_eq!(parsed.tag_name, "v0.2.0");
        assert_eq!(parsed.title(), "Folia v0.2.0");
        assert_eq!(parsed.notes(), Some("notes"));
        assert_eq!(parsed.assets.len(), 1);
        assert_eq!(parsed.assets[0].digest.as_deref(), Some("sha256:00"));
        assert_eq!(parsed.page_url(), "https://github.com/pity-zxcv/folia-rune/releases/tag/v0.2.0");
    }

    #[test]
    fn stable_selection_ignores_drafts_and_prereleases() {
        let releases = vec![
            release("v0.1.0", false, false),
            release("v0.2.0-nightly.1", true, false),
            release("v0.3.0", false, true),
        ];
        assert_eq!(
            select_release(&releases, Channel::Stable).map(|release| release.tag_name),
            Some("v0.1.0".to_owned())
        );
        assert_eq!(
            select_release(&releases, Channel::Nightly).map(|release| release.tag_name),
            Some("v0.2.0-nightly.1".to_owned())
        );
    }

    #[test]
    fn update_is_offered_only_for_a_newer_stable_release() {
        let releases = vec![release("v0.1.0", false, false), release("v0.2.0", false, false)];
        assert!(update_for(&releases, "0.2.0", Channel::Stable).is_none());
        assert_eq!(
            update_for(&releases, "0.1.9", Channel::Stable).map(|release| release.tag_name),
            Some("v0.2.0".to_owned())
        );
    }

    #[test]
    fn stable_channel_can_return_from_a_prerelease_build() {
        let releases = vec![release("v0.1.5", false, false)];
        assert_eq!(
            update_for(&releases, "0.2.0-nightly.1", Channel::Stable).map(|release| release.tag_name),
            Some("v0.1.5".to_owned())
        );
    }

    /// Serves GitHub-shaped release pages on a loopback socket so pagination can be
    /// exercised without any external network. Returns the API base URL and a counter
    /// of how many requests the listener has answered.
    async fn serve_pages(pages: Vec<String>) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let task_hits = hits.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else { return };
                let hits = task_hits.clone();
                let pages = pages.clone();
                tokio::spawn(async move {
                    let mut buffer = vec![0u8; 8192];
                    let read = socket.read(&mut buffer).await.unwrap();
                    let request = String::from_utf8_lossy(&buffer[..read]);
                    let path = request.split_whitespace().nth(1).unwrap_or("/");
                    let page: usize = path
                        .split_once('?')
                        .map(|(_, query)| query)
                        .unwrap_or("")
                        .split('&')
                        .find_map(|pair| pair.strip_prefix("page="))
                        .and_then(|value| value.parse().ok())
                        .unwrap_or(1);
                    hits.fetch_add(1, Ordering::SeqCst);
                    let body = pages.get(page.saturating_sub(1)).cloned().unwrap_or_else(|| "[]".to_owned());
                    let response = format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    socket.write_all(response.as_bytes()).await.unwrap();
                });
            }
        });
        (format!("http://{address}"), hits)
    }

    #[tokio::test]
    async fn paginates_until_a_short_page_and_finds_stable_after_thirty_prereleases() {
        use std::sync::atomic::Ordering;

        // Page one is exactly full with thirty prereleases, so the client must ask for
        // page two, where the only stable release lives.
        let page_one: Vec<serde_json::Value> = (1..=30)
            .map(|n| json!({"tag_name": format!("v9.9.9-nightly.{n}"), "prerelease": true, "draft": false}))
            .collect();
        let page_two = json!([{"tag_name": "v9.9.0", "prerelease": false, "draft": false}]);
        let (base, hits) = serve_pages(vec![serde_json::to_string(&page_one).unwrap(), page_two.to_string()]).await;

        let client = super::Client::with_api_base("offline/repo", Some("token".to_owned()), base).unwrap();
        let releases = client.releases().await.unwrap();

        assert_eq!(hits.load(Ordering::SeqCst), 2, "a full first page must trigger a second request");
        assert_eq!(releases.len(), 31);
        assert_eq!(
            select_release(&releases, Channel::Stable).map(|release| release.tag_name),
            Some("v9.9.0".to_owned())
        );
    }

    #[tokio::test]
    async fn stops_paginating_on_a_short_first_page() {
        use std::sync::atomic::Ordering;

        let page_one = json!([{"tag_name": "v1.0.0", "prerelease": false, "draft": false}]);
        let (base, hits) = serve_pages(vec![page_one.to_string()]).await;

        let client = super::Client::with_api_base("offline/repo", None, base).unwrap();
        let releases = client.releases().await.unwrap();

        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert_eq!(releases.len(), 1);
    }
}
