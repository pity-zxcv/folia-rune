// Tokenized loopback source bridge used by mpv: local bytes and remote streams are never exposed in process arguments.

use std::collections::HashMap;
use std::convert::Infallible;
use std::io::{Read, Seek, SeekFrom};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

use bytes::Bytes;
use futures_util::{StreamExt, stream};
use http_body_util::{BodyExt, Full, StreamBody};
use hyper::body::Incoming;
use hyper::header::{ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, RANGE};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use ring::rand::{SecureRandom, SystemRandom};
use tokio::net::TcpListener;
use tokio::sync::Notify;

const DEFAULT_CHUNK_SIZE: usize = 1024 * 1024;
const TOKEN_CHARS: usize = 32;

type Body = http_body_util::combinators::BoxBody<Bytes, Infallible>;
type LocalReader = Arc<dyn Fn(u64, usize) -> std::io::Result<Vec<u8>> + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceErrorCode {
    SourceUnreachable,
    SourceRejected,
}

#[derive(Clone)]
struct LocalBacking {
    size: u64,
    mime_type: String,
    reader: LocalReader,
}

#[derive(Clone)]
enum SourceEntryKind {
    Local(LocalBacking),
    Remote {
        url: String,
        #[allow(dead_code)]
        host: String,
    },
}

#[derive(Clone)]
struct SourceEntry {
    kind: SourceEntryKind,
}

impl SourceEntry {
    fn local(size: u64, mime_type: String, reader: LocalReader) -> Self {
        Self { kind: SourceEntryKind::Local(LocalBacking { size, mime_type, reader }) }
    }

    fn remote(url: String, host: String) -> Self {
        Self { kind: SourceEntryKind::Remote { url, host } }
    }
}

struct Shared {
    sources: Mutex<HashMap<String, Arc<SourceEntry>>>,
    errors: Mutex<HashMap<String, SourceErrorCode>>,
    active: Mutex<HashMap<String, Vec<Arc<AtomicBool>>>>,
    http: reqwest::Client,
    chunk_size: usize,
}

impl Shared {
    fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn entry(&self, token: &str) -> Option<Arc<SourceEntry>> {
        Self::lock(&self.sources).get(token).cloned()
    }

    fn record_error(&self, token: &str, entry: &Arc<SourceEntry>, code: SourceErrorCode) {
        let still_registered = Self::lock(&self.sources).get(token).is_some_and(|current| Arc::ptr_eq(current, entry));
        if still_registered {
            Self::lock(&self.errors).entry(token.to_owned()).or_insert(code);
        }
    }

    fn clear_error(&self, token: &str, entry: &Arc<SourceEntry>) {
        let still_registered = Self::lock(&self.sources).get(token).is_some_and(|current| Arc::ptr_eq(current, entry));
        if still_registered {
            Self::lock(&self.errors).remove(token);
        }
    }

    fn watch_connection(&self, token: &str) -> Arc<AtomicBool> {
        let cancelled = Arc::new(AtomicBool::new(false));
        Self::lock(&self.active).entry(token.to_owned()).or_default().push(Arc::clone(&cancelled));
        cancelled
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisteredSource {
    pub token: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SourceBridgeError {
    #[error("local source needs a byte size")]
    InvalidLocalSource,
    #[error("remote source URL must be http or https")]
    InvalidRemoteUrl,
    #[error("source bridge is not listening")]
    NotListening,
    #[error("source bridge I/O failed: {0}")]
    Io(String),
}

impl From<std::io::Error> for SourceBridgeError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

/// Parsed single byte range. Invalid and multipart ranges are ignored upstream-style; only impossible ranges become 416.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByteRange {
    Exact { start: u64, end: u64 },
    Unsatisfiable,
}

pub fn parse_range_header(value: Option<&str>, size: u64) -> Option<ByteRange> {
    let value = value?;
    if value.contains(',') {
        return None;
    }
    let trimmed = value.trim();
    let bytes = trimmed.as_bytes();
    let mut cursor = 0_usize;
    while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
        cursor += 1;
    }
    if bytes.len() < cursor + 5 || !trimmed[cursor..cursor + 5].eq_ignore_ascii_case("bytes") {
        return None;
    }
    cursor += 5;
    while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
        cursor += 1;
    }
    if bytes.get(cursor) != Some(&b'=') {
        return None;
    }
    cursor += 1;
    while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
        cursor += 1;
    }
    let spec = &trimmed[cursor..];
    let (first, last) = spec.split_once('-')?;
    let first = first.trim();
    let last = last.trim();
    if first.is_empty() && last.is_empty() {
        return None;
    }
    if first.is_empty() {
        let suffix = last.parse::<u64>().ok()?;
        if suffix == 0 || size == 0 {
            return Some(ByteRange::Unsatisfiable);
        }
        return Some(ByteRange::Exact { start: size.saturating_sub(suffix), end: size - 1 });
    }
    let start = first.parse::<u64>().ok()?;
    let explicit_end = if last.is_empty() { None } else { Some(last.parse::<u64>().ok()?) };
    if explicit_end.is_some_and(|end| end < start) {
        return None;
    }
    if start >= size {
        return Some(ByteRange::Unsatisfiable);
    }
    let end = explicit_end.map_or(size - 1, |end| end.min(size - 1));
    Some(ByteRange::Exact { start, end })
}

