// Network host for the mod market: cached catalog/README reads, bounded package downloads and serial installation.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use reqwest::redirect;
use serde_json::{Value, json};
use tokio::sync::Mutex;
use tokio::time::timeout;
use url::Url;

use crate::market_catalog::{MarketCatalog, MarketModEntry, normalize_catalog};
use crate::signature::builtin_trusted_keys;
use crate::zip_install::{INSTALL_MAX_ARCHIVE_BYTES, MarketExpectation, ZipInstallOptions, install_mod_from_zip, prune_staging_directory};
use crate::ModSystemGate;

pub const MARKET_ORIGIN: &str = "https://folium-compound.cielaniska.top";
pub const CATALOG_TTL: Duration = Duration::from_secs(10 * 60);
pub const FETCH_TIMEOUT: Duration = Duration::from_secs(15);
pub const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(3 * 60);
pub const RELEASE_STALL_TIMEOUT: Duration = Duration::from_secs(30);
pub const RELEASE_ROUTE_TIMEOUT: Duration = Duration::from_secs(60);
pub const CATALOG_MAX_BYTES: usize = 8 * 1024 * 1024;
pub const README_MAX_BYTES: usize = 256 * 1024;

pub const GITHUB_PROXY_PREFIXES: &[&str] =
    &["https://ghfast.top/", "https://edgeone.gh-proxy.com/", "https://gh-proxy.com/", "https://ghproxy.net/"];

pub fn github_proxy_urls(github_url: &str, prefixes: &[String]) -> Vec<String> {
    if !github_url.starts_with("https://github.com/") {
        return Vec::new();
    }
    prefixes.iter().map(|prefix| format!("{prefix}{github_url}")).collect()
}

/// Development override equivalent to FOLIA_MOD_MARKET_ORIGIN. Packaged builds never read it.
pub fn resolve_market_origin(is_packaged: bool, asked: Option<&str>) -> String {
    let fallback = MARKET_ORIGIN.to_owned();
    if is_packaged {
        return fallback;
    }
    let Some(asked) = asked.map(str::trim).filter(|asked| !asked.is_empty()) else { return fallback };
    let Ok(url) = Url::parse(asked) else { return fallback };
    if matches!(url.scheme(), "https" | "http") { url.origin().ascii_serialization() } else { fallback }
}

