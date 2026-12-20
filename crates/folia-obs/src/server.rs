use std::collections::HashMap;
use std::convert::Infallible;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use base64::Engine;
use bytes::Bytes;
use futures_util::stream;
use http_body_util::{BodyExt, Full, StreamBody};
use hyper::body::{Frame, Incoming};
use hyper::header::{ACCESS_CONTROL_ALLOW_ORIGIN, CACHE_CONTROL, CONNECTION, CONTENT_TYPE, HeaderValue};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use ring::rand::{SecureRandom, SystemRandom};
use serde::Serialize;
use serde_json::Value;
use tokio::net::TcpListener;
use tokio::sync::{Notify, mpsc};

type Body = http_body_util::combinators::BoxBody<Bytes, Infallible>;
type EventSender = mpsc::UnboundedSender<Bytes>;

#[derive(Debug, Clone)]
pub struct ObsServerConfig {
    pub enabled: bool,
    /// `0` is a native-test extension meaning an ephemeral loopback port. Upstream always uses its configured port.
    pub port: u16,
    /// Missing tokens are generated with upstream's 32-byte base64url shape; persistence remains host-owned.
    pub token: Option<String>,
    pub static_root: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsBrowserSourceStatus {
    pub enabled: bool,
    pub port: u16,
    pub token: Option<String>,
    pub url: Option<String>,
    pub client_count: usize,
}

#[derive(Default)]
struct LatestEvents {
    config: Option<Value>,
    clock: Option<Value>,
    audio: Option<Value>,
}

struct Shared {
    enabled: AtomicBool,
    port: u16,
    token: Mutex<String>,
    static_root: PathBuf,
    latest: Mutex<LatestEvents>,
    clients: Mutex<HashMap<u64, EventSender>>,
    next_client_id: Mutex<u64>,
}

pub struct ObsServerHandle {
    shared: Arc<Shared>,
    shutdown: Arc<Notify>,
    thread: Option<thread::JoinHandle<()>>,
}

impl ObsServerHandle {
    pub fn start(config: ObsServerConfig) -> std::io::Result<Self> {
        let listener = std::net::TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, config.port)))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let token = config.token.filter(|token| !token.trim().is_empty()).unwrap_or_else(generate_token);
        let shared = Arc::new(Shared {
            enabled: AtomicBool::new(config.enabled),
            port,
            token: Mutex::new(token),
            static_root: config.static_root,
            latest: Mutex::new(LatestEvents::default()),
            clients: Mutex::new(HashMap::new()),
            next_client_id: Mutex::new(0),
        });
        let shutdown = Arc::new(Notify::new());
        let server_shared = Arc::clone(&shared);
        let server_shutdown = Arc::clone(&shutdown);
        let thread = thread::Builder::new().name("folia-obs-browser-source".to_owned()).spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(runtime) => runtime,
                Err(_) => return,
            };
            runtime.block_on(run_server(listener, server_shared, server_shutdown));
        })?;
        Ok(Self { shared, shutdown, thread: Some(thread) })
    }

    pub fn port(&self) -> u16 {
        self.shared.port
    }

    pub fn token(&self) -> String {
        self.shared.token.lock().unwrap().clone()
    }

    /// Upstream regeneration rotates the stored token while the server keeps running; existing
    /// SSE clients are not disconnected, but new requests must use the new URL.
    pub fn regenerate_token(&self) -> String {
        let token = generate_token();
        *self.shared.token.lock().unwrap() = token.clone();
        token
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.shared.enabled.store(enabled, Ordering::SeqCst);
    }

    pub fn status(&self) -> ObsBrowserSourceStatus {
        status(&self.shared)
    }

    /// Null clears the retained payload without a broadcast, matching the upstream IPC handlers.
    pub fn publish_config(&self, payload: Value) {
        if payload.is_null() {
            self.shared.latest.lock().unwrap().config = None;
            return;
        }
        self.shared.latest.lock().unwrap().config = Some(payload.clone());
        broadcast(&self.shared, "config", &payload);
    }

    /// Null clears the retained payload without a broadcast, matching the upstream IPC handlers.
    pub fn publish_clock(&self, payload: Value) {
        if payload.is_null() {
            self.shared.latest.lock().unwrap().clock = None;
            return;
        }
        self.shared.latest.lock().unwrap().clock = Some(payload.clone());
        broadcast(&self.shared, "clock", &payload);
    }

    /// Null clears the retained payload without a broadcast, matching the upstream IPC handlers.
    pub fn publish_audio(&self, payload: Value) {
        if payload.is_null() {
            self.shared.latest.lock().unwrap().audio = None;
            return;
        }
        self.shared.latest.lock().unwrap().audio = Some(payload.clone());
        broadcast(&self.shared, "audio", &payload);
    }
}