fn empty_response(status: StatusCode) -> Response<Body> {
    let mut response = Response::new(Full::new(Bytes::new()).boxed());
    *response.status_mut() = status;
    response.headers_mut().insert(CONTENT_LENGTH, hyper::header::HeaderValue::from_static("0"));
    response
}

fn header_value_or(text: String, fallback: hyper::header::HeaderValue) -> hyper::header::HeaderValue {
    hyper::header::HeaderValue::from_str(&text).unwrap_or(fallback)
}

fn stream_body<S>(stream: S) -> Body
where
    S: futures_util::Stream<Item = Result<hyper::body::Frame<Bytes>, Infallible>> + Send + Sync + 'static,
{
    BodyExt::boxed(StreamBody::new(stream))
}

fn token_from_path(path: &str) -> Option<&str> {
    let token = path.strip_prefix('/')?.split('/').next()?;
    (token.len() == TOKEN_CHARS && token.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(token)
}

fn random_token(existing: &HashMap<String, Arc<SourceEntry>>) -> String {
    loop {
        let mut bytes = [0_u8; 16];
        if SystemRandom::new().fill(&mut bytes).is_ok() {
            let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
            if !existing.contains_key(&token) {
                return token;
            }
        } else {
            return format!(
                "{:032x}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|time| time.as_nanos())
                    .unwrap_or(0)
            );
        }
    }
}

fn safe_file_name(file_name: Option<&str>) -> String {
    let name = file_name.unwrap_or("audio");
    let sanitized: String =
        name.chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-') { character } else { '_' }
            })
            .collect();
    if sanitized.is_empty() { "audio".to_owned() } else { sanitized }
}

fn read_path_at(path: &Path, offset: u64, length: usize) -> std::io::Result<Vec<u8>> {
    let mut file = std::fs::File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut data = vec![0_u8; length];
    file.read_exact(&mut data)?;
    Ok(data)
}

fn rejected_content_type(content_type: &str) -> bool {
    let lower = content_type.to_ascii_lowercase();
    lower.contains("json") || lower.contains("xml") || lower.contains("html")
}

/// Owns the loopback HTTP bridge. mpv only receives `http://127.0.0.1:<port>/<token>/...` URLs.
pub struct SourceBridge {
    shared: Arc<Shared>,
    port: u16,
    shutdown: Arc<Notify>,
    thread: Option<thread::JoinHandle<()>>,
}