/// Development override equivalent to FOLIA_MOD_MARKET_RELEASE_PROXIES.
pub fn resolve_release_proxies(is_packaged: bool, asked: Option<&str>) -> Vec<String> {
    let fallback = || GITHUB_PROXY_PREFIXES.iter().map(|prefix| (*prefix).to_owned()).collect::<Vec<_>>();
    if is_packaged {
        return fallback();
    }
    let Some(asked) = asked.map(str::trim).filter(|asked| !asked.is_empty()) else { return fallback() };
    let prefixes = asked
        .split(',')
        .map(str::trim)
        .filter(|prefix| {
            prefix.ends_with('/')
                && Url::parse(prefix).is_ok_and(|url| matches!(url.scheme(), "https" | "http"))
        })
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if prefixes.is_empty() { fallback() } else { prefixes }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CatalogResponse {
    pub catalog: Option<MarketCatalog>,
    pub fetched_at: u64,
    pub stale: bool,
    pub error: Option<String>,
}

impl CatalogResponse {
    fn fresh(catalog: MarketCatalog, fetched_at: u64) -> Self {
        Self { catalog: Some(catalog), fetched_at, stale: false, error: None }
    }

    fn stale(catalog: MarketCatalog, fetched_at: u64, error: String) -> Self {
        Self { catalog: Some(catalog), fetched_at, stale: true, error: Some(error) }
    }

    fn failed(error: String) -> Self {
        Self { catalog: None, fetched_at: 0, stale: false, error: Some(error) }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadmeResponse {
    pub text: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketInstallResult {
    pub id: Option<String>,
    pub error: Option<String>,
}

impl MarketInstallResult {
    fn installed(id: String) -> Self {
        Self { id: Some(id), error: None }
    }

    fn failed(error: String) -> Self {
        Self { id: None, error: Some(error) }
    }

    pub fn ok(&self) -> bool {
        self.error.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketProgress {
    pub id: String,
    pub phase: String,
    pub received: Option<u64>,
    pub total: Option<u64>,
    pub error: Option<String>,
}

pub type MarketProgressCallback = Arc<dyn Fn(MarketProgress) + Send + Sync>;

struct CatalogCache {
    raw: Value,
    catalog: MarketCatalog,
    etag: Option<String>,
    fetched_at: u64,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_millis() as u64).unwrap_or(0)
}

fn write_atomic(file: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("market-cache-write:{error}"))?;
    }
    let mut temporary_name = file.as_os_str().to_os_string();
    temporary_name.push(format!(".{}.tmp", std::process::id()));
    let temporary = PathBuf::from(temporary_name);
    fs::write(&temporary, data).map_err(|error| format!("market-cache-write:{error}"))?;
    fs::rename(&temporary, file).map_err(|error| format!("market-cache-write:{error}"))
}

fn sha256_hex(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes).as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sha1_hex(text: &str) -> String {
    ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, text.as_bytes())
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

async fn read_body(
    mut response: reqwest::Response,
    max_bytes: usize,
    stall: Option<Duration>,
    mut on_bytes: impl FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, String> {
    let declared = response.content_length();
    if declared.is_some_and(|size| size > max_bytes as u64) {
        return Err("market-too-large".to_owned());
    }
    let mut chunks = Vec::new();
    let mut received = 0u64;
    loop {
        let next = response.chunk();
        let chunk_result = match stall {
            Some(limit) => match timeout(limit, next).await {
                Ok(inner) => inner,
                Err(_) => return Err("market-timeout".to_owned()),
            },
            None => next.await,
        };
        let chunk = match chunk_result {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(error) => return Err(format!("market-offline:{error}")),
        };
        received += chunk.len() as u64;
        if received > max_bytes as u64 {
            return Err("market-too-large".to_owned());
        }
        chunks.extend_from_slice(&chunk);
        on_bytes(received, declared);
    }
    Ok(chunks)
}

/// The market host. Construction builds no network connection; the two reqwest
/// clients encode the two upstream redirect policies (`error` for market-owned
/// files, `follow` for GitHub release routes).
pub struct ModMarket {
    origin: String,
    cache_dir: PathBuf,
    user_mods_dir: PathBuf,
    release_proxies: Vec<String>,
    market_http: reqwest::Client,
    release_http: reqwest::Client,
    memory: Mutex<Option<CatalogCache>>,
    catalog_load: Mutex<()>,
    install_lock: Mutex<()>,
    on_progress: MarketProgressCallback,
}

impl ModMarket {
    pub fn new(
        origin: String,
        cache_dir: PathBuf,
        user_mods_dir: PathBuf,
        release_proxies: Vec<String>,
        on_progress: Option<MarketProgressCallback>,
    ) -> Result<Self, String> {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let market_http = reqwest::Client::builder()
            .redirect(redirect::Policy::none())
            .build()
            .map_err(|error| format!("market-client:{error}"))?;
        let release_http = reqwest::Client::builder()
            .redirect(redirect::Policy::limited(10))
            .build()
            .map_err(|error| format!("market-client:{error}"))?;
        Ok(Self {
            origin: origin.trim_end_matches('/').to_owned(),
            cache_dir,
            user_mods_dir,
            release_proxies,
            market_http,
            release_http,
            memory: Mutex::new(None),
            catalog_load: Mutex::new(()),
            install_lock: Mutex::new(()),
            on_progress: on_progress.unwrap_or_else(|| Arc::new(|_| {})),
        })
    }

    fn catalog_file(&self) -> PathBuf {
        self.cache_dir.join("catalog.json")
    }

    async fn read_cached(&self) -> Option<CatalogCache> {
        if let Some(memory) = self.memory.lock().await.as_ref() {
            return Some(CatalogCache {
                raw: memory.raw.clone(),
                catalog: memory.catalog.clone(),
                etag: memory.etag.clone(),
                fetched_at: memory.fetched_at,
            });
        }
        let stored = fs::read_to_string(self.catalog_file()).ok()?;
        let stored: Value = serde_json::from_str(&stored).ok()?;
        if stored.get("origin").and_then(Value::as_str) != Some(self.origin.as_str()) {
            return None;
        }
        let raw = stored.get("raw")?.clone();
        let catalog = normalize_catalog(&raw, &self.origin)?;
        let cache = CatalogCache {
            raw,
            catalog,
            etag: stored.get("etag").and_then(Value::as_str).map(str::to_owned),
            fetched_at: stored.get("fetchedAt").and_then(Value::as_u64).unwrap_or(0),
        };
        *self.memory.lock().await = Some(CatalogCache {
            raw: cache.raw.clone(),
            catalog: cache.catalog.clone(),
            etag: cache.etag.clone(),
            fetched_at: cache.fetched_at,
        });
        Some(cache)
    }

    async fn store_cache(&self, cache: CatalogCache) {
        *self.memory.lock().await = Some(CatalogCache {
            raw: cache.raw.clone(),
            catalog: cache.catalog.clone(),
            etag: cache.etag.clone(),
            fetched_at: cache.fetched_at,
        });
        let stored = json!({
            "origin": self.origin,
            "raw": cache.raw,
            "etag": cache.etag,
            "fetchedAt": cache.fetched_at,
        });
        let _ = write_atomic(&self.catalog_file(), stored.to_string().as_bytes());
    }

    async fn request_market(&self, url: &str, etag: Option<&str>) -> Result<reqwest::Response, String> {
        let mut request = self.market_http.get(url).header(reqwest::header::CACHE_CONTROL, "no-store");
        if let Some(etag) = etag {
            request = request.header(reqwest::header::IF_NONE_MATCH, etag);
        }
        timeout(FETCH_TIMEOUT, request.send())
            .await
            .map_err(|_| "market-timeout".to_owned())?
            .map_err(|error| format!("market-offline:{error}"))
    }

    async fn fetch_catalog(&self) -> Result<CatalogCache, String> {
        let cached = self.read_cached().await;
        let url = format!("{}/catalog.json", self.origin);
        let response = self.request_market(&url, cached.as_ref().and_then(|cache| cache.etag.as_deref())).await?;
        let status = response.status();
        if status == reqwest::StatusCode::NOT_MODIFIED {
            if let Some(cached) = cached {
                let cache = CatalogCache { fetched_at: now_ms(), ..cached };
                self.store_cache(cache.clone_shallow()).await;
                return Ok(cache);
            }
        }
        if !status.is_success() {
            return Err(format!("market-http:{status}"));
        }
        let etag = response
            .headers()
            .get(reqwest::header::ETAG)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let bytes = timeout(FETCH_TIMEOUT, read_body(response, CATALOG_MAX_BYTES, None, |_, _| {}))
            .await
            .map_err(|_| "market-timeout".to_owned())??;
        let raw: Value = serde_json::from_slice(&bytes).map_err(|_| "market-catalog-format".to_owned())?;
        let catalog = normalize_catalog(&raw, &self.origin).ok_or_else(|| "market-catalog-format".to_owned())?;
        let cache = CatalogCache { raw, catalog, etag, fetched_at: now_ms() };
        self.store_cache(cache.clone_shallow()).await;
        Ok(cache)
    }

    pub async fn catalog(&self, force: bool) -> CatalogResponse {
        let cached = self.read_cached().await;
        if !force
            && cached.as_ref().is_some_and(|cache| {
                now_ms().saturating_sub(cache.fetched_at) < CATALOG_TTL.as_millis() as u64
            })
        {
            let cache = cached.expect("freshness checked above");
            return CatalogResponse::fresh(cache.catalog, cache.fetched_at);
        }
        let _guard = self.catalog_load.lock().await;
        let cached_after_wait = self.read_cached().await;
        if !force
            && cached_after_wait.as_ref().is_some_and(|cache| {
                now_ms().saturating_sub(cache.fetched_at) < CATALOG_TTL.as_millis() as u64
            })
        {
            let cache = cached_after_wait.expect("freshness checked above");
            return CatalogResponse::fresh(cache.catalog, cache.fetched_at);
        }
        match self.fetch_catalog().await {
            Ok(cache) => CatalogResponse::fresh(cache.catalog, cache.fetched_at),
            Err(error) => match self.read_cached().await {
                Some(cache) => CatalogResponse::stale(cache.catalog, cache.fetched_at, error),
                None => CatalogResponse::failed(error),
            },
        }
    }

    fn market_readme_link(&self, url: &str) -> Option<String> {
        let parsed = Url::parse(url).ok()?;
        if parsed.origin().ascii_serialization() == self.origin
            && parsed.path().starts_with("/readmes/")
            && !parsed.path().contains("..")
        {
            Some(parsed.to_string())
        } else {
            None
        }
    }

    pub async fn readme(&self, url: &str) -> ReadmeResponse {
        let Some(link) = self.market_readme_link(url) else {
            return ReadmeResponse { text: None, error: Some("market-readme-url".to_owned()) };
        };
        let file = self.cache_dir.join("readmes").join(format!("{}.md", sha1_hex(&link)));
        if let Ok(text) = fs::read_to_string(&file) {
            return ReadmeResponse { text: Some(text), error: None };
        }
        match self.request_market(&link, None).await {
            Ok(response) => {
                if !response.status().is_success() {
                    return ReadmeResponse {
                        text: None,
                        error: Some(format!("market-http:{}", response.status())),
                    };
                }
                match timeout(FETCH_TIMEOUT, read_body(response, README_MAX_BYTES, None, |_, _| {})).await {
                    Ok(Ok(bytes)) => match String::from_utf8(bytes) {
                        Ok(text) => {
                            let _ = write_atomic(&file, text.as_bytes());
                            ReadmeResponse { text: Some(text), error: None }
                        }
                        Err(_) => ReadmeResponse { text: None, error: Some("market-readme-format".to_owned()) },
                    },
                    Ok(Err(error)) => ReadmeResponse { text: None, error: Some(error) },
                    Err(_) => ReadmeResponse { text: None, error: Some("market-timeout".to_owned()) },
                }
            }
            Err(error) => ReadmeResponse { text: None, error: Some(error) },
        }
    }

    async fn download_package(
        &self,
        url: &str,
        release: bool,
        quick: bool,
        mut on_bytes: impl FnMut(u64, Option<u64>),
    ) -> Result<Vec<u8>, String> {
        let client = if release { &self.release_http } else { &self.market_http };
        let overall = if quick { RELEASE_ROUTE_TIMEOUT } else { DOWNLOAD_TIMEOUT };
        let started = Instant::now();
        let response = timeout(FETCH_TIMEOUT, client.get(url).header(reqwest::header::CACHE_CONTROL, "no-store").send())
            .await
            .map_err(|_| "market-timeout".to_owned())?
            .map_err(|error| format!("market-offline:{error}"))?;
        if !response.status().is_success() {
            return Err(format!("market-http:{}", response.status()));
        }
        let stall = if quick { Some(RELEASE_STALL_TIMEOUT) } else { None };
        let bytes = timeout(overall.saturating_sub(started.elapsed()), read_body(
            response,
            INSTALL_MAX_ARCHIVE_BYTES as usize,
            stall,
            |received, total| on_bytes(received, total),
        ))
        .await
        .map_err(|_| "market-timeout".to_owned())??;
        Ok(bytes)
    }

    fn progress(&self, id: &str, phase: &str, received: Option<u64>, total: Option<u64>, error: Option<String>) {
        (self.on_progress)(MarketProgress {
            id: id.to_owned(),
            phase: phase.to_owned(),
            received,
            total,
            error,
        });
    }

    async fn install_now(&self, mod_id: &str, gate: ModSystemGate) -> MarketInstallResult {
        let mut current = self.catalog(false).await;
        if current.catalog.is_none() {
            let error = current.error.clone().unwrap_or_else(|| "market-offline".to_owned());
            self.progress(mod_id, "error", None, None, Some(error.clone()));
            return MarketInstallResult::failed(error);
        }
        let contains = |catalog: &MarketCatalog| {
            catalog.mods.iter().any(|entry| entry.id == mod_id)
                || catalog.awesome.iter().any(|entry| entry.id == mod_id && entry.download.is_some())
        };
        if !contains(current.catalog.as_ref().expect("catalog checked above")) {
            let fresh = self.catalog(true).await;
            if fresh.catalog.is_some() && !fresh.stale {
                current = fresh;
            }
        }
        let catalog = current.catalog.as_ref().expect("catalog checked above").clone();
        let listed: Option<MarketModEntry> = catalog.mods.iter().find(|entry| entry.id == mod_id).cloned();
        let awesome = if listed.is_none() {
            catalog.awesome.iter().find(|entry| entry.id == mod_id && entry.download.is_some()).cloned()
        } else {
            None
        };
        let (entry_id, entry_version, download_url, download_sha256, download_size, digest, beta) = if let Some(entry) = listed {
            (
                entry.id,
                entry.version,
                entry.download.url,
                entry.download.sha256,
                entry.download.size.and_then(|size| size.as_u64()),
                Some(entry.digest),
                entry.channel == "beta",
            )
        } else if let Some(entry) = awesome.as_ref() {
            let download = entry.download.as_ref().expect("filtered above");
            (
                entry.id.clone(),
                download.version.clone(),
                download.url.clone(),
                download.sha256.clone(),
                Some(download.size),
                None,
                false,
            )
        } else {
            self.progress(mod_id, "error", None, None, Some("market-mod-not-found".to_owned()));
            return MarketInstallResult::failed("market-mod-not-found".to_owned());
        };

        let packages = self.cache_dir.join("packages");
        let zip_path = packages.join(format!("{entry_id}-{entry_version}.zip"));
        let routes = if awesome.is_some() {
            let mut routes = vec![download_url.clone()];
            routes.extend(github_proxy_urls(&download_url, &self.release_proxies));
            routes
        } else {
            vec![download_url.clone()]
        };
        let result = async {
            fs::create_dir_all(&packages).map_err(|error| format!("market-cache-write:{error}"))?;
            let mut bytes = None;
            let mut first_error = None;
            for (index, route) in routes.iter().enumerate() {
                self.progress(&entry_id, "download", Some(0), download_size, None);
                match self
                    .download_package(route, awesome.is_some(), index + 1 < routes.len(), |received, total| {
                        self.progress(&entry_id, "download", Some(received), total.or(download_size), None);
                    })
                    .await
                {
                    Ok(candidate) => {
                        self.progress(&entry_id, "verify", None, None, None);
                        if (awesome.is_some() && Some(candidate.len() as u64) != download_size)
                            || sha256_hex(&candidate) != download_sha256
                        {
                            let error = "market-checksum-mismatch".to_owned();
                            if first_error.is_none() {
                                first_error = Some(error);
                            }
                            continue;
                        }
                        bytes = Some(candidate);
                        break;
                    }
                    Err(error) => {
                        if first_error.is_none() {
                            first_error = Some(error);
                        }
                    }
                }
            }
            let bytes = bytes.ok_or_else(|| first_error.unwrap_or_else(|| "market-offline".to_owned()))?;
            write_atomic(&zip_path, &bytes)?;
            self.progress(&entry_id, "install", None, None, None);
            let expectation = if awesome.is_some() {
                MarketExpectation::unsigned_release(&entry_id, Some(&entry_version))
            } else {
                MarketExpectation::signed(&entry_id, Some(&entry_version), digest.as_deref().unwrap_or_default(), beta)
            };
            let user_mods_dir = self.user_mods_dir.clone();
            let zip_for_worker = zip_path.clone();
            let install_result = tokio::task::spawn_blocking(move || {
                let result = install_mod_from_zip(
                    &zip_for_worker,
                    &ZipInstallOptions {
                        user_mods_dir: &user_mods_dir,
                        mod_system_enabled: gate.mod_system_enabled,
                        community_enabled: gate.community_enabled,
                        keys: builtin_trusted_keys(),
                        revoked_digests: &[],
                        expect: Some(&expectation),
                    },
                );
                prune_staging_directory(&user_mods_dir);
                result
            })
            .await
            .map_err(|error| format!("market-install-task:{error}"))?;
            match install_result {
                Ok(success) => Ok(success.id),
                Err(error) => Err(error),
            }
        }
        .await;
        let _ = fs::remove_file(&zip_path);
        match result {
            Ok(id) => {
                self.progress(&entry_id, "done", None, None, None);
                MarketInstallResult::installed(id)
            }
            Err(error) => {
                let reason = if awesome.is_some()
                    && (error.starts_with("market-http:")
                        || error.starts_with("market-offline:")
                        || error.starts_with("market-timeout"))
                {
                    format!("market-release-unreachable:{error}")
                } else {
                    error
                };
                self.progress(&entry_id, "error", None, None, Some(reason.clone()));
                MarketInstallResult::failed(reason)
            }
        }
    }

    pub async fn install(&self, mod_id: &str, gate: ModSystemGate) -> MarketInstallResult {
        let valid_id = !mod_id.is_empty()
            && mod_id.bytes().next().is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
            && mod_id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
        if !valid_id {
            return MarketInstallResult::failed("market-mod-not-found".to_owned());
        }
        let _guard = self.install_lock.lock().await;
        self.install_now(mod_id, gate).await
    }
}

impl CatalogCache {
    fn clone_shallow(&self) -> Self {
        Self {
            raw: self.raw.clone(),
            catalog: self.catalog.clone(),
            etag: self.etag.clone(),
            fetched_at: self.fetched_at,
        }
    }
}


#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};
    use std::net::SocketAddr;
    use std::sync::Mutex as StdMutex;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use walkdir::WalkDir;
    use zip::write::SimpleFileOptions;

    use super::*;
    use crate::digest::compute_signed_digest;
    use crate::market_catalog::CATALOG_FORMAT;

    fn fixture_zip() -> (Vec<u8>, String) {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/more-progress-buttons");
        let digest = compute_signed_digest(&fixture).unwrap();
        let mut files = WalkDir::new(&fixture)
            .into_iter()
            .map(Result::unwrap)
            .filter(|entry| entry.file_type().is_file())
            .collect::<Vec<_>>();
        files.sort_by_key(|entry| entry.path().to_path_buf());
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for entry in files {
            let relative = entry.path().strip_prefix(&fixture).unwrap().to_string_lossy().replace('\\', "/");
            writer.start_file(relative, SimpleFileOptions::default()).unwrap();
            writer.write_all(&fs::read(entry.path()).unwrap()).unwrap();
        }
        (writer.finish().unwrap().into_inner(), digest)
    }

    async fn test_server(routes: Vec<(String, Vec<u8>, String)>) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let routes = Arc::new(routes);
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else { break };
                let routes = Arc::clone(&routes);
                tokio::spawn(async move {
                    let mut bytes = Vec::new();
                    let mut chunk = [0u8; 4096];
                    while !bytes.windows(4).any(|window| window == b"\r\n\r\n") {
                        let read = socket.read(&mut chunk).await.unwrap_or(0);
                        if read == 0 {
                            return;
                        }
                        bytes.extend_from_slice(&chunk[..read]);
                        if bytes.len() > 64 * 1024 {
                            return;
                        }
                    }
                    let request = String::from_utf8_lossy(&bytes);
                    let path = request.split_whitespace().nth(1).unwrap_or("/");
                    let found = routes.iter().find(|(route, _, _)| route == path);
                    let (status, body, content_type) = if let Some((_, body, content_type)) = found {
                        ("200 OK", body.clone(), content_type.clone())
                    } else {
                        ("404 Not Found", Vec::new(), "text/plain".to_owned())
                    };
                    let response = format!(
                        "HTTP/1.1 {status}\r\ncontent-length: {}\r\ncontent-type: {content_type}\r\nconnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(response.as_bytes()).await;
                    let _ = socket.write_all(&body).await;
                });
            }
        });
        address
    }

    #[test]
    fn origin_and_proxy_resolution_match_the_upstream_rules() {
        assert_eq!(resolve_market_origin(true, Some("http://127.0.0.1:9/path")), MARKET_ORIGIN);
        assert_eq!(resolve_market_origin(false, Some("http://127.0.0.1:9/path")), "http://127.0.0.1:9");
        assert_eq!(resolve_market_origin(false, Some("file:///tmp")), MARKET_ORIGIN);
        assert_eq!(
            resolve_release_proxies(false, Some("http://proxy.test/, not-a-url, https://x.test/no-slash")),
            vec!["http://proxy.test/"]
        );
        assert_eq!(
            github_proxy_urls("https://github.com/a/b/releases/download/t/x.zip", &["https://proxy.test/".to_owned()]),
            vec!["https://proxy.test/https://github.com/a/b/releases/download/t/x.zip"]
        );
    }

    #[tokio::test]
    async fn cached_catalog_readme_and_signed_market_install_round_trip() {
        let unique = now_ms();
        let root = std::env::temp_dir().join(format!("folia-market-client-{unique}-{}", std::process::id()));
        let cache_dir = root.join("cache");
        let user_mods = root.join("user-mods");
        let (zip_bytes, digest) = fixture_zip();
        let zip_sha256 = sha256_hex(&zip_bytes);
        let catalog = json!({
            "format": CATALOG_FORMAT,
            "version": 3,
            "mods": [{
                "id": "more-progress-buttons",
                "name": "Progress Buttons",
                "version": "1.0.0",
                "digest": digest,
                "download": {
                    "url": "/downloads/more-progress-buttons-1.0.0.zip",
                    "sha256": zip_sha256,
                    "size": zip_bytes.len()
                },
                "readme": "/readmes/more-progress-buttons-1.0.0.md"
            }]
        });
        let catalog_bytes = catalog.to_string().into_bytes();
        let address = test_server(vec![
            ("/catalog.json".to_owned(), catalog_bytes, "application/json".to_owned()),
            ("/downloads/more-progress-buttons-1.0.0.zip".to_owned(), zip_bytes, "application/zip".to_owned()),
            ("/readmes/more-progress-buttons-1.0.0.md".to_owned(), b"# readme\n".to_vec(), "text/markdown".to_owned()),
        ])
        .await;
        let origin = format!("http://{address}");
        let phases = Arc::new(StdMutex::new(Vec::new()));
        let progress_phases = Arc::clone(&phases);
        let market = ModMarket::new(
            origin,
            cache_dir,
            user_mods.clone(),
            Vec::new(),
            Some(Arc::new(move |progress| {
                progress_phases.lock().unwrap().push(progress.phase);
            })),
        )
        .unwrap();

        let catalog_response = market.catalog(true).await;
        assert!(catalog_response.error.is_none(), "catalog error: {:?}", catalog_response.error);
        assert_eq!(catalog_response.catalog.as_ref().unwrap().mods.len(), 1);
        assert!(!catalog_response.stale);

        let readme_url = catalog_response.catalog.as_ref().unwrap().mods[0].readme_url.clone().unwrap();
        let readme = market.readme(&readme_url).await;
        assert_eq!(readme.text.as_deref(), Some("# readme\n"));

        let install = market
            .install(
                "more-progress-buttons",
                ModSystemGate { mod_system_enabled: true, community_enabled: true },
            )
            .await;
        assert!(install.ok(), "install error: {:?}", install.error);
        assert!(user_mods.join("more-progress-buttons/client.mjs").is_file());
        assert!(user_mods.join("more-progress-buttons/folium.sig.json").is_file());
        let seen = phases.lock().unwrap();
        assert!(seen.iter().any(|phase| phase == "download"));
        assert!(seen.iter().any(|phase| phase == "verify"));
        assert!(seen.iter().any(|phase| phase == "install"));
        assert_eq!(seen.last().map(String::as_str), Some("done"));
        let _ = fs::remove_dir_all(root);
    }
}