impl Drop for ObsServerHandle {
    fn drop(&mut self) {
        self.shutdown.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn generate_token() -> String {
    let mut bytes = [0u8; 32];
    let _ = SystemRandom::new().fill(&mut bytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn encode_uri_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        let ascii = *byte as char;
        if ascii.is_ascii_alphanumeric() || matches!(ascii, '-' | '_' | '.' | '!' | '~' | '*' | '\'' | '(' | ')') {
            out.push(ascii);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn status(shared: &Shared) -> ObsBrowserSourceStatus {
    let enabled = shared.enabled.load(Ordering::SeqCst);
    let token = shared.token.lock().unwrap().clone();
    let url = Some(format!("http://127.0.0.1:{}/obs?obs=1&token={}", shared.port, encode_uri_component(&token)));
    ObsBrowserSourceStatus {
        enabled,
        port: shared.port,
        token: Some(token),
        url,
        client_count: shared.clients.lock().unwrap().len(),
    }
}

fn broadcast(shared: &Shared, event_name: &str, payload: &Value) {
    let serialized = serde_json::to_string(payload).unwrap_or_default();
    let bytes = Bytes::from(format!("event: {event_name}\ndata: {serialized}\n\n"));
    shared.clients.lock().unwrap().retain(|_, client| client.send(bytes.clone()).is_ok());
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
                    let client_id = Arc::new(Mutex::new(None::<u64>));
                    let response_client_id = Arc::clone(&client_id);
                    let service_shared = Arc::clone(&shared);
                    let service = service_fn(move |request| {
                        respond(request, Arc::clone(&service_shared), Arc::clone(&response_client_id))
                    });
                    let mut builder = http1::Builder::new();
                    builder.timer(TokioTimer::new());
                    let _ = builder.serve_connection(TokioIo::new(stream), service).await;
                    if let Some(id) = *client_id.lock().unwrap() {
                        shared.clients.lock().unwrap().remove(&id);
                    }
                });
            }
        }
    }
}

fn full_response(status_code: StatusCode, content_type: &'static str, text: impl Into<Bytes>) -> Response<Body> {
    let mut response = Response::new(Full::new(text.into()).map_err(|never| match never {}).boxed());
    *response.status_mut() = status_code;
    response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    response.headers_mut().insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response.headers_mut().insert(ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    response
}

fn json_response(status_code: StatusCode, payload: &impl Serialize) -> Response<Body> {
    full_response(status_code, "application/json; charset=utf-8", serde_json::to_string(payload).unwrap_or_default())
}

fn text_response(status_code: StatusCode, text: &'static str) -> Response<Body> {
    full_response(status_code, "text/plain; charset=utf-8", text)
}

fn static_content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|extension| extension.to_str()).unwrap_or_default().to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        _ => "application/octet-stream",
    }
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return None;
            }
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn resolve_static_path(root: &Path, pathname: &str) -> Option<PathBuf> {
    let normalized = if pathname == "/" || pathname == "/obs" { "/index.html" } else { pathname };
    let decoded = percent_decode(normalized)?;
    let mut out = root.to_path_buf();
    for component in Path::new(decoded.as_str()).components() {
        match component {
            Component::RootDir | Component::CurDir => {}
            Component::Normal(part) => out.push(part),
            Component::ParentDir | Component::Prefix(_) => return None,
        }
    }
    Some(out)
}