impl SourceBridge {
    pub fn start() -> Result<Self, SourceBridgeError> {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let listener = std::net::TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared {
            sources: Mutex::new(HashMap::new()),
            errors: Mutex::new(HashMap::new()),
            active: Mutex::new(HashMap::new()),
            http: reqwest::Client::new(),
            chunk_size: DEFAULT_CHUNK_SIZE,
        });
        let shutdown = Arc::new(Notify::new());
        let server_shared = Arc::clone(&shared);
        let server_shutdown = Arc::clone(&shutdown);
        let thread = thread::Builder::new().name("folia-hifi-source-bridge".to_owned()).spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(runtime) => runtime,
                Err(_) => return,
            };
            runtime.block_on(run_server(listener, server_shared, server_shutdown));
        })?;
        Ok(Self { shared, port, shutdown, thread: Some(thread) })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    fn allocate(&self, entry: SourceEntry, file_name: Option<&str>) -> RegisteredSource {
        let token = {
            let mut sources = Shared::lock(&self.shared.sources);
            let token = random_token(&sources);
            sources.insert(token.clone(), Arc::new(entry));
            token
        };
        RegisteredSource {
            url: format!("http://127.0.0.1:{}/{}/{}", self.port, token, safe_file_name(file_name)),
            token,
        }
    }

    /// Registers byte access to a local source. The callback is invoked off the HTTP response path and may slice a file-like object.
    pub fn register_local_reader(
        &self,
        size: u64,
        mime_type: impl Into<String>,
        file_name: Option<&str>,
        reader: LocalReader,
    ) -> Result<RegisteredSource, SourceBridgeError> {
        let mime_type = mime_type.into();
        let safe_mime = if mime_type.bytes().all(|byte| (0x20..=0x7e).contains(&byte)) && !mime_type.is_empty() {
            mime_type
        } else {
            "application/octet-stream".to_owned()
        };
        Ok(self.allocate(SourceEntry::local(size, safe_mime, reader), file_name))
    }

    /// Native local files are read directly by the host; unlike the browser implementation no renderer round-trip is needed.
    pub fn register_local_file(
        &self,
        path: impl Into<PathBuf>,
        mime_type: impl Into<String>,
    ) -> Result<RegisteredSource, SourceBridgeError> {
        let path = path.into();
        let size = std::fs::metadata(&path)?.len();
        let file_name = path.file_name().and_then(|name| name.to_str()).map(str::to_owned);
        let reader: LocalReader = Arc::new(move |offset, length| read_path_at(&path, offset, length));
        self.register_local_reader(size, mime_type, file_name.as_deref(), reader)
    }

    /// Registers an authenticated remote stream. The original URL remains only in process memory and is never placed in mpv arguments.
    pub fn register_remote(
        &self,
        url_text: &str,
        file_name: Option<&str>,
    ) -> Result<RegisteredSource, SourceBridgeError> {
        let parsed = url::Url::parse(url_text).map_err(|_| SourceBridgeError::InvalidRemoteUrl)?;
        if parsed.scheme() != "http" && parsed.scheme() != "https" {
            return Err(SourceBridgeError::InvalidRemoteUrl);
        }
        let host = parsed.host_str().unwrap_or_default().to_owned();
        Ok(self.allocate(SourceEntry::remote(parsed.to_string(), host), file_name))
    }

    /// Revokes a token and asks active pump loops for that token to truncate their responses.
    pub fn revoke(&self, token: &str) {
        Shared::lock(&self.shared.sources).remove(token);
        Shared::lock(&self.shared.errors).remove(token);
        if let Some(connections) = Shared::lock(&self.shared.active).remove(token) {
            for cancelled in connections {
                cancelled.store(true, Ordering::Release);
            }
        }
    }

    pub fn revoke_all(&self) {
        let tokens: Vec<String> = Shared::lock(&self.shared.sources).keys().cloned().collect();
        for token in tokens {
            self.revoke(&token);
        }
    }

    pub fn source_error(&self, token: &str) -> Option<SourceErrorCode> {
        Shared::lock(&self.shared.errors).get(token).copied()
    }
}

impl Drop for SourceBridge {
    fn drop(&mut self) {
        self.revoke_all();
        self.shutdown.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

async fn run_server(listener: std::net::TcpListener, shared: Arc<Shared>, shutdown: Arc<Notify>) {
    let Ok(listener) = TcpListener::from_std(listener) else { return };
    loop {
        tokio::select! {
            _ = shutdown.notified() => break,
            accepted = listener.accept() => {
                let Ok((stream, _peer)) = accepted else { continue };
                let shared = Arc::clone(&shared);
                tokio::spawn(async move {
                    let service = service_fn(move |request| respond(request, Arc::clone(&shared)));
                    let mut builder = http1::Builder::new();
                    builder.timer(TokioTimer::new());
                    let _ = builder.serve_connection(TokioIo::new(stream), service).await;
                });
            }
        }
    }
}

async fn respond(request: Request<Incoming>, shared: Arc<Shared>) -> Result<Response<Body>, Infallible> {
    if request.method() != Method::GET && request.method() != Method::HEAD {
        return Ok(empty_response(StatusCode::METHOD_NOT_ALLOWED));
    }
    let Some(token) = token_from_path(request.uri().path()).map(str::to_owned) else {
        return Ok(empty_response(StatusCode::NOT_FOUND));
    };
    let Some(entry) = shared.entry(&token) else {
        return Ok(empty_response(StatusCode::NOT_FOUND));
    };
    let head = request.method() == Method::HEAD;
    let range = request.headers().get(RANGE).and_then(|value| value.to_str().ok()).map(str::to_owned);
    let response = match &entry.kind {
        SourceEntryKind::Local(local) => local_response(&shared, &token, &entry, local, range.as_deref(), head),
        SourceEntryKind::Remote { url, .. } => remote_response(&shared, &token, &entry, url, range, head).await,
    };
    Ok(response)
}

fn local_response(
    shared: &Arc<Shared>,
    token: &str,
    entry: &Arc<SourceEntry>,
    local: &LocalBacking,
    range_header: Option<&str>,
    head: bool,
) -> Response<Body> {
    let range = parse_range_header(range_header, local.size);
    if range == Some(ByteRange::Unsatisfiable) {
        let mut response = empty_response(StatusCode::RANGE_NOT_SATISFIABLE);
        response.headers_mut().insert(
            CONTENT_RANGE,
            header_value_or(format!("bytes */{}", local.size), hyper::header::HeaderValue::from_static("bytes */0")),
        );
        return response;
    }
    let (start, end, partial) = match range {
        Some(ByteRange::Exact { start, end }) => (start, end, true),
        _ => (0, local.size.saturating_sub(1), false),
    };
    let length = if local.size == 0 { 0 } else { end + 1 - start };
    let cancelled = shared.watch_connection(token);
    let token_owned = token.to_owned();
    let entry_owned = Arc::clone(entry);
    let shared_owned = Arc::clone(shared);
    let local_owned = local.clone();
    let chunk_size = shared.chunk_size;
    let body_stream = stream::unfold((start, false), move |(position, mut done)| {
        let cancelled = Arc::clone(&cancelled);
        let token = token_owned.clone();
        let entry = Arc::clone(&entry_owned);
        let shared = Arc::clone(&shared_owned);
        let local = local_owned.clone();
        async move {
            if done || position > end || length == 0 || cancelled.load(Ordering::Acquire) {
                return None;
            }
            let amount = usize::try_from((end + 1 - position).min(chunk_size as u64)).unwrap_or(chunk_size);
            let read = tokio::task::spawn_blocking(move || (local.reader)(position, amount)).await;
            let data = match read {
                Ok(Ok(data)) if !data.is_empty() => data,
                _ => {
                    shared.record_error(&token, &entry, SourceErrorCode::SourceUnreachable);
                    return None;
                }
            };
            let advanced = position + data.len() as u64;
            if advanced > end {
                done = true;
                shared.clear_error(&token, &entry);
            }
            Some((Ok::<_, Infallible>(hyper::body::Frame::data(Bytes::from(data))), (advanced, done)))
        }
    });
    let mut response = Response::new(if head { Full::new(Bytes::new()).boxed() } else { stream_body(body_stream) });
    *response.status_mut() = if partial { StatusCode::PARTIAL_CONTENT } else { StatusCode::OK };
    response.headers_mut().insert(ACCEPT_RANGES, hyper::header::HeaderValue::from_static("bytes"));
    response.headers_mut().insert(
        CONTENT_TYPE,
        local.mime_type.parse().unwrap_or_else(|_| hyper::header::HeaderValue::from_static("application/octet-stream")),
    );
    response
        .headers_mut()
        .insert(CONTENT_LENGTH, header_value_or(length.to_string(), hyper::header::HeaderValue::from_static("0")));
    if partial {
        response.headers_mut().insert(
            CONTENT_RANGE,
            header_value_or(
                format!("bytes {start}-{end}/{}", local.size),
                hyper::header::HeaderValue::from_static("bytes */0"),
            ),
        );
    }
    response
}

async fn remote_response(
    shared: &Arc<Shared>,
    token: &str,
    entry: &Arc<SourceEntry>,
    url: &str,
    range: Option<String>,
    head: bool,
) -> Response<Body> {
    let method = if head { reqwest::Method::HEAD } else { reqwest::Method::GET };
    let mut request = shared.http.request(method, url);
    if let Some(range) = range {
        request = request.header(reqwest::header::RANGE, range);
    }
    let upstream = match request.send().await {
        Ok(response) => response,
        Err(_) => {
            shared.record_error(token, entry, SourceErrorCode::SourceUnreachable);
            return empty_response(StatusCode::BAD_GATEWAY);
        }
    };
    let status = upstream.status();
    let content_type = upstream
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    if rejected_content_type(&content_type) {
        shared.record_error(token, entry, SourceErrorCode::SourceRejected);
        return empty_response(StatusCode::BAD_GATEWAY);
    }
    if status.as_u16() >= 400 {
        shared.record_error(token, entry, SourceErrorCode::SourceUnreachable);
        return empty_response(status);
    }

    let mut response_builder = Response::new(Full::new(Bytes::new()).boxed());
    *response_builder.status_mut() = status;
    let decoded = upstream
        .headers()
        .get(reqwest::header::CONTENT_ENCODING)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|encoding| !encoding.eq_ignore_ascii_case("identity"));
    for name in [
        reqwest::header::CONTENT_TYPE,
        reqwest::header::CONTENT_LENGTH,
        reqwest::header::CONTENT_RANGE,
        reqwest::header::ACCEPT_RANGES,
    ] {
        if decoded && name == reqwest::header::CONTENT_LENGTH {
            continue;
        }
        if let Some(value) = upstream.headers().get(&name)
            && let Ok(value) = hyper::header::HeaderValue::from_bytes(value.as_bytes())
        {
            response_builder.headers_mut().insert(name, value);
        }
    }
    if head {
        return response_builder;
    }

    let cancelled = shared.watch_connection(token);
    let token_owned = token.to_owned();
    let entry_owned = Arc::clone(entry);
    let shared_owned = Arc::clone(shared);
    let upstream_stream = upstream.bytes_stream();
    let body_stream = stream::unfold((upstream_stream, false), move |(mut upstream_stream, done)| {
        let cancelled = Arc::clone(&cancelled);
        let token = token_owned.clone();
        let entry = Arc::clone(&entry_owned);
        let shared = Arc::clone(&shared_owned);
        async move {
            if done || cancelled.load(Ordering::Acquire) {
                return None;
            }
            match upstream_stream.next().await {
                Some(Ok(bytes)) => {
                    Some((Ok::<_, Infallible>(hyper::body::Frame::data(bytes)), (upstream_stream, done)))
                }
                Some(Err(_)) => {
                    shared.record_error(&token, &entry, SourceErrorCode::SourceUnreachable);
                    None
                }
                None => {
                    shared.clear_error(&token, &entry);
                    None
                }
            }
        }
    });
    *response_builder.body_mut() = stream_body(body_stream);
    response_builder
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_ranges_follow_http_semantics() {
        assert_eq!(parse_range_header(Some("bytes=2-4"), 10), Some(ByteRange::Exact { start: 2, end: 4 }));
        assert_eq!(parse_range_header(Some("bytes=2-"), 10), Some(ByteRange::Exact { start: 2, end: 9 }));
        assert_eq!(parse_range_header(Some("bytes=-3"), 10), Some(ByteRange::Exact { start: 7, end: 9 }));
        assert_eq!(parse_range_header(Some("bytes=10-"), 10), Some(ByteRange::Unsatisfiable));
        assert_eq!(parse_range_header(Some("bytes=4-2"), 10), None);
        assert_eq!(parse_range_header(Some("bytes=1-2,4-5"), 10), None);
    }

    #[tokio::test]
    async fn local_reader_is_served_by_token_with_ranges_and_revocation() {
        let bridge = SourceBridge::start().expect("bridge starts");
        let bytes = Arc::new(b"0123456789".to_vec());
        let reader: LocalReader = Arc::new(move |offset, length| {
            let start = offset as usize;
            let end = (start + length).min(bytes.len());
            Ok(bytes[start..end].to_vec())
        });
        let source = bridge.register_local_reader(10, "audio/flac", Some("test.flac"), reader).expect("registered");
        let client = reqwest::Client::new();
        let ranged =
            client.get(&source.url).header(reqwest::header::RANGE, "bytes=2-5").send().await.expect("response");
        assert_eq!(ranged.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            ranged.headers().get(reqwest::header::CONTENT_RANGE).and_then(|value| value.to_str().ok()),
            Some("bytes 2-5/10")
        );
        assert_eq!(ranged.bytes().await.expect("body").as_ref(), b"2345");
        let missing = client
            .get(format!("http://127.0.0.1:{}/{}/x", bridge.port(), "0".repeat(32)))
            .send()
            .await
            .expect("response");
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
        bridge.revoke(&source.token);
        let revoked = client.get(&source.url).send().await.expect("response");
        assert_eq!(revoked.status(), StatusCode::NOT_FOUND);
    }
    #[tokio::test]
    async fn remote_stream_is_proxied_without_credentials_in_the_bridge_url() {
        let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).expect("upstream binds");
        let upstream_port = listener.local_addr().expect("addr").port();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut stream, _) = listener.accept().expect("accepted");
            let mut request = [0_u8; 2048];
            let _ = stream.read(&mut request);
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: audio/flac\r\nContent-Length: 4\r\nConnection: close\r\n\r\nabcd")
                .expect("written");
        });
        let bridge = SourceBridge::start().expect("bridge starts");
        let source = bridge
            .register_remote(
                &format!("http://127.0.0.1:{upstream_port}/stream?u=secret-user&t=secret-token"),
                Some("remote.flac"),
            )
            .expect("registered");
        assert!(!source.url.contains("secret-user"));
        assert!(!source.url.contains("secret-token"));
        let response = reqwest::Client::new().get(&source.url).send().await.expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.bytes().await.expect("body").as_ref(), b"abcd");
    }
}