fn serve_static(shared: &Shared, pathname: &str) -> Response<Body> {
    let Some(path) = resolve_static_path(&shared.static_root, pathname) else {
        return text_response(StatusCode::FORBIDDEN, "Forbidden");
    };
    let Ok(bytes) = std::fs::read(&path) else {
        return text_response(StatusCode::NOT_FOUND, "Not found");
    };
    let mut response = full_response(StatusCode::OK, static_content_type(&path), bytes);
    if path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.ends_with("index.html")) {
        response.headers_mut().insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    } else {
        response.headers_mut().insert(CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable"));
    }
    response.headers_mut().remove(ACCESS_CONTROL_ALLOW_ORIGIN);
    response
}

fn token_matches(shared: &Shared, query: Option<&str>) -> bool {
    query
        .and_then(|query| {
            url::form_urlencoded::parse(query.as_bytes()).find(|(key, _)| key == "token").map(|(_, value)| value)
        })
        .is_some_and(|value| value.as_ref() == shared.token.lock().unwrap().as_str())
}

async fn respond(
    request: Request<Incoming>,
    shared: Arc<Shared>,
    connection_client_id: Arc<Mutex<Option<u64>>>,
) -> Result<Response<Body>, Infallible> {
    let path = request.uri().path().to_owned();
    let query = request.uri().query().map(str::to_owned);
    let method = request.method().clone();

    if path == "/obs/health" && method == Method::GET {
        return Ok(json_response(StatusCode::OK, &status(&shared)));
    }

    if !shared.enabled.load(Ordering::SeqCst) {
        return Ok(json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            &serde_json::json!({"error":"OBS browser source is disabled."}),
        ));
    }

    if path == "/obs/events" && method == Method::GET {
        if !token_matches(&shared, query.as_deref()) {
            return Ok(json_response(StatusCode::UNAUTHORIZED, &serde_json::json!({"error":"Unauthorized."})));
        }
        let id = {
            let mut next = shared.next_client_id.lock().unwrap();
            *next += 1;
            *next
        };
        let (sender, receiver) = mpsc::unbounded_channel::<Bytes>();
        let _ = sender.send(Bytes::from_static(b": connected\n\n"));
        {
            let latest = shared.latest.lock().unwrap();
            for (name, payload) in [("config", &latest.config), ("clock", &latest.clock), ("audio", &latest.audio)] {
                if let Some(payload) = payload {
                    let serialized = serde_json::to_string(payload).unwrap_or_default();
                    let _ = sender.send(Bytes::from(format!("event: {name}\ndata: {serialized}\n\n")));
                }
            }
        }
        shared.clients.lock().unwrap().insert(id, sender);
        *connection_client_id.lock().unwrap() = Some(id);

        let body_stream = stream::unfold(receiver, |mut receiver| async move {
            receiver.recv().await.map(|bytes| (Ok::<Frame<Bytes>, Infallible>(Frame::data(bytes)), receiver))
        });
        let mut response = Response::new(StreamBody::new(body_stream).map_err(|never| match never {}).boxed());
        response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("text/event-stream; charset=utf-8"));
        response.headers_mut().insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        response.headers_mut().insert(CONNECTION, HeaderValue::from_static("keep-alive"));
        response.headers_mut().insert("x-accel-buffering", HeaderValue::from_static("no"));
        response.headers_mut().insert(ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
        return Ok(response);
    }

    if path == "/obs" && method == Method::GET && !token_matches(&shared, query.as_deref()) {
        return Ok(json_response(StatusCode::UNAUTHORIZED, &serde_json::json!({"error":"Unauthorized."})));
    }

    Ok(serve_static(&shared, &path))
}
